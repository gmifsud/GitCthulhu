---
summary: Diff in its own window, drawn by the resolver's editor — design
status: pending
type: reference
word_count: 2215
language: en
---
# Diff in its own window, drawn by the resolver's editor — design

Requested by grego on 2026-12-08 (triage: "Diff in a separate window"). Approved 2026-12-08.

## Why

The Diff pane takes about half of the main window, so the commit graph gets half the height. grego wants the diff in a window of its own (on a second monitor, say), so the main window can be mostly graph.

The diff should be drawn by Cthulhu Resolve's editor: AvaloniaEdit behind `IEditorSurface`, with the band model (ADR 0004). grego has never seen that editor from GitCthulhu. Today GitCthulhu only starts the resolver from Compare → Resolve on a conflicted file, through `git mergetool`, so it shows up only during a conflict.

## What exists today

- **The resolver** (`resolver/`, .NET 10 + Avalonia 12) has one command, `cthulhu-resolve merge --base --local --remote --merged`: three panes, a save, and an exit code for git. `Resolve.Core` is headless; `Resolve.App` holds `IEditorSurface`, `AvaloniaEditSurface`, `ThreePaneView` (band model, synchronised scrolling) and the shell.
- **GitCthulhu finds the resolver** with `bundled_resolver()` (`git_adapter/src/lib.rs`): `GITCTHULHU_RESOLVER`, else beside the app or in `resolver/src/Resolve.App/bin/Release/net10.0/` up to four folders above the executable.
- **The Diff pane** (`gui_app/src/view/patch.rs`) shows `session.patches`: git's hunks (`core_domain::Patch` / `Hunk`), not whole files.
  - For a commit or stash it shows every file, which `focused_diff_path` can narrow to one.
  - On a working-tree file it offers Stage hunk and Discard hunk (`Message::StageHunk` / `DiscardHunk` → `edit_hunk`). `edit_hunk` refuses on a commit or stash, and refuses Stage on a staged file.
  - The top bar's B / W / F segment (`HunkMode`: Beside, Wide, Focus) sets how much room the diff gets.

## Goals

1. **One diff window that follows the selection.** grego's call. Click a changed file or a file in a commit, and the window shows that file's diff. It updates in place.
2. **Side by side:** the old text on the left, the new on the right, aligned with the band model.
3. **The window can stage.** grego's call. Each hunk offers what the Diff pane offers for that selection today: Stage hunk and Discard hunk on working-tree changes, and nothing on a commit or stash. Pressing one asks GitCthulhu, which runs git and sends the refreshed diff.
4. **The graph gets the height.** While the diff window is in use, the main window has no Diff pane.

## Non-goals

- Typing in the diff window, or the window saving files. Its panes are read-only.
- Comparing two arbitrary revisions: the Compare window stays as it is.
- Changing the conflict resolver's `merge` mode, or how Resolve is reached from Compare.
- A diff window that runs without GitCthulhu, or one window shared by two GitCthulhu windows.
- Word-level highlights inside changed lines (possible later: `Resolve.Core` has display diffs).

## Anti-goals (a failure even if it works)

