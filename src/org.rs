//! The parts of an Org file the merge cares about: a preamble and a flat list of
//! entries (a heading line and the body up to the next heading), each entry's
//! heading, planning line, drawers and text.

use std::collections::BTreeMap;

/// TODO keywords known without a `#+TODO:` line or `--keywords`: Org's default
/// and the most common additions.
const DEFAULT_KEYWORDS: &[&str] = &[
    "TODO",
    "NEXT",
    "STARTED",
    "WAITING",
    "HOLD",
    "DONE",
    "CANCELED",
    "CANCELLED",
];

pub const CONFLICT_TAG: &str = "SYNC_CONFLICT";

/// Lines keep their line terminators, so unchanged text is written back byte for byte.
pub fn lines(text: &str) -> Vec<String> {
    text.split_inclusive('\n').map(String::from).collect()
}

/// A line without its terminator.
pub fn content(line: &str) -> &str {
    line.strip_suffix('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .unwrap_or(line)
}

/// The line's terminator: `"\r\n"`, `"\n"` or `""` for a last line without one.
pub fn terminator(line: &str) -> &str {
    &line[content(line).len()..]
}

#[derive(Debug, Clone)]
pub struct Doc {
    pub preamble: Vec<String>,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub level: usize,
    /// The heading line, raw.
    pub heading: String,
    /// The lines after the heading up to the next heading, raw.
    pub body: Vec<String>,
}

/// The level of a heading line (`* `, `** ` ...), or None for any other line.
pub fn heading_level(line: &str) -> Option<usize> {
    let line = content(line);
    let stars = line.bytes().take_while(|&b| b == b'*').count();
    (stars > 0 && matches!(line.as_bytes().get(stars), Some(b' ' | b'\t'))).then_some(stars)
}

pub fn parse(text: &str) -> Doc {
    let mut preamble = Vec::new();
    let mut entries: Vec<Entry> = Vec::new();
    for line in lines(text) {
        if let Some(level) = heading_level(&line) {
            entries.push(Entry {
                level,
                heading: line,
                body: Vec::new(),
            });
        } else if let Some(e) = entries.last_mut() {
            e.body.push(line);
        } else {
            preamble.push(line);
        }
    }
    Doc { preamble, entries }
}

/// The file's TODO keywords: `#+TODO:`, `#+SEQ_TODO:` and `#+TYP_TODO:` lines
/// anywhere in the text, plus the defaults.
pub fn keywords(text: &str) -> Vec<String> {
    let mut words: Vec<String> = DEFAULT_KEYWORDS.iter().map(|w| w.to_string()).collect();
    for line in text.lines() {
        let line = line.trim_start();
        let upper = line.get(..12).unwrap_or(line).to_ascii_uppercase();
        let rest = ["#+TODO:", "#+SEQ_TODO:", "#+TYP_TODO:"]
            .iter()
            .find(|p| upper.starts_with(*p))
            .map(|p| &line[p.len()..]);
        if let Some(rest) = rest {
            for w in rest.split_whitespace().filter(|w| *w != "|") {
                let w = w.split('(').next().unwrap_or(w);
                if !w.is_empty() && !words.iter().any(|x| x == w) {
                    words.push(w.to_string());
                }
            }
        }
    }
    words
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    pub level: usize,
    pub keyword: Option<String>,
    pub priority: Option<String>,
    /// Whitespace collapsed to single spaces.
    pub title: String,
    pub tags: Vec<String>,
}

impl Heading {
    pub fn parse(line: &str, keywords: &[String]) -> Heading {
        let line = content(line);
        let level = line.bytes().take_while(|&b| b == b'*').count();
        let mut rest = line[level..].trim();
        let mut tags = Vec::new();
        let pos = rest
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map_or(0, |(p, c)| p + c.len_utf8());
        let last = &rest[pos..];
        if is_tag_group(last) {
            tags = last
                .split(':')
                .filter(|t| !t.is_empty())
                .map(String::from)
                .collect();
            rest = rest[..pos].trim_end();
        }
        let mut keyword = None;
        if let Some(first) = rest.split_whitespace().next()
            && keywords.iter().any(|k| k == first)
        {
            keyword = Some(first.to_string());
            rest = rest[first.len()..].trim_start();
        }
        let mut priority = None;
        if rest.starts_with("[#")
            && let Some(end) = rest.find(']')
        {
            priority = Some(rest[2..end].to_string());
            rest = rest[end + 1..].trim_start();
        }
        let title = rest.split_whitespace().collect::<Vec<_>>().join(" ");
        Heading {
            level,
            keyword,
            priority,
            title,
            tags,
        }
    }

    /// The heading line, tags at the end.
    pub fn render(&self, tags_end_column: Option<usize>) -> String {
        let mut s = "*".repeat(self.level);
        for part in [
            &self.keyword,
            &self.priority.as_ref().map(|p| format!("[#{p}]")),
            &Some(self.title.clone()),
        ]
        .into_iter()
        .flatten()
        {
            if !part.is_empty() {
                s.push(' ');
                s.push_str(part);
            }
        }
        if !self.tags.is_empty() {
            let group = format!(":{}:", self.tags.join(":"));
            let width = s.chars().count();
            let pad = tags_end_column
                .and_then(|end| end.checked_sub(width + group.chars().count()))
                .filter(|&p| p >= 1)
                .unwrap_or(1);
            s.push_str(&" ".repeat(pad));
            s.push_str(&group);
        }
        s
    }
}

fn is_tag_group(s: &str) -> bool {
    s.len() > 2
        && s.starts_with(':')
        && s.ends_with(':')
        && s[1..s.len() - 1]
            .split(':')
            .all(|t| !t.is_empty() && !t.contains(char::is_whitespace))
}

/// The column where a heading line ends, if it has tags: kept when the heading is rebuilt.
pub fn tags_end_column(line: &str) -> Option<usize> {
    let c = content(line).trim_end();
    let last = c.rsplit(char::is_whitespace).next()?;
    is_tag_group(last).then(|| c.chars().count())
}

/// The heading line with the conflict tag added to its tags.
pub fn with_conflict_tag(line: &str) -> String {
    let (c, term) = (content(line), terminator(line));
    let trimmed = c.trim_end();
    if let Some(last) = trimmed.rsplit(char::is_whitespace).next()
        && is_tag_group(last)
        && trimmed.len() > last.len()
    {
        if last.split(':').any(|t| t == CONFLICT_TAG) {
            return line.to_string();
        }
        return format!("{trimmed}{CONFLICT_TAG}:{term}");
    }
    format!("{trimmed} :{CONFLICT_TAG}:{term}")
}

pub const PLANNING_KINDS: &[&str] = &["CLOSED", "DEADLINE", "SCHEDULED"];

/// An entry's body taken apart. Ranges index the body lines.
#[derive(Debug, Clone)]
pub struct Body {
    /// The planning lines, raw.
    pub planning_lines: Vec<String>,
    /// `CLOSED`, `DEADLINE`, `SCHEDULED` → timestamp, as written.
    pub planning: BTreeMap<String, String>,
    pub drawers: Vec<Drawer>,
    /// Blank lines before the text.
    pub lead: Vec<String>,
    /// The text without blank lines at its start and end.
    pub text: Vec<String>,
    /// Blank lines at the end: the separation from the next entry.
    pub trail: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Drawer {
    pub name: String,
    /// All lines, `:NAME:` to `:END:`, raw.
    pub raw: Vec<String>,
    /// The lines between `:NAME:` and `:END:`, trimmed.
    pub items: Vec<String>,
}

impl Drawer {
    /// `PROPERTIES` as key → value, values trimmed; other drawers empty.
    pub fn properties(&self) -> Vec<(String, String)> {
        self.items
            .iter()
            .filter_map(|l| {
                let l = l.strip_prefix(':')?;
                let (k, v) = l.split_once(':')?;
                Some((k.to_string(), v.trim().to_string()))
            })
            .collect()
    }
}

fn is_blank(line: &str) -> bool {
    content(line).trim().is_empty()
}

fn drawer_name(line: &str) -> Option<String> {
    let t = content(line).trim();
    let name = t.strip_prefix(':')?.strip_suffix(':')?;
    (!name.is_empty()
        && name != "END"
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-'))
    .then(|| name.to_string())
}

fn planning_items(line: &str) -> Option<Vec<(String, String)>> {
    let mut rest = content(line).trim();
    let mut items = Vec::new();
    while !rest.is_empty() {
        let kind = PLANNING_KINDS
            .iter()
            .find(|k| rest.starts_with(&format!("{k}:")))?;
        rest = rest[kind.len() + 1..].trim_start();
        let close = match rest.chars().next()? {
            '<' => '>',
            '[' => ']',
            _ => return None,
        };
        let end = rest.find(close)?;
        let mut stamp_end = end + 1;
        // A range: <a>--<b>.
        if rest[stamp_end..].starts_with("--")
            && let Some(e2) = rest[stamp_end + 2..].find(close)
        {
            stamp_end += 2 + e2 + 1;
        }
        items.push((kind.to_string(), rest[..stamp_end].to_string()));
        rest = rest[stamp_end..].trim_start();
    }
    (!items.is_empty()).then_some(items)
}

impl Body {
    pub fn parse(lines: &[String]) -> Body {
        let mut i = 0;
        let mut planning_lines = Vec::new();
        let mut planning = BTreeMap::new();
        while i < lines.len() {
            let Some(items) = planning_items(&lines[i]) else {
                break;
            };
            planning.extend(items);
            planning_lines.push(lines[i].clone());
            i += 1;
        }
        let mut drawers = Vec::new();
        while i < lines.len() {
            let Some(name) = drawer_name(&lines[i]) else {
                break;
            };
            let Some(end) = (i + 1..lines.len()).find(|&j| content(&lines[j]).trim() == ":END:")
            else {
                break;
            };
            if (i + 1..end).any(|j| heading_level(&lines[j]).is_some()) {
                break;
            }
            drawers.push(Drawer {
                name,
                raw: lines[i..=end].to_vec(),
                items: lines[i + 1..end]
                    .iter()
                    .map(|l| content(l).trim().to_string())
                    .collect(),
            });
            i = end + 1;
        }
        let rest = &lines[i..];
        let lead = rest.iter().take_while(|l| is_blank(l)).count();
        let trail = rest[lead..]
            .iter()
            .rev()
            .take_while(|l| is_blank(l))
            .count();
        Body {
            planning_lines,
            planning,
            drawers,
            lead: rest[..lead].to_vec(),
            text: rest[lead..rest.len() - trail].to_vec(),
            trail: rest[rest.len() - trail..].to_vec(),
        }
    }

    pub fn drawer(&self, name: &str) -> Option<&Drawer> {
        self.drawers.iter().find(|d| d.name == name)
    }
}

/// An entry as compared: what Emacs and Orgzly may write differently is gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Norm {
    pub heading: Heading,
    pub planning: BTreeMap<String, String>,
    pub drawers: BTreeMap<String, Vec<String>>,
    pub text: Vec<String>,
}

pub fn text_key(line: &str) -> String {
    content(line).trim_end().to_string()
}

impl Norm {
    pub fn of(e: &Entry, keywords: &[String]) -> Norm {
        let body = Body::parse(&e.body);
        let mut heading = Heading::parse(&e.heading, keywords);
        heading.tags.sort();
        let drawers = body
            .drawers
            .iter()
            .map(|d| {
                let items = if d.name == "PROPERTIES" {
                    d.properties()
                        .into_iter()
                        .map(|(k, v)| format!(":{k}: {v}"))
                        .collect()
                } else {
                    d.items.clone()
                };
                (d.name.clone(), items)
            })
            .collect();
        Norm {
            heading,
            planning: body.planning,
            drawers,
            text: body.text.iter().map(|l| text_key(l)).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kw() -> Vec<String> {
        keywords("#+TODO: TODO(t) WAIT(w) | DONE(d) CANCELED(c)\n")
    }

    #[test]
    fn heading_parts() {
        let h = Heading::parse("** TODO [#A] Café   visit    :home:work:\n", &kw());
        assert_eq!(h.level, 2);
        assert_eq!(h.keyword.as_deref(), Some("TODO"));
        assert_eq!(h.priority.as_deref(), Some("A"));
        assert_eq!(h.title, "Café visit");
        assert_eq!(h.tags, vec!["home", "work"]);
        let h = Heading::parse("* USB-C cable", &kw());
        assert_eq!(h.keyword, None);
        assert_eq!(h.title, "USB-C cable");
    }

    #[test]
    fn heading_render_keeps_tag_column() {
        let line = "* TODO a    :x:\n";
        let mut h = Heading::parse(line, &kw());
        h.keyword = Some("DONE".into());
        assert_eq!(h.render(tags_end_column(line)), "* DONE a    :x:");
    }

    #[test]
    fn conflict_tag() {
        assert_eq!(
            with_conflict_tag("* TODO a\n"),
            "* TODO a :SYNC_CONFLICT:\n"
        );
        assert_eq!(
            with_conflict_tag("* TODO a  :x:\n"),
            "* TODO a  :x:SYNC_CONFLICT:\n"
        );
        assert_eq!(
            with_conflict_tag("* a :SYNC_CONFLICT:\n"),
            "* a :SYNC_CONFLICT:\n"
        );
    }

    #[test]
    fn body_parts() {
        let b = lines(
            "  CLOSED: [2026-12-04 Fri 19:52] SCHEDULED: <2026-12-04 Fri>\n  :PROPERTIES:\n  :LAST_REPEAT: [2026-09-25 Fri 09:08]\n  :END:\n\ntext\n\n",
        );
        let body = Body::parse(&b);
        assert_eq!(body.planning["CLOSED"], "[2026-12-04 Fri 19:52]");
        assert_eq!(body.planning["SCHEDULED"], "<2026-12-04 Fri>");
        assert_eq!(
            body.drawers[0].properties(),
            vec![("LAST_REPEAT".into(), "[2026-09-25 Fri 09:08]".into())]
        );
        assert_eq!(body.lead.len(), 1);
        assert_eq!(body.text, vec!["text\n"]);
        assert_eq!(body.trail.len(), 1);
    }

    #[test]
    fn emacs_and_orgzly_closing_normalize_alike() {
        let kw = kw();
        let emacs = Entry {
            level: 1,
            heading: "* DONE blood test\n".into(),
            body: lines("CLOSED: [2026-12-04 Fri 19:52] SCHEDULED: <2026-12-04 Fri>\n\nFasting\n"),
        };
        let orgzly = Entry {
            level: 1,
            heading: "* DONE blood test\n".into(),
            body: lines(
                "  CLOSED: [2026-12-04 Fri 19:52] SCHEDULED: <2026-12-04 Fri>\n\nFasting  \n\n",
            ),
        };
        assert_eq!(Norm::of(&emacs, &kw), Norm::of(&orgzly, &kw));
    }
}
