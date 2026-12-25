# Clean up on the dock: design

Approved by grego on 2026-12-25: "Yes please if fetch is already pruning it needs to be an option. Yes approved. Remember make it general rule to minimise information loss whatever the feature is".

## Why

The dock has a place kept for "Clean up: gc and prune". Loose objects and stray packs slow every reader of a repository (triage, "Repository health"). The button should tidy the object store without ever costing the user something they could still have got back.

## The rule that decides the rest

Minimise information loss. It is a general rule for every feature, not only this one. Here it means:

- plain `git gc`, never `--prune=now` and never `--aggressive`. git's two weeks of grace for unreachable objects are what Undo commit, Undo tidy and the lost stashes are found by;
- anything that removes a name is off unless ticked, and the dialog lists exactly what would go;
- what was removed is said afterwards with the commit it was at, so it can be made again.

## What the user sees

1. Clean up on the floating dock opens a dialog: the loose objects, the size and the packs as they are now, what the action does, and that every worktree of the repository shares the store.
2. A tick box, off to start with, for the local copies of remote branches that are gone from their remote. Each is listed with its commit. With none, the dialog says so. When a remote cannot be asked, the dialog says why and offers no box.
3. "Clean up" runs in the background as one Activity entry. The note afterwards gives the figures before and after, and each copy dropped with the commit it was at.
4. It does not start while another git action runs, as with the other dialogs.

## Approaches considered

- **`git gc --prune=now`, as other clients do.** Frees the most, at once. Refused: it deletes what undo and the lost stashes recover from, and cannot be undone.
- **`git maintenance run`.** Does more (commit graph, incremental repack) but its tasks depend on configuration, so what it does is harder to say in one dialog. Left for later.
- **Plain `git gc` (chosen).** One command whose effect can be said in a sentence, with git's own safety margin.

For the remote branches:

- **`git remote prune` when confirmed.** Could drop a branch that was not on the list, when the remote changed between the dialog and the answer.
- **Dry run for the list, then delete exactly those (chosen).** `git remote prune --dry-run` per remote makes the list; one `git update-ref --stdin` transaction deletes each only while it is still at the commit listed, all or none. Nothing is dropped that the user did not see.

## Parts

- `core_domain/src/cleanup.rs`: `StoreSize`, `StaleBranch`, `CleanUpFound`; three port methods (`clean_up_found`, `collect_garbage`, `drop_stale_branches`).
- `git_adapter/src/cleanup.rs`: `git count-objects -v`, the dry run with a limit of 20 seconds a remote, `git gc --quiet`, the transaction.
- `gui_app/src/ref_admin.rs`: the dialog and the action ride on the tags and remotes dialogs (`RefQuestion::CleanUp`, `RefPrompt::CleanUp`, `RefAction::CleanUp`). The objects are packed first, the branches dropped after, so a dropped branch's commits are not part of this gc.
- `gui_app/src/dock_tools.rs`: the button sends the question.

## Not in this change

- No setting to run it by itself, and no reminder that it is due.
- `git worktree prune`: missing worktrees have their own row and action in the sidebar.
- Cancelling a running gc.
