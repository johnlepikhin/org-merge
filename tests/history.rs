//! Past rebases of the real notes (`fixtures/private/N/FILE.{base,ours,theirs,resolved}`,
//! kept out of git). Skipped when the fixtures are absent. Run with `--nocapture` for
//! the report: what git merge-file did, what the driver did, and how its result differs
//! from what was resolved by hand then.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use org_merge::diff::lcs_pairs;
use org_merge::merge;

fn triples() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/private");
    let Ok(cases) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = cases
        .flatten()
        .filter(|c| c.path().is_dir())
        .flat_map(|c| fs::read_dir(c.path()).into_iter().flatten().flatten())
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|e| e == "base"))
        .map(|p| p.with_extension(""))
        .collect();
    out.sort();
    out
}

/// `general-TODO.org` + `base` → `general-TODO.org.base`.
fn with(stem: &Path, ext: &str) -> PathBuf {
    PathBuf::from(format!("{}.{ext}", stem.display()))
}

fn read(stem: &Path, ext: &str) -> Option<String> {
    fs::read_to_string(with(stem, ext)).ok()
}

fn git_conflicts(stem: &Path) -> i32 {
    let tmp = std::env::temp_dir().join(format!("org-merge-history-{}", std::process::id()));
    fs::copy(with(stem, "ours"), &tmp).unwrap();
    let status = Command::new("git")
        .arg("merge-file")
        .arg(&tmp)
        .arg(with(stem, "base"))
        .arg(with(stem, "theirs"))
        .status()
        .unwrap();
    fs::remove_file(&tmp).ok();
    status.code().unwrap_or(-1)
}

fn differing_lines(a: &str, b: &str) -> usize {
    let (a, b): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    a.len() + b.len() - 2 * lcs_pairs(&a, &b).len()
}

#[test]
fn past_rebases_merge_without_markers() {
    for stem in triples() {
        let (Some(b), Some(o), Some(t)) = (
            read(&stem, "base"),
            read(&stem, "ours"),
            read(&stem, "theirs"),
        ) else {
            continue;
        };
        let m = merge(&b, &o, &t);
        assert!(!m.text.contains("\n<<<<<<< "), "{stem:?}");
        // Merging is symmetric up to which side's copy comes first: same set of lines.
        let r = merge(&b, &t, &o);
        let sorted = |s: &str| {
            let mut v: Vec<String> = s
                .lines()
                .map(|l| l.trim_end().to_string())
                .filter(|l| !l.is_empty())
                .collect();
            v.sort();
            v
        };
        if m.stats.duplicated == 0 && m.stats.kept == 0 && m.stats.merged == 0 {
            assert_eq!(sorted(&m.text), sorted(&r.text), "{stem:?}: not symmetric");
        }
        let resolved = read(&stem, "resolved");
        println!(
            "{}: git merge-file conflicts={} | driver {:?} | lines differing from the hand-resolved: {}",
            stem.strip_prefix(env!("CARGO_MANIFEST_DIR"))
                .unwrap()
                .display(),
            git_conflicts(&stem),
            m.stats,
            resolved.map_or("-".to_string(), |r| differing_lines(&m.text, &r)
                .to_string()),
        );
    }
}

#[test]
fn invariants_on_real_files() {
    for stem in triples() {
        let versions: Vec<String> = ["base", "ours", "theirs"]
            .iter()
            .filter_map(|e| read(&stem, e))
            .collect();
        for b in &versions {
            for x in &versions {
                assert_eq!(&merge(b, x, x).text, x);
                assert_eq!(&merge(b, b, x).text, x);
                assert_eq!(&merge(b, x, b).text, x);
            }
        }
        // The same versions, but through the entry-wise path (no whole-file shortcut):
        // one side with a whitespace-only change.
        if let [b, o, _] = &versions[..] {
            let o2 = format!("{o}\n");
            let m = merge(b, o, &o2).text;
            assert!(
                m == *o || m == o2,
                "{stem:?}: a blank line changed more than itself"
            );
        }
    }
}
