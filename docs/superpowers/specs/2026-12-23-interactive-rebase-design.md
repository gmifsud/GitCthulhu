# Tidying up commits (interactive rebase): design

2026-12-23, approved by grego the same day ("Yes please go ahead"), both the quick actions and the list. Step 5, the last, of section 5 of `2026-12-21-git-operations-and-worktrees-design.md`.

## What you will be able to do

**Fix one commit quickly.** Right-click a commit of the branch you are on:

- **Change message…** for any commit, not only the last.
- **Combine with the one before…** makes one commit of the two. You see both messages together and edit the result.
- **Remove this commit…** takes it and its changes out of the branch.

**Tidy up several at once.** "Tidy up from here…" on the same menu lists that commit and all newer ones, newest first as in the graph. In the list you can:

- drag a commit to another place, or move it with Alt+Up and Alt+Down;
- choose for each one: Keep, Combine with the one before, or Remove;
- edit any message in place.

Nothing happens until you press the button, which says what it will do: "Rewrite 6 commits". Cancel leaves everything as it was.

## Before it starts

- **Commits already on a remote.** They can be changed, but the dialog warns that others may have them, and that the branch then needs a force push. That push stays a separate step, offered as it is after an amend today. GitCthulhu never pushes by itself.
- **Other branches on the same commits** stay on the old ones. The dialog names them.
- **Uncommitted changes.** Git refuses to start with changes to tracked files. The dialog says so and offers Stash. It does not stash by itself.
- **A merge in between.** The list stops above the newest merge commit, and on older commits the menu entries are grey and say why. Rewriting across a merge would flatten it.
- If the branch has moved since the list was opened, nothing is changed and the list is read again.

## When commits conflict

It stops, as a rebase does today, with the same bar at the top: Resolve next conflict, Continue, Skip this commit, Abort. The bar will also say how far it is: "commit 3 of 6". Abort puts everything back.

## Undo

Afterwards a notice says "Rewrote 6 commits" with an Undo button. It puts the branch back at its old commit and keeps uncommitted changes. If those are in the way, or the branch has moved on, it says so and does nothing. The old commits also stay in the reflog.

## Checked beforehand

With git 2.56.1, on throwaway repositories, and on `D:\Repos\Backend` by reading only:

| | Result |
|---|---|
| Reorder, new message, combine and remove in one go | Right; the authors are kept |
| A message with a line that starts with `#` | Kept |
| The very first commit of a repository | Works |
| Abort after a conflict | Everything back |
| Undo with other uncommitted changes | Branch back, changes kept |
| Rewriting 23 commits of this repository | 2.5 s |
| Commits above the last merge, on Backend's 12 newest branches | 0 to 47; 3 of the 12 have none |

**A fault found on the way.** When a rebase started in a terminal stops while combining commits, today's Continue puts git's own helper lines ("This is a combination of 2 commits") into the message. The fix is known and tried, and comes first.

## How it is built

- Git does the work with its own `git rebase -i`. GitCthulhu writes the list of steps, so no editor opens.
- For a new message it first makes a copy of the commit with the same content, author and date, and puts the copy in the list. The new message then also survives a stop for a conflict.
- Settings that would change the list, such as `rebase.autoSquash`, are switched off for this one run. Hooks and signing stay as they are configured.
- A commit that has nothing left to change after the reordering is left out.
- One new read (the commits that can be changed, and which are on a remote) and one new command (the list of steps, with the commit the branch was at).
- Tests first, on real throwaway repositories: each step alone and together, the first commit, a conflict in a plain commit and in a combined one, Skip, Abort, Undo, a branch that moved, uncommitted changes, a merge in the way, signing switched on.

## Not in this step

- Splitting a commit, or stopping at one to change its files.
- Rewriting across merge commits.
- Moving the other branches along.
- Moving commits to another branch; "Rebase onto" and cherry-pick are for that.

## Order

1. The fault in Continue. 2. The three quick actions, with Undo. 3. The list. Each is usable by itself and gets its own commit.

## Decided

- Both the list and the three quick actions, as the list is the only way to reorder.
