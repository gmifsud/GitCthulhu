# Git flow on the dock: design

Approved by grego on 2026-12-25: "yes agreed and approved". The approval covered the design below and one point asked by name: Finish keeps the branch unless "Delete the branch afterwards" is ticked, and the tick starts off.

## Why

The dock has a place kept for Git flow. People who work the Git flow way want to start a feature, release or hotfix, and to finish one, without typing the five or six commands each time and without getting the order wrong.

## The rule that decides the rest

Minimise information loss (the general rule from the Clean up design). Here it means:

- Finish never deletes the branch unless the box is ticked, and the box starts unticked;
- nothing is pushed, ever. Pushing stays a separate, visible act;
- every merge is made with a merge commit (`--no-ff`), so the branch stays visible in the history;
- Finish checks everything it can before it touches anything, and when a step fails it stops and says what was done and what was not. It does not try to roll back.

## What the user sees

1. Git flow on the floating dock opens a dialog.
2. In a repository that is not set up, the dialog asks for the main branch, the develop branch, the prefixes for feature, release and hotfix, and an optional tag prefix. The defaults are main, develop, `feature/`, `release/`, `hotfix/` and no tag prefix. "Set up" makes the develop branch from main when it is missing and saves the names.
3. In a repository that is set up, the dialog has two parts:
   - when the current branch is a feature, release or hotfix, a Finish part lists each step in plain words, where it ends, the "Delete the branch afterwards" tick box (off), and a Finish button. When the changes list is not empty, or another operation is waiting, it says so and the button is off;
   - a Start part: choose Feature, Release or Hotfix, type a name, see what it starts from, press Start.
4. Each action is one Activity entry carrying the commands it stands for. The note afterwards says where things were left.

## What each action runs

- **Set up:** `git branch --no-track develop main` when develop is missing, then `git config` for `gitflow.branch.master`, `gitflow.branch.develop`, `gitflow.prefix.feature`, `gitflow.prefix.release`, `gitflow.prefix.hotfix` and `gitflow.prefix.versiontag`. `bugfix/` and `support/` are written with their usual values when missing, so the `git flow` command line tool reads the same repository as set up.
- **Start:** `git switch -c PREFIXname BASE`. A feature starts from develop; a release starts from develop; a hotfix starts from main.
- **Finish feature:** switch to develop, merge the branch with a merge commit, optionally delete the branch.
- **Finish release or hotfix:** switch to main, merge the branch, tag main as TAGPREFIXname, switch to develop, merge the branch, optionally delete the branch.

Before Finish runs anything it refuses, changing nothing, when: an operation (merge, rebase, cherry-pick) is waiting, there are uncommitted changes, a branch it needs is missing, or the tag already exists.

When a step fails, the note reads "Finish stopped: it could not ...", then "Done:" and "Not done:" with the steps in plain words, then git's own reason. When the failed step is a merge with conflicts, the merge is left waiting in the changes list to be settled.

## Approaches considered

- **Call the `git flow` tool.** Least code. Refused: it is not installed with git on every machine (git for Windows ships the AVH edition, others ship none), its editions differ, and its Finish deletes the branch by default.
- **Our own settings file.** Free to shape. Refused: a repository set up here would not be set up for the command line tool or other clients, and the other way round.
- **Plain git commands, with the set-up kept in the same `gitflow.*` config keys the tool uses (chosen).** Works wherever git does, each step can be shown and logged as the command it is, and both ways of working read the same set-up.

For the look: a dialog card like the other dock dialogs rather than a drop-down menu, because Finish needs room to list its steps and the tick box before anything runs.

## Where the code is

- `core_domain/src/gitflow.rs`: the set-up, the kinds, the steps of a Finish, and `start_flow` and `finish_flow`, which run over the existing port methods.
- `git_adapter/src/gitflow.rs`: reading and writing the set-up (`flow_setup`, `set_up_flow` on the port).
- `gui_app/src/gitflow.rs` and `gui_app/src/view/gitflow.rs`: the dialog's state and its drawing; `gui_app/src/ref_admin.rs` carries it through the shared dialog pipeline.

## Not in this version

- Bugfix and support branches (their prefixes are saved for the tool's sake, nothing more).
- Changing the set-up afterwards from the dialog (`git config` does it).
- Squash or rebase on Finish, and pushing after Finish.
- Finish cannot be cancelled half-way, and has no busy look on the button.

## Checked

Unit tests in all three crates; the adapter tests run real git in temporary repositories. Clippy and the whole test suite pass. Both dialogs were seen in the off-screen window with a made-up repository. Not checked: the real app on a real repository, and a Finish that stops on a real conflict as seen in the window (it is covered by tests only).
