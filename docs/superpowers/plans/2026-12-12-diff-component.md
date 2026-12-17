---
status: pending
type: reference
word_count: 3268
language: en
---
# Row-based Diff Component Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the diff window's two synced AvaloniaEdit panes with a headless row model and one row renderer, then add resizable splits, an adjustable font, a readable file list, collapse, unified view, wrap, selection, copy and find.

**Architecture:** `Resolve.Core/Diff` turns two texts and git's hunks into a `RowList` (line rows with optional sides, fold rows, a one- or two-column layout flag). `Resolve.App/Diff/DiffView` is one `ILogicalScrollable` control that draws any `RowList` with `TextLayout`. `DiffWindow` stays the shell; protocol 2 adds file status, absent sides and the font size. The merge window is not touched.

**Tech Stack:** .NET 10, Avalonia 12.1.4, Avalonia.AvaloniaEdit 12.0.0 (highlighting engine only, in the new view), xunit.v3 + Avalonia.Headless.XUnit; Rust (core_domain, git_adapter, gui_app, test_support), serde.

**Spec:** `docs/superpowers/specs/2026-12-11-diff-component-design.md` (approved by grego 2026-12-12). Read it first; this plan argues from it.

## Global Constraints

- No new NuGet package or crate. `Resolve.Core` keeps zero package references: no Avalonia or AvaloniaEdit type in it.
- git runs only in GitCthulhu. `gui_app` depends on `core_domain` and iced only (ADR 0001); state changes go through the reducer (ADR 0002).
- ADR 0007: building rows is once per diff; draw, scroll and pointer work is O(visible rows) or O(log n).
- The merge window must not change: `ThreePaneViewTests.TheMergeWindowKeepsItsOwnLook`, `TwoPaneViewTests.MergeTintsKeepTheirColours` and `TheMergeWindowDrawsNoNumbers` stay and pass (move the last two to `ThreePaneViewTests` when `TwoPaneViewTests` is deleted in Task 13).
- Collapse and unified (Task 9) must not edit `DiffView` or its drawing helpers. If they need to, stop and report.
- British English in copy and identifiers. Working copy is CRLF: edit with the Edit tool or newline-preserving scripts, never `sed -i`.
- Commit to `main` after each task; never push. Test first.
- Tests never write under the real `%LOCALAPPDATA%` or `%APPDATA%`: every store takes its path.
- Run .NET tests with `dotnet test resolver/CthulhuResolve.slnx`; Rust with `cargo test --workspace`.

## Review Focus

1. **A 50,000-line file:** scrolling and jumping to the end lays out only visible rows (pinned in Task 4: `OnlyVisibleRowsAreLaidOut`).
2. **One very long line (minified, 1 MB):** the window stays responsive; a line is drawn up to 10,000 characters then "…", and copy still yields the whole line (Task 4: `ALongLineIsCutForDrawingOnly`; Task 11: `CopyGivesTheWholeLongLine`).
3. **Tabs, CRLF and a lone CR:** tabs draw 4 columns wide; a trailing `\r` is not part of the line text; a lone `\r` inside a line is drawn as `␍` and no longer stops alignment (Task 1: `LinesSplitWhereGitSplitsThem`).
4. **The same file arriving again after a stage** (new `seq`, new texts): the top row, the current row's line and the expanded folds are kept where the lines still exist (Task 5: `AReloadKeepsThePlace`; Task 9: `ExpandedFoldsSurviveAReload`).
5. **A bad or stale state file:** unreadable JSON, a negative size, or a place off every screen gives defaults, no error (Task 8: `ABadStateFileMeansDefaults`).

## File Structure

```
resolver/src/Resolve.Core/Diff/
  DiffDocument.cs     texts → lines, hunks → runs/words, the mismatch note
  DiffRow.cs          RowKind, RowSide, DiffRow (Line, Fold), RowLayout, RowList + lookups
  RowBuilder.cs       ViewOptions, DiffMode; DiffDocument → RowList
  RowSelection.cs     RowPosition, RowSelection → text            (Task 11)
  RowFind.cs          FindMatch, RowFind                          (Task 12)
resolver/src/Resolve.App/Diff/
  RowHighlighter.cs   IRowColours over AvaloniaEdit's DocumentHighlighter
  DiffView.cs         the control: scroll, layout cache, input
  DiffView.Draw.cs    drawing (numbers, tints, words, fillers, folds, selection, find marks)
  HeightIndex.cs      row tops for variable heights               (Task 10)
  RowChangeMarks.cs   the mark bar, from rows
  FindBar.cs          (Task 12)
resolver/src/Resolve.App/Shell/
  DiffWindow.cs       shell (modify)   FileListRow.cs   DiffWindowState.cs
resolver/src/Resolve.Core/DiffWindow/Protocol.cs   (modify: version 2)
core_domain/src/diff_window.rs, model.rs; git_adapter/src/diff.rs, lib.rs;
gui_app/src/diff_window.rs, app.rs, view/settings.rs; test_support/src/lib.rs
docs/adr/0008-diff-window-draws-rows.md
```

