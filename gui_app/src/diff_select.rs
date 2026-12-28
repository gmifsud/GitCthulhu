//! Selecting text in the Diff pane, as in a read-only editor: a caret, a selection made with
//! the mouse or the keys, and the text it covers. Worked out on the pane's laid-out lines
//! ([`crate::diff_view::Layout`]), with no widget involved, so it is tested as plain data.
//!
//! A selection stays in the column it began in: the old side, the new side, or the single
//! column of a unified diff. Copying a side never drags in the other side's text.

use crate::diff_view::{rows_for, wrapped_at, Cell, Layout, Line, Side};
use core_domain::LineChoice;

/// Which diff a selection is in: the Diff pane, or the Compare window's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Surface {
    Pane,
    Compare,
}

/// Sideways scrolling of a diff's text: the first character drawn, and how many fit across a
/// column (zero until the diff has been clicked, which is when its width is first known).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Columns {
    pub first: usize,
    pub visible: usize,
}

/// Characters kept between the caret and either edge when the text scrolls to follow it.
const FOLLOW_MARGIN: usize = 4;

impl Columns {
    /// Scrolled just far enough to show column `col`.
    pub(crate) fn following(self, col: usize) -> Self {
        let first = if col < self.first + FOLLOW_MARGIN.min(self.first) {
            col.saturating_sub(FOLLOW_MARGIN)
        } else if self.visible > FOLLOW_MARGIN * 2 && col + FOLLOW_MARGIN >= self.first + self.visible {
            col + FOLLOW_MARGIN + 1 - self.visible
        } else {
            self.first
        };
        Self { first, ..self }
    }

    /// Scrolled by `by` characters (negative: back towards the start), never past the point
    /// where the longest line, `longest` characters, ends.
    pub(crate) fn scrolled(self, by: i32, longest: usize) -> Self {
        let last = longest.saturating_sub(self.visible.max(1));
        let first = (self.first as i64 + i64::from(by)).clamp(0, last as i64) as usize;
        Self { first, ..self }
    }
}

/// The longest text line in the diff, in characters, over every column.
pub(crate) fn longest_line(layout: &Layout) -> usize {
    layout
        .lines
        .iter()
        .flat_map(|line| [Pane::Left, Pane::Right, Pane::Unified].map(|pane| line_text(line, pane)))
        .flatten()
        .map(|text| text.chars().count())
        .max()
        .unwrap_or(0)
}

/// Which column of text a position is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pane {
    Left,
    Right,
    Unified,
}

/// A place between two characters: the layout line, and how many characters precede it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Pos {
    pub line: usize,
    pub col: usize,
}

/// A selection: where it began and where the caret is now. Equal ends are a bare caret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DiffSelection {
    pub pane: Pane,
    pub anchor: Pos,
    pub caret: Pos,
}

/// How a click selects: a single click places the caret, a double click takes the word, a
/// triple click the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Grain {
    Caret,
    Word,
    Line,
}

/// A caret movement from the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Motion {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    /// Up or down by this many lines (a screenful).
    PageUp(usize),
    PageDown(usize),
    Top,
    Bottom,
}

/// A key the Diff pane answers while it has the caret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiffKey {
    Copy,
    SelectAll,
    /// Ctrl+F: open the find bar.
    Find,
    /// F3, Shift+F3: the next or previous match.
    FindNext(bool),
    Move(Motion, bool),
}

impl DiffSelection {
    /// The two ends in reading order.
    pub(crate) fn range(&self) -> (Pos, Pos) {
        if self.anchor <= self.caret {
            (self.anchor, self.caret)
        } else {
            (self.caret, self.anchor)
        }
    }

    pub(crate) fn is_caret(&self) -> bool {
        self.anchor == self.caret
    }
}

fn side_text(side: &Side) -> Option<String> {
    // The filler opposite an added or removed line holds no text and takes no caret.
    (side.cell != Cell::Empty).then(|| side.pieces.iter().map(|piece| piece.text.as_str()).collect())
}

