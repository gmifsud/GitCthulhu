---
status: pending
type: research
word_count: 3079
language: en
---
# Diff window: a row-based diff component — design

Requested by grego on 2026-12-11 after looking at the JetBrains-look window: "not bad but too basic to have any value", then "put some effort into building a diff component that can be extended … I'm not sure we are using the right tech". Approach and round-one scope chosen by grego on 2026-12-11. Approved by grego on 2026-12-12. Plan: `docs/superpowers/plans/2026-12-12-diff-component.md`.

## Why

The diff window (`cthulhu-resolve diff-window`) copies Rider's design: two separate editors (AvaloniaEdit) kept in step by a scroll map, with bands drawn between them. It works, but:

- **It is not worth opening.** The panels cannot be resized, the font is too large and fixed, the file list cuts every path so no file name shows, an added file leaves an empty half, and the selected file is drawn in the theme's red.
- **Every next feature fights the design.** Collapsing unchanged code, a unified view, soft wrap, staging single lines and several files in one scroll are each hard with two synced editors, because the two sides are aligned by scrolling at different speeds.

The tools grego would compare it with (Fork, Sublime Merge, GitHub, VS Code) align the sides differently: the diff is a list of rows, and a missing line on one side is a blank filler row. With that model the features above are changes to the row list.

## Goals (round one)

1. **A diff component that can be extended:** a headless row model in `Resolve.Core`, and one row renderer in `Resolve.App` that draws whatever rows it is given.
2. **Everything today's window does, on the new component:** side by side, syntax colouring, changed-line and changed-word tints, line numbers, pane headers, the toolbar and its counts, change marks by the scroll bar, F7 / F8, Stage / Unstage / Discard hunk with Alt+S / Alt+D, the out-of-step and lone-CR notes, never taking focus.
3. **grego's four complaints:**
   - the file list can be resized against the diff, and the two sides against each other;
   - the font size can be changed and is remembered;
   - the file list shows the file name first, with its folder dimmed after it;
   - the window remembers its size, place and splits.
4. **File status in the list:** added, modified, deleted, renamed.
5. **An added or deleted file** is one full-width pane, not an empty half beside a full-height band.
6. **Three features that prove the model:** collapse unchanged regions, a side by side / unified switch, soft wrap.
7. **Select, copy and find,** which the editor used to give for free.

## Non-goals (later rounds; each should be a row-list addition)

- Staging single lines or a selection (needs new git work in GitCthulhu: there is only hunk-level staging today).
- All files of a commit in one scroll.
- Ignore whitespace.
- Editing the right side in place.
- Moved-code or structural diff; TextMate grammars.
- Any change to the merge window, or to GitCthulhu's in-app Diff pane.

## Anti-goals (a failure even if it works)

- **The merge window changes its look or behaviour.** It keeps AvaloniaEdit and its bands; its guard tests (`TheMergeWindowKeepsItsOwnLook`, `MergeTintsKeepTheirColours`, `TheMergeWindowDrawsNoNumbers`) stay and pass.
- **The window runs git or computes the diff that staging relies on.** Unchanged from the 2026-12-08 design: git's hunks come from GitCthulhu, and display diffs are for drawing only.
- **A stage or discard lands on a hunk other than the one shown.** The `seq` rule stays.
- **Work proportional to the file on every scroll or pointer move** (ADR 0007). Building rows is once per diff; drawing is O(visible rows).
- **A feature in goal 6 that needs the renderer changed to add it.** The renderer is built once, generic over what a row list can say: line rows, fold rows, and a one-column or two-column layout flag. Collapse and unified are then added by emitting those rows from `Resolve.Core`, plus toolbar and header edits in the `DiffWindow` shell. If adding one forces an edit to `DiffView` itself, the seam is in the wrong place: stop and say so.

## Constraints

- .NET 10, Avalonia 12.1.4, Avalonia.AvaloniaEdit 12.0.0, as pinned in `resolver/Directory.Packages.props`. No new package.
- `Resolve.Core` has no package references and stays that way: the row model cannot use AvaloniaEdit or Avalonia types.
- git runs only in GitCthulhu. `gui_app` depends on `core_domain` and iced only (ADR 0001); app state stays a reducer (ADR 0002).
- British English. CRLF working copy. Commit to main, never push. Test first.

## Approaches