Tests mirror these under `resolver/tests/Resolve.Core.Tests/Diff/` and `resolver/tests/Resolve.App.Tests/`.

---

### Task 1: `DiffDocument`

**Files:** Create `resolver/src/Resolve.Core/Diff/DiffDocument.cs`; Test `resolver/tests/Resolve.Core.Tests/Diff/DiffDocumentTests.cs`.

**Interfaces:**
- Consumes: `Protocol.Blocks`, `DisplayDiff.Of`, `Run`, `RunKind`, `WordSpan`, `LineRange`, `LineMap.LineCount`, `WindowHunk`.
- Produces:
```csharp
namespace Resolve.Core.Diff;
public sealed class DiffDocument
{
    public const string MismatchNote = "The file changed while it was read: refresh to align it.";
    /// null text = that side is absent (added or deleted file).
    public static DiffDocument Create(string? leftText, string? rightText, IReadOnlyList<WindowHunk> hunks);
    public bool LeftAbsent { get; }
    public bool RightAbsent { get; }
    public IReadOnlyList<string> OldLines { get; }   // split on '\n' only, trailing '\r' removed, lone '\r' → '␍'
    public IReadOnlyList<string> NewLines { get; }
    public IReadOnlyList<(LineRange Old, LineRange New)> Hunks { get; }  // empty when Note is set
    public IReadOnlyList<Run> Runs { get; }          // inside hunks, Equal included, ordered; empty when Note is set
    public IReadOnlyList<WordSpan> OldWords { get; }
    public IReadOnlyList<WordSpan> NewWords { get; }
    public string? Note { get; }                     // MismatchNote when hunks do not fit the texts
}
```

