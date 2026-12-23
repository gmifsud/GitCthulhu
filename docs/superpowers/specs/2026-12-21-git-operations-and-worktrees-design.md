# Git operations and worktrees: what works, what does not, and the design

Date: 2026-12-21. Status: waiting for grego's approval. Nothing here is built.

Asked for: list every git operation a git client should have, make sure they work, and fix setting up a workspace, such as creating a worktree of ISL-Frontend while ISL-Backend is selected.

## 1. In short

- **Creating a worktree fails because of the dialog, not git.** 30 of the 34 attempts in the app's own log failed (10 to 21 December).
- **Five faults can lose work or act on the wrong thing without a warning.** They come first: section 3, faults 1 to 5.
- Of 78 operations below, 35 work, 18 are faulty and 25 are missing.
- The design is three rounds: stop the losses, replace the New worktree dialog, then repair the rest. New features come after.

How this was checked: the code; the app's activity log; the app's exact git arguments run on throwaway repositories (git 2.56.1); the adapter's 260 tests, which all pass. A council of four reviewers (architecture, user experience, risk, testing) gave one round of positions; where they differed, the choice is in section 6. The window itself was not driven.

## 2. Every operation

**Works** means the code does it, and neither the tests, the log nor these checks found a fault. **Faulty** means it exists but fails or does harm in a case named in section 3. **Missing** means the app has no such command.

### Repositories

| Operation | State | Note |
|---|---|---|
| Open, find from a subfolder, recent list | Works | |
| Create a new repository | Works | |
| Clone, with progress and cancel | Works | |
| SHA-256 repositories | Works | Built today, not yet seen by grego |
| List remotes | Works | |
| Add, rename, remove or edit a remote | Missing | |
| Submodules: update, add, remove | Missing | Discarding a changed submodule does nothing and reports success |
| LFS commands | Missing | Ordinary checkouts still use an installed LFS |
| Sparse checkout | Missing | |
| Edit git configuration, signing | Missing | The user's own configuration applies |

### Worktrees

| Operation | State | Note |
|---|---|---|
| List | Faulty | Fault 10: a worktree whose folder is gone is left out |
| Create | Faulty | Faults 6 to 9 |
| Create in a repository that is not in front | Missing | Fault 6 |
| Remove | Faulty | Fault 2 |
| Open as a tab, inspect | Works | |
| Lock and unlock | Missing | A locked one cannot be removed, even with Force |
| Clear the record of a missing one | Missing | Fault 10 |
| Move, repair | Missing | |

### Workspaces

| Operation | State | Note |
|---|---|---|
| Create, edit, delete, reorder | Works | |
| Add, rename and remove rows | Works | |
| Add a new worktree to the workspace in use | Missing | It has to be added by hand |
| New worktree from a repository row or a workspace row | Missing | |
| Tidy up rows whose worktree is gone | Missing | They show as "missing"; each is removed by hand |

### Branches

| Operation | State | Note |
|---|---|---|
| List, with ahead and behind | Works | |
| Switch | Works | Refused, correctly, when open in another worktree |
| Stash and switch | Faulty | Fault 17 |
| Check out a remote branch | Works | |
| Detach HEAD | Works | |
| Create | Faulty | Fault 14: may track a branch of another name |
| Rename | Works | |
| Delete a merged branch | Works | |
| Delete an unmerged branch | Works | since 2026-12-23: lists the commits only it holds, and can be restored |
| Delete a remote branch | Missing | |
| Set the upstream | Works | |
| Copy the remote branch's URL | Works | |

### Fetch, pull and push

| Operation | State | Note |
|---|---|---|
| Fetch, with prune, and automatic fetch | Works | 37 of 37 in the log |
| Fetch every remote | Missing | |
| Pull: fast-forward, merge or rebase | Works | 6 refusals in the log were for local changes in the way |
| Push | Faulty | Fault 14 |
| Publish a branch | Works | |
| Force push, with lease | Works | |
| Cancel a running fetch, pull or push | Missing | Fault 18 |

### Staging and files

