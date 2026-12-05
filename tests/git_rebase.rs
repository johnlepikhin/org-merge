//! git runs the driver in a rebase and a merge, as git-sync does.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Repo(PathBuf);

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("org-merge-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let r = Repo(dir);
        r.git(&["init", "-q", "-b", "master"]);
        r.git(&["config", "merge.org.name", "org-mode entry-wise merge"]);
        let driver = format!("{} %O %A %B %P", env!("CARGO_BIN_EXE_org-merge"));
        r.git(&["config", "merge.org.driver", &driver]);
        r.write(".gitattributes", "*.org merge=org\n");
        r
    }

    fn git(&self, args: &[&str]) -> std::process::Output {
        Command::new("git")
            .args(args)
            .current_dir(&self.0)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .env("GIT_EDITOR", "true")
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) {
        let out = self.git(args);
        assert!(
            out.status.success(),
            "git {args:?}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn write(&self, f: &str, text: &str) {
        fs::write(self.0.join(f), text).unwrap();
    }

    fn read(&self, f: &str) -> String {
        fs::read_to_string(self.0.join(f)).unwrap()
    }

    fn commit(&self, f: &str, text: &str, msg: &str) {
        self.write(f, text);
        self.ok(&["add", "-A"]);
        self.ok(&["commit", "-q", "-m", msg]);
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(Path::new(&self.0));
    }
}

const BASE: &str = "* TODO dentist\n  SCHEDULED: <2026-12-21 Mon>\n* TODO blood test\nSCHEDULED: <2026-12-04 Fri>\n\nFasting, 8am\n";
// The desktop: closed in Emacs, and a new entry added after it.
const DESKTOP: &str = "* TODO dentist\n  SCHEDULED: <2026-12-21 Mon>\n* DONE blood test\nSCHEDULED: <2026-12-04 Fri>\n\nFasting, 8am\n* TODO buy a water filter\n";
// The phone: closed in Orgzly.
const PHONE: &str = "* TODO dentist\n  SCHEDULED: <2026-12-21 Mon>\n\n* DONE blood test\n  CLOSED: [2026-12-04 Fri 19:52] SCHEDULED: <2026-12-04 Fri>\n\nFasting, 8am\n\n";
const MERGED: &str = "* TODO dentist\n  SCHEDULED: <2026-12-21 Mon>\n\n* DONE blood test\nCLOSED: [2026-12-04 Fri 19:52] SCHEDULED: <2026-12-04 Fri>\n\nFasting, 8am\n* TODO buy a water filter\n";

#[test]
fn a_rebase_of_the_phone_onto_the_desktop_goes_through() {
    let r = Repo::new("rebase");
    r.commit("t.org", BASE, "base");
    r.ok(&["checkout", "-q", "-b", "phone"]);
    r.commit("t.org", PHONE, "phone");
    r.ok(&["checkout", "-q", "master"]);
    r.commit("t.org", DESKTOP, "desktop");
    r.ok(&["checkout", "-q", "phone"]);
    r.ok(&["rebase", "master"]);
    assert_eq!(r.read("t.org"), MERGED);
}

#[test]
fn a_merge_goes_through_too() {
    let r = Repo::new("merge");
    r.commit("t.org", BASE, "base");
    r.ok(&["checkout", "-q", "-b", "phone"]);
    r.commit("t.org", PHONE, "phone");
    r.ok(&["checkout", "-q", "master"]);
    r.commit("t.org", DESKTOP, "desktop");
    r.ok(&["merge", "-q", "--no-edit", "phone"]);
    // In a merge, ours is the desktop: the same result.
    assert_eq!(r.read("t.org"), MERGED);
}

#[test]
fn without_the_attribute_git_conflicts_as_before() {
    let r = Repo::new("plain");
    r.write(".gitattributes", "");
    r.commit("t.org", BASE, "base");
    r.ok(&["checkout", "-q", "-b", "phone"]);
    r.commit("t.org", PHONE, "phone");
    r.ok(&["checkout", "-q", "master"]);
    r.commit("t.org", DESKTOP, "desktop");
    r.ok(&["checkout", "-q", "phone"]);
    assert!(!r.git(&["rebase", "master"]).status.success());
}
