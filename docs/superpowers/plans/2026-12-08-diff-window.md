---
status: pending
type: note
word_count: 3426
language: en
---
# Diff Window Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** One diff window, drawn by Cthulhu Resolve's editor, that follows GitCthulhu's selection side by side and can stage, unstage and discard hunks through GitCthulhu, so the main window can drop its Diff pane.

**Architecture:**
- GitCthulhu starts `cthulhu-resolve diff-window` once and keeps it running. The two sides talk in JSON lines over the child's stdin and stdout.
- GitCthulhu reads git: the hunks it already loads, plus two whole texts from a new port method. It sends them; the window draws them with a new `TwoPaneView` (`LineMap` + `BandCanvas` + two read-only `AvaloniaEditSurface`s).
- The window sends hunk requests back, and GitCthulhu runs them through the existing `edit_hunk` path.
- The process sits behind a `core_domain` port, implemented in `git_adapter` and injected by `app` (ADR 0001).

**Tech Stack:** Rust (iced 0.13, serde/serde_json), .NET 10 + Avalonia 12 + AvaloniaEdit 12, System.Text.Json (in the shared framework, no package), xUnit + Avalonia.Headless.

**Spec:** `docs/superpowers/specs/2026-12-08-diff-window-design.md`

## Global Constraints

- **Protocol:** one JSON object per line, UTF-8, `"type"` field first, snake_case names, `"protocol": 1`. The window's stdout carries only protocol lines; diagnostics go to stderr. The window exits when its stdin closes.
- **Copy, verbatim:**
  - placeholder: `Select a changed file or a commit to see its diff.`
  - binary: `Binary file: no text diff.`
  - too large (either side over 4 MiB): `Too large to show here (over 4 MiB).`
  - toggle not found: `Cthulhu Resolve is not built: dotnet build resolver/src/Resolve.App -c Release`
  - version mismatch: `Cthulhu Resolve is out of date: rebuild it`
  - process died: `The diff window stopped: <reason>`
  - main-window diff actions while on: `The diff is in its own window`
  - stale request: `The diff changed: try again`
  - discard confirmation: `Discard this hunk from <path>? This cannot be undone.`
  - staged file's hunk action: `Unstage hunk` (window and Diff pane), no confirmation
  - window title: `<repository folder> — <path>`
- **Pane labels:**
  - commit/stash/tag: `<short id>^` | `<short id>` (short = 7);
  - staged: `HEAD` | `Index`;
  - unstaged: `Index` | `Working tree`;
  - untracked: `(none)` | `Working tree`.
- **Rules:**
  - git runs only in GitCthulhu;
  - the window's panes are read-only;
  - the window never takes focus on a selection change;
  - a `show` is sent only when its content changed.
- **House style:** British English; CRLF working copy, so edit with the Edit tool or newline-preserving scripts, never `sed -i`; commit straight to `main`, no push.
- **Tests:**
  - Rust: `cargo test --workspace --offline`.
  - .NET, from `resolver/`: `dotnet test CthulhuResolve.slnx`. Warnings are errors there.

## Rulings made while planning

- **A new port method instead of a `Patch` field.** `diff_texts` returns both texts and resolves a rename's old path itself (30 places build a `Patch`).
- **Hunk ranges come from parsing `Hunk::header`.** `Hunk` has no numbers today; `Hunk::ranges()` parses `@@ -a,b +c,d @@`.
- **Non-UTF-8 text is shown lossily** (`String::from_utf8_lossy`). A NUL in the first 8,000 bytes of either side means binary.
- **Window keys:**
  - F7 / Shift+F7: next and previous hunk (as in the merge window);
  - F8 / Shift+F8: next and previous file;
  - Alt+S: Stage or Unstage at the caret;
  - Alt+D: Discard at the caret;
  - Ctrl+F: AvaloniaEdit's search panel.
  - On Mac, Keymap's existing Cmd/Option mapping applies.

## Review Focus