| Operation | State | Note |
|---|---|---|
| Status, line counts | Works | |
| Stage a file, folder or selection | Faulty | Faults 1 and 13 |
| Unstage | Faulty | Faults 1, 13 and 15 |
| Stage, unstage or discard a hunk | Works | Tested more than anything else here |
| Stage lines | Missing | Wanted already (diff window's later rounds) |
| Discard a file | Faulty | Fault 1 |
| Stop tracking | Faulty | Faults 1, 13 and 16 |
| Add to .gitignore | Works | |
| Delete all untracked files (clean) | Missing | |

### Commits and history

| Operation | State | Note |
|---|---|---|
| Commit | Works | |
| Amend, undo the last commit | Works | |
| Graph, search and filters, commit details | Works | |
| Cherry-pick | Faulty | Fault 12: an empty one can only be aborted; a merge commit is always refused |
| Revert | Works | Not merges, by design |
| Reset: soft, mixed, hard | Works | |
| Squash, reword or reorder older commits (interactive rebase) | Missing | |
| History of one file, and blame | Missing | |
| Reflog view | Works | since 2026-12-23 |
| Bisect | Missing | |
| Export and import patches | Missing | |

### Merge, rebase and conflicts

| Operation | State | Note |
|---|---|---|
| Merge, with a preview | Works | |
| Rebase onto a branch | Works | |
| Continue | Faulty | Fault 11 |
| Skip | Missing | Fault 12 |
| Abort | Faulty | Fault 19: one click, no question |
| Take yours or theirs | Faulty | Faults 4 and 12 |
| Mark resolved | Works | |
| Three-pane resolver, or your merge tool | Faulty | Fault 12: a file deleted on one side |

### Stashes and tags

| Operation | State | Note |
|---|---|---|
| Stash everything, list, show | Works | |
| Stash chosen files | Faulty | Faults 1, 13 and 16 |
| Apply, pop and drop | Faulty | Fault 3 |
| Find lost stashes | Works | |
| List tags | Works | |
| Create, delete and push tags | Missing | |

### Comparing

| Operation | State | Note |
|---|---|---|
| Diff of a file, commit or stash | Faulty | Fault 1, for names with brackets only |
| Compare one file between two versions | Works | |

## 3. The faults

**R** = reproduced on a throwaway repository. **L** = also in grego's own log. **C** = read in the code, not run.

### Loses work or acts on the wrong thing

1. **Discard takes more than it says (R).**
   - On an unstaged change it also throws away the staged version of the file.
   - On a newly added file with later edits it deletes the file from disk. On a staged rename it deletes the new file.
   - A name with square brackets is treated as a pattern: discarding `[ab].txt` also reverted `a.txt`. If the file was newly added, `a.txt` was deleted. Stage, unstage, stop tracking and stash have the same fault.
2. **Remove worktree loses files without Force (R).** Ignored files, such as `.env`, go without a word, and so do commits made on a detached HEAD. If a program holds a file open, the folder is left half deleted and git no longer knows it; a retry says "not a working tree".
3. **Stash pop, apply and drop go by position (R for git, C for the app).** All worktrees of a repository share one list, so a stash made in another worktree moves the positions and the wrong one can be dropped.
4. **"Yours" and "Theirs" are swapped during a rebase (R).** "Accept yours (keep this branch)" keeps the other side's text.
5. **A worktree can be made in the wrong repository (R).** The dialog uses the repository of the tab in front and never names it. With "Create this branch at HEAD" ticked, git succeeds and puts a Backend checkout in Frontend's folder.

### Creating a worktree

6. **There is no way to say which repository (R).** With Backend in front, a Frontend branch gives "invalid reference".
7. **Browse picks a folder that exists; git needs a new or empty one (R, L: 15 failures).**
8. **A failed attempt can leave its branch behind (R, L: 7 failures say the branch exists).** The retry then fails for a new reason.
9. **The branch is typed, with no list and no check (R, L: 8 failures).** A missing `feature/` or a backslash is enough.
10. **A worktree whose folder was deleted by hand disappears from the list but still holds its branch (R).** The branch cannot be deleted, and the same folder cannot be used again.

### Other failures

11. **Continue drops message lines that start with `#` after a conflict in a rebase or cherry-pick (R).** A ticket number at the start of a line is lost.
12. **Conflicts with no way out (R, L: 4 failures).** With the file deleted on one side, "Yours" fails and the merge tool waits for typing that cannot happen. A cherry-pick that turns out empty cannot continue, and there is no Skip.
13. **About 1,000 files or more fail on Windows' limit for a command's length (R, L).**
14. **A branch started from a remote branch of another name tracks that name, and Push then refuses (R).**
15. **Unstage fails before the first commit (R).**
16. **Untracked files among the chosen ones (R, L: 8 failures).** Stash refuses the lot; Stop tracking on a folder with nothing tracked shows git's error.
17. **Stash and switch can return changes to the wrong branch (R for git, C for the app)** when a post-checkout hook fails after the switch worked. A locked file can leave the stash half done.
18. **A stalled fetch, pull or push cannot be stopped and has no time limit (C).**
19. **Abort asks nothing (C),** though it throws away every conflict already resolved.

## 4. The design

Each round is tests first, and each ends with the real window rendered off-screen.

### Round 1: stop losing work

- **Paths:** one route for every command that takes files. Names are taken literally, and lists go to git through its input instead of the command line. This ends the bracket fault, and the length limit for all but stash.
- **Stash with a very long list:** git's own list option fails there and leaves a half-made stash. When the choice is every change, the app stashes everything; otherwise it refuses before starting and says why.
- **Discard** on an unstaged change goes back to the staged version, and leaves staged work alone. On a staged change the question says both go. When a file will be deleted from disk, the question says so and names it.
- **Remove worktree** first lists what would go: uncommitted files, ignored files (big folders as one line) and commits on no branch, with the offer of a branch for those. Afterwards it checks that both the folder and git's record are gone, and offers to finish if not.
- **Stashes** are found by their commit id immediately before anything runs.
- **Conflict sides** are named by branch or commit, never "yours" and "theirs", during a rebase.

### Round 2: worktrees and workspaces

One dialog, opened from the Worktrees header, a repository row, a workspace row, a tab, a branch or a commit:

```
+- New worktree ----------------------------------------+
| Repository  [ ISL-Frontend                   Change ] |
| Branch      [ feature/23542-Eyesel-SL-...    Choose ] |
|             Local branch.                             |
| Folder      [ D:\Repos\ISL\ISL-Frontend.worktrees\    |
|               feature\23542-Eyesel-SL-...    Browse ] |
|             New folder.                               |
| [x] Add to Eyesel.Customer                            |
| [x] Open its tab when ready                           |
|                                [ Cancel ]  [ Create ] |
+-------------------------------------------------------+
```

- **Repository** is the row it was opened from, else the one in front. Any repository in the list can be chosen; it need not be open. Only one repository is still on screen at a time.
- **Branch** opens the Ctrl+P list: local, remote, and those open in another worktree. Typing part of a name finds it. The last row makes a new branch and shows what it starts from: the remote's default branch, unless changed.
- **Folder** fills itself in: the repository's `.worktrees` folder, then the branch, with each `/` as a folder. Browse picks the parent.
- **Problems show under their field before Create can be pressed,** with a way out: "This branch is already open in ...: Open that worktree"; "This folder already has files in it: Use ...-2"; "This folder is for ISL-Backend worktrees, but you chose ISL-Frontend".
- **If git still fails,** the app removes the branch only if this attempt made it and nothing has moved it, then says exactly what is left. It never deletes a folder.
- **The new worktree joins the workspace in use** and its tab opens. If you have gone to another repository meanwhile, it does not pull you back.

Upkeep:

- A missing worktree stays in the list as "folder missing", with "Create again" and "Clear record". Nothing is cleared automatically: the drive may only be unplugged.
- A locked one shows its reason and "Unlock".
- Removing a worktree takes its row out of the workspaces.

For the code: the request names its repository and runs through a short-lived adapter from the existing worktree opener, as the status probe does. ADR 0001 and ADR 0002 stand.

### Round 3: the other failures

Faults 11 to 19: Skip, conflicts with a deleted side, `#` lines kept, tracking and Push, Unstage before the first commit, untracked files among the chosen ones, Stash and switch, a question before Abort, and Cancel for fetch, pull and push.

### Keeping the list true

One new test file has a row for every command the app can give git, run on seven awkward repositories: no commits yet, odd names, conflicts, detached HEAD, several worktrees, no upstream, and an upstream of another name. Two rules hold throughout: a refusal changes nothing, and files that were not named are not touched. A command added without a row fails the tests. It grows with each round. The estimate is 10 to 15 seconds for its slowest repository, mostly alongside the 43 seconds the suite takes now.

## 5. After that: what is missing

Suggested order, each with its own short design:

1. Remote branches: delete; remotes: add, edit, remove; fetch every remote. Tags: create, delete, push.
2. Line staging.
3. File history and blame.
4. Delete an unmerged branch, showing the commits that would be lost; a reflog view.
5. Interactive rebase, only once Continue, Skip and Abort are right.

Not suggested: submodules, LFS commands, sparse checkout, bisect, patch files and a configuration editor. Nothing in the log asks for them, and the built-in terminal covers them. Pull requests stay out, as decided before.

## 6. Where the reviewers differed

| Question | Choice |
|---|---|
| Check before creating, or tidy up after? | Both: the check catches the ordinary cases, the tidy-up the rest |
| A Prune button? | No. It also clears worktrees on an unplugged drive. One record at a time |
| Remove a locked worktree with a second Force? | No. Unlock first, on purpose |
| "Tidy worktrees" list, moving and repairing worktrees | Later. Round 2 is useful without them |
| Deleted files to the Recycle Bin | Later. The question will name them first |

## 7. To decide

1. The three rounds and their order.
2. The change to Discard in round 1: staged work is left alone.
