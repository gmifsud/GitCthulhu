# Staging single lines: design

2026-12-22, for grego to approve. Step 2 of section 5 of `2026-12-21-git-operations-and-worktrees-design.md`. Nothing here is built.

## What you will be able to do

Select lines in the diff of a working-tree file, by dragging as you do now to copy. While the selection covers changed lines, that hunk's buttons act on those lines and say so:

| File | Buttons now | With lines selected |
|---|---|---|
| Not staged, or new | Stage hunk, Discard hunk | Stage 3 lines, Discard 3 lines |
| Staged | Unstage hunk | Unstage 3 lines |

It works in the main window and in the diff window, where Alt+S and Alt+D follow the selection too. With nothing selected everything is as it is today.

## How it behaves

**What counts as selected.** Any line the selection touches, whole, even when only part of its text is highlighted. Unchanged lines in between are ignored. In the unified view an old line and its new version are two lines, and you can take one without the other. Side by side, a row is one change, so its old and new line go together.

**Several hunks.** A selection that runs over more than one hunk gives each of them its own buttons, for its own lines.

**Order.** When three changed lines sit together and you stage the first, its new version takes the place of its old one. The simple way of doing this puts it after the other two; tried, and it does.

**The end of a file.** When the file has no line break at its end, adding a line after the last one also changes that last line. Staging only the added line makes git join the two without a warning (tried: `a` and `b` became `ab`). So those lines go together, and the button counts them all.

**Discard.** Deletes the chosen lines from the file at once, as Discard hunk does today, with no question.

**Afterwards.** The diff is read again and the selection is cleared. A request about a diff that has since changed is refused, as for a hunk.

**What stays whole.** Binary files, links and conflicted files have no line buttons, as they have no hunk buttons now. Windows line ends are kept byte for byte.

## Order of work

1. The git side: a hunk cut down to the chosen lines, with tests for every case above, new and deleted files, and Windows line ends.
2. The main window.
3. The diff window, whose messages to the app gain the chosen lines.

## Checked beforehand

On throwaway repositories with git 2.56.1: staging the first, middle or last of three changed lines, only an addition, only a removal, one line of a new file and one of a deleted file; unstaging and discarding one pair; Windows line ends. Unstaging one line of a new file has not been tried properly yet.

## Left out

Editing the text while staging it, a tick box beside every line, and splitting one line by its words.