/// The text `pane` shows on `line`, or `None` when the line has none there: a file or hunk
/// header, a note, a filler, or a line of the other diff mode.
pub(crate) fn line_text(line: &Line, pane: Pane) -> Option<String> {
    match (line, pane) {
        (Line::Split { left, .. }, Pane::Left) => side_text(left),
        (Line::Split { right, .. }, Pane::Right) => side_text(right),
        (Line::Unified { text, .. }, Pane::Unified) => Some(text.clone()),
        _ => None,
    }
}

fn text_at(layout: &Layout, pane: Pane, line: usize) -> Option<String> {
    layout.lines.get(line).and_then(|line| line_text(line, pane))
}

fn length(layout: &Layout, pane: Pane, line: usize) -> usize {
    text_at(layout, pane, line).map_or(0, |text| text.chars().count())
}

/// The text line nearest `line`: itself, else the next one below, else the last one above.
fn snap(layout: &Layout, pane: Pane, line: usize) -> Option<usize> {
    let has = |index: usize| text_at(layout, pane, index).is_some();
    let last = layout.lines.len().checked_sub(1)?;
    let line = line.min(last);
    (line..=last).find(|&index| has(index)).or_else(|| (0..line).rev().find(|&index| has(index)))
}

/// `pos` moved onto real text: the nearest text line, and a column within it.
fn clamp(layout: &Layout, pane: Pane, pos: Pos) -> Option<Pos> {
    let line = snap(layout, pane, pos.line)?;
    // Snapped off a header onto another line: the column no longer means anything there.
    let col = if line == pos.line { pos.col.min(length(layout, pane, line)) } else { 0 };
    Some(Pos { line, col })
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The run of like characters around column `col`: a word, a run of spaces, or one symbol.
pub(crate) fn word_at(text: &str, col: usize) -> (usize, usize) {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return (0, 0);
    }
    let at = col.min(chars.len() - 1);
    let class = |c: char| if is_word(c) { 0 } else if c.is_whitespace() { 1 } else { 2 };
    let kind = class(chars[at]);
    if kind == 2 {
        return (at, at + 1);
    }
    let start = (0..at).rev().take_while(|&index| class(chars[index]) == kind).last().unwrap_or(at);
    let end = (at..chars.len()).take_while(|&index| class(chars[index]) == kind).last().map_or(at, |index| index + 1);
    (start, end)
}

/// A press at `pos` in `pane`. `extend` (Shift held) moves only the caret of a selection
/// already in that pane. `None` when the press is not on text.
pub(crate) fn pressed(
    layout: &Layout,
    current: Option<DiffSelection>,
    pane: Pane,
    pos: Pos,
    grain: Grain,
    extend: bool,
) -> Option<DiffSelection> {
    let text = text_at(layout, pane, pos.line)?;
    let col = pos.col.min(text.chars().count());
    let at = Pos { line: pos.line, col };
    match grain {
        Grain::Caret => match current {
            Some(held) if extend && held.pane == pane => Some(DiffSelection { caret: at, ..held }),
            _ => Some(DiffSelection { pane, anchor: at, caret: at }),
        },
        Grain::Word => {
            let (start, end) = word_at(&text, col);
            Some(DiffSelection { pane, anchor: Pos { line: at.line, col: start }, caret: Pos { line: at.line, col: end } })
        }
        Grain::Line => Some(DiffSelection {
            pane,
            anchor: Pos { line: at.line, col: 0 },
            caret: Pos { line: at.line, col: text.chars().count() },
        }),
    }
}

/// The selection with its caret dragged to `pos`, kept on text.
pub(crate) fn dragged(layout: &Layout, held: DiffSelection, pos: Pos) -> DiffSelection {
    match clamp(layout, held.pane, pos) {
        Some(caret) => DiffSelection { caret, ..held },
        None => held,
    }
}

/// Everything in `pane`, or `None` when it has no text.
pub(crate) fn select_all(layout: &Layout, pane: Pane) -> Option<DiffSelection> {
    let first = snap(layout, pane, 0)?;
    let last = (0..layout.lines.len()).rev().find(|&index| text_at(layout, pane, index).is_some())?;
    Some(DiffSelection {
        pane,
        anchor: Pos { line: first, col: 0 },
        caret: Pos { line: last, col: length(layout, pane, last) },
    })
}

