//! Merges of the kinds that conflicted between Orgzly and Emacs.

use org_merge::{Stats, merge};

fn check(base: &str, ours: &str, theirs: &str, expected: &str) -> Stats {
    let m = merge(base, ours, theirs);
    assert_eq!(
        m.text, expected,
        "\n--- got ---\n{}\n--- expected ---\n{}",
        m.text, expected
    );
    assert!(!m.text.contains("<<<<<<<"));
    m.stats
}

const HEAD: &str = "#+FILETAGS: home\n#+PROPERTY: LOGGING nil\n\n";

#[test]
fn closing_one_entry_and_adding_the_next_one() {
    let base = format!("{HEAD}* TODO a\nSCHEDULED: <2026-12-04 Fri>\n* TODO c\n");
    let ours = format!(
        "{HEAD}* DONE a\nCLOSED: [2026-12-04 Fri 09:00] SCHEDULED: <2026-12-04 Fri>\n* TODO c\n"
    );
    let theirs =
        format!("{HEAD}* TODO a\nSCHEDULED: <2026-12-04 Fri>\n\n* TODO b\n  text\n\n* TODO c\n");
    // The blank line Orgzly put after `a` is whitespace only: ours' `a` wins as a whole.
    let expected = format!(
        "{HEAD}* DONE a\nCLOSED: [2026-12-04 Fri 09:00] SCHEDULED: <2026-12-04 Fri>\n* TODO b\n  text\n\n* TODO c\n"
    );
    let s = check(&base, &ours, &theirs, &expected);
    assert_eq!(s, Stats::default());
}

#[test]
fn the_same_entry_closed_in_emacs_and_in_orgzly() {
    // Emacs marked it DONE without CLOSED; Orgzly wrote CLOSED, indented it and added blank lines.
    let base = "* TODO dentist\n  SCHEDULED: <2026-12-21 Mon>\n* TODO blood test\nSCHEDULED: <2026-12-04 Fri>\n\nFasting, 8am\n";
    let ours = "* TODO dentist\n  SCHEDULED: <2026-12-21 Mon>\n* DONE blood test\nSCHEDULED: <2026-12-04 Fri>\n\nFasting, 8am\n";
    let theirs = "* TODO dentist\n  SCHEDULED: <2026-12-21 Mon>\n\n* DONE blood test\n  CLOSED: [2026-12-04 Fri 19:52] SCHEDULED: <2026-12-04 Fri>\n\nFasting, 8am\n\n";
    // The blank line Orgzly added after `dentist` is that entry's only change: taken.
    let expected = "* TODO dentist\n  SCHEDULED: <2026-12-21 Mon>\n\n* DONE blood test\nCLOSED: [2026-12-04 Fri 19:52] SCHEDULED: <2026-12-04 Fri>\n\nFasting, 8am\n";
    let s = check(base, ours, theirs, expected);
    assert_eq!(s.merged, 1);
    assert_eq!(s.duplicated, 0);
}

#[test]
fn the_same_entry_closed_on_both_sides_at_different_times() {
    let base = "* TODO a\n";
    let ours = "* DONE a\nCLOSED: [2026-12-04 Fri 09:00]\n";
    let theirs = "* DONE a\n  CLOSED: [2026-12-04 Fri 19:52]\n";
    check(
        base,
        ours,
        theirs,
        "* DONE a\nCLOSED: [2026-12-04 Fri 19:52]\n",
    );
}

#[test]
fn a_repeating_task_done_on_both_sides() {
    let base = "* TODO Haircut\n  SCHEDULED: <2026-11-23 Mon +7w>\n  :PROPERTIES:\n  :LAST_REPEAT: [2026-10-05 Mon 10:00]\n  :END:\n";
    let ours = "* TODO Haircut\n  SCHEDULED: <2027-01-11 Mon +7w>\n  :PROPERTIES:\n  :LAST_REPEAT: [2026-11-23 Mon 09:00]\n  :END:\n";
    let theirs = "* TODO Haircut\n  SCHEDULED: <2027-01-11 Mon +7w>\n  :PROPERTIES:\n  :LAST_REPEAT: [2026-11-23 Mon 13:12]\n  :END:\n";
    let expected = "* TODO Haircut\n  SCHEDULED: <2027-01-11 Mon +7w>\n  :PROPERTIES:\n  :LAST_REPEAT: [2026-11-23 Mon 13:12]\n  :END:\n";
    check(base, ours, theirs, expected);
}

#[test]
fn a_repeating_task_shifted_differently_takes_the_later_date_and_both_logbooks() {
    let base = "* TODO x\n  SCHEDULED: <2026-11-01 Sun .+1w>\n  :LOGBOOK:\n  - old\n  :END:\n";
    let ours = "* TODO x\n  SCHEDULED: <2026-11-08 Sun .+1w>\n  :LOGBOOK:\n  - ours note\n  - old\n  :END:\n";
    let theirs = "* TODO x\n  SCHEDULED: <2026-11-10 Tue .+1w>\n  :LOGBOOK:\n  - theirs note\n  - old\n  :END:\n";
    let expected = "* TODO x\n  SCHEDULED: <2026-11-10 Tue .+1w>\n  :LOGBOOK:\n  - theirs note\n  - ours note\n  - old\n  :END:\n";
    check(base, ours, theirs, expected);
}

