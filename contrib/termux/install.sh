#!/data/data/com.termux/files/usr/bin/bash
#
# Builds org-merge in Termux (Android) and makes it the merge driver of a
# repository, e.g. the one Orgzly syncs with.
#
# Usage: bash install.sh SRC REPO
#   SRC   a copy of this crate (Cargo.toml and src/), e.g. on shared storage
#   REPO  the notes repository
#
# The binary goes to ~/bin: make sure ~/bin is on PATH wherever git runs
# (scripts started by Termux:Tasker or termux-job-scheduler get no login PATH).
set -eu
src=${1:?usage: install.sh SRC REPO}
repo=${2:?usage: install.sh SRC REPO}
build=$HOME/.cache/org-merge-build

command -v cargo >/dev/null || pkg install -y rust
rm -rf "$build"
mkdir -p "$build" "$HOME/bin"
cp -r "$src/Cargo.toml" "$src/src" "$build/"
(cd "$build" && cargo build --release)
install -m 700 "$build/target/release/org-merge" "$HOME/bin/org-merge"

git -C "$repo" config merge.org.name "org-mode entry-wise merge"
git -C "$repo" config merge.org.driver "org-merge %O %A %B %P"
"$HOME/bin/org-merge" --version
