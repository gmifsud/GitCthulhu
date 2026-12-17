---
summary: Diff Window Toolbar, Branch Headers and Jump to Source Implementation Plan
status: pending
type: reference
word_count: 1955
language: en
---
# Diff Window Toolbar, Branch Headers and Jump to Source Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Give the diff window a JetBrains-like icon toolbar, headers that name the branch and revision of each side with lock icons, and a Jump to Source button that opens the file in the user's editor.

**Architecture:** GitCthulhu (Rust) decides the branch for each side and sends it, with the revisions and whether the file can be opened, in protocol 3; it also runs the editor when the window asks. The diff window (.NET, `DiffWindow` shell) draws the toolbar and headers; the row renderer `DiffView` only gains a way to report the current row's line.

**Tech Stack:** Rust (core_domain, gui_app, app, config_adapter, test_support), .NET 10 + Avalonia 12.1.4 (`resolver/src/Resolve.App/Shell`), xunit.v3 + Avalonia.Headless.

**Spec:** `docs/superpowers/specs/2026-12-13-diff-window-toolbar-design.md` (approved by grego 2026-12-13). Read it first.

## Global Constraints

- No new NuGet package or crate; icons are vector geometry drawn by the window (no icon font).
- The window never starts a program or runs git; GitCthulhu runs the editor.
- The editor command is never run through a shell: it is split into program and arguments once, from the setting; `{file}` and `{line}` are substituted into single arguments.
- `gui_app` depends on `core_domain` and iced only (ADR 0001): starting a process goes behind a port supplied by `app`. State changes go through the reducer (ADR 0002). No work proportional to the repository on a selection change (ADR 0007): the branch rule uses what the session already holds, no git call.
- Nothing in the diff window takes the system accent: new controls must pass `NothingTakesTheSystemAccent`. The merge window must not change.
- `Resolve.Core` keeps zero package references. `DiffView*.cs` changes are limited to exposing the current row's line.
- British English. Keep each file's own line endings (several `gui_app` files are LF). Commit to `main` after each task; never push. Test first.
- Another session is redesigning Settings in this same folder (`gui_app/src/view/settings.rs`, `gui_app/src/app.rs`, `core_domain/src/model.rs` may change under you): re-read before editing, keep edits small, commit only your files, never stash or reset.
- Exact copy: tool tips "Previous change (Shift+F7)", "Next change (F7)", "Open the working copy in your editor (F4)", "Previous file (Shift+F8)", "Next file (F8)", "Collapse unchanged", "Side by side", "Unified", "Settings"; the setting's label "Editor command"; lock tips "Read-only: a committed version" and "Read-only: the diff window does not edit files". Key names follow `Keymap` per platform.

## Review Focus

1. **A path with spaces, quotes or a leading dash** (`my file.cs`, `a".cs`, `-x.cs`): the editor receives it as one argument; nothing else is added to the command line (Task 4: `a_path_cannot_add_arguments`).
2. **An editor command that does not exist or fails to start:** GitCthulhu says so in its error line and the window's status line; nothing crashes or blocks `update` (Task 4: `a_missing_editor_reports_and_carries_on`).
3. **A commit that is not on the checked-out branch, with no label and no filter:** no branch is shown, on either side (Task 1: `no_branch_when_none_applies`).
4. **A very long branch name or path in a narrow window:** the header keeps the lock, the revision and the file's name; the branch is trimmed before the revision is (Task 2: `ALongBranchNeverHidesTheRevisionOrFileName`).
5. **A request made on a diff that has since changed** (stale `seq`): `open_file` is dropped like a stale hunk request (Task 4: `a_stale_open_file_is_dropped`).

---

### Task 1: The branch rule and protocol 3 (Rust)

**Files:** Modify `core_domain/src/diff_window.rs`, `gui_app/src/diff_window.rs`, `git_adapter/src/diff_window.rs` (version test), `test_support/src/lib.rs`; tests in each file's `mod tests` and `gui_app/src/app.rs` `mod diff_window_tests`.

