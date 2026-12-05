//! The three-way merge of Org files, entry by entry. It never leaves conflict
//! markers: an entry both sides changed in incompatible ways is kept twice, the
//! other side's copy tagged `:SYNC_CONFLICT:`.

use std::collections::HashMap;

use crate::diff::{Chunk, diff3, merge_lines};
use crate::org::{
    self, Body, CONFLICT_TAG, Doc, Drawer, Entry, Heading, Norm, PLANNING_KINDS, content,
    terminator, text_key, with_conflict_tag,
};

/// What the merge had to do beyond taking one side's text.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Stats {
    /// Entries changed on both sides, merged field by field.
    pub merged: usize,
    /// Entries kept twice, the other side's copy tagged.
    pub duplicated: usize,
    /// Entries one side deleted and the other changed: kept, tagged.
    pub kept: usize,
    /// The text before the first heading changed on both sides in the same place.
    pub preamble_conflict: bool,
}

#[derive(Debug)]
pub struct Merged {
    pub text: String,
    pub stats: Stats,
}

/// Merges `ours` and `theirs`, both descended from `base`.
pub fn merge(base: &str, ours: &str, theirs: &str) -> Merged {
    merge_with(base, ours, theirs, &[])
}

/// Like [`merge`], with TODO keywords besides the defaults and those of the
/// files' `#+TODO:` lines (as set in Emacs' `org-todo-keywords`).
pub fn merge_with(base: &str, ours: &str, theirs: &str, extra_keywords: &[String]) -> Merged {
    let stats = Stats::default();
    if ours == theirs || base == theirs {
        return Merged {
            text: ours.to_string(),
            stats,
        };
    }
    if base == ours {
        return Merged {
            text: theirs.to_string(),
            stats,
        };
    }
    let mut keywords = org::keywords(base);
    for w in org::keywords(ours)
        .into_iter()
        .chain(org::keywords(theirs))
        .chain(extra_keywords.iter().cloned())
    {
        if !keywords.contains(&w) {
            keywords.push(w);
        }
    }
    let mut m = Merger {
        keywords,
        stats,
        out: Vec::new(),
    };
    let (b, o, t) = (org::parse(base), org::parse(ours), org::parse(theirs));
    let preamble = m.preamble(&b, &o, &t);
    m.entries(&b, &o, &t);
    let mut lines = preamble;
    lines.extend(place_duplicates(std::mem::take(&mut m.out)));
    Merged {
        text: join(lines, ours),
        stats: m.stats,
    }
}

/// An entry ready for output; `dup` is the other side's copy, which goes after
/// this entry's subtree.
struct Out {
    level: usize,
    lines: Vec<String>,
    dup: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Key {
    level: usize,
    title: String,
    nth: usize,
}

struct Merger {
    keywords: Vec<String>,
    stats: Stats,
    out: Vec<Out>,
}

enum EntryMerge {
    Lines(Vec<String>),
    Conflict,
}

fn entry_lines(e: &Entry) -> Vec<String> {
    let mut v = vec![e.heading.clone()];
    v.extend(e.body.iter().cloned());
    v
}

fn tagged_lines(e: &Entry) -> Vec<String> {
    let mut v = vec![with_conflict_tag(&e.heading)];
    v.extend(e.body.iter().cloned());
    v
}

fn same(a: &Entry, b: &Entry) -> bool {
    a.heading == b.heading && a.body == b.body
}

impl Merger {
    fn keys(&self, doc: &Doc) -> Vec<Key> {
        let mut seen: HashMap<(usize, String), usize> = HashMap::new();
        doc.entries
            .iter()
            .map(|e| {
                let title = Heading::parse(&e.heading, &self.keywords).title;
                let n = seen.entry((e.level, title.clone())).or_default();
                *n += 1;
                Key {
                    level: e.level,
                    title,
                    nth: *n,
                }
            })
            .collect()
    }

    fn norm(&self, e: &Entry) -> Norm {
        Norm::of(e, &self.keywords)
    }