1. **Texts and hunks out of step** (the file changed between reading the patch and reading the texts): `LineMap.Build` throws. The window shows both texts without bands and the note `The file changed while it was read: refresh to align it.`, and never crashes. Test: Task 5, `mismatched_hunks_show_the_texts_without_bands`.
2. **A request about a diff that has since changed** (an old `seq`): it is dropped and the window shows `The diff changed: try again`. Test: Task 8, `a_stale_stage_is_dropped_and_said`.
3. **The window process dies or is killed:** the toggle turns off, the Diff pane returns, and the error says why. Test: Task 8, `a_dead_window_brings_the_pane_back`.
4. **Fast clicking through files:** only the latest `show` is written, and `update` never blocks. Test: Task 7, `the_outbox_keeps_only_the_latest_show`.
5. **Edge texts:**
   - CRLF files keep their line count;
   - a file without a final newline;
   - a deleted file (right side empty);
   - a new file (left side empty).

   Tests: Task 2, `diff_texts_cover_new_deleted_and_renamed`; Task 5, `crlf_and_missing_final_newline_align`.

---

### Task 1: Protocol types, ports and fakes (`core_domain`, `test_support`)

**Files:**
- Create: `core_domain/src/diff_window.rs` (exported from `lib.rs`)
- Modify:
  - `core_domain/src/model.rs` (`Hunk::ranges`)
  - `core_domain/src/ports.rs` (`diff_texts`, default `Err`)
  - `test_support/src/lib.rs`

**Interfaces — Produces:**
- `#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)] #[serde(tag = "type", rename_all = "snake_case")] pub enum ToWindow` (the same derives on `WindowHunk`, `HunkAction`, `FromWindow`):
  - `Show { seq: u64, repository: String, path: String, left_label: String, right_label: String, left_text: String, right_text: String, hunks: Vec<WindowHunk>, files: Vec<String> }`
  - `Placeholder { seq: u64, text: String }`
  - `Status { seq: u64, text: String }`
  - `Close`
- `pub struct WindowHunk { pub old_start: u32, pub old_lines: u32, pub new_start: u32, pub new_lines: u32, pub actions: Vec<HunkAction> }`
- `#[serde(rename_all = "snake_case")] pub enum HunkAction { Stage, Unstage, Discard }`
- `#[serde(tag = "type", rename_all = "snake_case")] pub enum FromWindow`:
  - `Hello { protocol: u32 }`
  - `Request { seq: u64, hunk: usize, action: HunkAction }`
  - `PickFile { seq: u64, path: String }`
  - `Closed`
- `pub const DIFF_WINDOW_PROTOCOL: u32 = 1;`
- `pub trait DiffWindowLauncher: Send + Sync`:
  - `fn found(&self) -> bool;`
  - `fn launch(&self) -> Result<(Box<dyn DiffWindowSender>, Box<dyn DiffWindowReceiver>), DomainError>;` (blocks until `Hello`; a protocol mismatch is `Err` with the out-of-date copy)
