# DiffLine

One line of a patch: gutter, mark, text, on a solid wash that says what happened to it. Hand-written from `gui_app/src/theme.rs` (the diff tokens), `gui_app/src/diff_view.rs` (row heights) and `gui_app/src/view/patch.rs` (column widths).

**Anatomy.** A row is as tall as the code font needs (its size times 1.2, plus 2: 19 at 14 px). The line numbers stand in a `diff-gutter` as wide as the longest number, `diff-number` beside an unchanged line and `diff-number-changed` beside a changed one. Side by side, the buttons that stage and discard a change are in the gutter between the two texts, on the change's first row; in one column they are after the numbers, before a 14 px mark column (`+`, `-`, or nothing). Unchanged lines away from a change are folded into one row on `diff-gutter` that says how many they are and opens with a click. File headers, only where several files are shown, are `diff-file-row` 26 on `bg-sidebar` with a hairline under; notes 22.

**Washes.** `diff-text` on all of them, with the words of the code in the `code-*` inks where the language is known. Added: `added-bg`. Removed: `removed-line-bg`. A changed pair in the side-by-side view: `modified-bg`. The side of a row with no line: `diff-filler`. The washes are opaque, never alpha over the pane. Word-level changes inside a line get `added-word-bg`, `removed-word-bg` or `modified-word-bg` behind the words only.

**What the consumer provides.** Line numbers (old and new), the kind, the text, and the changed-word ranges if any.

**Don't** colour the gutter with the line's wash, use red for a removed line, or tint context lines.