    fn preamble(&mut self, b: &Doc, o: &Doc, t: &Doc) -> Vec<String> {
        if let Some(lines) = merge_lines(&b.preamble, &o.preamble, &t.preamble, text_key) {
            return lines;
        }
        self.stats.preamble_conflict = true;
        let mut lines = o.preamble.clone();
        if lines.last().is_some_and(|l| terminator(l).is_empty()) {
            lines.last_mut().unwrap().push('\n');
        }
        lines.push(format!(
            "# {CONFLICT_TAG}: the header as the other side had it:\n"
        ));
        lines.extend(t.preamble.iter().map(|l| format!("# {}\n", content(l))));
        lines
    }

    fn entries(&mut self, b: &Doc, o: &Doc, t: &Doc) {
        let (kb, ko, kt) = (self.keys(b), self.keys(o), self.keys(t));
        let index =
            |keys: &[Key]| -> HashMap<Key, usize> { keys.iter().cloned().zip(0..).collect() };
        let (ib, io, it) = (index(&kb), index(&ko), index(&kt));
        // An entry moved on one side is met twice: where it was, still there in the base
        // and on the other side, and where it went. It is written where it went.
        let mut written = std::collections::HashSet::new();
        for chunk in diff3(&kb, &ko, &kt) {
            match chunk {
                Chunk::Stable {
                    b: bi,
                    o: oi,
                    t: ti,
                } => {
                    self.both(Some(&b.entries[bi]), &o.entries[oi], &t.entries[ti]);
                }
                Chunk::Unstable {
                    b: br,
                    o: or,
                    t: tr,
                } => {
                    let (in_b, in_o, in_t) = (&kb[br], &ko[or], &kt[tr]);
                    let mut order: Vec<Key> = in_o.to_vec();
                    order.extend(in_t.iter().filter(|k| !in_o.contains(k)).cloned());
                    for k in order {
                        let moved_away = in_b.contains(&k)
                            && ((in_o.contains(&k) && !in_t.contains(&k) && it.contains_key(&k))
                                || (in_t.contains(&k)
                                    && !in_o.contains(&k)
                                    && io.contains_key(&k)));
                        if moved_away || !written.insert(k.clone()) {
                            continue;
                        }
                        let be = ib.get(&k).map(|&i| &b.entries[i]);
                        let oe = io.get(&k).map(|&i| &o.entries[i]);
                        let te = it.get(&k).map(|&i| &t.entries[i]);
                        match (oe, te) {
                            (Some(oe), Some(te)) => self.both(be, oe, te),
                            (Some(e), None) | (None, Some(e)) => self.one(be, e),
                            (None, None) => {}
                        }
                    }
                }
            }
        }
    }

    /// An entry only one side has: inserted there, or deleted on the other side.
    fn one(&mut self, base: Option<&Entry>, e: &Entry) {
        match base {
            None => self.out.push(Out {
                level: e.level,
                lines: entry_lines(e),
                dup: None,
            }),
            Some(b) if same(b, e) || self.norm(b) == self.norm(e) => {}
            Some(_) => {
                // Deleted on one side, changed on the other: keep it, visibly.
                self.stats.kept += 1;
                self.out.push(Out {
                    level: e.level,
                    lines: tagged_lines(e),
                    dup: None,
                });
            }
        }
    }

    /// An entry both sides have.
    fn both(&mut self, base: Option<&Entry>, o: &Entry, t: &Entry) {
        let lines = match self.merge_entry(base, o, t) {
            EntryMerge::Lines(lines) => lines,
            EntryMerge::Conflict => {
                self.stats.duplicated += 1;
                self.out.push(Out {
                    level: o.level,
                    lines: entry_lines(o),
                    dup: Some(tagged_lines(t)),
                });
                return;
            }
        };
        self.out.push(Out {
            level: o.level,
            lines,
            dup: None,
        });
    }

    fn merge_entry(&mut self, base: Option<&Entry>, o: &Entry, t: &Entry) -> EntryMerge {
        if same(o, t) {
            return EntryMerge::Lines(entry_lines(o));
        }
        if let Some(b) = base {
            if same(b, o) {
                return EntryMerge::Lines(entry_lines(t));
            }
            if same(b, t) {
                return EntryMerge::Lines(entry_lines(o));
            }
        }
        let (no, nt) = (self.norm(o), self.norm(t));
        if no == nt {
            return EntryMerge::Lines(entry_lines(o));
        }
        let Some(b) = base else {
            return EntryMerge::Conflict;
        };
        let nb = self.norm(b);
        if nb == no {
            return EntryMerge::Lines(entry_lines(t));
        }
        if nb == nt {
            return EntryMerge::Lines(entry_lines(o));
        }
        match self.merge_fields(b, o, t) {
            Some(lines) => {
                self.stats.merged += 1;
                EntryMerge::Lines(lines)
            }
            None => EntryMerge::Conflict,
        }
    }