- [ ] **Step 1: Failing tests**
  - `LinesSplitWhereGitSplitsThem`: `Create("a\r\nb\rc\n", "", [])` → `OldLines == ["a", "b␍c"]` (the text's final newline adds no line; same count as `LineMap.LineCount`).
  - `AHunkGivesRunsAndWords`: old `"a\nb\nc\n"`, new `"a\nB\nc\nd\n"`, hunk `(1,3,1,4)` → runs Equal(0..1), Changed(1..2|1..2), Equal(2..3), Added(3..3|3..4); one word span per side on line 1.
  - `AHunkTheDisplayDiffSeesAsEqualIsChangedWhole` (texts differ only by a final newline; one hunk) → one `Changed` run covering the hunk.
  - `HunksThatDoNotFitGiveTheNote`: a hunk past the end → `Note == MismatchNote`, `Runs` and `Hunks` empty, lines still present.
  - `AnAbsentSideIsNotAnEmptyOne`: `Create(null, "x\n", …).LeftAbsent` true; `Create("", "x\n", …).LeftAbsent` false.
- [ ] **Step 2:** Run `dotnet test resolver/tests/Resolve.Core.Tests --filter DiffDocumentTests`; expect compile failure.
- [ ] **Step 3: Implement.** Validate hunks with `LineMap.Build(blocks, oldCount, newCount)` (catch `ArgumentException` → note), then per block call `DisplayDiff.Of` exactly as `TwoPaneView.Align` does today (lines 262-278), without any editor.
- [ ] **Step 4:** Tests pass.
- [ ] **Step 5:** Commit `feat(resolve): diff document for the row model`.

### Task 2: Rows, side by side, and lookups

**Files:** Create `Resolve.Core/Diff/DiffRow.cs`, `RowBuilder.cs`; Test `Resolve.Core.Tests/Diff/RowBuilderTests.cs`, `RowListTests.cs`.

**Interfaces — Produces:**
```csharp
public enum RowKind { Equal, Added, Removed, Changed }
public enum RowLayout { TwoColumns, OneColumn }
public enum DiffMode { SideBySide, Unified }
public readonly record struct RowSide(int Line, IReadOnlyList<WordSpan> Words);   // 0-based line of that text
public abstract record DiffRow
{
    /// Hunk and Difference are indexes into DiffDocument.Hunks and the non-Equal runs; -1 for none.
    public sealed record Line(RowSide? Old, RowSide? New, RowKind Kind, int Hunk, int Difference) : DiffRow;
    /// Hidden equal lines; Key is Old.Start, stable across rebuilds of the same texts.
    public sealed record Fold(LineRange Old, LineRange New) : DiffRow { public int Key => Old.Start; public int Count => Old.End - Old.Start; }
}
public sealed record ViewOptions(DiffMode Mode = DiffMode.SideBySide, bool CollapseUnchanged = false, int Context = 3);
public static class RowBuilder
{
    public static RowList Build(DiffDocument document, ViewOptions options, IReadOnlySet<int> expandedFolds);
}
public sealed class RowList
{
    public RowLayout Layout { get; }
    public IReadOnlyList<DiffRow> Rows { get; }
    public int DifferenceCount { get; }
    public int HunkCount { get; }
    public int FirstRowOfDifference(int difference);
    public int FirstRowOfHunk(int hunk);
    public int DifferenceAt(int row);          // -1 outside every difference
    public int HunkAt(int row);                // -1 outside every hunk
    public int RowOfNewLine(int line);         // -1 when hidden in a fold or not present
    public int RowOfOldLine(int line);
    public int NextDifference(int row, bool forward);   // wraps; -1 when there are none
}
```
This task implements `SideBySide` with `CollapseUnchanged == false` only; other options throw `NotSupportedException` until Task 9.

- [ ] **Step 1: Failing tests**
  - `EqualLinesPairUp`; `AChangedRunPairsRowByRowAndPadsTheShorterSide` (2 old vs 3 new → 3 rows, third has `Old == null`, all `Changed`, same `Difference`); `AnAddedRunHasNoOldSide`; `ARemovedRunHasNoNewSide`; `LinesOutsideHunksAreEqualRowsWithNoHunk`; `WordsLandOnTheirOwnRows`.
  - `TheNoteGivesPlainPairedRows`: with `Note` set, rows pair line i with line i, kind `Equal`, `DifferenceCount == 0`.
  - `RowListTests`: `DifferenceAt`/`HunkAt`/`FirstRowOf…` round trips; `NextDifferenceWraps`; `LookupsOnAnEmptyDocument` (both texts empty → zero rows, every lookup -1, no throw).
  - `LookupsAreLogarithmic`: 100,000 equal lines with 1,000 hunks; 10,000 `DifferenceAt` calls finish under 50 ms.
- [ ] **Step 2:** Run, expect fail. **Step 3:** Implement (lookups by binary search over arrays built once). **Step 4:** Pass. **Step 5:** Commit `feat(resolve): side-by-side rows and lookups`.

### Task 3: `RowHighlighter`

**Files:** Create `Resolve.App/Diff/RowHighlighter.cs`; Modify `Resolve.App/Editor/AvaloniaEditSurface.cs` (lines 105-175: make `HighlightingFor`, `Retune`, `ColoursOf` call into the new file, behaviour unchanged); Test `Resolve.App.Tests/RowHighlighterTests.cs`.

**Interfaces — Produces:**
```csharp
namespace Resolve.App.Diff;
public enum DiffSide { Old, New }
public readonly record struct ColourSpan(int Start, int Length, Color Colour);
public interface IRowColours { IReadOnlyList<ColourSpan> ColoursOf(DiffSide side, int line); }
public sealed class RowHighlighter : IRowColours
{
    /// Null when no definition claims the path's extension, or it cannot load (AvaloniaEdit's TeX).
    public static RowHighlighter? For(string path, DiffDocument document);
    internal static IHighlightingDefinition? DefinitionFor(string extension);   // moved from AvaloniaEditSurface
}
```
UI thread only (`DocumentHighlighter` requires it). One `TextDocument` per side built from the joined lines.

- [ ] **Step 1: Failing tests** (`[AvaloniaFact]`): `ACSharpKeywordGetsThePaletteColour` (`"class A {}"` → a span at 0, length 5, colour `DiffPalette.SyntaxColourFor("Keywords")` or whatever name the existing `TwoPaneViewTests` syntax test asserts; reuse its expectation); `AnUnknownExtensionGivesNoHighlighter`; `TypeScriptUsesJavaScript`; `MarkdownUsesMarkDown`; `LaterLinesAreRightAfterAJump` (a block comment opened on line 1 colours line 500 when asked first).
- [ ] **Step 2-4:** Fail, implement, pass; the existing `TwoPaneViewTests` and `ThreePaneViewTests` still pass.
- [ ] **Step 5:** Commit `refactor(resolve): syntax colours as a row highlighter`.

### Task 4: `DiffView` — scrolling and drawing any row list

**Files:** Create `Resolve.App/Diff/DiffView.cs`, `DiffView.Draw.cs`; Modify `Resolve.App/Editor/DiffPalette.cs` (add `Filler`, `FoldRow`, `CurrentRow`, `Selection`, `FindMatch` brushes); Test `Resolve.App.Tests/DiffViewTests.cs`.

**Interfaces — Produces:**
```csharp
public sealed class DiffView : Control, ILogicalScrollable
{
    public const int DrawnLineLimit = 10_000;
    public const double MinSplit = 0.15, MaxSplit = 0.85;
    public void Show(DiffDocument document, RowList rows, IRowColours? colours);   // keeps the top row by its line where it can
    public RowList Rows { get; }
    public double FontSize { get; set; }       // default 12; text and numbers
    public double Split { get; set; }          // old side's share of the text width, TwoColumns only; default 0.5
    public bool Wrap { get; set; }             // Task 10; false here
    public int CurrentRow { get; }             // -1 for none
    public void GoToRow(int row);              // makes it current; scrolls it a third down unless well in view
    public event Action<int>? CurrentRowChanged;
    public event Action<int>? FoldActivated;   // Fold.Key
    public event Action<double>? SplitChanged; // after a divider drag
    internal (int From, int To) VisibleRows { get; }
    internal int LayoutsCreated { get; }
    internal double RowHeight { get; }
}
```
The view is built knowing every row shape now: `Line` rows with one or two sides, `Fold` rows, and both layouts (TwoColumns: old number | old text | divider | new number | new text; OneColumn: old number | new number | text, where the text is the row's new side if it has one, else its old side). All rows have one height in this task. Fold rows draw "⋯ N unchanged lines" centred; click or Enter on a current fold row raises `FoldActivated`. Keys: Up, Down, PageUp, PageDown, Ctrl+Home, Ctrl+End move the current row. Tabs draw as 4 columns. One horizontal offset serves both sides.

- [ ] **Step 1: Failing tests** (host in a `Window` 800×400, `Show()`, `UpdateLayout()`, `RunJobs()`, as `TwoPaneViewTests.Host`; rows are hand-made, not built):
  - `OnlyVisibleRowsAreLaidOut`: 50,000 line rows; after render `LayoutsCreated <= 2 * (VisibleRows.To - VisibleRows.From) + 4`; after `GoToRow(49_999)` and render it grows by no more than the same bound.
  - `TheExtentIsRowsTimesRowHeight`; `ScrollingMovesTheVisibleRows`.
  - `ALongLineIsCutForDrawingOnly`: a 1,000,000-character line renders (bounded time is implied by the test finishing) and the laid-out text length is `DrawnLineLimit + 1`.
  - `AFoldRowRaisesFoldActivatedOnClickAndEnter` (hand-made `Fold(new(10,52), new(10,52))` → key 10).
  - `OneColumnLayoutHasNoDivider`; `TwoColumnDividerDragChangesTheSplit` (mouse down on the divider, move +100 px → `Split` grows, clamped to `MaxSplit`, `SplitChanged` raised once on release).
  - `ArrowKeysMoveTheCurrentRow`; `GoToRowScrollsItIntoView`.
  - `ChangingTheFontSizeKeepsTheTopRow`: scroll to row 1,000, set `FontSize = 16` → `VisibleRows.From == 1000`, `RowHeight` larger.
- [ ] **Step 2:** Fail. **Step 3:** Implement. `ILogicalScrollable`: `Extent`, `Offset`, `Viewport`, `ScrollSize` (one row), `PageScrollSize`, `BringIntoView`, `RaiseScrollInvalidated`; host it in a `ScrollViewer` inside the test and the window. Cache one `TextLayout` per visible row side, keyed by (row, side, font size, width); dispose on leaving. Text via `TextLayout` with `textStyleOverrides` from `IRowColours`. **Step 4:** Pass. **Step 5:** Commit `feat(resolve): the row view draws and scrolls rows`.

### Task 5: Parity, and the swap into `DiffWindow`

**Files:** Create `Resolve.App/Diff/RowChangeMarks.cs`; Modify `DiffView*.cs` (tints, words, numbers, hunk buttons), `Resolve.App/Shell/DiffWindow.cs`; Test `DiffViewTests.cs`, `DiffWindowTests.cs` (port every `TwoPaneViewTests` case that still means something: tints, words, numbers, action strip, headers, change marks, the note; drop band and scroll-sync cases).

**Interfaces:**
- Consumes: Tasks 1-4.
- Produces on `DiffView`: `void SetHunkActions(IReadOnlyList<WindowHunk> hunks)`; `event Action<int, HunkAction>? HunkRequested`; internal `RegionTint? TintAt(int row, DiffSide side)`, `IReadOnlyList<WordSpan> WordsAt(int row, DiffSide side)`, `bool NumberIsBright(int row, DiffSide side)`, `IReadOnlyList<Control> VisibleHunkButtons`.
- `RowChangeMarks(DiffView view)`: `void Set(RowList rows)`; one mark per difference, coloured as its kind, click → `view.GoToRow(first row of it)`.
- `DiffWindow` exposes `internal DiffView? View`, keeps `FileList`, `PlaceholderText`, `StatusLine`, toolbar members, `StatusLifetime`.

Rules carried over: Equal rows untinted; Added green on the new side, Removed grey on the old, Changed blue on both, with `DiffPalette.ChangedWord` on word spans; a filler side is drawn with `DiffPalette.Filler`; numbers of non-Equal rows are brighter; hunk buttons (`Stage hunk` / `Unstage hunk` / `Discard hunk`, same labels and font size 11) sit at the right of the hunk's first row, for visible hunks only. Under `DiffDocument.Note`: no tints, marks, buttons or counts, and the status line shows the note. F7 / Shift+F7 use `RowList.NextDifference(CurrentRow, forward)`; Alt+S / Alt+D use `RowList.HunkAt(CurrentRow)`. Headers: `"{label}  {path}"` over each side.

- [ ] **Step 1: Failing tests:** the ported cases above, plus
  - `AReloadKeepsThePlace`: show, scroll so new line 300 is the top row, make new line 310 current; show the same texts with one hunk removed → top row is still new line 300, current row is new line 310.
  - `HunkButtonsExistOnlyForVisibleHunks` (1,000 hunks → `VisibleHunkButtons.Count` < 60).
  - `DiffWindowTests`: all existing cases pass against the new view (edit only how they reach into the view).
- [ ] **Step 2:** Fail. **Step 3:** Implement; `DiffWindow.OnShow` builds `DiffDocument.Create(show.LeftText, show.RightText, show.Hunks)`, `RowBuilder.Build(…)`, `RowHighlighter.For(show.Path, document)` and calls `View.Show`. `TwoPaneView` is no longer constructed (deleted in Task 13). **Step 4:** `dotnet test resolver/CthulhuResolve.slnx` all green, including the three merge guard tests. **Step 5:** Commit `feat(resolve): the diff window draws rows`.

### Task 6: Protocol 2 — status, old path, absent sides

**Files:** Modify `resolver/src/Resolve.Core/DiffWindow/Protocol.cs`, `core_domain/src/diff_window.rs`, `core_domain/src/model.rs` (`Patch`), `core_domain/src/ports.rs` (`DiffTexts` if it does not already tell a missing side from an empty one), `git_adapter/src/diff.rs`, `git_adapter/src/lib.rs`, `gui_app/src/diff_window.rs`, `test_support/src/lib.rs`; Tests beside each (`DiffWindowProtocolTests.cs`, the Rust `mod tests` in each file, `gui_app/src/app.rs` `mod diff_window_tests`).

**Interfaces — Produces:**
```rust
pub const DIFF_WINDOW_PROTOCOL: u32 = 2;
#[serde(rename_all = "snake_case")] pub enum FileStatus { Added, Modified, Deleted, Renamed, Untracked, Conflicted }
pub struct WindowFile { pub path: String, pub status: FileStatus, #[serde(skip_serializing_if = "Option::is_none")] pub old_path: Option<String> }
// ToWindow::Show gains: status: FileStatus, old_path: Option<String>, left_absent: bool, right_absent: bool; files: Vec<WindowFile>
// Patch gains: pub kind: ChangeKind, pub old_path: Option<String>
```
```csharp
public const int Version = 2;
public enum FileStatus { Added, Modified, Deleted, Renamed, Untracked, Conflicted }
public sealed record WindowFile(string Path, FileStatus Status, string? OldPath);
// ToWindow.Show: … IReadOnlyList<WindowFile> Files, FileStatus Status, string? OldPath, bool LeftAbsent, bool RightAbsent
```
Rules: working-tree files take their status from `kinds.of(place, path)`, except **a staged `Renamed` is sent as `Added` with no old path** (spec: its diff is read against an empty `HEAD:<new path>`). Commit, stash and tag files take `Patch.kind` / `Patch.old_path`, filled by `git_adapter/src/diff.rs` from the `new file mode`, `deleted file mode` and `rename from` headers it already parses. `left_absent` is true when the left version does not exist (untracked, added, the staged rename); `right_absent` when the right does not (deleted). `DiffWindow.OnShow` passes `null` to `DiffDocument.Create` for an absent side.

- [ ] **Step 1: Failing tests**
  - Rust `core_domain`: `show_serialises_files_as_objects`; `old_path_is_omitted_when_none`.
  - Rust `git_adapter`: `patch_kinds_from_a_commit` (a commit adding, deleting, modifying and renaming one file each → the four kinds, old path on the rename); hello with protocol 1 is refused with `WINDOW_OUT_OF_DATE`.
  - Rust `gui_app`: `an_untracked_file_is_left_absent`; `a_deleted_file_is_right_absent`; `a_staged_rename_is_sent_as_added`; `a_commit_rename_carries_its_old_path`; `an_empty_tracked_file_is_not_absent`.
  - .NET: `ShowParsesFilesStatusAndAbsentSides`; `AShowWithoutStatusIsRefused` (`FormatException`); `HelloSaysVersion2`; `DiffWindowTests.AnAbsentSideReachesTheDocument`.
- [ ] **Step 2-4:** Fail, implement, `cargo test --workspace` and `dotnet test` green. **Step 5:** Commit `feat(diff-window): protocol 2 with file status and absent sides`.

### Task 7: Font size

**Files:** Modify `core_domain/src/model.rs` (`AppSettings`), `core_domain/src/diff_window.rs`, `gui_app/src/diff_window.rs`, `gui_app/src/app.rs`, `gui_app/src/view/settings.rs`, `Protocol.cs`, `DiffWindow.cs`, `Shell/Keymap.cs`; Tests beside each.

**Interfaces — Produces:**
```rust
// AppSettings
pub diff_window_font_size: u8,  // DEFAULT_DIFF_WINDOW_FONT_SIZE = 12, MIN 8, MAX 24; serde default for old files
// ToWindow::Settings { font_size: u8 }      FromWindow::SetFontSize { size: u8 }
```
```csharp
public sealed record Settings(int FontSize) : ToWindow;        // "settings"
public static string SetFontSize(int size);                    // {"type":"set_font_size","size":n}
// DiffCommand gains FontLarger, FontSmaller (Ctrl+= / Ctrl+-, Cmd on macOS style)
```
Behaviour: GitCthulhu sends `settings` right after a successful launch and whenever the setting changes (never bumping `seq`). Settings → Appearance gets a row "Diff window text size" (8-24), built like the `ui_size` row. In the window, Ctrl+wheel over the view and the two keys change `DiffView.FontSize` by 1 within 8-24 at once and send `set_font_size`; GitCthulhu clamps, saves through the normal settings path, and does not echo a `settings` back for a value equal to the one it now holds.

- [ ] **Step 1: Failing tests:** Rust `settings_are_sent_after_launch`, `changing_the_setting_sends_settings`, `set_font_size_is_clamped_and_saved` (30 → 24), `an_old_settings_file_gets_the_default`; .NET `SettingsSetTheViewFontSize`, `CtrlWheelChangesTheFontAndTellsGitCthulhu`, `TheFontStopsAtItsLimits`, `ForDiff` key cases per platform style.
- [ ] **Step 2-4:** Fail, implement, green. **Step 5:** Commit `feat(diff-window): adjustable text size`.

### Task 8: Shell — file list, splitter, remembered state

**Files:** Create `Resolve.App/Shell/FileListRow.cs`, `Resolve.App/Shell/DiffWindowState.cs`; Modify `DiffWindow.cs`, `Resolve.App/Program.cs` (pass the state path); Test `DiffWindowTests.cs`, `DiffWindowStateTests.cs`.

**Interfaces — Produces:**
```csharp
public sealed record DiffWindowState(double Width = 1200, double Height = 800, int? X = null, int? Y = null, bool Maximised = false,
    double FileListWidth = 260, double Split = 0.5, DiffMode Mode = DiffMode.SideBySide, bool CollapseUnchanged = true, bool Wrap = false)
{
    public static DiffWindowState Load(string path);   // defaults for a missing, unreadable or nonsensical file; never throws
    public void Save(string path);                      // AtomicFileWriter
    public static string DefaultPath { get; }           // {LocalApplicationData}/CthulhuResolve/diff-window.json
}
// DiffWindow constructor gains: string? statePath = null  (null = keep nothing, for tests that do not care)
internal static (string Name, string Folder) FileListRow.Split(string path);   // "a/b/C.cs" → ("C.cs", "a/b")
```
File list row: status letter (A `DiffPalette.Added` ink, M changed ink, D removed ink, R, U for untracked, ! for conflicted), the name, then the folder in dimmed text with `TextTrimming.PrefixCharacterEllipsis` (or leading "…" built by hand if that member is missing in 12.1.4); tool tip: the full path, and "renamed from {old}" when there is one. Selection brush `DiffPalette.Selection`, overriding the theme's accent. Body grid columns: `{FileListWidth}px, Auto (GridSplitter, 4 px), *`; the list column has `MinWidth 120`, and the list still hides (with its splitter) under two files. State is saved on close and on `SplitChanged`/splitter release; a saved place is used only if its rectangle meets some screen's working area. Sizes below 400×300 or non-finite numbers are replaced by defaults field by field.

- [ ] **Step 1: Failing tests:** `SplitGivesNameAndFolder` (also a path with no folder, and backslashes); `TheListShowsNameThenFolder`; `AStatusLetterPerFile`; `DraggingTheSplitterWidensTheList`; `StateRoundTrips`; `ABadStateFileMeansDefaults` (cases: `"{"`, `{"width":-5}`, `{"x":99999,"y":99999}` → `X == null` after screen check, `{"split":7}` → 0.5); `ClosingSavesTheState` (temp path); `TheWindowOpensAtItsSavedSizeAndSplit`.
- [ ] **Step 2-4:** Fail, implement, green. **Step 5:** Commit `feat(resolve): resizable, remembered diff window with a readable file list`.

### Task 9: Collapse, unified, single pane (row list only)

**Files:** Modify `Resolve.Core/Diff/RowBuilder.cs`, `DiffWindow.cs` (toolbar toggles "Side by side / Unified" and "Collapse unchanged", headers, fold state); Test `RowBuilderTests.cs`, `DiffWindowTests.cs`. **Do not edit `Resolve.App/Diff/DiffView*.cs`.**

Rules:
- **Collapse:** with at least one difference, every stretch of Equal rows farther than `Context` lines from a difference becomes one `Fold` when it would hide 4 lines or more (hiding fewer costs more than it saves), unless its key is in `expandedFolds`. A document with no differences is not folded.
- **Unified:** `Layout = OneColumn`; a Changed run emits its old lines as `Removed` rows then its new lines as `Added` rows, keeping `Hunk`, `Difference` and words; Equal rows carry both sides (both numbers shown).
- **Single pane:** `LeftAbsent` or `RightAbsent` → `OneColumn` whatever the mode, rows of kind Added (or Removed), never folded.
- Shell: the window holds `HashSet<int>` of expanded keys per path, cleared when the path changes; `FoldActivated` adds the key and rebuilds; a toggle rebuilds with the new options and saves them in `DiffWindowState`. In OneColumn the header is one line: `"{left label} → {right label}  {path}"`, or the one existing side's label for a single pane.

- [ ] **Step 1: Failing tests:** `AFarStretchFolds` (100 equal lines between two differences, context 3 → 3 rows, a fold of 94, 3 rows); `AShortStretchDoesNotFold` (≤ 9 lines between differences at context 3); `AnExpandedFoldIsRows`; `NoDifferencesMeansNoFolds`; `UnifiedPutsOldBeforeNew`; `UnifiedEqualRowsCarryBothNumbers`; `AnAddedFileIsOneColumnInEitherMode`; `LookupsSeeThroughFolds` (`RowOfNewLine` of a hidden line is -1); `DiffWindowTests.ExpandedFoldsSurviveAReload`; `TogglingUnifiedKeepsTheCurrentLine`.
- [ ] **Step 2-4:** Fail, implement, green. Verify `git diff --stat HEAD -- resolver/src/Resolve.App/Diff/` is empty before committing; if it is not, stop and report.
- [ ] **Step 5:** Commit `feat(resolve): collapse unchanged, unified view, one pane for added and deleted files`.

### Task 10: Wrap

**Files:** Create `Resolve.App/Diff/HeightIndex.cs`; Modify `DiffView*.cs`, `DiffWindow.cs` (toolbar toggle "Wrap", saved); Test `HeightIndexTests.cs`, `DiffViewTests.cs`.

**Interfaces — Produces:**
```csharp
internal sealed class HeightIndex   // a Fenwick tree of row heights
{
    public HeightIndex(int rows, double estimate);
    public void Set(int row, double height);     // O(log n)
    public double TopOf(int row);                // O(log n)
    public int RowAt(double y);                  // O(log n)
    public double Total { get; }
}
```
With `Wrap`, each side's `TextLayout` gets `TextWrapping.Wrap` and its column's width; a row's height is its taller side; unmeasured rows use one line's height. When a measured height differs from the estimate, the offset is adjusted so the top visible row does not move. Changing the width, split, font or wrap re-estimates all rows and keeps the top row. No horizontal scrolling while wrapping.

- [ ] **Step 1: Failing tests:** `HeightIndexTests` (`TopOfSumsHeights`, `RowAtFindsTheRow`, `SetChangesLaterTops`, 1,000,000 rows built in under 100 ms); `AWrappedRowIsTallerThanOneLine` (a 2,000-character line at 800 px; assert `> RowHeight`, not an exact value: headless metrics are stubs); `BothSidesOfARowShareItsHeight`; `NarrowingTheWindowKeepsTheTopRow`; `WrapOffRestoresOneHeight`.
- [ ] **Step 2-4:** Fail, implement, green. **Step 5:** Commit `feat(resolve): soft wrap in the row view`.

### Task 11: Selection and copy

**Files:** Create `Resolve.Core/Diff/RowSelection.cs`; Modify `DiffView*.cs`, `Keymap.cs`; Test `RowSelectionTests.cs`, `DiffViewTests.cs`.

**Interfaces — Produces:**
```csharp
public enum RowColumn { Old, New }   // in OneColumn rows, the side the row shows
public readonly record struct RowPosition(int Row, int Column);
public sealed record RowSelection(RowColumn Side, RowPosition Anchor, RowPosition Caret)
{
    /// The selected text of that side, lines joined by "\n", skipping fillers and fold rows; whole lines from the document, not the drawn cut.
    public string TextIn(DiffDocument document, RowList rows);
}
// DiffView: public RowSelection? Selection { get; }  public string SelectedText { get; }  public void SelectAll(RowColumn side);
```
Mouse: drag within one side selects; Shift+click extends; double-click selects a word; a click without a drag clears and sets the current row. In OneColumn, a selection spans rows of both kinds and takes each row's shown side. Ctrl+C (Cmd+C) copies with `TopLevel.GetTopLevel(this)?.Clipboard` (`SetTextAsync`); Ctrl+A selects the side the pointer was last in (the new side by default).

- [ ] **Step 1: Failing tests:** `TextSkipsFillersAndFolds`; `TextWithinOneLine`; `ABackwardsSelectionGivesTheSameText`; `CopyGivesTheWholeLongLine` (a row whose drawing was cut at `DrawnLineLimit`); `DraggingSelectsOnOneSideOnly`; `DoubleClickSelectsAWord`; `CtrlCPutsTheTextOnTheClipboard` (headless clipboard); `UnifiedSelectionTakesEachRowsSide`.
- [ ] **Step 2-4:** Fail, implement, green. **Step 5:** Commit `feat(resolve): select and copy in the row view`.

### Task 12: Find

**Files:** Create `Resolve.Core/Diff/RowFind.cs`, `Resolve.App/Diff/FindBar.cs`; Modify `DiffView*.cs` (match marks), `DiffWindow.cs`, `Keymap.cs`; Test `RowFindTests.cs`, `DiffWindowTests.cs`.

**Interfaces — Produces:**
```csharp
public readonly record struct FindMatch(RowColumn Side, int Line, int Start, int Length);
public static class RowFind
{
    /// Every match in both texts, ordered by new line then old line then column; empty for an empty needle. Ordinal; case-insensitive unless matchCase.
    public static IReadOnlyList<FindMatch> All(DiffDocument document, string needle, bool matchCase);
}
// DiffView: public void SetFindMatches(IReadOnlyList<FindMatch> matches, int current);
// DiffCommand gains Find (Ctrl+F), FindNext (F3 / Enter in the bar), FindPrevious (Shift+F3), CloseFind (Esc)
```
The bar sits above the view: a text box, "Match case", "n of m" (or "No matches"), previous, next, close. Going to a match whose line is in a fold adds that fold's key to the expanded set first, then `GoToRow`. Matches are recomputed when the text, the case box or the diff changes; a search over a 50,000-line pair is run once per change, not per key repeat faster than 150 ms (debounce).

- [ ] **Step 1: Failing tests:** `FindsOnBothSides`; `CaseIsIgnoredUnlessAsked`; `AnEmptyNeedleFindsNothing`; `OverlappingMatchesDoNotOverlap` (`"aaa"` for `"aa"` → one match); `CtrlFOpensTheBarAndEscReturnsFocusToTheView`; `NextWrapsAndCounts` ("2 of 5"); `AMatchInAFoldExpandsIt`; `ANewDiffKeepsTheNeedle`.
- [ ] **Step 2-4:** Fail, implement, green. **Step 5:** Commit `feat(resolve): find in the diff window`.

### Task 13: Retire the old view, record the decision, render

**Files:** Delete `Resolve.App/Panes/TwoPaneView.cs`, `Panes/ChangeMarks.cs`, `Editor/WordBackground.cs`, `tests/Resolve.App.Tests/TwoPaneViewTests.cs` (after moving `MergeTintsKeepTheirColours` and `TheMergeWindowDrawsNoNumbers` into `ThreePaneViewTests.cs`); Modify `Editor/AvaloniaEditSurface.cs` (remove `UseDiffLook`, `SetWords`), `Panes/BandCanvas.cs` (remove `ShowNumbers`, `Runs` and the number drawing they guard); Create `docs/adr/0008-diff-window-draws-rows.md`; Modify `CLAUDE.md` (decisions log, one line), `docs/analysis/2026-11-24-usability-triage.md` (the "Diff window after the JetBrains look" row), memory note `requested-items-status`.

- [ ] **Step 1:** Move the two guard tests; delete the files; remove the dead members. `dotnet test resolver/CthulhuResolve.slnx` and `cargo test --workspace` green; `dotnet build resolver/src/Resolve.App -c Release` has no new warnings.
- [ ] **Step 2:** Write ADR 0008 in the form of ADR 0007: context (two synced editors fought collapse, wrap, unified), decision (the diff window draws rows from a headless row model; AvaloniaEdit stays for the merge window and for highlighting), consequences (selection and find are ours; screen-reader reading of the diff text is a limitation).
- [ ] **Step 3: Off-screen render** (memory `offscreen-render-check`): the real window with a C# file side by side, unified, collapsed and wrapped; an added file; a commit with several files including a rename. Look at each image; fix what is wrong before going on.
- [ ] **Step 4:** Update the triage row and the memory note with what was built, the commits, and what was not checked.
- [ ] **Step 5:** Commit `refactor(resolve): retire the two-editor diff view; ADR 0008`.
- [ ] **Step 6: Hand check — ask grego first** before using his screen: resize both splits, change the font, restart and see them kept; stage a hunk; find; copy. Record the result in the triage row.

---

## Calls made in this plan (not in the spec)

- **The lone-CR note is retired.** The row model splits lines exactly where git does, so a lone carriage return no longer breaks alignment; it is drawn as `␍`. The mismatch note stays.
- A line is drawn up to 10,000 characters; copy and find still see all of it.
- Collapse hides a stretch only when that hides 4 lines or more.
- The file list's default width becomes 260 (it was 200), minimum 120.
- GitCthulhu does not echo `settings` back for a size the window itself just asked for.
