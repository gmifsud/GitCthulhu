# File history and blame: design

2026-12-23, approved by grego the same day and built. Step 3 of section 5 of `2026-12-21-git-operations-and-worktrees-design.md`.

## What you will be able to do

**File history.** Right-click a file, in the changes, in a commit's files or in Compare, and choose "History of this file". The history pane then lists only the commits that changed it, newest first, also from before it was renamed.

**Blame.** Press "Blame" above a file's diff. The pane shows the whole file, and beside each block of lines who last changed it, when, and in which commit.

The two lead to each other: a commit in the file's history opens the file's change in it, and a blamed line opens the commit that wrote it.

## File history

- It opens in the history pane, not in a new window. A chip at the top reads "History of Order.cs" with a cross; the cross or Escape brings the full graph back, scrolled where it was.
- The rows look as they do now (message, author, date, id), without the graph's lines: commits that are far apart have no line between them to draw.
- Clicking a row shows that commit's change to this file. A row's right-click menu is the one a commit has today.
- Where the file had another name, the row says so: "renamed from Orders.cs".
- From a commit's files, the history starts at that commit. From the changes it starts at the current branch.
- The rows come in pages, so the first ones are there at once.
- **Merges are not listed.** Git leaves them out when it follows renames. Asked to include them, it lists 6,465 merges for one Backend file with 399 ordinary commits. A change made by hand while merging is therefore missing from the list; blame does show it.

## Blame

- "Blame" is a switch above the diff in the main window. Pressing it again brings the diff back.
- Each block shows author, date and short id at its first line, and again at the top of the view when that line is scrolled away. Blame opens at the lines the diff was showing. Hovering shows the commit's message.
- Clicking a block selects that commit in the history. If the commit is not loaded yet, it is loaded first.
- "Blame before this commit", in the block's right-click menu, shows the file as it was just before that change, so you can walk past a reformatting. A Back button undoes each step.
- A working-tree file is blamed as it is on disk, and lines not committed yet say "Not committed". A file in a commit is blamed as of that commit.
- Binary, deleted and conflicted files have no Blame button that works; its tip says why. A link or a file over 4 MiB is found out only when read, so there the pane says why.
- If the file changes on disk while blame is open, it is read again.

## Speed

Timed on `D:\Repos\Backend` (15,841 commits) with its most often changed C# file, 16,391 lines, second run:

| | Time |
|---|---|
| First 50 rows of the file's history | 0.3 s |
| Its whole history, renames included | 0.8 s |
| Blame | 1.4 s |

Both run in the background with a "Reading" note, and are dropped when you move on. Only the visible lines are drawn (ADR 0007).

## How it is built

- Two new read methods on the repository port: the history of a path from a commit, in pages, and the blame of a path at a commit or on disk. Git does the work (`log --follow` and `blame --porcelain`); the paths are passed so that no character in them has a special meaning.
- Each history row keeps the name the file had in that commit, as its diff has to be asked for under that name.
- The history pane's own filters (branch, author, text) stay as they are and are put back when the file's history closes.
- Tests first, on real throwaway repositories: a rename, a rename with changes, a deleted file, a name with spaces and brackets, uncommitted lines, Windows line ends, no line break at the end.

## Not in this step

- Blame in the separate diff window.
- The history of a folder or of a few lines.
- Ignoring listed commits or whitespace in blame, beyond what the repository's own git settings already do.

## Order

1. File history. 2. Blame. Each is usable by itself and gets its own commit.
