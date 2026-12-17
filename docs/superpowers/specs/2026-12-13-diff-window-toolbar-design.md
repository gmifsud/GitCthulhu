---
summary: "Diff window: icon toolbar, branch in the headers, Jump to Source — design (short)"
status: pending
type: note
word_count: 1403
language: en
---
# Diff window: icon toolbar, branch in the headers, Jump to Source — design (short)

Requested by grego on 2026-12-12 with a screenshot of the JetBrains diff toolbar: "I would have loved to have a toolbar with buttons like as shown in the image. Aside from the commit revision number i would like to see the branch and make it easy to identify what code am i looking at". His calls, 2026-12-12 and 2026-12-13: a commit's header names the branch he is viewing it from; every button in the screenshot is included; the pencil opens the file through an editor command set in Settings; the lock icons are included. Approved by grego on 2026-12-13. Plan: `docs/superpowers/plans/2026-12-13-diff-window-toolbar.md`.

## Why

The window's toolbar is worded buttons, and its headers say only `e810867^` or `Working tree` and the path. grego wants the compact toolbar he knows from Rider, and headers that say at a glance which code each side is.

## Goals

1. **An icon toolbar,** left to right as in the screenshot:
   - previous change, next change;
   - Jump to Source (the pencil);
   - previous file, "2/6 files" (the count in the accent blue), next file;
   - collapse unchanged (a toggle);
   - then, at the right: "1 difference", a two-part switch (side by side / unified), a settings gear.
   Every icon has a tool tip with its name and key. Icons are vector shapes drawn by the window: no icon font, no new package.
2. **The gear** opens a small menu: Wrap (a tick), and text size: smaller, larger, reset to 12.
3. **Headers that identify the code.** Each side reads: lock icon, branch, revision (accent blue), then the path dimmed. For example `🔒 main · Index   src/Billing/…/InvoiceCalculator.cs` and `🔒 feature/orders · e810867   docs/notes.md`. A renamed file still shows its old path on the left.
4. **The branch shown:**
   - Working tree, Index and HEAD: the checked-out branch; on a detached HEAD, `detached <short id>`.
   - A commit, stash or tag, in this order: a branch or tag label sitting exactly on that commit in the graph; otherwise the branch the history is filtered to, but only if that branch contains the commit in the loaded history (ruling during the build, 2026-12-13); otherwise the checked-out branch, but only if the commit is in its loaded history. If none applies, no branch is shown: a missing branch is better than a wrong one.
   - The left side of a commit's diff (its parent) takes the same branch as the right.
- The window's title gains the branch: ` · — `.
5. **The lock** marks a side that cannot be edited. Every side is read-only today, so both show it; its tool tip says why ("Read-only: a committed version", "Read-only: the diff window does not edit files"; added during the build: "Read-only: the staged version" for the index, "Read-only: there is no version on this side" for an absent side). When a later round lets the right side be edited, that side loses its lock.
6. **Jump to Source (F4, the pencil):** opens the file on show in grego's editor at the current row's line (the first visible line when no row is current). A row with no line in the new file (a deleted line) gives the nearest new line, the next one first (build ruling).
   - The window asks GitCthulhu; GitCthulhu runs the editor. The window never starts programs (as it never runs git).
   - **Settings → Git gains "Editor command"**: a text box with ready-made choices for Rider (`rider --line {line} "{file}"`, the command JetBrains Toolbox installs), VS Code (`code -g "{file}:{line}"`) and Zed (`zed "{file}:{line}"`). `{file}` is the absolute path, `{line}` the 1-based line. Empty means Windows' default program for the file, without the line. That fallback opens only plain text and source types on an allowlist: the default program for a `.bat`, `.js` or `.py` would run it, and the file comes from a repository grego may not control. Any other type asks for an editor command first (ruling during the build, 2026-12-13).
   - It opens the working copy of the file. On a commit's new side that is today's file at the same line number, which may have moved since; the tool tip says "Open the working copy in your editor (F4)".
   - The pencil is disabled, with the reason in its tool tip, when the file does not exist in the working tree (a deleted file, or a path that no longer exists).
   - A failure to start the editor shows in the window's status line and in GitCthulhu's error line.

## Non-goals

- Editing in the window; the settings gear holding anything beyond Wrap and text size; ignore-whitespace.
- Naming every branch that contains a commit (it needs a git query per selection, and deep in history the answer is "nearly all").
- Changing the row renderer's drawing of code, the merge window, or GitCthulhu's in-app Diff pane.
- The Settings panel's look and movement (its own session, 2026-12-13).

## Anti-goals

- The window starts a program or runs git.
- The editor command is run through a shell, or a path from a repository can add arguments or commands to it. The command is split into program and arguments once, from the setting; `{file}` and `{line}` are substituted into single arguments.
- A header names a branch the code is not on.
- An icon that does nothing when pressed (a disabled one says why). So the view switch and collapse are disabled, with the reason, on a file they cannot change: two sides that could not be lined up, or only one side (build ruling).

## Approach

One sensible way, building on what exists: GitCthulhu works out the branch and sends it; the window draws. Protocol 3 adds to `show` an optional `left_branch` and `right_branch`, the revisions as their own fields (`left_revision`, `right_revision`; they replaced `left_label` and `right_label`, which are dropped: the window ignores them from a GitCthulhu that still sends them), and `can_open` with a reason when false; and adds a request from the window, `open_file {seq, path, line}`. The toolbar and headers are shell work in `DiffWindow`; `DiffView` is not touched except to report the current row's line. Considered and dropped: the window launching the editor itself (breaks the "window only draws and asks" rule and would need the setting sent to it), and computing "branches containing" (above).

## Left to the builder

- The icons' exact shapes and sizes, the separators, the menu's look.
- Field names in the protocol and the name of the new `AppSettings` field (remember `config_adapter` and `app/src/startup.rs`'s `merge_window_settings`).
- How "the commit is in the checked-out branch's loaded history" is decided from what the session already holds, without a git call.
- How the one-column (unified, single-pane) header lays out two branches and revisions when they differ.

## Calls made (not discussed with grego)

- F4 for Jump to Source, as in Rider.
- The gear holds Wrap and text size; Wrap leaves the toolbar.
- The left side of a commit shows the same branch as the right.
- Jump to Source opens the working copy even from a commit's diff, and says so.
- The editor runs detached; GitCthulhu does not wait for it.
- "Editor command" lives on the Git tab of Settings.

## Checks

- **Rust:** the branch for each kind of selection (working tree, index, detached HEAD, a commit with a label on it, a commit under a branch filter, a commit on the checked-out branch, a commit where none applies); `open_file` runs the configured command with `{file}` and `{line}` substituted as single arguments (a path with spaces and quotes; a fake launcher records the program and arguments); an empty command uses the default opener; a stale `seq` is dropped; the setting survives save and load; protocol 3 handshake.
- **.NET:** every toolbar button does what its worded one did; the gear's menu; the view switch; headers for each layout, with and without a branch, with a rename; the pencil disabled with its reason; F4 sends `open_file` with the current row's line; nothing takes the system accent (the existing red-accent test covers the new controls).
- **Off-screen render** with a red accent forced: the toolbar and headers at text sizes 9, 12 and 16; icons legible; nothing red.
- **By hand, with grego's leave:** Jump to Source into Rider at the right line.
