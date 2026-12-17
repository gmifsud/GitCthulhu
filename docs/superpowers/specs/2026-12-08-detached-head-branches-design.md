---
summary: "Detached HEAD: create, publish and track a branch — design (short)"
status: pending
type: note
word_count: 552
language: en
---
# Detached HEAD: create, publish and track a branch — design (short)

Requested by grego on 2026-12-06, from a worktree of `D:\Repos\Editors\kuana-editor` sitting on a detached HEAD. Approved 2026-12-08.

## Why

grego could not see how to:
- turn a detached worktree into a branch;
- give that branch an upstream.

Push offered "Publish to origin", which git refused ("HEAD is not on a branch"). Rename was greyed out with no reason given.

The worktree is detached because its branch (`main`) is checked out in another worktree, and git will not check out one branch twice. So the way out is a new branch here, not a switch to `main`.

## What exists today

- **Create works on a detached HEAD.** It opens the branch dialog at `HEAD` with "Checkout branch" ticked, then creates the branch and switches the worktree onto it (`ask_branch`, `confirm_branch` in `gui_app/src/app.rs`).
- **Publish works once on a branch.** It runs `git push --set-upstream -- <remote> HEAD`.
- **Nothing on screen points to Create.** Push's Publish ignores whether HEAD is on a branch at all (`tracking.rs`, `sync_buttons`).

## Goals

1. **On a detached HEAD, Push becomes "Create branch…".** It opens the Create dialog at `HEAD`. The branch line reads "Detached HEAD: create a branch to push".
2. **The Create dialog gains "Publish to <remote>".** It is shown when the repository has a remote, and off by default. When ticked, the new branch is checked out, then published with its upstream set.
   - The box shows only while "Checkout branch" is ticked: publishing pushes `HEAD`.
3. **Rename's disabled tip on a detached HEAD** says: "No branch to rename here: Create makes one at this commit."
4. **"Set upstream…" for a local branch with no upstream.**
   - **Where:** the branch's context menu.
   - **How:** it opens the Ctrl+P palette limited to remote branches, then runs `git branch --set-upstream-to=<remote branch> -- <branch>`.
   - **What it needs:** a new port method, `set_upstream(branch, upstream)`.

## Non-goals

- No separate "attach to a remote branch" command: Create from a remote branch already sets tracking (git's `branch.autoSetupMerge`).
- No unsetting or changing an upstream a branch already has.
- No change to worktree creation.

## Approaches

1. **Chosen: build on the dialog and the palette that exist.** Create, Publish and the Ctrl+P palette (`PalettePurpose`) are reused. Push only changes what it offers on a detached HEAD.
2. A new "Detached HEAD" panel with every option in one place. Dropped: it duplicates Create, and the problem was discoverability, not missing actions.
3. Auto-creating a branch named after the worktree folder. Dropped: it would make a branch nobody chose. Naming stays grego's call.

## Left to the builder

- The palette purpose's name.
- How the publish step chains after create and checkout. The existing `run_branch_then` and the publish task should be reused.
- Whether the Push button's "Create branch…" uses the Add or the Branch icon.

## Checks

- **Unit tests:**
  - sync buttons on a detached HEAD;
  - the Create dialog's publish box: shown, hidden, and the chained publish;
  - Rename's reason;
  - Set upstream offered only without an upstream;
  - the adapter's `set_upstream` against a real repository (git_adapter tests);
  - a remote branch name starting with `-` is refused.
- **Off-screen render:** Push on a detached HEAD, and the Create dialog with the box.