/// One row of text up or down from `at` in a diff whose long lines wrap at `fit`: within a long
/// line, else onto the line above or below. `None` at either end of the diff.
fn row_step(layout: &Layout, pane: Pane, at: Pos, fit: usize, down: bool) -> Option<Pos> {
    let has = |index: usize| text_at(layout, pane, index).is_some();
    let here = length(layout, pane, at.line);
    let (row, within) = wrapped_at(at.col, here, fit);
    if down {
        if row + 1 < rows_for(here, fit) {
            return Some(Pos { line: at.line, col: (at.col + fit).min(here) });
        }
        let line = (at.line + 1..layout.lines.len()).find(|&index| has(index))?;
        Some(Pos { line, col: within.min(length(layout, pane, line)) })
    } else {
        if row > 0 {
            return Some(Pos { line: at.line, col: at.col - fit });
        }
        let line = (0..at.line).rev().find(|&index| has(index))?;
        let there = length(layout, pane, line);
        Some(Pos { line, col: ((rows_for(there, fit) - 1) * fit + within).min(there) })
    }
}

/// The selection after a caret movement. Without `extend` the selection collapses to the caret.
pub(crate) fn moved(layout: &Layout, held: DiffSelection, motion: Motion, extend: bool) -> DiffSelection {
    let pane = held.pane;
    // With long lines wrapped, up, down and a page count the rows of text drawn, not the lines.
    let rows = match motion {
        Motion::Up => Some((false, 1)),
        Motion::Down => Some((true, 1)),
        Motion::PageUp(count) => Some((false, count.max(1))),
        Motion::PageDown(count) => Some((true, count.max(1))),
        _ => None,
    };
    if let (Some(fit), Some((down, count))) = (layout.wrap, rows) {
        let caret = (0..count).fold(held.caret, |at, _| row_step(layout, pane, at, fit, down).unwrap_or(at));
        return DiffSelection { pane, anchor: if extend { held.anchor } else { caret }, caret };
    }
    let has = |index: usize| text_at(layout, pane, index).is_some();
    let above = |from: usize| (0..from).rev().find(|&index| has(index));
    let below = |from: usize| (from + 1..layout.lines.len()).find(|&index| has(index));
    let steps = |from: usize, count: usize, next: &dyn Fn(usize) -> Option<usize>| {
        (0..count).fold(from, |line, _| next(line).unwrap_or(line))
    };
    let Pos { line, col } = held.caret;
    let on = |line: usize| Pos { line, col: col.min(length(layout, pane, line)) };
    let caret = match motion {
        Motion::Left if col > 0 => Pos { line, col: col - 1 },
        Motion::Left => above(line).map_or(held.caret, |line| Pos { line, col: length(layout, pane, line) }),
        Motion::Right if col < length(layout, pane, line) => Pos { line, col: col + 1 },
        Motion::Right => below(line).map_or(held.caret, |line| Pos { line, col: 0 }),
        Motion::Up => above(line).map_or(held.caret, on),
        Motion::Down => below(line).map_or(held.caret, on),
        Motion::Home => Pos { line, col: 0 },
        Motion::End => Pos { line, col: length(layout, pane, line) },
        Motion::PageUp(count) => on(steps(line, count.max(1), &above)),
        Motion::PageDown(count) => on(steps(line, count.max(1), &below)),
        Motion::Top => snap(layout, pane, 0).map_or(held.caret, |line| Pos { line, col: 0 }),
        Motion::Bottom => (0..layout.lines.len())
            .rev()
            .find(|&index| has(index))
            .map_or(held.caret, |line| Pos { line, col: length(layout, pane, line) }),
    };
    DiffSelection { pane, anchor: if extend { held.anchor } else { caret }, caret }
}

/// The selected text, one line per diff line. Headers and fillers inside the range are left
/// out: what is copied is the file's text, as that side shows it.
pub(crate) fn selected_text(layout: &Layout, held: &DiffSelection) -> String {
    let (start, end) = held.range();
    let mut lines = Vec::new();
    for index in start.line..=end.line.min(layout.lines.len().saturating_sub(1)) {
        let Some(text) = text_at(layout, held.pane, index) else {
            continue;
        };
        let from = if index == start.line { start.col } else { 0 };
        let to = if index == end.line { end.col } else { usize::MAX };
        lines.push(text.chars().skip(from).take(to.saturating_sub(from)).collect::<String>());
    }
    lines.join("\n")
}

