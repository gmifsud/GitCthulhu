---
status: pending
type: note
word_count: 455
language: en
---
# ADR 0008: The diff window draws rows

Status: Accepted (2026-12-12)

## Context

The diff window (`cthulhu-resolve diff-window`) first copied Rider's design: two read-only AvaloniaEdit editors kept in step by a scroll map, with bands drawn between them, as ADR 0004 chose for the merge window. The two sides were aligned by scrolling them at different speeds, not by giving them the same rows.

Every change asked of the window fought that design. Resizing the sides had to keep two editors and a band in step; collapsing unchanged code, a unified view and soft wrap each change how many lines a side shows at a given height, which the scroll map cannot express; staging single lines needs a row to mean the same line on both sides. The tools grego compares it with (Fork, Sublime Merge, GitHub, VS Code) align differently: the diff is a list of rows, and a missing line on one side is a blank filler row.

## Decision

The approach was chosen by grego on 2026-12-11; the spec was approved on 2026-12-12.

1. **The diff is a row list, built headless.** `Resolve.Core/Diff` turns the two texts and git's hunks into a `RowList`: line rows with an optional side each, fold rows, and a one- or two-column layout. It has no Avalonia or AvaloniaEdit type.
2. **One control draws any row list.** `Resolve.App/Diff/DiffView` draws the rows it is given with `TextLayout`, only those in view (ADR 0007): numbers, tints, changed words, fillers, folds, selection and find marks.
3. **AvaloniaEdit stays where it earns its place.** The merge window keeps its editors and bands, because RESULT is edited. The diff window uses AvaloniaEdit's highlighting engine headlessly (`RowHighlighter`) for syntax colours, and no editor control.

This narrows ADR 0004: its editor-behind-a-port and band model now apply to the merge window only.

## Why

With one list of rows the sides cannot drift: a row is one height on both sides, and alignment is a property of the data, not of scrolling. A feature becomes a change to the rows a builder emits, which can be tested without a window. Collapse and the unified view were added that way, without touching the renderer (commit 12d895a).

## Consequences

- Selection, copy and find are ours to build and keep; the editor no longer gives them.
- Screen-reader reading of the diff text is a limitation: the rows are drawn, not exposed as text. The merge window's accessible conflict navigator is unaffected.
- Later rounds (staging single lines, all files of a commit in one scroll, ignore whitespace, editing the right side) are row-list additions, each pinned by `Resolve.Core` tests first.
- The two-editor diff view (`TwoPaneView`, its change marks and word background) is retired.

Spec: `docs/superpowers/specs/2026-12-11-diff-component-design.md`.
