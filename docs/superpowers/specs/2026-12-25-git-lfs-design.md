# Git LFS on the dock: design

Approved by grego on 2026-12-25: "Yes approved", to the design below with prune, migrate and file locking left out of this version.

## Why

The dock has a place kept for Git LFS. The button is for seeing what LFS is doing in a repository, and for the few things people do often, without learning the `git lfs` commands.

## The rule that decides the rest

Minimise information loss (the general rule from the Clean up design). Here it means:

- Track and Stop tracking only edit the top `.gitattributes`. Nothing is staged or committed; the edit shows in the changes list to be reviewed like any other;
- stopping a pattern leaves the files already in LFS where they are;
- Set up changes this repository only (`git lfs install --local`), never the user's own git settings;
- nothing here deletes a local copy of an LFS file. Prune is left out.

## What the user sees

1. Git LFS on the floating dock opens a dialog.
2. Where git-lfs is not installed, the dialog says so and offers only Close.
3. Otherwise it shows the version; a warning and "Set up for this repository" when the repository is not set up; how many LFS files the checked out commit has, their size, and how many are still pointers waiting to be downloaded, with "Download files" when any are; the tracked patterns, each with "Stop tracking" when the top `.gitattributes` names it, or the folder file that names it when not; and a field to track a new pattern.
4. Each button runs one command as one Activity entry, the dialog closes, and the note afterwards says what was done and what is left to do (review and commit `.gitattributes`; how many files still wait).

## What each action runs

- **Reading:** `git lfs version`, `git lfs track --json`, `git lfs ls-files --json`. Set up means both that git is told to run git-lfs (`filter.lfs.clean` at any level) and that the pre-push hook that sends the files is in place.
- **Set up:** `git lfs install --local`.
- **Track:** `git lfs track -- PATTERN`. An empty pattern or one on more than a line is refused. A pattern the top file already names is refused in the dialog.
- **Stop tracking:** `git lfs untrack -- PATTERN`, only for a pattern the top `.gitattributes` names; otherwise refused, changing nothing.
- **Download files:** `git lfs pull`. It can be stopped from Activity like a fetch.

## One thing git-lfs does by itself

git-lfs writes a one-line mark (`lfs.repositoryformatversion = 0`) into the repository's own `.git/config` the first time it is asked anything about a repository, a listing included. So opening the dialog leaves that line. It is local, is not committed, and is what running any `git lfs` command by hand would leave. For that reason the five port methods are not run by the every-operation rules, which require a read to change nothing at all; their own tests in `git_adapter/src/tests/lfs.rs` say what each may change.

## Approaches considered

- **Read `.gitattributes` and the pointer files ourselves.** Works without git-lfs and leaves no mark. Refused: it would drift from what git-lfs really does (nested attribute files, escaping, exclusions), and every action needs git-lfs anyway.
- **Show LFS state in the changes list, a badge on each file.** Useful, but changes a screen that is already settled. Not in this version.
- **Ask git-lfs itself, from a dialog on the dock (chosen).** What is shown is what git-lfs will act on, and each action is one command that can be logged.

## Where the code is

- `core_domain/src/lfs.rs`: what the dialog shows (`LfsFound`, `LfsPattern`).
- `git_adapter/src/lfs.rs`: the five port methods (`lfs_found`, `lfs_set_up`, `lfs_track`, `lfs_untrack`, `lfs_download`).
- `gui_app/src/lfs.rs` and `gui_app/src/view/lfs.rs`: the dialog's state, its words and its drawing; `gui_app/src/ref_admin.rs` carries it through the shared dialog pipeline.

## Not in this version

- Prune (deletes local copies of old LFS files; to come later as a ticked option that lists what would go and checks the remote first).
- Migrate (rewrites history) and file locking.
- Patterns in a folder's own `.gitattributes` are listed but not edited.
- The dialog closes after each action rather than staying open and refreshing.

## Checked

Unit tests in all three crates; the adapter tests run the real git-lfs in temporary repositories, and say nothing beyond "not installed" on a machine without it. Clippy and the whole test suite pass. The dialog was seen in the off-screen window in two states, with made-up figures: installed but not set up with files waiting, and not installed. Not checked: the real app on a real repository, and a real download from a server.