- **The window runs git, or touches the index or files.** git runs in GitCthulhu only (ADR 0005's rule, carried over).
- **A stage or discard lands on a hunk other than the one shown.** For example, a click arrives after the diff has changed underneath.
- **Clicking through files makes GitCthulhu stutter**, or a slow or stuck diff window blocks GitCthulhu's view (ADR 0007).
- **A diff window that outlives GitCthulhu.**

## Approaches

1. **Chosen (grego, 2026-12-08): one long-lived process, messages over its standard input and output.**
   - GitCthulhu starts `cthulhu-resolve diff-window` and keeps it running. It writes one message per selection and reads the window's requests back.
   - It needs no ports and no names. When GitCthulhu exits, the window's input closes and the window quits.
   - It is ADR 0004's "GitCthulhu starts the resolver as a process", kept open.
2. **The window as a named-pipe server** that GitCthulhu connects to. Dropped: it brings pipe naming, stale pipes and access checks, and a window that can outlive GitCthulhu, all for cases nobody asked for.
3. **A new process per selection**, with paths on the command line. Dropped: every click pays .NET and Avalonia start-up time, and the window closes and reopens. That rules out following the selection.
4. **A side-by-side view in iced.** Dropped: iced's editor has no gutter, line backgrounds or undo (ADR 0004), and the point is the resolver's editor.

## Design

### What the window shows

- **A working-tree file** (unstaged, staged or untracked):
  - the left is the version before (the index for unstaged, HEAD for staged, empty for untracked);
  - the right is the version after (the working tree for unstaged, the index for staged).
- **A commit's, stash's or tag's file:** the parent's version on the left, the commit's on the right. A tag shows its commit, as the Diff pane does today (`Session::patch_query`).
- **A renamed file:** the left side is read from the old path. `Patch` carries no old path today, so the new port method (or `Patch`) must.
  - Several files: the window has a narrow file list on its left listing them, in the Diff pane's order.
  - The window shows the file GitCthulhu has focused (`focused_diff_path`), else the first.
  - Picking a file in the window's list changes the window only.
  - One file at a time with this list is grego's call (2026-12-08). Today's "All files" view, every file of a commit one after another, has no counterpart in the window.
- **Whole files, both sides,** aligned by git's hunks, which GitCthulhu sends with the texts. The window never computes the diff that staging relies on. It may use `Resolve.Core`'s display diffs for nothing beyond drawing.
- **Nothing selected, or a selection with no diff** (a branch, a remote): a quiet placeholder, "Select a changed file or a commit to see its diff." The window stays open.
- **A binary file, or one too large to send** (the limit is the builder's): a one-line note in place of the panes.
- **Title:** `<repository> — <path>`.

### Staging from the window

- Each hunk's actions are decided by GitCthulhu and sent with the diff: the window draws what it is told, the same rules as `edit_hunk`.
  - **Unstaged or untracked:** Stage hunk, and Discard hunk, which changes the file on disk.
  - **Staged:** Unstage hunk. Today's pane calls it "Discard hunk", but git only unstages it (`git apply --cached --reverse`). The window uses the true word, and so does the Diff pane from now on.
  - **Commit, stash or tag:** none.
- **Discard** (a real one, unstaged or untracked) asks for confirmation in the diff window itself (its existing `ConfirmDialog`), then sends the request. A confirmation in the main window would appear on the other monitor. Unstage does not ask: nothing is lost.
- **A request while GitCthulhu is busy** is refused with the busy reason shown in the window, never dropped silently.
- **The request names the diff it was made on** (a sequence number from the show message) and the hunk's index. GitCthulhu drops a request whose sequence number is not the latest it sent: the hunk may have moved.
- After the git action, GitCthulhu re-reads as it does now and sends the new diff. Errors show where they show today (the main window's error line and Activity).

### The protocol (stdin / stdout, one JSON object per line, UTF-8)

- **Start:**
  - the window writes `hello` with a protocol version;
  - GitCthulhu checks it and, on a mismatch, stops the process and says "Cthulhu Resolve is out of date: rebuild it".
- **GitCthulhu → window:**
  - `show {seq, repository, path, left_label, right_label, left_text, right_text, hunks: [{old_start, old_lines, new_start, new_lines, actions}], files?}`;
  - `placeholder {seq, text}`;
  - `close`.
- **Window → GitCthulhu:**
  - `stage {seq, hunk}`;
  - `discard {seq, hunk}`;
  - `pick_file {seq, path}` (the window's own list; GitCthulhu answers with a `show`);
  - `closed` (the user closed the window).
- **Hand-off rules:**
  - stdout carries only protocol lines, and stderr carries the window's diagnostics, which GitCthulhu logs;
  - the window exits when its stdin closes.
- The exact field names, escaping of large texts, and the size limit are the builder's.

### GitCthulhu side

- **Behind a port (ADR 0001).** `gui_app` depends on `core_domain` and iced only. Starting the process, the JSON, and finding the executable (`bundled_resolver()`, private to `git_adapter` today) go behind a port that the `app` composition root supplies. A fake implements it in tests.
- **The window never takes focus** or comes to the front on a selection change, so the arrow keys keep walking the graph.
- **A `show` is sent only when the diff changed** (a new selection, or new texts after a refresh). An automatic refresh with nothing new must not bump `seq` and make a fresh click look stale.
- **While the toggle is on,** the main window's diff actions (Find in diff, step through changes, Show more, the unified/side-by-side switch, `ActionId::ToggleDiffSplit`, file stepping) are disabled with the reason "The diff is in its own window". Turning the toggle on also leaves Focus mode (`HunkMode::Focus`), which would otherwise hide every rail.

- **A "Diff window" toggle in the top bar**, beside B / W / F and the layout segment:
  - **On:** it starts the process (once), hides the Diff pane in every layout, and hides B / W / F.
  - **Off,** or the window closed by the user: the Diff pane returns.
  - The choice is saved with the layout.
- **Not found** (`bundled_resolver()` finds nothing): the toggle is disabled with the reason "Cthulhu Resolve is not built: dotnet build resolver/src/Resolve.App -c Release".
- **The process is owned by the window, not a tab.** The window follows the active tab's selection.
- **Writing never blocks `update`:** sends go through a background writer, and only the latest selection matters (older unsent shows are dropped). Reads come back as messages.
- **Reading the two whole texts** is new: `git show <rev>:<path>`, the index (`:<path>`), and the working-tree file. That needs a port method. Its name and shape are the builder's (`GitRepository`, `git_adapter`, fake).
- **If the window process dies,** the toggle turns off, the Diff pane returns, and the error line says the diff window stopped.

### Resolver side

- **A new command:** `cthulhu-resolve diff-window`, parsed by `CommandLine` beside `merge`.
- **A new `TwoPaneView`** built from what `ThreePaneView` already has: two `AvaloniaEditSurface`s, read-only, with a `BandCanvas` between them and the synchronised scroll map.
  - Hunk tints come from `RegionTint`, plus a new tint for unchanged context if the builder needs one.
  - Each hunk's actions sit in the band or the gutter beside it; where is the builder's call.
- **A protocol reader and writer in `Resolve.Core`,** headless and testable without a window.
- **Keyboard:** next and previous hunk; next and previous file; stage, unstage and discard the hunk at the caret. The keys follow `Keymap` (Windows and macOS styles).
- **Find:** AvaloniaEdit's own search panel (Ctrl+F) in each pane, local to the window, with nothing in the protocol. The whole files are there, so "Show more" has no counterpart.

## Constraints

- git ≥ 2.38 and the .NET 10 SDK, as the resolver already requires.
- ADR 0007: no work proportional to the repository on a selection change beyond what the Diff pane does today, plus reading two texts.
- British English in copy and identifiers. Files are CRLF in the working copy.
- Commit straight to main, no push (grego's standing rule).

## Left to the builder

- Field names, escaping and the size limit of the protocol, and the "too large" threshold.
- Where hunk actions are drawn, the colours, and the window's remembered size and place.
- The port method for reading a version of a file.
- Whether the window's file list is a list box or a menu.

## Calls made (not discussed with grego)

- Discard confirms in the diff window, not the main window.
- The toggle lives in the top bar and is saved with the layout. Closing the window brings the Diff pane back.
- Branches and remotes show a placeholder; the window stays open. Tags show their commit (the builder check found the Diff pane already does).
- On a staged file the action is "Unstage hunk" with no confirmation, in the window and in the Diff pane.
- The main window's diff actions are disabled with a reason while the window is in use; the window has its own Find (AvaloniaEdit's search) and hunk and file keys.
- The window never takes focus on a selection change.
- The process sits behind a port supplied by `app` (ADR 0001).

## Checks

- **Unit tests, Rust:**
  - the toggle's states (on, off, not found, process died);
  - a `show` built for each selection kind;
  - a stale `stage` (old `seq`) is dropped;
  - the writer keeps only the latest show;
  - the port method against a real repository.
- **Unit tests, .NET:**
  - the protocol reader and writer;
  - `diff-window` parsing;
  - the two-pane line map from git's hunks.
- **End to end:** GitCthulhu's side against a scripted fake window process, and the resolver against a scripted stdin (no display).
- **Off-screen render:** the main window with the toggle on (no Diff pane, graph full height).
- **By hand, once, on Windows:** the real diff window following clicks, a hunk staged from it, and a discard with its confirmation.
