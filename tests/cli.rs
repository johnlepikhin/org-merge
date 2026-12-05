//! The binary as git calls it.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn files(name: &str, base: &[u8], ours: &[u8], theirs: &[u8]) -> [PathBuf; 3] {
    let dir = std::env::temp_dir().join(format!("org-merge-cli-{name}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let paths = [dir.join("base"), dir.join("ours"), dir.join("theirs")];
    for (p, text) in paths.iter().zip([base, ours, theirs]) {
        fs::write(p, text).unwrap();
    }
    paths
}

fn run(args: &[&str], files: &[PathBuf; 3]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_org-merge"))
        .args(args)
        .args(files)
        .arg("notes.org")
        .output()
        .unwrap();
    (
        out.status.code().unwrap(),
        fs::read_to_string(&files[1]).unwrap_or_default(),
    )
}

#[test]
fn writes_the_merge_to_ours() {
    let f = files("ok", b"* a\n* b\n", b"* a\nx\n* b\n", b"* a\n* b\ny\n");
    assert_eq!(run(&[], &f), (0, "* a\nx\n* b\ny\n".to_string()));
}

#[test]
fn takes_keywords() {
    let f = files("kw", b"* WAIT a\n", b"* DONE a\n", b"* WAIT a\nnote\n");
    assert_eq!(
        run(&["--keywords", "WAIT,VERIFY"], &f),
        (0, "* DONE a\nnote\n".to_string())
    );
}

#[test]
fn falls_back_to_conflict_markers_on_non_utf8() {
    let f = files("bin", b"a\n\xff\n", b"b\n\xff\n", b"c\n\xff\n");
    let (code, _) = run(&[], &f);
    assert_eq!(code, 1);
    assert!(fs::read(&f[1]).unwrap().starts_with(b"<<<<<<< ours"));
}
