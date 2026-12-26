# Bisect on the dock: design

Approved by grego on 2026-12-25: "yes to all", to the design below as a dialog, without a bar under the tabs.

## Why

The dock has a place kept for Bisect. Bisect finds the commit that broke something: git checks out commits half way between one that worked and the broken one, and the user says of each whether it is good or bad. The button is for doing that without remembering the `git bisect` commands or where a bisect stands.

## The rule that decides the rest

Minimise information loss (the general rule from the Clean up design). Here it means:

- Start stashes nothing and is refused while tracked files have uncommitted changes;
- a start that git refuses half way is taken back, so nothing is left half begun;
- Stop keeps the bisect's log in a file in the git folder before `git bisect reset` deletes it, and does not reset when the log cannot be kept. Each stopped bisect is added after the ones kept before;
- once the first bad commit is found, no more marks are taken, because git would accept one and spoil its own answer;
- the note after each step, and so the Activity log, carries the whole commit id.

## What the user sees

1. Bisect on the floating dock opens a dialog. It reads what git keeps each time it opens, so a bisect started in a terminal shows too.
2. With no bisect under way: the broken commit is where the working tree is now; a field takes a commit, tag or branch that still worked; Start. Start is off, with the reason in red, while there are uncommitted changes or a merge or rebase waits.
3. With one under way: the branch it started on, the commit to test with its subject, roughly how many steps are left, what was marked so far, and Good, Bad, Skip, Stop and Close.
4. When it is found: the first bad commit's whole id and subject, "Copy hash", Stop and Close.
5. A commit's right-click menu in the history has "Start bisect: this one worked…", which opens the dialog with the field filled.
6. Each button runs one command as one Activity entry and the dialog closes. The note says which commit to test now and how many steps are left, or names the first bad commit.

## What each action runs

- Start: `git bisect start BAD GOOD`, with both resolved to commit ids first.
- Good, Bad, Skip: `git bisect good`, `bad` or `skip`, in the words the bisect was started with when a terminal chose other ones.
- Stop: append `BISECT_LOG` to `gitcthulhu-bisect.log` in the git folder, then `git bisect reset`.

## How the state is read

Only from sources git does not translate: the `BISECT_START`, `BISECT_LOG` and `BISECT_TERMS` files of the working tree's own git folder, the refs under `refs/bisect/`, and `git rev-list --bisect-vars` for the steps left. The sentences git prints are in the user's language and are never read.

## Approaches

1. A dialog on the dock that reads the state each time (chosen). Two clicks a step, and nothing new on the window.
2. A bar under the tabs while a bisect is under way, with Good, Bad and Skip on it. One click a step, but a new strip to draw, place and keep right in every layout. Left out at approval.
3. `git bisect run` with a test command. Fast when there is a script, but it runs a command over many commits unattended. Left for later, perhaps through Custom actions.

## Not in this version

`git bisect run`, undoing one mark, choosing other words than good and bad, limiting to paths, replaying a log, and tagging the result.

## Checked

Six tests against real git (start, narrowing to the answer with a skip, stopping twice, refusals, a bisect started in a terminal with other words), the rules every operation must keep, the dialog's own tests, and the off-screen window in three states with made-up commits. Not checked: the real app on a real repository.