1. **Chosen (grego, 2026-12-11): a headless row model and our own row renderer.** Collapse, unified, wrap, and later line staging and many files, become row-list work. Cost: selection, copy and find are ours to build. The merge window keeps AvaloniaEdit because it needs real editing.
2. **The row model, with the two AvaloniaEdit panes kept as the view.** Cheapest; fixes the four complaints; collapse through AvaloniaEdit's folding. Dropped: wrap and unified stay awkward, so the same wall comes back.
3. **Monaco's diff editor in a web view.** Every feature at once. Dropped: a browser engine in the resolver, a third stack (TypeScript) to extend it, and the licence of Avalonia's web view was not checked.
4. **Drawing the diff in iced inside GitCthulhu.** Dropped: ADR 0004 already ruled it out.

A research pass on the pinned versions (2026-12-11, probes run in a scratch folder) found approach 1 feasible: every primitive it needs exists and works. Its findings are used below.

## Design

### The layers

```
GitCthulhu ──show (texts, git hunks, files, settings)──▶ DiffWindow (shell)
                                                           │
Resolve.Core (headless)                                    ▼
  DiffDocument  = texts + git hunks + display runs + word spans (one file)
  RowBuilder    : (DiffDocument, ViewOptions, FoldState) → rows
  DiffRow       = Line | Fold            (FileHeader reserved for "many files")
  RowSelection, RowFind                  (positions, text out, matches)
                                                           │
Resolve.App                                                ▼
  DiffView      one control: draws rows, scrolls, hit-tests
  RowHighlighter adapter over AvaloniaEdit's highlighting → plain colour spans
  ChangeMarks   rewritten against rows
```

### The row model (`Resolve.Core`)

- **`DiffDocument`:** built once per `show` from the two texts and git's hunks, using the existing `DisplayDiff` inside each hunk (unchanged rule: a hunk the display diff sees as equal is tinted whole). It also carries the reason the texts cannot be aligned (the mismatch and lone-CR notes), in which case rows are the two texts paired line by line with no tints, marks or actions.
- **`ViewOptions`:** `Mode` (side by side, unified), `CollapseUnchanged` (with a context count; 3 unless the builder finds better), plus nothing else in round one. Wrap is a renderer option, not a row option.
- **`DiffRow`:**
  - `Line`: an optional old line (number, text range) and an optional new line, a kind (equal, added, removed, changed), word spans per side, and the git hunk it belongs to (or none). A side with no line is a filler.
  - `Fold`: a run of hidden equal lines and its count ("⋯ 42 unchanged lines"). Activating it expands it; that is `FoldState`, held beside the options.
- **Side by side** pairs a changed run's old and new lines row by row and pads the shorter side with fillers. **Unified** emits a changed run's old lines, then its new lines, as single-sided rows. Both come from the same `DiffDocument`. The row list carries its layout (two columns, or one column with both numbers), because a one-sided row alone does not say which is meant.
- **An added or deleted file** is built as one-column rows whatever the mode. The rule keys on a side being absent (`show` says so with `left_absent` / `right_absent`), not on the status word, so it holds for every way a file can lack a side.
- **`RowSelection`** holds an anchor and a caret as (row, side, column) and returns the selected text of one side with real line breaks, skipping fillers and fold rows. **`RowFind`** searches the document's lines (hidden ones too) and returns matches as (side, line, range); going to a match in a fold expands it.
- **Lookups the shell needs,** each O(log n): row of a line, hunk of a row, difference (non-equal run) of a row and the next or previous one. These replace `TwoPaneView.HunkAt` / `DifferenceAt` / `DifferenceLine`.

### The renderer (`Resolve.App`, `DiffView`)

