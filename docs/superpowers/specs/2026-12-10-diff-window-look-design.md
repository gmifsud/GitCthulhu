---
summary: "Diff window: a JetBrains-like look — design (short)"
status: pending
type: note
word_count: 644
language: en
---
# Diff window: a JetBrains-like look — design (short)

Requested by grego on 2026-12-10, with a screenshot of Rider's side-by-side diff, because the diff window (`cthulhu-resolve diff-window`, built 2026-12-09) "looks very basic". Approved 2026-12-10.

## Why

The diff window works, but it reads as a raw editor:
- black panes;
- no line numbers;
- no syntax colouring;
- whole hunks washed purple;
- no header or toolbar.

grego wants it to look and read like the JetBrains diff he uses daily.

## Goals (side by side only)

1. **Syntax colouring** by file extension, from AvaloniaEdit's built-in highlighters (C#, XML/csproj, JSON, JS/TS, CSS, HTML, SQL, Python, Markdown…). Other files stay plain. The colours are retuned to a JetBrains-like dark palette.
2. **Line numbers** for both sides, in the middle gutter beside the bands, as in the screenshot. The numbers of changed lines are brighter.
3. **JetBrains-style tints:**
   - only changed lines are tinted: added green, changed blue, removed grey;
   - the exact changed words carry a stronger tint;
   - context lines inside a hunk get no tint;
   - bands take the same colours.
4. **A header over each pane:** the side's label (`9f319f9^`, `Index`, `Working tree`…) and the file path.
5. **A toolbar:**
   - previous and next change;
   - "n/m files" with previous and next file;
   - the "k differences" count.
   - Stage hunk / Unstage hunk / Discard hunk stay on the hunks.
6. **Change marks** in the scrollbar area: one mark per changed line block, coloured as its tint; clicking a mark scrolls there.
7. **Editor colours:** background #1E1F22, gutter a step lighter, text JetBrains-like. The rest of GitCthulhu is unchanged.

## Non-goals

- A one-pane (unified) view.
- TextMate grammars (Approach 2).
- Changing what is staged: staging still uses git's hunks, exactly as today.
- Restyling GitCthulhu's in-app Diff pane.

## Approaches

1. **Chosen (grego, 2026-12-10): restyle in place with AvaloniaEdit's built-in highlighters.** No new dependency; most of the look for the least risk.
2. TextMate grammars (`AvaloniaEdit.TextMate`): richer colouring for more languages, but a new package, grammar files, and per-line colouring cost to check. Kept for later; it would only touch colouring.
3. Monaco's diff editor in a web view (ADR 0004's fallback): looks like VS Code at once, but drops the band model and the editor port and adds a browser engine — a rewrite.

## How (for the builder)

- **Changed lines and words** are worked out inside each git hunk, for display only, with `Resolve.Core`'s in-process line and word diffs (the "display diffs" the resolver spec keeps for this). The rules:
  - context lines (equal on both sides) are untinted;
  - a removed-only run is grey on the left;
  - an added-only run is green on the right;
  - a paired run is blue on both sides, with a word-level tint on the changed words.
- **Tints are new `RegionTint` members or a separate decoration kind** for the diff window. The merge window's tints and glyphs stay as they are.
- **Line numbers:** AvaloniaEdit's line-number margin on each surface, placed against the bands.
- **The out-of-step and lone-CR notes (Task 5) still apply:** in those states the window shows no tints, bands or marks, only the texts with numbers and colouring.
- **The header and the toolbar** live in `DiffWindow.cs`; the counts come from the shown diff. Keys stay as they are (F7, F8, Alt+S, Alt+D, Ctrl+F).

## Checks

- **Headless tests:**
  - a highlighter is picked by extension, with none for an unknown one;
  - a hunk with context lines tints only the changed lines;
  - a paired line gets word tints on the changed words only;
  - the toolbar counts and the file count;
  - a scrollbar mark per changed block;
  - the notes still suppress tints.
- **By hand:** a C# file and a JSON file side by side, compared with the screenshot.