#[test]
fn new_entries_on_both_sides_at_the_same_place() {
    let base = "* a\n* z\n";
    let ours = "* a\n* b\n* z\n";
    let theirs = "* a\n* c\n** c1\n* z\n";
    check(base, ours, theirs, "* a\n* b\n* c\n** c1\n* z\n");
}

#[test]
fn text_edited_on_both_sides_keeps_the_other_copy_after_the_subtree() {
    let base = "* TODO a :x:\ntext\n** child\n* b\n";
    let ours = "* TODO a :x:\nours text\n** child\n* b\n";
    let theirs = "* TODO a :x:\ntheirs text\n** child\n* b\n";
    let expected =
        "* TODO a :x:\nours text\n** child\n* TODO a :x:SYNC_CONFLICT:\ntheirs text\n* b\n";
    let s = check(base, ours, theirs, expected);
    assert_eq!(s.duplicated, 1);
}

#[test]
fn text_edits_in_different_places_of_one_entry_merge() {
    let base = "* a\n1\n2\n3\n4\n";
    let ours = "* DONE a\n1 ours\n2\n3\n4\n";
    let theirs = "* a\n1\n2\n3\n4 theirs\n";
    check(base, ours, theirs, "* DONE a\n1 ours\n2\n3\n4 theirs\n");
}

#[test]
fn deleted_on_one_side_and_changed_on_the_other_is_kept_tagged() {
    let base = "* a\n* TODO b\n* c\n";
    let ours = "* a\n* c\n"; // archived in Emacs
    let theirs = "* a\n* DONE b\n* c\n"; // closed in Orgzly
    let s = check(base, ours, theirs, "* a\n* DONE b :SYNC_CONFLICT:\n* c\n");
    assert_eq!(s.kept, 1);
    // Deleted and untouched: gone.
    check(base, ours, "* a\nnote\n* TODO b\n* c\n", "* a\nnote\n* c\n");
}

#[test]
fn an_entry_moved_on_one_side() {
    let base = "* a\n* b\n* c\n";
    let ours = "* b\n* a\n* c\n";
    let theirs = "* a\ntext\n* b\n* c\n";
    check(base, ours, theirs, "* b\n* a\ntext\n* c\n");
}

#[test]
fn the_header_merges_as_text() {
    let base = "#+TITLE: x\n\n* a\n";
    let ours = "#+TITLE: x\n#+STARTUP: overview\n\n* a\n";
    let theirs = "#+TITLE: x\n\n* a\nnote\n";
    check(
        base,
        ours,
        theirs,
        "#+TITLE: x\n#+STARTUP: overview\n\n* a\nnote\n",
    );
    let s = check(
        "#+TITLE: x\n* a\n",
        "#+TITLE: y\n* a\n",
        "#+TITLE: z\n* a\n",
        "#+TITLE: y\n# SYNC_CONFLICT: the header as the other side had it:\n# #+TITLE: z\n* a\n",
    );
    assert!(s.preamble_conflict);
}

#[test]
fn same_titles_are_told_apart_by_order() {
    let base = "* Rescue drills\n** a\n* Rope drills\n** a\n";
    let ours = "* Rescue drills\n** a\nours\n* Rope drills\n** a\n";
    let theirs = "* Rescue drills\n** a\n* Rope drills\n** a\ntheirs\n";
    check(
        base,
        ours,
        theirs,
        "* Rescue drills\n** a\nours\n* Rope drills\n** a\ntheirs\n",
    );
}

#[test]
fn line_ends_are_kept() {
    check(
        "* a\r\n* b\r\n",
        "* a\r\nx\r\n* b\r\n",
        "* a\r\n* b\r\ny\r\n",
        "* a\r\nx\r\n* b\r\ny\r\n",
    );
    check("* a\n* b", "* a\nx\n* b", "* a\n* b\ny", "* a\nx\n* b\ny");
}

#[test]
fn a_file_without_headings() {
    check("a\nb\nc\n", "A\nb\nc\n", "a\nb\nC\n", "A\nb\nC\n");
}

#[test]
fn tags_and_priority_merge() {
    let base = "* TODO a :x:\n";
    let ours = "* TODO [#A] a :x:\n";
    let theirs = "* TODO a :x:y:\nbody\n";
    check(base, ours, theirs, "* TODO [#A] a :x:y:\nbody\n");
}

#[test]
fn keywords_beyond_the_defaults() {
    // WAIT is no default keyword: without it, `WAIT a` and `DONE a` are different entries.
    let base = "* WAIT a\n* z\n";
    let ours = "* DONE a\n* z\n";
    let theirs = "* WAIT a\nnote\n* z\n";
    let kw = vec!["WAIT".to_string()];
    let m = org_merge::merge_with(base, ours, theirs, &kw);
    assert_eq!(m.text, "* DONE a\nnote\n* z\n");
    // The file's own #+TODO: line counts too.
    let head = "#+TODO: WAIT | DONE\n";
    let m = merge(
        &format!("{head}{base}"),
        &format!("{head}{ours}"),
        &format!("{head}{theirs}"),
    );
    assert_eq!(m.text, format!("{head}* DONE a\nnote\n* z\n"));
}