- **One custom control implementing `ILogicalScrollable`,** as AvaloniaEdit's own `TextView` does. It draws only the visible rows.
- **Text** is drawn with `TextLayout` (colour spans as style overrides; `HitTestPoint`, `HitTestTextPosition`, `HitTestTextRange` for selection and find marks). Layouts are cached for visible rows and dropped when they leave.
- **Columns, side by side:** old number, old text, a divider that can be dragged, new number, new text, then the change marks. The split is a ratio the control owns, so no `GridSplitter` sits beside an auto-sized column (the fault of the last attempt). Unified and single-pane: old number, new number, text.
- **Bands go.** Rows are aligned by fillers, so there is nothing to connect. Tints run the full width of their side; a filler is drawn in a quiet hatch or a darker tone (the builder's choice, from `DiffPalette`).
- **Built knowing every row shape from the start** (step 2 of the order of work): line rows, fold rows (drawn, and expanded on click or Enter) and both layouts, tested with hand-made row lists before any builder emits folds or one-column rows.
- **Wrap** (off by default): each side wraps to its column; a row is as tall as its taller side. Row heights then vary, so the control keeps a height index (estimates for rows not yet measured, corrected as they are) and keeps the top visible row in place when the width or the font changes. Without wrap every row has one height and one horizontal scroll offset serves both sides.
- **Current row.** There is no text caret. Clicking a row, F7 / Shift+F7, a change mark or a find match makes a row current (a quiet highlight); Up / Down / PageUp / PageDown / Ctrl+Home / Ctrl+End move it. Alt+S and Alt+D act on the hunk of the current row.
- **Hunk actions** are glyph buttons in the gutter at each hunk's first row (`+` stage, `−` unstage, `↺` discard; the full label and key in each tool tip and automation name), a row tall and at the text's size, placed for visible hunks only. The gutter widens by the widest hunk's buttons only when some hunk offers an action, so no button covers code.
- **Selection:** drag within one side (or the single column); double-click a word; Shift+click extends; Ctrl+A selects that side; Ctrl+C copies the text without numbers. Selecting across the two sides at once is not offered.
- **Find:** Ctrl+F opens one find bar for the window (text, match case, n of m, Enter / F3 next, Shift+F3 previous, Esc closes); matches are marked on both sides.
- **Syntax colours:** `RowHighlighter` wraps AvaloniaEdit's `DocumentHighlighter` over a `TextDocument` per side and hands the renderer plain (start, length, colour) spans for a line when it is first drawn. The picking and retuning rules of `AvaloniaEditSurface.UseDiffLook` (`HighlightingFor`, `Retune`) move into it unchanged. It runs on the UI thread; a first jump to the end of a 50,000-line file costs about 0.1 s once (measured), which is accepted. Going off-thread is left for when it is felt.
- **Accessibility:** the control has a name and the toolbar, file list and find bar are ordinary controls; a screen reader reading the diff text itself is a round-one limitation, as it is for the resolver's RESULT pane (O1).

### The window shell (`DiffWindow`)

- **Layout:** toolbar; then file list | splitter | `DiffView`; then the status line. The file list is a pixel-width column with a `GridSplitter` between it and a star column (two real columns, so the splitter works).
- **File list rows:** a status letter in its colour (A green, M blue, D grey, R with the old name in the tool tip), the file name, then the folder dimmed and trimmed at its start if short of room; the full path in a tool tip. The selection uses the palette's selection colour, not the theme accent. The list still shows only with two files or more, in GitCthulhu's order.
- **Toolbar additions:** Side by side / Unified, Collapse unchanged, Wrap, and Find. The pane headers stay (label and path per side; one header in unified and single-pane, naming both labels).
- **Font size** arrives from GitCthulhu (below). Ctrl+wheel, Ctrl+= and Ctrl+- change it in the window and tell GitCthulhu, which saves it. It applies to the diff text and numbers; the toolbar and file list keep the theme's size.
- **Remembered by the resolver** in one small file under the user's local application data (`CthulhuResolve/diff-window.json`, written with `AtomicFileWriter`): window size, place and maximised state, file list width, side split, mode, collapse, wrap. A missing or unreadable file means defaults, never an error; a saved place that is off every screen is ignored. Tests pass their own path and never touch the real folder.

### Protocol (version 2)

- `show.files` becomes a list of `{path, status, old_path?}` with `status` one of `added`, `modified`, `deleted`, `renamed`, `untracked`, `conflicted`.
- `show` gains `status` and `old_path?` for the file on show (so a single file needs no list), used for the headers, and `left_absent` / `right_absent` for the single-pane rule (an empty file is not an absent one).
- New, to the window: `settings {font_size}`; sent after `hello` and whenever the setting changes.
- New, from the window: `set_font_size {size}`.
- `Protocol.Version` and `DIFF_WINDOW_PROTOCOL` both become 2. The existing mismatch handling ("Cthulhu Resolve is out of date: rebuild it") covers an old build.
- Everything else, including `seq` and hunk requests, is unchanged.

### GitCthulhu side

- **Status for each file:** for working-tree files from `RepoStatus.kinds` (`kinds.of(place, path)`), which the session already holds. **A staged rename is sent as `added`, with no old path:** its texts and hunks are read against `HEAD:<new path>`, which is empty, so that is what the window is truly showing, and Unstage hunk keeps applying exactly what is drawn. Pairing it with its old path would change what staging applies and is left for a later round. For a commit's or stash's files the patches carry paths only, so `Patch` gains a change kind and an old path, filled by `git_adapter`'s diff parser (which already reads both and drops them). The fake in `test_support` follows.
- **The font size:** `AppSettings` gains a diff window font size (default 12, 8 to 24), shown in Settings → Appearance as "Diff window text size". It is sent in `settings` at launch and on change; `set_font_size` from the window updates and saves it through the normal reducer path.
- **Nothing else changes** in how shows are built, deduplicated or sent, nor in `edit_hunk`.

### What is retired

Once the new view passes the old view's tests (ported to it), remove: `TwoPaneView`, the diff-only parts of `AvaloniaEditSurface` (`UseDiffLook`, `SetWords`), `WordBackground`, `BandCanvas`'s diff-only switches (`ShowNumbers`, `Runs`), and the old `ChangeMarks`. `BandCanvas`, `ScrollSync`, `LineMap`, `RegionBackground` and the surface itself stay for the merge window.

### Decision record

ADR 0008: the diff window draws rows itself from a headless row model; AvaloniaEdit stays for the merge window (this narrows ADR 0004, which chose AvaloniaEdit for the resolver's editors). One line in `CLAUDE.md`'s decisions log.

## Order of work (for the plan)

1. Row model in `Resolve.Core`: document, side-by-side rows, lookups. Tests only.
2. `DiffView` drawing rows at parity (tints, words, numbers, colours, scroll, current row, hunk buttons, change marks), swapped into `DiffWindow`; old view's tests ported.
3. Shell: splitters, file list rows, window state file, font size; protocol 2 and the GitCthulhu side.
4. Collapse, unified, single-pane for added and deleted files (row-list only), then wrap.
5. Selection and copy, then find.
6. Retire the old view; ADR 0008; off-screen render; hand check.

Each step leaves the window working.

## Left to the builder

- Type and member names, the exact shape of rows, and how fold state is keyed across a reload of the same file.
- The height index's structure, and how layouts are cached.
- Filler look, selection and current-row colours, the fold row's look, toolbar glyphs.
- Field names of the state file, and the name of the new `AppSettings` field.
- Whether `settings` is its own message or rides on `show`, if one proves simpler on the Rust side.

## Calls made (not discussed with grego)

- The curved bands between the panes go; rows are aligned by fillers instead.
- No text caret: a current row, and mouse selection.
- Selection stays within one side.
- Collapse is on by default with 3 lines of context; wrap is off by default; side by side is the default mode; all three are remembered.
- The font size default is 12 (it is 13 today), range 8 to 24, and applies to the diff text only.
- Added and deleted files are single-pane in both modes.
- Highlighting stays on the UI thread for now.
- Renames in a commit or stash show the old name in the left header and the list's tool tip, which needs `Patch` to carry it. A staged rename in the working tree shows as an added file (the builder check found its diff is read that way today).
- The single pane is decided by an absent side, sent explicitly, not by the status word.
- "Row-list only" means no edit to `DiffView`; the shell's toolbar and headers may change.
- ADR 0008 is written as part of this work.

## Checks

- **Headless, `Resolve.Core`:** rows for each run kind in both modes; fillers; folds and expanding them; single-pane files; the unaligned notes; lookups; selection text across fillers and folds; find including hidden lines.
- **Headless, `Resolve.App`** (the existing `[AvaloniaFact]` pattern, asserting internal state and draw counts, no pixels): only visible rows are laid out; the divider drag changes the split; font size changes row height and keeps the top row; hunk buttons, change marks and counts as today; keys; the state file round trip, and a bad file; protocol 2 parsing. Geometry that depends on real text metrics (wrap points, hit-testing) is asserted loosely here, because headless tests use stub metrics.
- **Rust:** file status and old path in `show` for working-tree and commit selections; `settings` sent at launch and on change; `set_font_size` saved; version 2 handshake.
- **Guard:** the merge window tests named above, untouched.
- **Extension proof:** the commits that add collapse and unified do not touch `DiffView` or its drawing helpers; they may touch `Resolve.Core` and the `DiffWindow` shell.
- **Off-screen render** of the real window (memory `offscreen-render-check`): a C# file side by side, unified, collapsed, wrapped; an added file; a commit with several files.
- **By hand, with grego's leave:** resize both splits, change the font, restart and see them kept; stage a hunk; find; copy.
