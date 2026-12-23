# Deleting unmerged branches, and the reflog: design

2026-12-23, approved by grego the same day ("yes please go ahead") and built. Step 4 of section 5 of `2026-12-21-git-operations-and-worktrees-design.md`.

## What you will be able to do

**Delete any branch, knowing what goes.** Today an unmerged branch is refused with git's own message. Delete will instead say which commits are on no other branch, and let you go on. Afterwards you can restore the branch with one press.

**See where a branch has been.** "Reflog" lists every place the current checkout or a branch has pointed to: each commit, amend, reset, rebase, pull and checkout. Work that seems lost after a reset or a rebase can be found there and put on a new branch.

## Deleting a branch

- The question is about lost commits, not about "merged". Git refuses a branch that is not merged into its upstream, or into the branch you are on, even when all its commits are safe on another branch.
- **Nothing would be lost:** the question says that all its commits are also on another branch or a tag. The button reads Delete.
- **Something would be lost:** it lists the commits that are nowhere else, newest first, up to ten and a count. The button reads "Delete anyway".
- When the branch's remote branch is gone, the question says so: it was often merged there. After a squash merge the commits still count as nowhere else, as the merged commit is a new one.
- If the branch has moved since the question was asked, nothing is deleted and the question is asked again.
- A branch that is checked out in a worktree is not deleted; the message names the worktree.
- **Restore.** After the delete a notice says "Deleted feature/x" with a Restore button. It puts the branch back at the same commit, with its upstream. Activity keeps the commit's id, so that the branch can still be made again later.

## The reflog

- It opens in the history pane, as a file's history does. A chip reads "Reflog of main", or "Reflog of this checkout", with a cross; the cross or Escape brings the graph back.
- Opened from the command palette for the checkout in front, and from the right-click menu of a local branch for that branch.
- Each row says what happened in plain words ("Commit", "Amend", "Reset", "Checkout from a to b"), the commit's message, when it happened, and its id. Newest first.
- A commit that is on no branch or tag is marked "on no branch".
- Clicking a row shows that commit's changes. Its right-click menu offers New branch from here…, Reset current branch to here… and Copy hash, which work as they do in the graph.
- Looking changes nothing in the repository.

## What it cannot do

- Git keeps these entries for 90 days, or 30 for commits that nothing holds, unless the repository says otherwise. Older ones are gone.
- Git throws a branch's own reflog away with the branch. The commits then show only in the reflog of a checkout they were made in, which is why Restore and the id in Activity matter.
- Each worktree has its own list, so work done in another worktree is found from that worktree's tab.
- Changes that were never committed are not in it.

## Checked beforehand

With git 2.56.1, on throwaway repositories, and on `D:\Repos\Backend` by reading only:

| | Result |
|---|---|
| Backend branches not checked out anywhere | 51 |
| Of those, refused by git today | 12 |
| Of the 12, with no commit that is only there | 4 |
| Finding the commits that are only on one branch | 0.3 s |
| Reading Backend's reflog, 149 entries | 0.3 s |

A branch made again at its old commit had all its commits back.

## How it is built

- One new read for the question (the commits only this branch has, its tip, its upstream, its worktree), and the delete takes the tip that was shown. Just before deleting, the tip is compared again.
- One new read for the reflog, in pages. It uses the history pane's list that file history brought in.
- Restore uses the existing way of making a branch, and then sets the upstream.
- Tests first, on real throwaway repositories: merged elsewhere, not merged, moved meanwhile, checked out in a worktree, upstream gone, restore with an upstream; for the reflog a reset, an amend, a rebase, a checkout and an empty log.

## Not in this step

- Deleting several branches at once.
- Deleting entries from the reflog, and changing how long git keeps them.
- One list for all worktrees together.

## Order

1. Deleting a branch, with Restore. 2. The reflog. Each is usable by itself and gets its own commit.

## Decided

Both parts as described, in this order.

## Added while building

- Deleting the branch that the history is filtered to clears the filter.
- The reflog is read again after each load of the repository, so "on no branch" goes once a branch holds the commit.
- The words for a clone, a pull or a fetch leave out the address, which may hold a password.
