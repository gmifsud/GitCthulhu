---
summary: "Outgoing commits review window — design (short)"
status: approved
type: note
language: en
---
# Outgoing commits review window — design (short)

Asked by grego, 2026-12-25: "i need a quick way to be able to see the outgoing commits of the active worktree / branch
in a modal or window seperate to gitcthulu that shows the graph in a simplified form on one side with the ability to
multiselect commits and the files of whatever commits i select accumulated in a file tree and most importantly on the
other size the code of whatever file is selected from the accumulated file tree. Ideally we use the same component we
used for the diff window".

**Status: approved by grego, 2026-12-25 ("outgoing commits window looks good"). Nothing is built yet.**

## Intent

Before a push, read what is about to leave: which commits, which files, and the code. Today that takes clicking each
commit in the history and reading its files one commit at a time.

## What grego sees

A second top-level window, "Outgoing", drawn by Cthulhu Resolve like the Diff window. It is a window, not a modal: it
never blocks GitCthulhu, and it can sit on another screen.

```
 Outgoing · Backend · feature/tenant-db  →  origin/feature/tenant-db        4 commits   [Refresh]
┌──────────────────────────┬───────────────────────────────────────────────────────────────────┐
│ ● a1b2c3d Fix the lease  │  src/Tenants/Resolver.cs     before a1b2c3d~  →  after 9f8e7d6     │
│ ● 9f8e7d6 Add resolver   │ ┌──────────────────────────────┬──────────────────────────────┐   │
│ ●─╮ 77aa001 Merge main   │ │ 12  var tenant = Find(id);   │ 12  var tenant = Find(id);   │   │
│ ● │ 51c0ffe Rename field │ │ 13- return tenant;           │ 13+ return tenant ?? Default;│   │
├──────────────────────────┤ │ 14  }                        │ 14  }                        │   │
│ ▾ src                    │ └──────────────────────────────┴──────────────────────────────┘   │
│   ▾ Tenants              │                                                                   │
│       M Resolver.cs      │                                                                   │
│       A Lease.cs         │                                                                   │
│ ▸ tests            (3)   │                                                                   │
└──────────────────────────┴───────────────────────────────────────────────────────────────────┘
```

- **Left, top: the commits.** Newest first, one line each: a dot on a lane, the short id, the summary; author and date
  in the tip. Lanes are drawn only as far as a merge needs them. Click selects one, Ctrl+click adds or removes,
  Shift+click takes a run, Ctrl+A takes all. **All are selected when the window opens**, so the first thing shown is
  everything the push would send.
- **Left, bottom: the files** of the selected commits, as one folder tree with status letters (A, M, D, R) and a count
  on a folded folder. A file touched by several selected commits appears once.
- **Right: the code** of the file picked in the tree, in the Diff window's own component: side by side or unified,
  collapse unchanged, wrap, find, select and copy, syntax colours, F7/F8, F4 to open in the editor. It is read-only:
  no stage or discard glyphs, as these are commits, not the working tree.
- The three panes are resizable, and their sizes are kept.

## Rules

1. **What "outgoing" is.** The commits on the branch that its upstream does not have (`@{upstream}..HEAD`). With no
   upstream: the commits that are on no remote, as the graph's unpushed marks already use. The title says which, so
   "4 commits → origin/x" and "4 commits on no remote" are never confused. At most 1000 are listed, and the title says
   so when the list is cut.
2. **What the code pane compares.** For the picked file: on the left, the file as it was before the oldest selected
   commit that touches it; on the right, the file as it is after the newest selected commit that touches it.
   - One commit selected: that commit's change to the file.
   - A run of commits, or all: their combined change, with intermediate back-and-forth cancelled out.
   - **Commits picked with gaps:** the comparison then also holds what the unselected commits in between did to that
     file. The header says so in words ("includes 2 commits not selected") and those commits get a hollow dot in the
     list, so nothing is shown as belonging to a commit it does not belong to.