    /// Both sides changed the entry: each part is merged on its own.
    fn merge_fields(&self, b: &Entry, o: &Entry, t: &Entry) -> Option<Vec<String>> {
        let kw = &self.keywords;
        let (hb, ho, ht) = (
            Heading::parse(&b.heading, kw),
            Heading::parse(&o.heading, kw),
            Heading::parse(&t.heading, kw),
        );
        let heading = Heading {
            level: o.level,
            keyword: merge3(&hb.keyword, &ho.keyword, &ht.keyword, |_, _| None)?,
            priority: merge3(&hb.priority, &ho.priority, &ht.priority, |_, _| None)?,
            title: merge3(&hb.title, &ho.title, &ht.title, |_, _| None)?,
            tags: merge_set(&hb.tags, &ho.tags, &ht.tags),
        };
        let (bb, bo, bt) = (
            Body::parse(&b.body),
            Body::parse(&o.body),
            Body::parse(&t.body),
        );

        let mut planning = std::collections::BTreeMap::new();
        for kind in PLANNING_KINDS {
            let get = |body: &Body| body.planning.get(*kind).cloned();
            let v = merge3(&get(&bb), &get(&bo), &get(&bt), |x, y| match (x, y) {
                (Some(x), Some(y)) if *kind == "CLOSED" || is_repeater(x) || is_repeater(y) => {
                    Some(Some(later(x, y)))
                }
                _ => None,
            })?;
            if let Some(v) = v {
                planning.insert(kind.to_string(), v);
            }
        }

        let mut names: Vec<String> = bo.drawers.iter().map(|d| d.name.clone()).collect();
        for d in bt.drawers.iter().chain(&bb.drawers) {
            if !names.contains(&d.name) {
                names.push(d.name.clone());
            }
        }
        let mut drawers = Vec::new();
        for name in &names {
            let (db, dor, dt) = (bb.drawer(name), bo.drawer(name), bt.drawer(name));
            if let Some(items) = merge_drawer(name, db, dor, dt)? {
                drawers.push((name.clone(), items));
            }
        }

        let text = merge_lines(&bb.text, &bo.text, &bt.text, text_key)?;

        // Rendering: ours' layout, the side's own lines wherever a part equals it.
        let nl = match terminator(&o.heading) {
            "" => "\n",
            t => t,
        };
        let mut lines = Vec::new();
        let sorted = |h: &Heading| {
            let mut h = h.clone();
            h.tags.sort();
            h
        };
        let merged_sorted = sorted(&heading);
        if merged_sorted == sorted(&ho) {
            lines.push(o.heading.clone());
        } else if merged_sorted == sorted(&ht) {
            lines.push(format!("{}{nl}", content(&t.heading)));
        } else {
            lines.push(format!(
                "{}{nl}",
                heading.render(org::tags_end_column(&o.heading))
            ));
        }

        let indent = bo
            .planning_lines
            .first()
            .or(bo.drawers.first().map(|d| &d.raw[0]))
            .or(bt.planning_lines.first())
            .map(|l| leading_ws(l))
            .unwrap_or_default();
        if planning == bo.planning {
            lines.extend(bo.planning_lines.iter().cloned());
        } else if planning == bt.planning {
            lines.extend(
                bt.planning_lines
                    .iter()
                    .map(|l| format!("{indent}{}{nl}", content(l).trim_start())),
            );
        } else if !planning.is_empty() {
            let items: Vec<String> = ["CLOSED", "DEADLINE", "SCHEDULED"]
                .iter()
                .filter_map(|k| planning.get(*k).map(|v| format!("{k}: {v}")))
                .collect();
            lines.push(format!("{indent}{}{nl}", items.join(" ")));
        }

        for (name, items) in &drawers {
            let norm = |d: Option<&Drawer>| d.map(drawer_items);
            if norm(bo.drawer(name)).as_ref() == Some(items) {
                lines.extend(bo.drawer(name).unwrap().raw.iter().cloned());
            } else if norm(bt.drawer(name)).as_ref() == Some(items) {
                let d = bt.drawer(name).unwrap();
                let ind = bo
                    .drawer(name)
                    .map(|d| leading_ws(&d.raw[0]))
                    .unwrap_or_else(|| indent.clone());
                lines.extend(
                    d.raw
                        .iter()
                        .map(|l| format!("{ind}{}{nl}", content(l).trim_start())),
                );
            } else {
                let ind = bo
                    .drawer(name)
                    .or(bt.drawer(name))
                    .map(|d| leading_ws(&d.raw[0]))
                    .unwrap_or_else(|| indent.clone());
                lines.push(format!("{ind}:{name}:{nl}"));
                lines.extend(items.iter().map(|i| format!("{ind}{i}{nl}")));
                lines.push(format!("{ind}:END:{nl}"));
            }
        }
        lines.extend(bo.lead.iter().cloned());
        lines.extend(text);
        lines.extend(bo.trail.iter().cloned());
        Some(lines)
    }
}

/// A drawer's lines as compared and as rebuilt: properties as `:KEY: value`.
fn drawer_items(d: &Drawer) -> Vec<String> {
    if d.name == "PROPERTIES" {
        d.properties()
            .into_iter()
            .map(|(k, v)| format!(":{k}: {v}"))
            .collect()
    } else {
        d.items.clone()
    }
}

/// The merged drawer's lines, None when it is gone; the outer None is a conflict.
fn merge_drawer(
    name: &str,
    b: Option<&Drawer>,
    o: Option<&Drawer>,
    t: Option<&Drawer>,
) -> Option<Option<Vec<String>>> {
    let items = |d: Option<&Drawer>| d.map(drawer_items);
    let (ib, io, it) = (items(b), items(o), items(t));
    if io == it || ib == io {
        return Some(it);
    }
    if ib == it {
        return Some(io);
    }
    match name {
        "PROPERTIES" => {
            let props = |d: Option<&Drawer>| d.map(|d| d.properties()).unwrap_or_default();
            let (pb, po, pt) = (props(b), props(o), props(t));
            let mut keys: Vec<String> = po.iter().map(|(k, _)| k.clone()).collect();
            for (k, _) in pt.iter().chain(&pb) {
                if !keys.contains(k) {
                    keys.push(k.clone());
                }
            }
            let get = |p: &[(String, String)], k: &str| {
                p.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone())
            };
            let mut out = Vec::new();
            for k in keys {
                let v = merge3(&get(&pb, &k), &get(&po, &k), &get(&pt, &k), |x, y| {
                    match (x, y) {
                        (Some(x), Some(y)) if k == "LAST_REPEAT" => Some(Some(later(x, y))),
                        _ => None,
                    }
                })?;
                if let Some(v) = v {
                    out.push(format!(":{k}: {v}"));
                }
            }
            Some((!out.is_empty() || o.is_some() || t.is_some()).then_some(out))
        }
        "LOGBOOK" => {
            // Notes from both sides; the other side's new ones on top, like a fresh note.
            let (lb, lo, lt) = (
                ib.unwrap_or_default(),
                io.unwrap_or_default(),
                it.unwrap_or_default(),
            );
            let mut out: Vec<String> = lt
                .iter()
                .filter(|l| !lb.contains(l) && !lo.contains(l))
                .cloned()
                .collect();
            out.extend(
                lo.into_iter()
                    .filter(|l| !(lb.contains(l) && !lt.contains(l))),
            );
            Some(Some(out))
        }
        _ => {
            let (lb, lo, lt) = (
                ib.unwrap_or_default(),
                io.unwrap_or_default(),
                it.unwrap_or_default(),
            );
            merge_lines(&lb, &lo, &lt, |l| l.to_string()).map(Some)
        }
    }
}

