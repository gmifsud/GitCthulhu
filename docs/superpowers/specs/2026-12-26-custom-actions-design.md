# Custom actions on the dock: design

Approved by grego on 2026-12-25: "yes to all".

## Why

The dock has a place kept for Custom actions. Everyone has a few commands they run in a repository over and over: a build, a test run, a script that tidies generated files. The button lets the user save such a command once, under a name, and run it from the dock, with the exact command shown first and its result recorded.

## The rule that decides the rest

The program only runs a command the user has seen and agreed to, and nothing that comes from a repository can become part of one. Here it means:

- actions are kept in the user's own settings, never read from a file in a repository, so opening somebody else's repository cannot add or change one;
- the first run of an action, and the first after any change to its command, shows the command with its values written in and asks. The command that was agreed to is stored beside the action, and the question is asked again whenever the two differ, which also catches a settings file changed outside the program;
- the values of the placeholders are never pasted into the script. A branch name may hold `;`, `$(`, quotes and backticks. The values are set as environment variables on the shell's process (`GITCTHULHU_REPO`, `GITCTHULHU_BRANCH`, `GITCTHULHU_COMMIT`) and each placeholder in the script becomes a reference to its variable. The form with the values written in is for reading and for the log only;
- minimise information loss (the general rule from the Clean up design): removing an action asks once, showing the command, and leaves an Activity entry that carries the command so it can be typed in again.

## What the user sees

1. Custom actions on the floating dock opens a dialog that lists the saved actions. Each row has the name, the command in monospace, and Run, Edit and Remove. With none saved it says so and offers "Add action".
2. Add and Edit ask for a name and a command line. A line underneath says which shell runs it (PowerShell on Windows, sh elsewhere) and names the three placeholders: `{repo}` for the worktree's folder, `{branch}` for the branch checked out, `{commit}` for the commit selected. A name must be there and be the only one of its kind; a command must be there.
3. Remove asks once, showing the name and the command.
4. Run, the first time and the first time after the command changed, shows the command with the values written in, the shell and the folder, and asks. Later runs start at once.
5. An action that uses a placeholder with nothing to stand for is refused with the reason: `{commit}` with no commit selected, `{branch}` on a detached HEAD.
6. One action runs at a time. The running one has Stop on its row in place of Run; Run on the other rows, and Edit and Remove on the running row, wait. Stop ends the shell and whatever it started. The dialog can be closed while the action runs, and Escape steps back out of it a page at a time.
7. Under the list, "Last output" names the action, says that it is running or how it ended and how long it took, and shows the lines as they arrive, the ones from standard error in the colour for removals.
8. In Activity the run is a running entry, then a finished one with the command as it was run (values written in), how long it took, how it ended, and the last lines of its output. The tab it ran in is read again when it ends, since the command may have changed the repository.

## What each action runs

- **Run:** the platform shell with the script, in the worktree's folder, with stdin closed, stdout and stderr read line by line. On Windows that is PowerShell 7 when installed, else Windows PowerShell, with `-NoProfile -NonInteractive`; elsewhere `sh -c`. It is the same starter the line console uses (`shell_stream` in `gui_app/src/jobs.rs`), with the three variables added to the environment. No new place in the window starts a process.
- **The script:** the command as typed, with `{branch}` turned into `${env:GITCTHULHU_BRANCH}` for PowerShell or `"${GITCTHULHU_BRANCH}"` for sh, and the same for the other two. The text is gone through once, so a folder whose name holds `{branch}` is not filled in a second time.
- **Stop:** `taskkill /PID n /T /F` on Windows, which ends the shell and its children; `kill -TERM` elsewhere. The entry is recorded as stopped whatever exit code the shell then gives.
- **How it ended:** exit code 0 is a success; any other is a failure that names the code.
- **Output kept:** the last 8 KiB, counted in bytes because the activity log is compacted by size. Colour codes are taken out. When earlier lines were dropped the first line says so. A single line longer than the cap keeps its end.
- **Add, Edit, Remove:** change the list in the settings and save them straight away. Editing keeps the command that was agreed to, so a new name alone asks nothing and a new command asks again.

## Approaches considered

- **Fill the values into the script text, with quoting.** Simple to show and to explain. Refused: quoting rules differ between PowerShell and sh and between their quote styles, and one mistake lets a branch name run a command. A value that is never in the script cannot be run.
- **Read the actions from a file in the repository, so a team can share them.** Useful, but then opening a repository changes what a button runs. Not in this version, and not without its own question each time such a file changes.
- **Run the action in the program's terminal.** The output would be where commands already are. Refused for this version: the terminal is the user's own session, and typing into it would mix an action's lines with theirs and make Stop and the recorded result unreliable.
- **Carry the dialog through the shared dialog pipeline in `ref_admin`.** That pipeline runs one blocking call and closes. An action has to stream, be stopped and outlive the dialog, so the dialog has its own small state on the window.
- **The user's own settings, the values in the environment, a dialog of its own (chosen).**

## Where the code is

- `core_domain/src/custom_actions.rs`: the saved action, the placeholders, the two shells, and `action_run`, which turns a command and its values into the script, the form for reading and the environment.
- `core_domain/src/model.rs`: `AppSettings::custom_actions`, and `ActivityRecord::output`.
- `config_adapter/src/lib.rs`: the actions in the settings file.
- `gui_app/src/custom_actions.rs`: the dialog's state and messages, the running action, the kept output, and the handling of each message.
- `gui_app/src/view/custom_actions.rs`: the dialog's drawing. `gui_app/src/view/activity.rs` draws an entry's output.
- `gui_app/src/jobs.rs`: `shell_stream_with_environment`. `gui_app/src/activity.rs`: the two lanes, one for a run and one for a removal. `gui_app/src/dock_tools.rs`: the button.

## Not in this version

- More placeholders than the three.
- Keyboard shortcuts for actions.
- Actions shared through a file in the repository, and actions of one repository only.
- Reordering the list.
- Commands that need something typed while they run: stdin is closed.
- Running in the program's terminal.
- A placeholder inside quotes: in sh the reference brings its own quotes, and PowerShell fills nothing in inside single quotes. The form says to write them outside quotes.
- Closing the program does not stop a running action.
- Stop outside Windows ends the shell with `kill -TERM`, which may leave what the shell started running.

## Checked

Unit tests in the three crates: placeholders to environment references for both shells, with a hostile branch name; the values in the environment as they are; the first-run and after-change question; add, edit and remove with the settings saved; the Activity entry a removal leaves; one at a time, without closing the running entry; the recorded run with its command, end and output; Stop; the output cap; the settings round trip, an action typed into the file by hand included; an activity line written before there was any output. One test runs the real shell with a hostile value in the environment and sees it printed as text, not run. Clippy passes on the crates touched. Not checked: the dialog on screen, the real app on a real repository, Stop on a real long-running command, and sh, since the tests ran on Windows.