3. **A merge commit** is listed and selectable; its files are what it changed against its first parent.
4. **Which worktree.** The window is opened for one worktree and stays on it; the title always names repository and
   branch. It does not jump when another tab comes to the front. Opening it from another tab points the same window
   at that one. It refreshes itself when that branch moves (commit, amend, push, fetch) and keeps the selection for
   the commits that are still there.
5. **Nothing to push:** the window says "Nothing outgoing: feature/x is level with origin/feature/x" in place of the
   panes.
6. Nothing in the window changes the repository. Only GitCthulhu runs git, as with the Diff window.

## Where it opens from

- A button beside Push (and on the dock's Push when the dock is on): the ahead count becomes clickable, tip "Review
  outgoing commits".
- Ctrl+P: `> Review outgoing commits`.
- The right-click menu of a worktree, tab or local branch: "Review outgoing commits". For a branch that is not checked
  out, it lists that branch's outgoing commits without switching to it (selection inspects).

## Approaches

1. **A new window in Cthulhu Resolve, its own process, reusing the Diff window's parts — chosen.** `cthulhu-resolve
   outgoing-window`, started and fed over stdin and stdout exactly as `diff-window` is. It reuses `DiffView`, the row
   builder, the toolbar, the theme and font settings, the find bar and the link. New: the commit list with its lane
   column, and the folder tree (the Diff window's file list is flat). Its own process means the Diff window and this one
   can be open together, and the Diff window's protocol (version 3) is not touched.
2. **Add a commits pane to the existing Diff window.** Less new code, but that window is defined as following the
   selection in the main window (a decision in the handover's section 6); a mode that ignores the selection inside it
   would make it unclear what it is showing. Declined.
3. **A floating panel inside GitCthulhu (iced).** It could reuse the real graph, but it is not separate from the
   app, it competes with the graph for room, and the main window's diff pane lacks most of what the Diff window does.
   Declined.

## How it is built (my calls)

- **Rust, `core_domain`:** a port method for the outgoing list (ids, parents, summary, author, date, upstream name,
  whether cut), and one for the files changed across a selection with, per file, the two revisions to compare. Both
  have refusing defaults like the other optional ports.
- **Rust, `git_adapter`:** `git rev-list --parents` for the list; per selected commit `git diff-tree --name-status -M`
  to learn which commits touch which path (following renames), then the existing `compare_file_as` and `diff_texts`
  for the two sides. No new way of reading text.
- **Rust, `gui_app`:** `outgoing_window.rs` beside `diff_window.rs`, sharing its outbox and launch code. Reads run as
  jobs, never on the UI thread; a reply about a selection that has since changed is dropped by sequence number, as
  the Diff window does.
- **Protocol:** its own, version 1. To the window: `outgoing` (title parts and commits with lane and parents),
  `files` (the tree's entries for a selection), `show` (the same fields as the Diff window's, minus hunks actions),
  `placeholder`, `status`, `settings`, `close`. From the window: `hello`, `select_commits`, `pick_file`, `open_file`,
  `refresh`, `set_font_size`, `closed`.
- **.NET:** `OutgoingWindow` in `Resolve.App/Shell`, with the lane layout computed in Rust and only drawn here.
  Headless tests for the list, the tree and selection, as `DiffWindowTests` does.
- Lanes are worked out by GitCthulhu from the parents, so the window draws and does not think.

## Not in this round

- Acting on commits from the window (push, squash, reword, cherry-pick). The dock and the history already do these.
- Incoming commits. The same window could show them later with the sides swapped.
- All files in one scroll; that is already agreed as a later round for the Diff window and would arrive here with it.

## Checks before it is called done

Tests first, on real repositories: upstream and no upstream, a merge in the range, a rename, a file added then deleted
within the range, gaps in the selection, a cut list, non-UTF-8 and CRLF text. The real window rendered off-screen at
two sizes. Clippy and the workspace tests, then the resolver's own tests.