fn merge3<T: PartialEq + Clone>(
    b: &T,
    o: &T,
    t: &T,
    resolve: impl FnOnce(&T, &T) -> Option<T>,
) -> Option<T> {
    if o == t || b == t {
        Some(o.clone())
    } else if b == o {
        Some(t.clone())
    } else {
        resolve(o, t)
    }
}

fn merge_set(b: &[String], o: &[String], t: &[String]) -> Vec<String> {
    let mut out: Vec<String> = o
        .iter()
        .filter(|x| !(b.contains(x) && !t.contains(x)))
        .cloned()
        .collect();
    out.extend(
        t.iter()
            .filter(|x| !b.contains(x) && !o.contains(x))
            .cloned(),
    );
    out
}

/// The date and time of a timestamp, comparable as text.
fn stamp_key(s: &str) -> (String, String) {
    let date = s
        .trim_start_matches(['<', '['])
        .get(..10)
        .unwrap_or("")
        .to_string();
    let time = s
        .split(|c: char| c.is_whitespace() || c == '>' || c == ']')
        .find(|w| {
            let mut p = w.split(':');
            matches!((p.next(), p.next(), p.next()), (Some(h), Some(m), None)
                if (1..=2).contains(&h.len()) && m.len() == 2 && h.chars().chain(m.chars()).all(|c| c.is_ascii_digit()))
        })
        .map(|w| format!("{w:0>5}"))
        .unwrap_or_default();
    (date, time)
}