/// The changed lines a selection touches, a hunk at a time: `(path, index)` of the hunk and its
/// lines, whole however little of them is covered. Side by side a row is one change, so both of
/// its sides go; in one column an old line and its new one are apart. Hunks it touches only in
/// lines that did not change are left out, and a bare caret chooses nothing.
pub(crate) fn chosen_lines<'a>(layout: &'a Layout, held: &DiffSelection) -> Vec<((&'a str, usize), LineChoice)> {
    let (start, end) = held.range();
    let mut chosen: Vec<((&str, usize), LineChoice)> = Vec::new();
    if held.is_caret() || start.line >= layout.lines.len() {
        return chosen;
    }
    // Stopping before a line's first character does not touch it, unless it has none.
    let stops_short = end.line > start.line && end.col == 0 && length(layout, held.pane, end.line) > 0;
    let last = if stops_short { end.line - 1 } else { end.line.min(layout.lines.len() - 1) };
    for (at, line) in layout.lines.iter().enumerate().take(last + 1).skip(start.line) {
        let (Some(rows), true) = (layout.hunk_at(at), line.is_change()) else {
            continue;
        };
        let hunk = (rows.path.as_str(), rows.index);
        let (old, new) = match line {
            Line::Split { left, right } => (left.number, right.number),
            Line::Unified { old, new, .. } => (*old, *new),
            _ => continue,
        };
        if chosen.last().is_none_or(|(held, _)| *held != hunk) {
            chosen.push((hunk, LineChoice::default()));
        }
        if let Some((_, lines)) = chosen.last_mut() {
            lines.old.extend(old);
            lines.new.extend(new);
        }
    }
    chosen
}

/// Every place `needle` occurs in `pane`, in reading order, as (start, end) of each match.
/// Case is ignored; matches never span lines. An empty needle matches nothing.
pub(crate) fn find(layout: &Layout, pane: Pane, needle: &str) -> Vec<(Pos, Pos)> {
    let needle: Vec<char> = needle.chars().flat_map(char::to_lowercase).collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    for (line, entry) in layout.lines.iter().enumerate() {
        let Some(text) = line_text(entry, pane) else {
            continue;
        };
        // Lowered a character at a time, keeping each one's column, so a character whose
        // lower case is longer (İ) still reports the column the caret uses.
        let lowered: Vec<(usize, char)> =
            text.chars().enumerate().flat_map(|(col, c)| c.to_lowercase().map(move |low| (col, low))).collect();
        let mut at = 0;
        while at + needle.len() <= lowered.len() {
            if lowered[at..at + needle.len()].iter().map(|(_, c)| *c).eq(needle.iter().copied()) {
                let start = lowered[at].0;
                let end = lowered[at + needle.len() - 1].0 + 1;
                found.push((Pos { line, col: start }, Pos { line, col: end }));
                at += needle.len();
            } else {
                at += 1;
            }
        }
    }
    found
}

/// The match to go to from `from`: the first that starts after it going forward, the last that
/// starts before it going back, wrapping round at either end. `None` when there are none.
pub(crate) fn next_match(matches: &[(Pos, Pos)], from: Option<Pos>, forward: bool) -> Option<usize> {
    if matches.is_empty() {
        return None;
    }
    let Some(from) = from else {
        return Some(if forward { 0 } else { matches.len() - 1 });
    };
    if forward {
        Some(matches.iter().position(|(start, _)| *start > from).unwrap_or(0))
    } else {
        Some(matches.iter().rposition(|(start, _)| *start < from).unwrap_or(matches.len() - 1))
    }
}

/// The top of every line, and the bottom of the last: `tops[i]..tops[i + 1]` is line `i`.
pub(crate) fn tops(layout: &Layout) -> Vec<f32> {
    let mut tops = Vec::with_capacity(layout.lines.len() + 1);
    let mut top = 0.0;
    tops.push(top);
    for line in &layout.lines {
        top += layout.height_of(line);
        tops.push(top);
    }
    tops
}

/// The line drawn at height `y`, if any.
pub(crate) fn line_at(tops: &[f32], y: f32) -> Option<usize> {
    if y < 0.0 || tops.len() < 2 || y >= *tops.last()? {
        return None;
    }
    Some(tops.partition_point(|&top| top <= y).saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff_view::Piece;
    use core_domain::DiffLineKind;

    fn side(cell: Cell, text: &str) -> Side {
        Side { number: Some(1), cell, pieces: vec![Piece { text: text.to_string(), changed: false }] }
    }

    fn empty() -> Side {
        Side { number: None, cell: Cell::Empty, pieces: vec![] }
    }

    /// 0 file · 1 fold · 2 context · 3 changed pair · 4 added (right only) · 5 fold · 6 context
    fn split() -> Layout {
        Layout {
            lines: vec![
                Line::File { path: "a.rs".into(), shut: false, added: 0, removed: 0 },
                Line::Fold { path: "a.rs".into(), first: 1, count: 4 },
                Line::Split { left: side(Cell::Context, "fn main() {"), right: side(Cell::Context, "fn main() {") },
                Line::Split { left: side(Cell::Changed, "    old_call();"), right: side(Cell::Changed, "    new_call(1);") },
                Line::Split { left: empty(), right: side(Cell::Added, "    extra();") },
                Line::Fold { path: "a.rs".into(), first: 9, count: 4 },
                Line::Split { left: side(Cell::Context, "}"), right: side(Cell::Context, "}") },
            ],
            hunks: vec![],
            hidden: 0,
            row: 20.0,
            wrap: None,
        }
    }

    fn at(line: usize, col: usize) -> Pos {
        Pos { line, col }
    }

    fn held(pane: Pane, anchor: Pos, caret: Pos) -> DiffSelection {
        DiffSelection { pane, anchor, caret }
    }

    fn choice(old: &[u32], new: &[u32]) -> LineChoice {
        LineChoice { old: old.iter().copied().collect(), new: new.iter().copied().collect() }
    }

    /// Two hunks, laid out as the pane does: 0 fold, then the first's rows.
    fn two_hunks(split: bool) -> Layout {
        use core_domain::{ChangeKind, DiffLine, Hunk, Patch};
        let hunk = |header: &str, lines: &[(DiffLineKind, &str)]| Hunk {
            header: header.into(),
            lines: lines.iter().map(|(kind, text)| DiffLine::new(*kind, *text)).collect(),
        };
        let (same, gone, came) = (DiffLineKind::Context, DiffLineKind::Removed, DiffLineKind::Added);
        let patch = Patch {
            path: "a.rs".into(),
            hunks: vec![
                hunk("@@ -5,3 +5,4 @@", &[(same, "top"), (gone, "a"), (gone, "b"), (came, "A"), (came, "B"), (came, "C")]),
                hunk("@@ -20,2 +21,1 @@", &[(same, "mid"), (gone, "z")]),
            ],
            binary: false,
            kind: ChangeKind::Modified,
            old_path: None,
        };
        let folds = crate::diff_folds::DiffFolds::default();
        let shape = crate::diff_view::Shape { focus: None, budget: 100, split, row: 20.0, folds: &folds, all: false, tab: 4 };
        crate::diff_view::layout(&[patch], &shape)
    }

    #[test]
    fn a_row_side_by_side_is_chosen_with_both_its_sides() {
        // 1 top · 2 a/A · 3 b/B · 4 C · 5 fold · 6 mid · 7 z
        let layout = two_hunks(true);
        let chosen = |pane, from, to| chosen_lines(&layout, &held(pane, from, to));
        assert_eq!(chosen(Pane::Right, at(2, 0), at(2, 1)), vec![(("a.rs", 0), choice(&[6], &[6]))]);
        assert_eq!(chosen(Pane::Left, at(3, 1), at(2, 0)), vec![(("a.rs", 0), choice(&[6, 7], &[6, 7]))], "dragged upwards");
        assert_eq!(
            chosen(Pane::Left, at(3, 0), at(7, 1)),
            vec![(("a.rs", 0), choice(&[7], &[7, 8])), (("a.rs", 1), choice(&[21], &[]))],
            "each hunk its own"
        );
        assert_eq!(chosen(Pane::Left, at(1, 0), at(1, 3)), vec![], "a line that did not change");
        assert_eq!(chosen(Pane::Left, at(2, 1), at(2, 1)), vec![], "a caret");
    }

    #[test]
    fn in_one_column_an_old_line_and_its_new_one_are_apart() {
        // 2 top · 3 -a · 4 -b · 5 +A · 6 +B · 7 +C
        let layout = two_hunks(false);
        let chosen = |from, to| chosen_lines(&layout, &held(Pane::Unified, from, to));
        assert_eq!(chosen(at(2, 0), at(2, 1)), vec![(("a.rs", 0), choice(&[6], &[]))]);
        assert_eq!(chosen(at(3, 0), at(4, 1)), vec![(("a.rs", 0), choice(&[7], &[6]))]);
    }

    #[test]
    fn a_selection_that_stops_before_a_lines_first_character_does_not_touch_it() {
        let layout = two_hunks(false);
        let chosen = |from, to| chosen_lines(&layout, &held(Pane::Unified, from, to));
        assert_eq!(chosen(at(2, 0), at(3, 0)), vec![(("a.rs", 0), choice(&[6], &[]))]);
    }

    #[test]
    fn a_click_places_the_caret_on_text_and_nowhere_else() {
        let layout = split();
        let caret = pressed(&layout, None, Pane::Right, at(3, 99), Grain::Caret, false).expect("on text");
        assert_eq!(caret, held(Pane::Right, at(3, 16), at(3, 16)), "past the end of the line is its end");
        assert!(caret.is_caret());
        assert_eq!(pressed(&layout, None, Pane::Left, at(1, 0), Grain::Caret, false), None, "a fold");
        assert_eq!(pressed(&layout, None, Pane::Left, at(4, 0), Grain::Caret, false), None, "a filler");
        assert_eq!(pressed(&layout, None, Pane::Unified, at(2, 0), Grain::Caret, false), None, "the other mode");
    }

    #[test]
    fn a_shift_click_extends_only_a_selection_in_the_same_column() {
        let layout = split();
        let start = pressed(&layout, None, Pane::Left, at(2, 3), Grain::Caret, false);
        let extended = pressed(&layout, start, Pane::Left, at(3, 4), Grain::Caret, true).expect("extended");
        assert_eq!(extended, held(Pane::Left, at(2, 3), at(3, 4)));
        let other = pressed(&layout, start, Pane::Right, at(3, 4), Grain::Caret, true).expect("a new caret");
        assert!(other.is_caret() && other.pane == Pane::Right);
    }

    #[test]
    fn a_double_click_takes_the_word_and_a_triple_click_the_line() {
        let layout = split();
        let word = pressed(&layout, None, Pane::Left, at(3, 6), Grain::Word, false).expect("word");
        assert_eq!(selected_text(&layout, &word), "old_call");
        let line = pressed(&layout, None, Pane::Right, at(3, 6), Grain::Line, false).expect("line");
        assert_eq!(selected_text(&layout, &line), "    new_call(1);");
        assert_eq!(word_at("a  b", 1), (1, 3), "a run of spaces");
        assert_eq!(word_at("f(x)", 1), (1, 2), "one symbol");
        assert_eq!(word_at("", 0), (0, 0));
    }

    #[test]
    fn copied_text_is_one_side_only_without_headers_or_fillers() {
        let layout = split();
        let right = held(Pane::Right, at(2, 3), at(6, 1));
        assert_eq!(selected_text(&layout, &right), "main() {\n    new_call(1);\n    extra();\n}");
        // The same lines on the old side: the filler opposite the added line is skipped.
        let left = held(Pane::Left, at(6, 1), at(2, 3));
        assert_eq!(selected_text(&layout, &left), "main() {\n    old_call();\n}", "a backwards drag reads the same");
        assert_eq!(selected_text(&layout, &held(Pane::Left, at(2, 3), at(2, 3))), "");
    }

    #[test]
    fn select_all_covers_the_column_from_its_first_text_to_its_last() {
        let layout = split();
        let all = select_all(&layout, Pane::Left).expect("text");
        assert_eq!(all, held(Pane::Left, at(2, 0), at(6, 1)));
        assert_eq!(select_all(&layout, Pane::Unified), None);
    }

    #[test]
    fn the_caret_moves_over_text_lines_and_skips_folds_and_fillers() {
        let layout = split();
        let caret = |line, col| held(Pane::Left, at(line, col), at(line, col));
        assert_eq!(moved(&layout, caret(3, 14), Motion::Down, false).caret, at(6, 1), "past the filler and the fold");
        assert_eq!(moved(&layout, caret(6, 0), Motion::Up, false).caret, at(3, 0));
        assert_eq!(moved(&layout, caret(3, 0), Motion::Left, false).caret, at(2, 11), "wraps to the end of the line above");
        assert_eq!(moved(&layout, caret(2, 11), Motion::Right, false).caret, at(3, 0));
        assert_eq!(moved(&layout, caret(2, 0), Motion::Up, false).caret, at(2, 0), "nowhere to go: stays");
        assert_eq!(moved(&layout, caret(3, 5), Motion::Home, false).caret, at(3, 0));
        assert_eq!(moved(&layout, caret(3, 5), Motion::End, false).caret, at(3, 15));
        assert_eq!(moved(&layout, caret(2, 0), Motion::PageDown(50), false).caret, at(6, 0));
        assert_eq!(moved(&layout, caret(6, 1), Motion::Top, false).caret, at(2, 0));
        assert_eq!(moved(&layout, caret(2, 0), Motion::Bottom, false).caret, at(6, 1));
    }

    #[test]
    fn shift_keeps_the_anchor_and_a_plain_move_collapses_the_selection() {
        let layout = split();
        let start = held(Pane::Right, at(2, 0), at(2, 0));
        let extended = moved(&layout, moved(&layout, start, Motion::Down, true), Motion::End, true);
        assert_eq!(extended, held(Pane::Right, at(2, 0), at(3, 16)));
        assert_eq!(selected_text(&layout, &extended), "fn main() {\n    new_call(1);");
        assert!(moved(&layout, extended, Motion::Right, false).is_caret());
    }

    #[test]
    fn a_drag_onto_a_header_lands_on_the_nearest_text() {
        let layout = split();
        let start = held(Pane::Left, at(2, 3), at(2, 3));
        assert_eq!(dragged(&layout, start, at(5, 7)).caret, at(6, 0), "the hunk header: the line below");
        assert_eq!(dragged(&layout, start, at(3, 99)).caret, at(3, 15));
        assert_eq!(dragged(&layout, start, at(99, 0)).caret, at(6, 0), "below the last line");
    }

    #[test]
    fn a_unified_diff_is_one_column() {
        let layout = Layout {
            lines: vec![
                Line::Unified { old: Some(1), new: None, kind: DiffLineKind::Removed, text: "old".into() },
                Line::Unified { old: None, new: Some(1), kind: DiffLineKind::Added, text: "new".into() },
            ],
            hunks: vec![],
            hidden: 0,
            row: 20.0,
            wrap: None,
        };
        let all = select_all(&layout, Pane::Unified).expect("text");
        assert_eq!(selected_text(&layout, &all), "old\nnew");
    }

    #[test]
    fn find_ignores_case_stays_in_its_column_and_never_spans_lines() {
        let layout = split();
        let right = find(&layout, Pane::Right, "CALL");
        assert_eq!(right, vec![(at(3, 8), at(3, 12))], "new_call(1) on the new side only");
        let left = find(&layout, Pane::Left, "call");
        assert_eq!(left, vec![(at(3, 8), at(3, 12))], "old_call() on the old side");
        assert_eq!(find(&layout, Pane::Left, "extra"), vec![], "the filler holds no text");
        assert_eq!(find(&layout, Pane::Right, "{\n"), vec![]);
        assert_eq!(find(&layout, Pane::Right, ""), vec![]);
        assert_eq!(find(&layout, Pane::Right, "()").len(), 2, "main() and extra()");
    }

    #[test]
    fn the_next_match_wraps_round_both_ways() {
        let matches = vec![(at(2, 0), at(2, 1)), (at(3, 4), at(3, 5)), (at(6, 0), at(6, 1))];
        assert_eq!(next_match(&matches, None, true), Some(0));
        assert_eq!(next_match(&matches, None, false), Some(2));
        assert_eq!(next_match(&matches, Some(at(2, 0)), true), Some(1), "after the one the caret is on");
        assert_eq!(next_match(&matches, Some(at(6, 0)), true), Some(0), "past the last: the first");
        assert_eq!(next_match(&matches, Some(at(3, 4)), false), Some(0));
        assert_eq!(next_match(&matches, Some(at(2, 0)), false), Some(2), "before the first: the last");
        assert_eq!(next_match(&[], None, true), None);
    }

    #[test]
    fn sideways_scrolling_follows_the_caret_with_a_margin_and_stops_at_the_longest_line() {
        let view = Columns { first: 0, visible: 40 };
        assert_eq!(view.following(10), view, "in view: no scroll");
        assert_eq!(view.following(36).first, 1, "four characters short of the edge");
        assert_eq!(view.following(100).first, 65);
        let far = Columns { first: 60, visible: 40 };
        assert_eq!(far.following(62).first, 58, "back towards the start, keeping the margin");
        assert_eq!(far.following(2).first, 0);
        assert_eq!(Columns { first: 0, visible: 0 }.following(500).first, 0, "width not known yet: never scrolls right");

        assert_eq!(view.scrolled(12, 100).first, 12);
        assert_eq!(view.scrolled(500, 100).first, 60, "the longest line's end stays at the right edge");
        assert_eq!(view.scrolled(-5, 100).first, 0);
        assert_eq!(view.scrolled(5, 20).first, 0, "everything fits: nothing to scroll");
        assert_eq!(longest_line(&split()), 16);
    }

    #[test]
    fn in_wrapped_lines_up_and_down_go_a_row_of_text_at_a_time() {
        // At ten characters a row: line 2 (11 characters) and line 3 (15 on the old side) are two rows each.
        let layout = split().wrapped(Some(10));
        let caret = |line, col| held(Pane::Left, at(line, col), at(line, col));
        let down = |line, col| moved(&layout, caret(line, col), Motion::Down, false).caret;
        let up = |line, col| moved(&layout, caret(line, col), Motion::Up, false).caret;
        assert_eq!(down(2, 3), at(2, 11), "the second row of the same line, which ends sooner");
        assert_eq!(down(2, 11), at(3, 1), "then the line below, as far along its row");
        assert_eq!(down(3, 1), at(3, 11));
        assert_eq!(down(3, 11), at(6, 1), "past the filler and the fold");
        assert_eq!(down(6, 1), at(6, 1), "nowhere to go: stays");
        assert_eq!(up(6, 1), at(3, 11), "the last row of the line above");
        assert_eq!(up(3, 11), at(3, 1));
        assert_eq!(up(3, 1), at(2, 11));
        assert_eq!(up(2, 1), at(2, 1));
        assert_eq!(moved(&layout, caret(2, 3), Motion::PageDown(3), false).caret, at(3, 11), "a page counts rows of text");
        assert_eq!(moved(&layout, caret(3, 11), Motion::PageUp(2), true), held(Pane::Left, at(3, 11), at(2, 11)));
        // Not wrapped: a line at a time, as it was.
        assert_eq!(moved(&split(), caret(2, 3), Motion::Down, false).caret, at(3, 3));
    }

    #[test]
    fn the_lines_under_a_wrapped_one_start_lower() {
        let layout = split().wrapped(Some(10));
        assert_eq!(tops(&layout), [0.0, 28.0, 48.0, 88.0, 128.0, 168.0, 188.0, 208.0]);
        assert_eq!(line_at(&tops(&layout), 100.0), Some(3), "the second row of line 3");
        assert_eq!(tops(&split()), [0.0, 28.0, 48.0, 68.0, 88.0, 108.0, 128.0, 148.0], "not wrapped: as it was");
    }

    #[test]
    fn a_height_maps_to_the_line_drawn_there() {
        let layout = split();
        let tops = tops(&layout);
        assert_eq!(tops.len(), layout.lines.len() + 1);
        assert_eq!(line_at(&tops, 0.0), Some(0));
        assert_eq!(line_at(&tops, tops[2]), Some(2), "a line starts at its top");
        assert_eq!(line_at(&tops, tops[3] - 0.5), Some(2));
        assert_eq!(line_at(&tops, *tops.last().expect("tops")), None, "below the last line");
        assert_eq!(line_at(&tops, -1.0), None);
    }
}
