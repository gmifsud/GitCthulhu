---
status: pending
type: reference
word_count: 1924
language: en
---
# Diff Window Look Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The diff window reads like the JetBrains side-by-side diff:
- syntax colouring;
- line numbers in the middle gutter;
- changed-line and changed-word tints;
- pane headers, a toolbar, scrollbar marks;
- a charcoal background.

**Architecture:**
- A headless `DisplayDiff` in `Resolve.Core` splits each git hunk into equal / removed / added / changed runs, with word spans for changed lines.
- The view draws tints and bands per run instead of per hunk; the band column also draws both sides' line numbers.
- The diff-only look is opt-in, so the merge window (which shares `AvaloniaEditSurface`, `RegionBackground` and `BandCanvas`) keeps its look.
- Staging and the scroll map still use git's hunks.

**Tech Stack:** .NET 10, Avalonia 12, Avalonia.AvaloniaEdit 12.0.0 (built-in `.xshd` highlighting, no new package), xUnit + Avalonia.Headless.

**Spec:** `docs/superpowers/specs/2026-12-10-diff-window-look-design.md`

## Global Constraints

- **Side by side only.** No unified view, no TextMate, no change to what is staged (git hunks, `HunkAt`, `HunkRequested` unchanged).
- **The merge window looks exactly as it does today.** Every new look is opt-in from the diff window.
- **Colours (diff window only):**

  | Role | Colour |
  |---|---|
  | Editor background | #1E1F22 |
  | Gutter / band column | #2B2D30 |
  | Text | #BCBEC4 |
  | Line numbers | #4B5059 |
  | Line numbers of changed lines | #A1A3AB |
  | Added line | #294436 |
  | Changed line | #2A3A55 |
  | Removed line | #3A3D41 |
  | Added word | #3E6B4B |
  | Changed word | #3D5A8A |
  | Removed word | #55595F |

- **Syntax colours** (by `.xshd` colour name; others keep their own):
  - Keyword / ValueTypeKeywords / ReferenceTypeKeywords / … containing "Keyword": #CF8E6D
  - String / Char: #6AAB73
  - Comment: #7A7E85
  - Number / NumberLiteral: #2AACB8
  - Preprocessor: #B3AE60
  - MethodCall: #56A8F5
- **Highlighter by extension:** `HighlightingManager.Instance.GetDefinitionByExtension(ext)`.
  - `.ts`, `.tsx`, `.jsx`, `.mjs` and `.cjs` use the JavaScript definition.
  - `.md` uses "MarkDown" (by name).
  - An unknown extension gets none.