fn later(a: &str, b: &str) -> String {
    if stamp_key(b) > stamp_key(a) {
        b.to_string()
    } else {
        a.to_string()
    }
}

fn is_repeater(stamp: &str) -> bool {
    stamp.split_whitespace().any(|w| {
        let w = w.trim_end_matches(['>', ']']);
        let digits = w
            .strip_prefix(".+")
            .or_else(|| w.strip_prefix("++"))
            .or_else(|| w.strip_prefix('+'));
        digits.is_some_and(|d| d.chars().next().is_some_and(|c| c.is_ascii_digit()))
    })
}

fn leading_ws(line: &str) -> String {
    line.chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

/// The output lines, each other side's copy right after the subtree of the entry it duplicates.
fn place_duplicates(out: Vec<Out>) -> Vec<String> {
    let mut lines = Vec::new();
    let mut pending: Vec<(usize, Vec<String>)> = Vec::new();
    for o in out {
        while pending.last().is_some_and(|(level, _)| *level >= o.level) {
            lines.extend(pending.pop().unwrap().1);
        }
        lines.extend(o.lines);
        if let Some(dup) = o.dup {
            pending.push((o.level, dup));
        }
    }
    while let Some((_, dup)) = pending.pop() {
        lines.extend(dup);
    }
    lines
}

/// The lines as one text: every line but the last ends with a line break, and the
/// end of the file is as in `ours`.
fn join(mut lines: Vec<String>, ours: &str) -> String {
    let nl = if ours.contains("\r\n") { "\r\n" } else { "\n" };
    let n = lines.len();
    for (i, l) in lines.iter_mut().enumerate() {
        if i + 1 < n && terminator(l).is_empty() {
            l.push_str(nl);
        }
    }
    let mut text = lines.concat();
    if !ours.is_empty() && !ours.ends_with('\n') {
        while text.ends_with('\n') {
            text.pop();
            if text.ends_with('\r') {
                text.pop();
            }
        }
    } else if !text.is_empty() && !text.ends_with('\n') {
        text.push_str(nl);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps() {
        assert_eq!(
            later("[2026-11-21 Sat 13:12]", "[2026-11-21 Sat 9:05]"),
            "[2026-11-21 Sat 13:12]"
        );
        assert_eq!(
            later("<2026-12-04 Fri>", "<2026-12-11 Fri>"),
            "<2026-12-11 Fri>"
        );
        assert!(is_repeater("<2027-01-04 Mon 14:00 +7w>"));
        assert!(is_repeater("<2026-12-25 Fri .+3m>"));
        assert!(is_repeater("<2026-12-25 Fri ++1d>"));
        assert!(!is_repeater("<2026-12-25 Fri>"));
        assert!(!is_repeater("<2026-12-25 Fri 10:00-11:00>"));
    }

    #[test]
    fn sets() {
        let v = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        assert_eq!(merge_set(&v("a b"), &v("a b c"), &v("b d")), v("b c d"));
    }
}