**Interfaces — Produces:**
```rust
pub const DIFF_WINDOW_PROTOCOL: u32 = 3;
// ToWindow::Show gains (all serialised; Option fields omitted when None):
//   left_branch: Option<String>, right_branch: Option<String>,
//   left_revision: String, right_revision: String,      // "e810867^", "e810867", "HEAD", "Index", "Working tree", "(none)"
//   can_open: bool, cannot_open_reason: Option<String>  // filled in Task 4; Task 1 sends can_open = false, reason None
// gui_app/src/diff_window.rs
pub(crate) fn branch_for(session: &WorktreeSession, source: &DiffSource) -> Option<String>;
```
`left_label` / `right_label` stay as they are. Rule for `branch_for`, from the spec:
- `DiffSource::File` (working tree, index, HEAD): the checked-out branch's name; on a detached HEAD, `"detached"` (the short id is already the revision where relevant).
- `DiffSource::Commit`: first a branch or tag label sitting exactly on that commit (local branch before remote branch before tag, the first in the order the graph shows them); else `session.branch_filter` when set; else the checked-out branch when the commit is in the session's loaded history reachable from HEAD (use what the session already holds — find how the graph marks commits reachable from HEAD or how `focus_current_branch` decides it; no git call); else `None`.
- Both sides of a show take the same branch.

- [ ] **Step 1: Failing tests** (`gui_app`): `the_working_tree_names_the_checked_out_branch`; `a_detached_head_says_detached`; `a_commit_with_a_branch_label_names_it` (local before remote before tag); `a_commit_under_a_branch_filter_names_the_filter`; `a_commit_on_the_checked_out_branch_names_it`; `no_branch_when_none_applies` (both `left_branch` and `right_branch` are `None`); `both_sides_take_the_same_branch`; `revisions_are_sent_beside_the_labels`. `core_domain`: `a_show_omits_branches_that_are_none`, `show_round_trips_with_branches`. `git_adapter`: a protocol-2 hello is refused.
- [ ] **Step 2:** `cargo test -p gui_app diff_window` — fails to compile. **Step 3:** Implement. **Step 4:** `cargo test --workspace` green, no new clippy warnings.
- [ ] **Step 5:** Commit `feat(diff-window): protocol 3 sends each side's branch and revision`.

### Task 2: Headers with lock, branch, revision and path (.NET)

**Files:** Modify `resolver/src/Resolve.Core/DiffWindow/Protocol.cs`; `resolver/src/Resolve.App/Shell/DiffWindow.cs` (+ a new partial `DiffWindow.Headers.cs` for the header building); create `resolver/src/Resolve.App/Shell/Icons.cs`; tests `DiffWindowProtocolTests.cs`, `DiffWindowTests.cs`.