- **Notes unchanged:** in the mismatch and lone-CR states there are no tints, bands, marks or hunk buttons. Line numbers and colouring stay.
- **House style:** British English; CRLF working copy (Edit tool or newline-preserving scripts, never `sed -i`); commit straight to `main`, no push; trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`; C# test names PascalCase; warnings are errors.
- **Tests:** from `resolver/`, `dotnet test CthulhuResolve.slnx` (about 8 min; filter while iterating).

## Review Focus

1. **A hunk whose old and new runs differ in length** (3 lines replaced by 5): pairs line by line, extra lines whole-line tinted, no crash. Test: Task 1, `UnequalChangedRunPairsThenTintsTheRest`.
2. **Very long lines and minified files:** the word diff is capped (lines over 2,000 characters get whole-line tint only). Test: Task 1, `LongLinesSkipTheWordDiff`.
3. **The merge window is unchanged:** its tints, bands and glyphs keep today's colours. Test: Task 2, `MergeTintsKeepTheirColours`.
4. **Line numbers stay right after scrolling and after `Load` of a shorter file.** Test: Task 3, `NumbersFollowScrollAndLoad`.
5. **Marks for a file of 1 line and of 100,000 lines** are clamped inside the bar. Test: Task 4, `MarksStayInsideTheBar`.

---

### Task 1: `DisplayDiff` in Resolve.Core

**Files:**
- Create: `resolver/src/Resolve.Core/DiffWindow/DisplayDiff.cs`
- Test: `resolver/tests/Resolve.Core.Tests/DisplayDiffTests.cs`

**Interfaces — Produces:**
- `public enum RunKind { Equal, Removed, Added, Changed }`
- `public readonly record struct Run(LineRange Old, LineRange New, RunKind Kind)`: lines are absolute zero-based document lines, end exclusive.
- `public readonly record struct WordSpan(int Line, int Column, int Length)`: absolute zero-based line.
- `public sealed record HunkView(IReadOnlyList<Run> Runs, IReadOnlyList<WordSpan> OldWords, IReadOnlyList<WordSpan> NewWords)`
- `public static HunkView DisplayDiff.Of(IReadOnlyList<string> oldLines, int oldStart, IReadOnlyList<string> newLines, int newStart)`: the hunk's lines (without terminators) and where they start.
- `public const int DisplayDiff.WordDiffLimit = 2000;`

**How:**
- Line runs come from `LineDiff.Compute(a, b, DiffAlgorithm.Histogram)` on line ids (a local `Dictionary<string,int>` interning), giving Equal runs between edits.
- An edit with old only is Removed; with new only, Added; with both, Changed.
- Inside a Changed run, line *i* pairs with line *i* up to the shorter count. Each pair gets a token diff, where tokens are maximal runs of `[\p{L}\p{N}_]`, runs of whitespace, or single other characters, and `LineDiff.Compute` runs on token ids. The non-equal tokens' spans become WordSpans on each side.
- Unpaired lines in a Changed run get no word spans.
- A pair with either line over `WordDiffLimit` characters gets no word spans.

- [ ] **Step 1: Failing tests:**
  - `ContextLinesAreEqualRuns`: old `[a,b,c]`, new `[a,X,c]` → runs Equal(0..1), Changed(1..2 / 1..2), Equal(2..3).
  - `RemovedAndAddedRuns`: an insert-only hunk gives Added; a delete-only hunk gives Removed.
  - `ChangedWordsAreOnlyTheDifferentTokens`: `"int total = a + b;"` → `"long total = a + c;"` gives OldWords at the columns of `int` and `b`, and NewWords at the columns of `long` and `c`.
  - `UnequalChangedRunPairsThenTintsTheRest`: 3 old lines replaced by 5 new → one Changed run (3 / 5); words only on 3 pairs.
  - `LongLinesSkipTheWordDiff`: a 2,001-character pair gives no WordSpans.
  - `StartsAreAbsolute`: `oldStart` 40 and `newStart` 42 offset every range and span.
- [ ] **Step 2: Run** `dotnet test CthulhuResolve.slnx --filter FullyQualifiedName~DisplayDiff`. Expected: build failure.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the filter, then the full suite. Expected: all pass.
- [ ] **Step 5: Commit** `feat(resolve): split hunks into changed lines and words for display`.

### Task 2: Diff tints, word tints and the diff palette

**Files:**
- Create:
  - `resolver/src/Resolve.App/Editor/DiffPalette.cs` (the colours from Global Constraints as `IBrush` statics)
  - `resolver/src/Resolve.App/Editor/WordBackground.cs` (an `IBackgroundRenderer` filling WordSpans)
- Modify:
  - `IEditorSurface.cs`: `RegionTint` gains `Added`, `Changed`, `Removed` at the end;
  - `RegionBackground.cs`: `Washes` / `Inks` extended from `DiffPalette`. The three new tints draw no left-edge glyph; the existing glyphs are unchanged.
  - `AvaloniaEditSurface.cs`: `internal void SetWords(IReadOnlyList<WordSpan> spans, IBrush wash)` and `internal void UseDiffLook(string path)`.
    - `UseDiffLook` sets the background, foreground and highlighter by extension.
    - It retunes the definition's named colours once per definition (a static `HashSet` guard; definitions are shared).
  - `TwoPaneView.cs`: `Align` builds decorations, bands and words from `DisplayDiff.Of` per hunk (lines read from the shown texts):
    - Changed → `Changed` on both sides;
    - Removed → `Removed` on the left;
    - Added → `Added` on the right;
    - Equal → nothing.
    - Bands are one `BandBlock` per non-Equal run with that tint.
    - The `LineMap` still uses `Protocol.Blocks(show.Hunks)`.
- Test: `TwoPaneViewTests.cs`

**Interfaces:**
- Consumes: Task 1's `DisplayDiff.Of`, `Run`, `RunKind`, `WordSpan`.
- Produces: `RegionTint.Added/Changed/Removed`, `AvaloniaEditSurface.UseDiffLook(string)`, `SetWords(...)`, `internal IReadOnlyList<WordSpan> Words` (for tests).

- [ ] **Step 1: Failing tests:**
  - `OnlyChangedLinesAreTinted`: a hunk with 3 context lines around 1 changed line gives `TintAt` null on the context lines and `Changed` on the changed line, on both sides.
  - `AddedAndRemovedLinesTakeTheirTints`.
  - `ChangedWordsAreTinted`: `view.Right.Words` equals Task 1's spans.
  - `BandsFollowRunsNotHunks`: a hunk of 1 changed and 1 added line separated by context gives 2 band blocks.
  - `MergeTintsKeepTheirColours`: `WashFor` of the six old tints keeps today's colours, so the merge tests stay unchanged and green.
  - `ACsFileIsColouredAndAnUnknownOneIsNot`: path `x.cs` gives a non-null `SyntaxHighlighting`, named "C#"; `x.unknownext` gives null; `x.ts` gives "JavaScript".
  - The notes still suppress tints: the existing `MismatchedHunksShowTheTextsWithoutBands` and `ALoneCarriageReturnTurnsActionsOff` also assert `Words` is empty.
- [ ] **Step 2: Run** `--filter FullyQualifiedName~TwoPaneView`. Expected: build failure.
- [ ] **Step 3: Implement** (`TwoPaneView` calls `UseDiffLook(show.Path)` on both surfaces in the constructor and in `Load`).
- [ ] **Step 4: Run** the filter, then the full suite. Expected: all pass, the merge tests unchanged.
- [ ] **Step 5: Commit** `feat(resolve): JetBrains-like tints, word tints and colouring in the diff window`.

### Task 3: Line numbers in the band column

**Files:**
- Modify: `resolver/src/Resolve.App/Panes/BandCanvas.cs`
  - `internal bool ShowNumbers { get; init; }`, false by default, so the merge window is unchanged;
  - when true it paints the gutter background and draws the left pane's numbers right-aligned against the left edge and the right pane's left-aligned against the right edge, only for visible lines;
  - numbers of lines inside a non-Equal run use the brighter colour;
  - the font is the editors' font at 12.
- Modify: `TwoPaneView.cs`
  - the band column becomes `Auto` with `BandCanvas { ShowNumbers = true, Width = 96 }`;
  - the splitters keep their places.
- Test: `TwoPaneViewTests.cs`

**Interfaces — Produces:** `internal IEnumerable<(int Line, bool Left, double Y, bool Changed)> BandCanvas.Numbers()` (the drawn list, for tests).

- [ ] **Step 1: Failing tests:**
  - `NumbersShowForEachVisibleLineOnBothSides`: the first visible numbers are 1.., left and right.
  - `ChangedLinesHaveBrightNumbers`.
  - `NumbersFollowScrollAndLoad`: scroll the left by 20 lines → the first left number is 21; `Load` a 3-line file → the numbers are 1..3.
  - `TheMergeWindowDrawsNoNumbers`: a `BandCanvas` built as the merge view does has no `Numbers()`.
- [ ] **Step 2: Run** `--filter FullyQualifiedName~TwoPaneView`. Expected: build failure.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the filter, then the full suite. Expected: all pass.
- [ ] **Step 5: Commit** `feat(resolve): line numbers in the diff window's middle gutter`.