- `pub trait DiffWindowSender: Send { fn send(&mut self, message: &ToWindow) -> Result<(), DomainError>; }` (dropping it closes the window's stdin)
- `pub trait DiffWindowReceiver: Send { fn receive(&mut self) -> Option<Result<FromWindow, DomainError>>; }` (`None` at end of stream)
- `pub struct HunkRanges { pub old_start: u32, pub old_lines: u32, pub new_start: u32, pub new_lines: u32 }`; `impl Hunk { pub fn ranges(&self) -> Option<HunkRanges> }` (a missing count means 1)
- `pub enum DiffSource { File { path: String, place: FileDisposition }, Commit { id: String, path: String } }`
- `pub enum DiffTexts { Text { left: String, right: String }, Binary, TooLarge }`
- On `GitRepository`: `fn diff_texts(&self, source: &DiffSource) -> Result<DiffTexts, DomainError>`
- **Fakes:**
  - `FakeGitRepository.diff_texts_result: Result<DiffTexts, DomainError>`, defaulting to `Ok(Text { left: "", right: "" })`;
  - `test_support::FakeDiffWindow`: `found: bool`, `sent: Arc<Mutex<Vec<ToWindow>>>`, `inbox: Arc<Mutex<VecDeque<Option<Result<FromWindow, DomainError>>>>>`, `launch_result: Result<(), DomainError>`. `launch` returns halves that record into `sent` and pop `inbox`; an empty inbox blocks on a `Condvar` until a push.

- [ ] **Step 1: Failing tests** in `core_domain/src/diff_window.rs`:
  - `show_serialises_to_one_snake_case_line`: `serde_json::to_string(&ToWindow::Show{..})` starts `{"type":"show","seq":1,` and contains no newline.
  - `requests_parse_from_the_window`: `{"type":"request","seq":4,"hunk":2,"action":"discard"}` → `FromWindow::Request{seq:4,hunk:2,action:Discard}`.
  - `hunk_ranges_read_the_header`: `"@@ -10,3 +12,4 @@ fn x"` → `(10,3,12,4)`; `"@@ -5 +5,0 @@"` → `(5,1,5,0)`; `"not a header"` → `None`.
  - `serde_json` becomes a dev-dependency of `core_domain`.
- [ ] **Step 2: Run** `cargo test --offline -p core_domain diff_window`. Expected: compile failure.
- [ ] **Step 3: Implement** the types, the default `diff_texts` (`Err(Unknown("this repository cannot read file versions"))`) and the fakes.
- [ ] **Step 4: Run** `cargo test --workspace --offline`. Expected: all pass.
- [ ] **Step 5: Commit** `feat(domain): diff window protocol, ports and file texts`.

### Task 2: `diff_texts` in the adapter

**Files:**
- Modify: `git_adapter/src/lib.rs` (beside `version_bytes`)
- Test: `git_adapter/src/tests.rs`

**Interfaces:**
- Consumes: `DiffSource`, `DiffTexts` (Task 1).
- **Sides:**

  | Source | Left | Right |
  |---|---|---|
  | Commit | `<id>^:<old path>` (empty for a root commit or an added file) | `<id>:<path>` (empty when deleted) |
  | Staged | `HEAD:<old path>` | `:<path>` |
  | Unstaged | `:<path>` | the disk |
  | Untracked | empty | the disk |

- **Old path:**
  - Commit: `git diff-tree -r -M --name-status --no-commit-id <id>^ <id>`; a root commit diffs against the empty tree.
  - Staged: `git diff --cached -M --name-status`.
- **Reading:** through the existing `cat-file --filters` helper, not `version_bytes`'s stage-only guard. Every path passes `require_safe_path`, and the id is checked as `require_compare_revision` does for revisions.

- [ ] **Step 1: Failing tests** with `TestRepo` / `git_in`.
  - `diff_texts_cover_new_deleted_and_renamed`, one commit that adds `n.txt`, deletes `d.txt` and renames `a.txt` → `b.txt` with one line changed:
    - Commit `n.txt` gives `("", "new\n")`;
    - `d.txt` gives `("gone\n", "")`;
    - `b.txt` gives left = old `a.txt` content.
  - `diff_texts_reads_index_and_disk`: an unstaged edit gives `(index, disk)`; staged gives `(HEAD, index)`; untracked gives `("", disk)`.
  - `diff_texts_says_binary_and_too_large`: a file with a NUL gives `Binary`; a 4 MiB + 1 byte file gives `TooLarge`.
  - `diff_texts_refuses_option_like_input`: path `-x` gives `Err`; commit id `--all` gives `Err`.
- [ ] **Step 2: Run** `cargo test --offline -p git_adapter diff_texts`. Expected: they fail (the default `Err`).
- [ ] **Step 3: Implement** `fn diff_texts(&self, source: &DiffSource) -> Result<DiffTexts, DomainError>`.
- [ ] **Step 4: Run** `cargo test --workspace --offline`. Expected: all pass.
- [ ] **Step 5: Commit** `feat(git): read both sides of a file's diff`.

### Task 3: The launcher in the adapter

**Files:**
- Create:
  - `git_adapter/src/diff_window.rs`
  - `git_adapter/examples/fake_diff_window.rs`, a scripted stand-in: it prints `{"type":"hello","protocol":N}` with N from env `FAKE_PROTOCOL` (default 1), echoes each stdin line to stderr, prints `{"type":"closed"}` when it reads a `close` line, and exits at end of input.
- Modify: `git_adapter/src/lib.rs`
  - `pub fn diff_window_launcher() -> impl DiffWindowLauncher`;
  - `bundled_resolver` becomes `pub(crate)`.

**Interfaces:**
- Consumes: Task 1's traits.
- **The process:** `Command::new(resolver).arg("diff-window")` with stdin and stdout piped and stderr inherited. On Windows add `CREATE_NO_WINDOW`; the child makes its own window.
- **Sender:** owns `ChildStdin` and the `Child`. Each send is `serde_json::to_string` plus `\n`, then a flush. Drop closes stdin, waits up to 2 s, then kills.
- **Receiver:** a `BufReader<ChildStdout>`, one line per `receive`. A malformed line is `Err` and the stream continues.
- **Test seam:** `diff_window_launcher_at(path: PathBuf) -> impl DiffWindowLauncher`. The public one uses `bundled_resolver()`.

- [ ] **Step 1: Failing tests** in `git_adapter/src/diff_window.rs`. `cargo test` builds the example; the tests find it at `<current_exe's parent's parent>/examples/fake_diff_window[.exe]`.
  - `launch_reads_hello_and_round_trips`: send `Close` → `receive()` is `Some(Ok(Closed))`, then `None`.
  - `a_newer_window_is_refused`: `FAKE_PROTOCOL=2` → `launch` is `Err` with `Cthulhu Resolve is out of date: rebuild it`.
  - `not_found_is_reported`: a missing path → `found() == false`.
- [ ] **Step 2: Run** `cargo test --offline -p git_adapter diff_window`. Expected: compile failure.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace --offline`. Expected: all pass.
- [ ] **Step 5: Commit** `feat(git): start and talk to the diff window`.

### Task 4: Protocol and command in `Resolve.Core`

**Files:**
- Create: `resolver/src/Resolve.Core/DiffWindow/Protocol.cs`
- Modify:
  - `resolver/src/Resolve.Core/Cli/CommandLine.cs`: a `"diff-window"` arm, `ParseOutcome.DiffWindow` (no arguments; anything after it is `Invalid`), and a `Usage` line;
  - `resolver/tests/Resolve.Core.Tests/CommandLineTests.cs`.
- Test: `resolver/tests/Resolve.Core.Tests/DiffWindowProtocolTests.cs`

**Interfaces — Produces:**
- `public const int Protocol.Version = 1;`
- `public abstract record ToWindow` with `Show(long Seq, string Repository, string Path, string LeftLabel, string RightLabel, string LeftText, string RightText, IReadOnlyList<WindowHunk> Hunks, IReadOnlyList<string> Files)`, `Placeholder(long Seq, string Text)`, `Status(long Seq, string Text)`, `Close`.
- `public sealed record WindowHunk(int OldStart, int OldLines, int NewStart, int NewLines, IReadOnlyList<HunkAction> Actions)`
- `public enum HunkAction { Stage, Unstage, Discard }`
- `public static ToWindow? Protocol.Parse(string line)` (null for an unknown `type`; malformed JSON throws `FormatException`)
- `public static string Protocol.Hello()`, `Request(long seq, int hunk, HunkAction action)`, `PickFile(long seq, string path)`, `Closed()`: each one line, no newline inside, `JsonNamingPolicy.SnakeCaseLower`.
- `public static IReadOnlyList<(LineRange Side, LineRange Result)> Protocol.Blocks(IReadOnlyList<WindowHunk> hunks)`. Count 0 → `LineRange(start, start)`, else `LineRange(start - 1, start - 1 + count)`.

- [ ] **Step 1: Failing tests:**
  - `ParsesShow` and `ParsesPlaceholderStatusClose`, using the Rust side's exact strings from Task 1's test;
  - `UnknownTypeIsNull`;
  - `RequestIsOneSnakeCaseLine`;
  - `BlocksFromGitHunks`, where `(10,3,12,4)` → `([9,12),[11,15))` and `(5,0,6,2)` → `([5,5),[5,7))`;
  - `DiffWindowParses`;
  - `DiffWindowTakesNoArguments`.
- [ ] **Step 2: Run** `dotnet test CthulhuResolve.slnx --filter "FullyQualifiedName~DiffWindow|FullyQualifiedName~CommandLine"`. Expected: build failure.
- [ ] **Step 3: Implement.** `Program.PrepareAsync`'s switch gets a `DiffWindow` case now, returning a new `Prepared` shape: `Prepared(int? ExitCode, MergeToolSession? Session, bool DiffWindow)`. The window itself is Task 6; until then the case returns exit code `Usage`.
- [ ] **Step 4: Run** `dotnet test CthulhuResolve.slnx`. Expected: all pass.
- [ ] **Step 5: Commit** `feat(resolve): diff-window command and protocol`.

### Task 5: `TwoPaneView`

**Files:**
- Create:
  - `resolver/src/Resolve.App/Panes/TwoPaneView.cs`
  - `resolver/src/Resolve.App/Panes/ScrollSync.cs`: `FractionalLine` and `Follow` moved out of `ThreePaneView` as `internal static`, which `ThreePaneView` then calls.
- Test: `resolver/tests/Resolve.App.Tests/TwoPaneViewTests.cs`

**Interfaces:**
- Consumes: `Protocol.Blocks`, `LineMap.Build`, `BandCanvas`, `AvaloniaEditSurface(text, readOnly: true, newLine)`.
- Produces `public sealed class TwoPaneView : Grid`:
  - `public TwoPaneView(Show show)`;
  - `public void Load(Show show)`, which resyncs both surfaces;
  - `public int HunkAt(int line)` (by the right pane's caret; -1 outside a hunk);
  - `public void GoToHunk(int index)`;
  - `public string? Note { get; }`;
  - `public event Action<int, HunkAction>? HunkRequested`.
- **Layout:** columns `"*,Auto,0.08*,Auto,*"`. Tints:
  - a removed-only block `FromLeft`;
  - an added-only block `FromRight`;
  - a changed block `Both`.
  - No new `RegionTint` member.
- **Actions:** each hunk's buttons in a thin strip above the right pane, at the hunk's first line, labelled `Stage hunk` / `Unstage hunk` / `Discard hunk` from the hunk's `Actions`.
- **New line:** `"\r\n"` when the text contains `"\r\n"`, else `"\n"`.

- [ ] **Step 1: Failing headless tests (`[AvaloniaFact]`):**
  - `TwoHunksMakeTwoBandsAndDecorations`;
  - `ScrollingTheLeftFollowsOnTheRight` (asserts through `LineMap`);
  - `mismatched_hunks_show_the_texts_without_bands` (a hunk past the end of the text): `Note == "The file changed while it was read: refresh to align it."` and no exception;
  - `crlf_and_missing_final_newline_align`;
  - `ActionsFollowTheHunk`: a hunk with `[Stage, Discard]` shows both buttons, and pressing Discard raises `HunkRequested(0, Discard)`;
  - `ThreePaneViewTests` still pass after `ScrollSync` is extracted.
- [ ] **Step 2: Run** `dotnet test CthulhuResolve.slnx --filter FullyQualifiedName~TwoPaneView`. Expected: build failure.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `dotnet test CthulhuResolve.slnx`. Expected: all pass.
- [ ] **Step 5: Commit** `feat(resolve): two-pane read-only diff view`.

### Task 6: The diff window shell and `Program`

**Files:**
- Create:
  - `resolver/src/Resolve.App/Shell/DiffWindow.cs`
  - `resolver/src/Resolve.App/Shell/DiffWindowLink.cs`: reads `TextReader` lines on a background thread and posts each parsed message with `Dispatcher.UIThread.Post`; writes go through a lock to a `TextWriter`.
- Modify:
  - `resolver/src/Resolve.App/Program.cs`
  - `resolver/src/Resolve.App/Shell/Keymap.cs`: a `DiffCommand` table, keys as the Rulings say.
- Test: `resolver/tests/Resolve.App.Tests/DiffWindowTests.cs`

**Interfaces:**
- `public DiffWindow(TextReader input, TextWriter output, Func<string, Task<bool>> confirm)`
- **Body:** a `Grid` `"200,*"`: a `ListBox` of `Show.Files` (hidden when fewer than 2), then a placeholder `TextBlock` or a `TwoPaneView`, and a status line under them.
- **Messages:**
  - `Show` → `Load`, title as Global Constraints;
  - `Placeholder` → the text;
  - `Status` → the status line;
  - `Close` → `Close()`;
  - end of input → `Close()`.
- **Requests:**
  - `HunkRequested` → `Request(seq of the shown diff, hunk, action)`;
  - `Discard` asks `confirm("Discard this hunk from <path>? This cannot be undone.")` first;
  - picking a file in the list → `PickFile`;
  - the user closing the window → `Closed()`, then exit 0.
- **Search:** `AvaloniaEdit.Search.SearchPanel.Install` on each surface's `TextEditor` (via `View`). The surface's tunnel Enter handler skips events whose source is inside the search panel.
- **Focus:** `ShowActivated = false`, and no `Activate()` on messages.
- **`Program.Main`:** `diff-window` writes `Protocol.Hello()` to stdout first, then runs the Avalonia lifetime with the `DiffWindow` as the main window.

- [ ] **Step 1: Failing headless tests:**
  - `AShowLoadsTheView` (with `StringReader` input and `StringWriter` output);
  - `EndOfInputCloses`;
  - `DiscardAsksThenSends`: a confirm returning `true` writes `{"type":"request","seq":7,"hunk":0,"action":"discard"}`, and `false` writes nothing;
  - `PickingAFileSends`;
  - `UnstageNeedsNoConfirmation`;
  - `EnterInTheSearchBoxIsNotSwallowed`.
- [ ] **Step 2: Run** `dotnet test CthulhuResolve.slnx --filter FullyQualifiedName~DiffWindowTests`. Expected: build failure.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `dotnet test CthulhuResolve.slnx`, then `dotnet build src/Resolve.App -c Release`. Expected: all pass.
- [ ] **Step 5: Commit** `feat(resolve): the diff window`.

### Task 7: GitCthulhu — the toggle, the outbox and the layout

**Files:**
- Create: `gui_app/src/diff_window.rs`
- Modify:
  - `gui_app/src/app.rs`: the field, `new`, the `RepositoryOpened` copy (`:2953-3002`), `install_layout`;
  - `gui_app/src/lib.rs`: `run` and `run_welcome` take `diff_window: DiffWindowKeeper`;
  - `gui_app/src/layout.rs`: `new_panes(…, show_diff: bool)`; Columns without Diff becomes `Graph | Inspector`;
  - `gui_app/src/view/top_bar.rs`: the toggle beside `hunk_segment`, which is hidden while on;
  - `gui_app/src/actions.rs`;
  - `core_domain/src/model.rs`: `WindowLayout.diff_window: bool`, `#[serde(default)]`;
  - `config_adapter/src/lib.rs` (the DTO);
  - `app/src/startup.rs` (`merge_window_settings`);
  - `app/src/main.rs` (injects `git_adapter::diff_window_launcher()`).

**Interfaces:**
- **Produces:**
  - `pub type DiffWindowKeeper = Arc<dyn core_domain::DiffWindowLauncher>`; GitApp field `diff_window_launcher`, with a not-found default in `new`;
  - `pub(crate) struct Outbox`, with `fn push(&self, message: ToWindow)`. A `Show` or `Placeholder` replaces any queued `Show`/`Placeholder`; `Status` and `Close` append. Also `fn spawn_writer(sender: Box<dyn DiffWindowSender>) -> Arc<Outbox>`, a thread waiting on a `Condvar`;
  - `pub(crate) enum DiffWindowState { Off, Starting, On { outbox: Arc<Outbox>, seq: u64, last: Option<ToWindow> } }`;
  - messages: `Message::ToggleDiffWindow`, `Message::DiffWindowStarted(Result<(), DomainError>)` and `Message::DiffWindowEvent(Option<Result<FromWindow, DomainError>>)` (the receiver runs as `Task::run` of a stream, as `shell_stream` does);
  - `ActionContext.diff_window_on: bool`. `ToggleDiffSplit` is refused with `The diff is in its own window`.
- **On:** turning it on leaves `HunkMode::Focus` (`restore_focus_mode`). The choice is saved in `WindowLayout.diff_window`; at launch, a saved `true` starts the window.

- [ ] **Step 1: Failing tests:**
  - `the_outbox_keeps_only_the_latest_show`: push `Show(1)`, `Show(2)`, `Status`, `Show(3)` before the writer runs → the fake sender receives `Status`, `Show(3)`;
  - `the_toggle_is_disabled_when_resolve_is_not_built` (`FakeDiffWindow { found: false }`), with the reason copy;
  - `turning_it_on_hides_the_diff_pane_and_saves_it`: no `WorkspacePane::Diff` in the panes, and `window_layout().diff_window`;
  - `turning_it_on_leaves_focus_mode`;
  - `diff_actions_say_where_the_diff_is`;
  - `a_saved_window_starts_at_launch`;
  - `layout.rs`: `columns_without_the_diff_keep_graph_and_inspector`;
  - `config_adapter`: `diff_window_round_trips` (an old file without the key reads `false`).
- [ ] **Step 2: Run** `cargo test --offline -p gui_app --lib`. Expected: compile failure.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace --offline`. Expected: all pass.
- [ ] **Step 5: Commit** `feat(gui): a Diff window toggle that hides the Diff pane`.

### Task 8: GitCthulhu — following the selection, and the window's requests

**Files:**
- Modify:
  - `gui_app/src/diff_window.rs`
  - `gui_app/src/app.rs`: after `PatchLoaded` and on `FocusDiffPath` / `ClearDiffFocus`, `edit_hunk`, a `DiffTextsLoaded` handler;
  - `gui_app/src/jobs.rs`: `diff_texts_in_background`;
  - `gui_app/src/view/patch.rs`: the staged label becomes `Unstage hunk`.

**Interfaces:**
- **Produces:**
  - `pub(crate) fn window_hunks(patch: &Patch, place: Option<FileDisposition>) -> Vec<WindowHunk>`. Actions:
    - unstaged or untracked: `[Stage, Discard]`;
    - staged: `[Unstage]`;
    - none: `[]`;
  - `pub(crate) fn show_for(session: &WorktreeSession, texts: DiffTexts, seq: u64, repository: &str) -> ToWindow`. It gives a `Placeholder` for `Binary` / `TooLarge`, and `Show` otherwise, with `files` from `session.patches` paths.
- **Flow:**
  1. On a patch load or focus change with the window on, call `diff_source(session) -> Option<DiffSource>` (the focused path, else the first patch's path).
  2. Run `diff_texts_in_background`, then `Message::DiffTextsLoaded { session: SessionKey, generation: u64, result }`.
  3. Build the `ToWindow`. If it equals `last` with `seq` ignored, send nothing. Otherwise `seq += 1` and push.
  4. A selection with no `patch_query` pushes the placeholder copy.
- **Requests:**
  - `Request` with `seq != current` pushes `Status { text: "The diff changed: try again" }`;
  - while `loading`, it pushes `Status { text: BUSY_REASON }`;
  - otherwise `Stage` → `edit_hunk(path, hunk, true)`, and `Unstage` / `Discard` → `edit_hunk(path, hunk, false)`.
  - `PickFile` → `FocusDiffPath(path)`.
  - `Closed` → toggle off.
  - `None` or `Err` from the receiver → toggle off, and error `The diff window stopped: <reason>` (`<reason>` is `it closed` for `None`).

- [ ] **Step 1: Failing tests** with `FakeDiffWindow` and `FakeGitRepository`:
  - `a_selected_file_sends_its_show`: labels `Index` / `Working tree`, actions `[Stage, Discard]`;
  - `a_staged_file_offers_unstage_only`;
  - `a_commit_sends_its_files_and_the_focused_one`;
  - `a_branch_sends_the_placeholder`;
  - `the_same_diff_is_not_sent_twice`;
  - `a_stale_stage_is_dropped_and_said`;
  - `a_request_while_busy_is_refused_aloud`;
  - `a_window_discard_runs_the_hunk_discard`: activity title `Discard hunk`;
  - `a_dead_window_brings_the_pane_back`;
  - `the_pane_says_unstage_on_a_staged_file` (`view/patch.rs`).
- [ ] **Step 2: Run** `cargo test --offline -p gui_app --lib`. Expected: compile failure.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace --offline` and `cargo clippy --workspace --offline`. Expected: all pass, and no new warnings in touched files.
- [ ] **Step 5: Commit** `feat(gui): the diff window follows the selection and stages`.

### Task 9: See it, record it

**Files:**
- Modify:
  - `docs/analysis/2026-11-24-usability-triage.md`
  - `resolver/README.md` (a `diff-window` line in the Phase 1 table)
  - memory `requested-items-status.md`

- [ ] **Step 1: Render off-screen** at 1282×832 with the harness from memory `offscreen-render-check`, with the toggle on (`FakeDiffWindow { found: true }`):
  - the main window has no Diff pane;
  - the graph takes the height;
  - the toggle is drawn.

  Then remove the harness, and restore `Cargo.toml`, `Cargo.lock` and `lib.rs`.
- [ ] **Step 2: Real window, by hand** (`dotnet build resolver/src/Resolve.App -c Release`, then `.\build.ps1 run`), on a scratch repository, never with a path argument:
  - the window follows clicks;
  - Alt+S stages a hunk;
  - Discard confirms;
  - closing the window brings the pane back.

  Screenshots of the diff window only, with grego's OK to use the screen.
- [ ] **Step 3: Update** the triage row (✅, commits, what was seen), the README and the memory note.
- [ ] **Step 4: Commit** `docs(triage): diff window built`.