**Interfaces — Produces:**
```csharp
public const int Version = 3;
// ToWindow.Show gains: string LeftRevision, string RightRevision, bool CanOpen,
//   string? LeftBranch = null, string? RightBranch = null, string? CannotOpenReason = null
internal static class Icons   // vector geometry, no font
{
    public static Geometry Lock, PreviousChange, NextChange, JumpToSource, PreviousFile, NextFile,
        Collapse, SideBySide, Unified, Settings;
    public static Control Of(Geometry shape, double size);   // a Path filled with the current foreground
}
```
Each pane header becomes a row: lock icon (tool tip per the spec: a committed version when the revision is a commit or `HEAD`/`Index`-style ref that is not the working tree; "the diff window does not edit files" for the working tree), branch in the normal text colour, " · ", revision in `DiffPalette`'s accent blue (add `DiffPalette.Accent` if none exists), then the path dimmed. Trimming order when short of room: the path's folder first (keeping the file's name), then the branch; the lock and the revision are never trimmed. Without a branch: lock, revision, path. A rename keeps the old path on the left. One-column layout: one header, `lock  {branch} · {left revision} → {right revision}   {path}` (old path → path for a rename; both branches shown as `{left branch} · {left revision} → {right branch} · {right revision}` only when the branches differ). Title: `{repository} · {branch} — {path}` (right branch, else left; no ` · ` when neither).

- [ ] **Step 1: Failing tests:** `ShowParsesBranchesRevisionsAndCanOpen`; `AShowWithoutBranchesParses`; `HelloSaysVersion3`; `HeadersShowLockBranchRevisionAndPath` (text parts and their brushes: revision uses the accent brush, path the dimmed one); `AHeaderWithoutABranchShowsRevisionAndPath`; `ALongBranchNeverHidesTheRevisionOrFileName`; `TheLockSaysWhyTheSideIsReadOnly`; `TheOneColumnHeaderNamesBothRevisions`; `TheTitleNamesTheBranch`; the existing rename header tests updated to the new shape without weakening them.
- [ ] **Step 2-4:** Fail, implement, `dotnet test resolver/CthulhuResolve.slnx` green (including `NothingTakesTheSystemAccent`), no new warnings.
- [ ] **Step 5:** Commit `feat(resolve): headers name each side's branch and revision`.

### Task 3: The icon toolbar, view switch and gear

**Files:** Modify `resolver/src/Resolve.App/Shell/DiffWindow.cs` (toolbar construction; consider a partial `DiffWindow.Toolbar.cs`), `Shell/Keymap.cs` (no new keys in this task), `Icons.cs`; tests `DiffWindowTests.cs`.

Layout, left to right: previous change, next change │ Jump to Source (present but disabled until Task 4, tool tip "Open the working copy in your editor (F4)") │ previous file, "2/6 files" in the accent blue, next file │ collapse (toggle) — then right-aligned: "1 difference", a two-part switch (side by side | unified; exactly one is on), the gear. The gear opens a menu: "Wrap" (ticked when on), a separator, "Smaller text", "Larger text", "Reset text size" (12). The worded "Unified", "Collapse unchanged" and "Wrap" toggles go; keep the internal members tests use, retyped as needed (`CollapseButton` stays a `ToggleButton`; `UnifiedButton`/`WrapButton` are replaced by `SideBySideButton`, `UnifiedSwitchButton` and `WrapItem`). Every icon button has `AutomationProperties.Name` (its plain name) and its tool tip with the key. Disabled states as today (no diff on show; unified off for a single-pane file). Icons follow the theme's foreground and are 16 px at the default scale.

- [ ] **Step 1: Failing tests:** `TheToolbarHasEveryButtonInOrder` (automation names in order); `EveryToolbarButtonHasANameAndATip`; `TheViewSwitchHasExactlyOneSideOn` and switching rebuilds rows and saves the state; `TheGearMenuTogglesWrapAndChangesTheTextSize` (text size change sends `set_font_size`; reset sends 12); `CollapseIsAToggleAndIsSaved`; `TheFileCountIsInTheAccentColour`; all existing toolbar, toggle and state tests pass against the new controls (edit how they reach the controls, not what they assert).
- [ ] **Step 2-4:** Fail, implement, suite green, no new warnings.
- [ ] **Step 5:** Commit `feat(resolve): an icon toolbar with a view switch and a settings menu`.

### Task 4: Jump to Source

**Files:** Rust — `core_domain/src/model.rs` (`AppSettings.editor_command: String`, default empty), `core_domain/src/ports.rs` or a new `core_domain/src/editor.rs` (the port), `core_domain/src/diff_window.rs` (`FromWindow::OpenFile`), `config_adapter/src/lib.rs`, `app/src/startup.rs` (`merge_window_settings`), `app/src/main.rs` (supply the launcher), `gui_app/src/diff_window.rs`, `gui_app/src/app.rs`, `gui_app/src/view/settings.rs`, `test_support/src/lib.rs`. .NET — `Protocol.cs`, `Shell/Keymap.cs`, `Shell/DiffWindow*.cs`, `resolver/src/Resolve.App/Diff/DiffView.cs` (expose the current row's line only).

**Interfaces — Produces:**
```rust
// core_domain
pub trait EditorLauncher: Send + Sync {
    /// Starts the editor detached and returns at once; Err says why it could not start.
    fn open(&self, command: &str, file: &std::path::Path, line: u32) -> Result<(), DomainError>;
}
/// Program and arguments for `command` with {file} and {line} substituted into single arguments.
/// An empty command gives None (use the OS default opener).
pub fn editor_invocation(command: &str, file: &std::path::Path, line: u32) -> Option<(String, Vec<String>)>;
// FromWindow::OpenFile { seq: u64, path: String, line: u32 }   — {"type":"open_file","seq":..,"path":"..","line":..}
```
```csharp
public static string OpenFile(long seq, string path, int line);   // Protocol
// DiffCommand gains JumpToSource (F4)
// DiffView: public int? CurrentLine(DiffSide side)   // the current row's 0-based line on that side, or the first visible row's
```
Rules:
- `editor_invocation` splits the command on whitespace outside double quotes (quotes removed); an argument containing `{file}` or `{line}` has them replaced inside that one argument; a command with no `{file}` gets the file appended as a last argument. No shell, no environment expansion.
- The real launcher (in `app`) uses `std::process::Command::new(program).args(args)`, stdin/stdout/stderr null, spawned and not waited for; an empty command uses the platform's default opener for the file (Windows: `explorer.exe <file>` or `cmd /c start` is NOT allowed — use `ShellExecuteW` via the `windows-sys` crate only if it is already a dependency; otherwise `explorer.exe` with the file as its single argument).
- GitCthulhu resolves `path` against the repository's working tree and refuses a path that escapes it (`..`, absolute) or does not exist; `line` is 1-based, at least 1.
- `can_open` in `show` is true when that working-tree file exists; otherwise `cannot_open_reason` is "The file is not in the working tree".
- Settings → Git: a row "Editor command" (text box; a pick list of the three ready-made commands from the spec that fills the box), saved like the other Git settings.
- The window: the pencil and F4 send `open_file` with `show.Seq`, `show.Path` and the right side's current line + 1 (the left side's when the right has none); disabled with `cannot_open_reason` as its tool tip when `can_open` is false. GitCthulhu drops a stale `seq`, and reports a failure as a `status` to the window and in its own error line.

- [ ] **Step 1: Failing tests** — Rust: `editor_invocation_substitutes_single_arguments`; `a_path_cannot_add_arguments` (`my file.cs`, `a".cs`, `-x.cs` each arrive as exactly one argument, argument count unchanged); `a_command_without_file_gets_it_appended`; `an_empty_command_means_the_default_opener`; `open_file_runs_the_configured_command` (fake launcher records command, file, line); `a_stale_open_file_is_dropped`; `a_path_outside_the_working_tree_is_refused`; `a_missing_editor_reports_and_carries_on` (fake returns Err → a `Status` goes to the window and the error line is set); `can_open_follows_the_working_tree`; `the_editor_command_survives_save_and_load` and the merge in `startup.rs`. .NET: `F4AndThePencilSendOpenFileWithTheCurrentLine`; `ThePencilIsDisabledWithItsReason`; `OpenFileUsesTheLeftLineWhenTheRightHasNone`; keymap cases per platform style.
- [ ] **Step 2-4:** Fail, implement, both suites green, no new warnings.
- [ ] **Step 5:** Commit `feat(diff-window): Jump to Source through an editor command`.

### Task 5: Render, record, hand check

**Files:** Modify `docs/analysis/2026-11-24-usability-triage.md` (the "Diff window toolbar and headers" row), memory note `requested-items-status`; the throwaway render probe under the session scratchpad (not committed).

- [ ] **Step 1: Off-screen render** with the application accent forced to red: the toolbar and headers at text sizes 9, 12 and 16; a working-tree file, a commit under a branch, a commit with no branch, a rename, unified; the gear's menu open. Look at every image: icons legible and aligned, nothing red, the revision readable in blue, long branches trimmed without losing the revision. Fix what is wrong (test first), re-render.
- [ ] **Step 2:** Update the triage row and the memory note: what was built, the commits, what was not checked.
- [ ] **Step 3:** Commit `docs(triage): diff window toolbar and branch headers built`.
- [ ] **Step 4: Hand check — ask grego first:** Jump to Source into Rider at the right line; the headers on a commit viewed under a branch filter.

## Calls made in this plan (not in the spec)

- A command with no `{file}` gets the file appended.
- GitCthulhu refuses a path outside the working tree for `open_file`.
- Branch labels on a commit are preferred local, then remote, then tag.
- The worded Unified / Wrap toggles are removed, not kept beside the icons.
