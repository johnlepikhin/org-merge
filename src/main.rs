//! `org-merge [--keywords WORDS] BASE OURS THEIRS [PATH]`: git's merge driver
//! interface (`driver = org-merge %O %A %B %P`). Writes the result to OURS and
//! exits 0. If the files cannot be merged entry-wise (not UTF-8, an internal
//! error), it falls back to `git merge-file`, whose conflict markers make git
//! report a conflict as it would without the driver.

use std::process::{Command, ExitCode};
use std::{env, fs, panic};

const USAGE: &str = "\
usage: org-merge [--keywords WORDS] BASE OURS THEIRS [PATH]

A git merge driver for Org mode files: merges entry by entry and never leaves
conflict markers. An entry changed on both sides in incompatible ways is kept
twice, the second copy tagged :SYNC_CONFLICT:.

  --keywords WORDS  TODO keywords besides TODO NEXT STARTED WAITING HOLD DONE
                    CANCELED CANCELLED and the files' #+TODO: lines, separated
                    by spaces or commas (e.g. \"WAIT VERIFY DELEGATED\")
  --version         print the version
  -h, --help        print this help

In .git/config or ~/.gitconfig:
  [merge \"org\"]
      name = org-mode entry-wise merge
      driver = org-merge %O %A %B %P
and in .gitattributes:
  *.org merge=org";

fn main() -> ExitCode {
    let mut keywords = Vec::new();
    let mut files = Vec::new();
    let mut args = env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--version" => {
                println!("org-merge {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "--keywords" => {
                let Some(words) = args.next() else {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                };
                keywords.extend(
                    words
                        .split(|c: char| c == ',' || c.is_whitespace())
                        .filter(|w| !w.is_empty() && *w != "|")
                        .map(|w| w.split('(').next().unwrap_or(w).to_string()),
                );
            }
            _ => files.push(a),
        }
    }
    if !(3..=4).contains(&files.len()) {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    let (base, ours, theirs) = (&files[0], &files[1], &files[2]);
    let path = files.get(3).map_or(ours.as_str(), String::as_str);

    let read = |p: &str| fs::read(p).ok().and_then(|b| String::from_utf8(b).ok());
    let merged = match (read(base), read(ours), read(theirs)) {
        (Some(b), Some(o), Some(t)) => {
            panic::catch_unwind(|| org_merge::merge_with(&b, &o, &t, &keywords)).ok()
        }
        _ => None,
    };
    let Some(merged) = merged else {
        eprintln!("org-merge: {path}: cannot merge entry-wise, falling back to git merge-file");
        return fallback(base, ours, theirs);
    };
    if let Err(e) = fs::write(ours, &merged.text) {
        eprintln!("org-merge: {path}: cannot write the result: {e}");
        return ExitCode::from(2);
    }
    let s = &merged.stats;
    let entries = |n: usize| {
        if n == 1 {
            "1 entry".to_string()
        } else {
            format!("{n} entries")
        }
    };
    let mut notes = Vec::new();
    if s.merged > 0 {
        notes.push(format!("{} merged field by field", entries(s.merged)));
    }
    if s.duplicated > 0 {
        notes.push(format!(
            "{} kept from both sides, tagged :SYNC_CONFLICT:",
            entries(s.duplicated)
        ));
    }
    if s.kept > 0 {
        notes.push(format!(
            "{} deleted on one side kept, tagged :SYNC_CONFLICT:",
            entries(s.kept)
        ));
    }
    if s.preamble_conflict {
        notes.push("header kept from both sides".to_string());
    }
    if !notes.is_empty() {
        eprintln!("org-merge: {path}: {}", notes.join("; "));
    }
    ExitCode::SUCCESS
}

fn fallback(base: &str, ours: &str, theirs: &str) -> ExitCode {
    let status = Command::new("git")
        .args([
            "merge-file",
            "-L",
            "ours",
            "-L",
            "base",
            "-L",
            "theirs",
            ours,
            base,
            theirs,
        ])
        .status();
    match status.map(|s| s.code()) {
        Ok(Some(0)) => ExitCode::SUCCESS,
        Ok(Some(c)) if c > 0 => ExitCode::from(1),
        _ => ExitCode::from(2),
    }
}
