# org-merge

A git merge driver for [Org mode](https://orgmode.org) files. It merges entry by
entry instead of line by line, and it never leaves conflict markers in your notes.

It was written for notes kept in git and edited in two places, typically Emacs on
a computer and [Orgzly](https://www.orgzlyrevived.com) on a phone, synced
automatically (git-sync, a cron job, Tasker). Plain `git merge` fails there all the
time: an automatic sync then stops until someone resolves the conflict by hand.

## What it merges

| Both sides... | git | org-merge |
|---|---|---|
| changed different entries that happen to be adjacent (closed one task, added another below it) | conflict | both changes |
| closed the same task, each app writing it its own way (`CLOSED:`, indentation, blank lines) | conflict | one entry, with `CLOSED:` |
| marked the same repeating task done (`SCHEDULED: <… +1w>`, `LAST_REPEAT`) | conflict | the later date and `LAST_REPEAT`, both `LOGBOOK` notes |
| changed different fields of one entry (state, priority, tags, properties, planning, body lines) | conflict if close | field by field |
| added entries at the same place | conflict | both entries |
| one moved an entry, the other edited it | conflict | the moved entry with the edit |
| one deleted an entry, the other edited it | conflict | the edited entry, tagged `:SYNC_CONFLICT:` |
| edited the same lines of an entry's text | conflict | both versions of the entry, the second tagged `:SYNC_CONFLICT:` |

The result is always a valid Org file. Search for the `SYNC_CONFLICT` tag
(in Emacs `C-c / m SYNC_CONFLICT`, in Orgzly `t.SYNC_CONFLICT`), keep the version
you want and delete the other.

Whitespace-only differences never conflict: when the sides differ only in
indentation of planning lines and drawers, trailing spaces or blank lines around
the text, the side git calls "ours" wins as a whole.

## How it works

The file is split into its header (text before the first heading) and a flat list
of entries, each one a heading line and the text up to the next heading. Entries
are matched by level and title (without TODO keyword, priority and tags), so
closing a task or retagging it keeps it the same entry; same titles are told apart
by their order.

The three lists of entries are compared with diff3. An entry changed on one side
takes that side's text byte for byte. An entry changed on both sides is merged
part by part: TODO keyword, priority, title, tags, each planning timestamp, each
property, `LOGBOOK` lines, other drawers and the body text (a line-wise diff3).
The header merges as text; if both sides changed the same lines of it, the other
side's version is kept below as `# SYNC_CONFLICT:` comments.

If a file cannot be merged this way (it is not UTF-8, or org-merge fails), it
falls back to `git merge-file`, and git reports a conflict as it would without
the driver.

## Install

```sh
cargo install --git https://github.com/johnlepikhin/org-merge
```

No dependencies besides the Rust standard library. On Android, build it in
[Termux](https://termux.dev) with [`contrib/termux/install.sh`](contrib/termux/install.sh).

## Set up a repository

Tell git about the driver, in `.git/config` of the notes repository or in
`~/.gitconfig`, on every machine:

```sh
git config merge.org.name "org-mode entry-wise merge"
git config merge.org.driver "org-merge %O %A %B %P"
```

And commit a `.gitattributes`:

```gitattributes
*.org          merge=org
*.org_archive  merge=org
```

A machine without the driver configured merges as plain git does, so install the
driver everywhere before committing `.gitattributes`. git runs the driver in
`merge`, `rebase`, `cherry-pick` and `pull`, so tools built on them (git-sync,
magit) use it too. The driver must be on the `PATH` of the process that runs git;
give its full path in `merge.org.driver` if that is not the case (cron, Tasker).

### TODO keywords

Keywords are recognised from the files' `#+TODO:`, `#+SEQ_TODO:` and `#+TYP_TODO:`
lines, plus `TODO NEXT STARTED WAITING HOLD DONE CANCELED CANCELLED`. Add the ones
set only in Emacs' `org-todo-keywords`, or `WAIT foo` and `DONE foo` will be taken
for two different entries:

```sh
git config merge.org.driver "org-merge --keywords 'WAIT VERIFY' %O %A %B %P"
```

## Limits

- Entries are matched by title: renaming a heading on one side while editing the
  entry on the other keeps both, tagged.
- A heading inside a source block (a line starting with `* ` that Org would also
  take for a heading) is taken for a heading.
- Notes in an entry's body outside `LOGBOOK` (`org-log-into-drawer` off) are plain
  text: two state changes logged on both sides at the same place conflict.

## Development

```sh
cargo test
```

`tests/history.rs` also replays real merges if you put them under
`fixtures/private/<case>/<file>.{base,ours,theirs}` (with an optional
`.resolved`, the result you once made by hand). The directory is ignored by git.
Run `cargo test --test history -- --nocapture` for a report comparing org-merge
with `git merge-file` and with your resolution.

## License

GPL-3.0-or-later.