### Task 4: Pane headers, the toolbar and scrollbar marks

**Files:**
- Modify: `TwoPaneView.cs`
  - a header row (`RowDefinitions "Auto,*"`) with a `TextBlock` over each pane: `"{LeftLabel}  {Path}"` and `"{RightLabel}  {Path}"`, on the gutter colour;
  - `internal int DifferenceCount`, the number of non-Equal runs.
- Create: `resolver/src/Resolve.App/Panes/ChangeMarks.cs`, a `Control`, 10 px wide, right of the right pane:
  - one mark per non-Equal run, at `run.New.Start / max(1, lineCount)` of its height (Removed runs at their right-side position);
  - at least 2 px tall, clamped inside;
  - coloured as the tint;
  - a click scrolls the right pane to that run's line;
  - `internal IReadOnlyList<(double Top, double Height, RegionTint Tint)> Marks` for tests.
- Modify: `DiffWindow.cs`
  - a toolbar row above the body, with buttons ↑ (previous change), ↓ (next change), ← → around `"{i}/{n} files"`, and `"{k} difference"` / `"{k} differences"`;
  - ↑ / ↓ call `StepHunk`; ← / → call `StepFile`; ← / → are disabled when fewer than 2 files;
  - the window background is #1E1F22;
  - `internal TextBlock DifferencesText`, `FilesText`.
- Test: `TwoPaneViewTests.cs`, `DiffWindowTests.cs`

**Interfaces — Consumes:** Task 2's runs (via `TwoPaneView`).

- [ ] **Step 1: Failing tests:**
  - `HeadersShowLabelAndPath`: `"Index  file.txt"` and `"Working tree  file.txt"`.
  - `ToolbarCountsDifferencesAndFiles`: 2 runs gives `"2 differences"`; 1 gives `"1 difference"`; files `["a","b"]` showing b gives `"2/2 files"`; one file hides the file arrows' effect (disabled).
  - `ToolbarArrowsWalkHunksAndFiles`: ↓ moves the caret like F7, → sends `pick_file` like F8.
  - `MarksStayInsideTheBar`: a 1-line file and a 100,000-line file → every mark's top ≥ 0 and top + height ≤ bar height.
  - `ClickingAMarkScrolls`.
  - `NoMarksWhileANoteShows`.
- [ ] **Step 2: Run** `--filter "FullyQualifiedName~TwoPaneView|FullyQualifiedName~DiffWindowTests"`. Expected: build failure.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the filter, then the full suite and `dotnet build src/Resolve.App -c Release`. Expected: all pass.
- [ ] **Step 5: Commit** `feat(resolve): pane headers, toolbar and change marks in the diff window`.

### Task 5: See it, record it

- [ ] **Step 1:** Run the real window on a scratch repository with a `.cs` and a `.json` change, as in the 2026-12-09 hand check. Back up `%APPDATA%\git_cthulhu` first and restore it byte for byte after; no GitCthulhu copy may be open while doing it. grego's OK is needed to use the screen. Screenshot the diff window beside the JetBrains reference.
- [ ] **Step 2:** Update the triage row (✅, commits, what was seen), `resolver/README.md`, and the memory note `requested-items-status`.
- [ ] **Step 3:** Commit `docs(triage): the diff window's JetBrains look`.
