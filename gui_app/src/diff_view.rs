//! What the Diff pane draws, worked out before any widget exists.
//!
//! Side by side, after the JetBrains diff viewer: removed and added runs inside a hunk are
//! paired line for line into *modified* rows; what is left over is *removed* (old side only)
//! or *added* (new side only) against an empty filler. Inside a modified pair the changed
//! words are marked by a token-level longest common subsequence.
//!
//! The lines between two changes are one row that counts them, until it is opened.
//!
//! Every line kind has a known height, so the scroll offset of each difference is a plain
//! sum. The view draws with those heights and the reducer scrolls with the same numbers.

use core_domain::{DiffLineKind, Hunk, Patch};

use crate::diff_folds::DiffFolds;

/// Height of a file's title row, the space round it included.
pub(crate) const FILE_HEIGHT: f32 = 28.0;
/// Height of a note such as "Binary file".
pub(crate) const NOTE_HEIGHT: f32 = 22.0;
/// Rows kept above a difference when jumping to it.
const JUMP_MARGIN_ROWS: f32 = 3.0;
/// Most lines drawn from opened folds. Past it the folds left stay shut, however they were asked
/// for: every line is laid out again on each frame.
const OPENED_MAX: usize = 20_000;
/// Above this many token pairs, inline marking falls back to prefix and suffix.
const MAX_TOKEN_PAIRS: usize = 40_000;

/// How one side of a row reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cell {
    Context,
    /// One half of a modified pair.
    Changed,
    Added,
    Removed,
    /// Nothing on this side (the other side was added or removed).
    Empty,
}

/// A run of text and whether it is part of the change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Piece {
    pub text: String,
    pub changed: bool,
}

/// One side of a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Side {
    pub number: Option<u32>,
    pub cell: Cell,
    pub pieces: Vec<Piece>,
}

/// One drawn line of the pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Line {
    /// The title row of one file among several. `shut`: its lines are not shown, only this row,
    /// which still says how many lines the file `added` and `removed`.
    File { path: String, shut: bool, added: usize, removed: usize },
    Note { text: String },
    /// `count` unchanged lines not shown, from line `first` of the new version.
    Fold { path: String, first: u32, count: u32 },
    /// Side by side.
    Split { left: Side, right: Side },
    /// One column with both line numbers.
    Unified { old: Option<u32>, new: Option<u32>, kind: DiffLineKind, text: String },
}

impl Line {
    /// A row of the file's text, which a selection may cover.
    pub(crate) fn is_text(&self) -> bool {
        matches!(self, Line::Split { .. } | Line::Unified { .. })
    }

    pub(crate) fn is_change(&self) -> bool {
        match self {
            Line::Split { left, right } => left.cell != Cell::Context || right.cell != Cell::Context,
            Line::Unified { kind, .. } => *kind != DiffLineKind::Context,
            _ => false,
        }
    }
}

/// Height of one row of text at a font size: the letters, the space their descenders need, and a
/// pixel above and below.
pub(crate) fn row_height(size: f32) -> f32 {
    (size * 1.2).ceil() + 2.0
}

/// Where one hunk of a patch is among the lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HunkRows {
    pub path: String,
    /// Its place in the patch.
    pub index: usize,
    pub lines: std::ops::Range<usize>,
    /// Where each run of changed lines in it starts: the run's buttons go there.
    pub changes: Vec<usize>,
}

/// The pane's lines, and how many text rows the budget left out.
pub(crate) struct Layout {
    pub lines: Vec<Line>,
    /// In the order of the lines.
    pub hunks: Vec<HunkRows>,
    pub hidden: usize,
    /// Height of a row of text.
    pub row: f32,
    /// Long lines go on below: the characters that fit across a column of text. `None` keeps
    /// one line a row.
    pub wrap: Option<usize>,
}

/// How to lay a diff out.
#[derive(Clone, Copy)]
pub(crate) struct Shape<'a> {
    /// Show this file only.
    pub focus: Option<&'a str>,
    /// Most rows of the hunks to show.
    pub budget: usize,
    pub split: bool,
    /// Height of a row of text.
    pub row: f32,
    pub folds: &'a DiffFolds,
    /// Every fold is open, where its file has been read.
    pub all: bool,
    /// Columns between tab stops.
    pub tab: usize,
}

impl Layout {
    pub(crate) fn height_of(&self, line: &Line) -> f32 {
        match line {
            Line::File { .. } => FILE_HEIGHT,
            Line::Note { .. } => NOTE_HEIGHT,
            Line::Fold { .. } => self.row,
            Line::Split { .. } | Line::Unified { .. } => self.row * self.rows_of(line) as f32,
        }
    }

    /// The same lines with long ones wrapped at `fit` characters, or not at all.
    pub(crate) fn wrapped(self, fit: Option<usize>) -> Self {
        Self { wrap: fit.filter(|fit| *fit > 0), ..self }
    }

    /// Rows of text a line is drawn on: one, or as many as its longer side needs when long
    /// lines wrap. Side by side both halves are one row of the list, so they are as tall.
    pub(crate) fn rows_of(&self, line: &Line) -> usize {
        let Some(fit) = self.wrap else {
            return 1;
        };
        let side = |side: &Side| side.pieces.iter().map(|piece| piece.text.chars().count()).sum::<usize>();
        let characters = match line {
            Line::Split { left, right } => side(left).max(side(right)),
            Line::Unified { text, .. } => text.chars().count(),
            _ => return 1,
        };
        rows_for(characters, fit)
    }

    /// The hunk that line `at` is part of.
    pub(crate) fn hunk_at(&self, at: usize) -> Option<&HunkRows> {
        let next = self.hunks.partition_point(|hunk| hunk.lines.start <= at);
        self.hunks[..next].last().filter(|hunk| hunk.lines.contains(&at))
    }

    /// Index of the first line of each difference (a run of changed rows).
    pub(crate) fn changes(&self) -> Vec<usize> {
        let mut starts = Vec::new();
        let mut inside = false;
        for (index, line) in self.lines.iter().enumerate() {
            let change = line.is_change();
            if change && !inside {
                starts.push(index);
            }
            // File and fold rows are never changes, so they end a run.
            inside = change;
        }
        starts
    }

    /// Scroll offset that shows line `index` a few rows below the top.
    pub(crate) fn offset_of(&self, index: usize) -> f32 {
        let top: f32 = self.lines.iter().take(index).map(|line| self.height_of(line)).sum();
        (top - JUMP_MARGIN_ROWS * self.row).max(0.0)
    }
}

/// Rows that `characters` wrapped at `fit` take: an empty line still has one.
pub(crate) fn rows_for(characters: usize, fit: usize) -> usize {
    characters.div_ceil(fit.max(1)).max(1)
}

/// Where character boundary `col` of a line of `characters` is once wrapped at `fit`: its row,
/// and the characters before it on that row. The end of a line that fills its last row stays on
/// that row, at its right edge.
pub(crate) fn wrapped_at(col: usize, characters: usize, fit: usize) -> (usize, usize) {
    let fit = fit.max(1);
    let row = (col / fit).min(rows_for(characters, fit) - 1);
    (row, col - row * fit)
}

/// The difference one step from `current` among `count`. With none current, forward is the
/// first and back the last. `None` past either end.
pub(crate) fn step(current: Option<usize>, count: usize, forward: bool) -> Option<usize> {
    let next = match (current, forward) {
        (None, true) => Some(0),
        (None, false) => count.checked_sub(1),
        (Some(at), true) => Some(at + 1),
        (Some(at), false) => at.checked_sub(1),
    };
    next.filter(|at| *at < count)
}

/// Lay out `patches` as `shape` says.
pub(crate) fn layout(patches: &[Patch], shape: &Shape<'_>) -> Layout {
    let shown = || patches.iter().filter(|patch| shape.focus.is_none_or(|path| patch.path == path));
    // One file is named above the diff.
    let named = shown().nth(1).is_some();
    let mut lines = Vec::new();
    let mut hunks = Vec::new();
    let mut left = shape.budget;
    let mut hidden = 0;
    let mut opened = 0;
    for patch in shown() {
        if named {
            let shut = shape.folds.is_closed(&patch.path);
            let (added, removed) = crate::view::patch_stats(patch);
            lines.push(Line::File { path: patch.path.clone(), shut, added, removed });
            // A file shown alone has no title row to open it by, so only these can be shut.
            if shut {
                continue;
            }
        }
        if patch.binary {
            lines.push(Line::Note { text: "Binary file".to_string() });
            continue;
        }
        // The first line after what has been drawn, on the old side and on the new.
        let mut next = (1, 1);
        for (index, hunk) in patch.hunks.iter().enumerate() {
            let ranges = hunk.ranges();
            let hunk = displayable(hunk, shape.tab);
            let rows = if shape.split { split_rows(&hunk) } else { unified_rows(&hunk) };
            if left == 0 {
                hidden += rows.len();
                continue;
            }
            match ranges {
                Some(ranges) => {
                    let count = ranges.first_new().saturating_sub(next.1);
                    unchanged(&mut lines, &patch.path, next, count, shape, &mut opened);
                    next = (ranges.first_old() + ranges.old_lines, ranges.first_new() + ranges.new_lines);
                }
                // Not a header that says where it is, so what is before it cannot be counted.
                None => lines.push(Line::Note { text: hunk.header.clone() }),
            }
            let shown = rows.len().min(left);
            hidden += rows.len() - shown;
            left -= shown;
            let from = lines.len();
            lines.extend(rows.into_iter().take(shown));
            let changes = (from..lines.len()).filter(|&at| lines[at].is_change() && (at == from || !lines[at - 1].is_change())).collect();
            hunks.push(HunkRows { path: patch.path.clone(), index, lines: from..lines.len(), changes });
        }
        // How many lines follow the last change is known once the file has been read.
        if let Some(text) = shape.folds.lines(&patch.path).filter(|_| hidden == 0) {
            let count = (text.len() as u32 + 1).saturating_sub(next.1);
            unchanged(&mut lines, &patch.path, next, count, shape, &mut opened);
        }
    }
    Layout { lines, hunks, hidden, row: shape.row, wrap: None }
}

/// The `count` unchanged lines from `next` (old and new line) on: themselves where they are open
/// and have been read, else one row that stands for them.
fn unchanged(lines: &mut Vec<Line>, path: &str, next: (u32, u32), count: u32, shape: &Shape<'_>, opened: &mut usize) {
    if count == 0 {
        return;
    }
    let (old, new) = next;
    let from = new as usize - 1;
    let text = shape
        .folds
        .lines(path)
        .filter(|_| shape.all || shape.folds.is_open(path, new, new + count - 1))
        .filter(|_| *opened + count as usize <= OPENED_MAX)
        .and_then(|text| text.get(from..from + count as usize));
    let Some(text) = text else {
        lines.push(Line::Fold { path: path.to_string(), first: new, count });
        return;
    };
    *opened += text.len();
    lines.extend((0..count).zip(text).map(|(at, text)| {
        let (old, new) = (Some(old + at), Some(new + at));
        let text = display_text(text, shape.tab);
        if shape.split {
            let side = |number| Side { number, cell: Cell::Context, pieces: whole(&text, false) };
            Line::Split { left: side(old), right: side(new) }
        } else {
            Line::Unified { old, new, kind: DiffLineKind::Context, text }
        }
    }));
}

/// Old and new start lines from `@@ -a,b +c,d @@`. Missing or bad headers start at 1.
fn starts(header: &str) -> (u32, u32) {
    let number = |part: &str| part.split(',').next().and_then(|n| n.parse().ok());
    let mut parts = header.split_whitespace().skip(1);
    let old = parts.next().and_then(|p| p.strip_prefix('-')).and_then(number);
    let new = parts.next().and_then(|p| p.strip_prefix('+')).and_then(number);
    (old.unwrap_or(1), new.unwrap_or(1))
}

fn unified_rows(hunk: &Hunk) -> Vec<Line> {
    let (mut old, mut new) = starts(&hunk.header);
    hunk.lines
        .iter()
        .map(|line| {
            let (o, n) = match line.kind {
                DiffLineKind::Context => (Some(old), Some(new)),
                DiffLineKind::Removed => (Some(old), None),
                DiffLineKind::Added => (None, Some(new)),
            };
            old += u32::from(o.is_some());
            new += u32::from(n.is_some());
            Line::Unified { old: o, new: n, kind: line.kind, text: line.text.clone() }
        })
        .collect()
}

/// A hunk whose lines can be drawn as they are: tabs expanded to the next tab stop, `tab` apart, carriage
/// returns and other control characters dropped. iced's basic text shaping has no tab glyph:
/// it drew a box and misplaced every glyph after it, so indented code came out spread apart.
fn displayable(hunk: &Hunk, tab: usize) -> Hunk {
    Hunk {
        header: hunk.header.clone(),
        lines: hunk
            .lines
            .iter()
            .map(|line| core_domain::DiffLine::new(line.kind, display_text(&line.text, tab)))
            .collect(),
    }
}

pub(crate) fn display_text(text: &str, tab: usize) -> String {
    let mut out = String::with_capacity(text.len());
    let mut column = 0;
    for c in text.chars() {
        match c {
            '\t' => {
                let spaces = tab - column % tab;
                out.extend(std::iter::repeat_n(' ', spaces));
                column += spaces;
            }
            c if c.is_control() => {}
            c => {
                out.push(c);
                column += 1;
            }
        }
    }
    out
}

fn whole(text: &str, changed: bool) -> Vec<Piece> {
    vec![Piece { text: text.to_string(), changed }]
}

fn empty_side() -> Side {
    Side { number: None, cell: Cell::Empty, pieces: Vec::new() }
}

/// Side-by-side rows for one hunk.
pub(crate) fn split_rows(hunk: &Hunk) -> Vec<Line> {
    let (mut old, mut new) = starts(&hunk.header);
    let mut rows = Vec::new();
    let mut lines = hunk.lines.iter().peekable();
    while let Some(line) = lines.next() {
        if line.kind == DiffLineKind::Context {
            rows.push(Line::Split {
                left: Side { number: Some(old), cell: Cell::Context, pieces: whole(&line.text, false) },
                right: Side { number: Some(new), cell: Cell::Context, pieces: whole(&line.text, false) },
            });
            old += 1;
            new += 1;
            continue;
        }
        // A change run: removed lines, then added lines (git prints them in that order).
        let mut removed = Vec::new();
        let mut added = Vec::new();
        let mut current = Some(line);
        while let Some(line) = current {
            match line.kind {
                DiffLineKind::Removed if added.is_empty() => removed.push(line.text.as_str()),
                DiffLineKind::Added => added.push(line.text.as_str()),
                _ => break,
            }
            current = match lines.peek() {
                Some(next) if next.kind != DiffLineKind::Context && !(next.kind == DiffLineKind::Removed && !added.is_empty()) => lines.next(),
                _ => None,
            };
        }
        for pair in 0..removed.len().max(added.len()) {
            let row = match (removed.get(pair), added.get(pair)) {
                (Some(before), Some(after)) => {
                    let (left, right) = changed_pieces(before, after);
                    let row = Line::Split {
                        left: Side { number: Some(old), cell: Cell::Changed, pieces: left },
                        right: Side { number: Some(new), cell: Cell::Changed, pieces: right },
                    };
                    old += 1;
                    new += 1;
                    row
                }
                (Some(before), None) => {
                    let row = Line::Split {
                        left: Side { number: Some(old), cell: Cell::Removed, pieces: whole(before, false) },
                        right: empty_side(),
                    };
                    old += 1;
                    row
                }
                (None, Some(after)) => {
                    let row = Line::Split {
                        left: empty_side(),
                        right: Side { number: Some(new), cell: Cell::Added, pieces: whole(after, false) },
                    };
                    new += 1;
                    row
                }
                (None, None) => unreachable!("pair index is below the longer run"),
            };
            rows.push(row);
        }
    }
    rows
}

/// Words, runs of spaces, and single punctuation marks.
fn tokens(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let class = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            0
        } else if c.is_whitespace() {
            1
        } else {
            2
        }
    };
    let mut previous: Option<u8> = None;
    for (at, c) in text.char_indices() {
        let kind = class(c);
        if let Some(prev) = previous {
            if prev != kind || kind == 2 {
                out.push(&text[start..at]);
                start = at;
            }
        }
        previous = Some(kind);
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

fn merged(parts: Vec<(&str, bool)>) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    for (text, changed) in parts {
        match pieces.last_mut() {
            Some(last) if last.changed == changed => last.text.push_str(text),
            _ => pieces.push(Piece { text: text.to_string(), changed }),
        }
    }
    pieces
}

/// Each side of a modified pair split into unchanged and changed runs.
pub(crate) fn changed_pieces(before: &str, after: &str) -> (Vec<Piece>, Vec<Piece>) {
    let a = tokens(before);
    let b = tokens(after);
    if a.len().saturating_mul(b.len()) > MAX_TOKEN_PAIRS {
        return prefix_suffix(before, after);
    }
    // lcs[i][j] = longest common subsequence of a[i..] and b[j..].
    let mut lcs = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            lcs[i][j] = if a[i] == b[j] { lcs[i + 1][j + 1] + 1 } else { lcs[i + 1][j].max(lcs[i][j + 1]) };
        }
    }
    let (mut i, mut j) = (0, 0);
    let (mut left, mut right) = (Vec::new(), Vec::new());
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            left.push((a[i], false));
            right.push((b[j], false));
            i += 1;
            j += 1;
        } else if lcs[i + 1][j] >= lcs[i][j + 1] {
            left.push((a[i], true));
            i += 1;
        } else {
            right.push((b[j], true));
            j += 1;
        }
    }
    left.extend(a[i..].iter().map(|token| (*token, true)));
    right.extend(b[j..].iter().map(|token| (*token, true)));
    (merged(left), merged(right))
}

/// Common prefix and suffix unchanged, the middle changed. For very long lines.
fn prefix_suffix(before: &str, after: &str) -> (Vec<Piece>, Vec<Piece>) {
    let prefix = before
        .char_indices()
        .zip(after.chars())
        .take_while(|((_, x), y)| x == y)
        .last()
        .map_or(0, |((at, c), _)| at + c.len_utf8());
    let rest_a = &before[prefix..];
    let rest_b = &after[prefix..];
    let suffix = rest_a.chars().rev().zip(rest_b.chars().rev()).take_while(|(x, y)| x == y).map(|(c, _)| c.len_utf8()).sum::<usize>();
    let split = |text: &str, rest: &str| {
        let cut = rest.len() - suffix.min(rest.len());
        merged(vec![(&text[..prefix], false), (&rest[..cut], true), (&rest[cut..], false)])
            .into_iter()
            .filter(|piece| !piece.text.is_empty())
            .collect()
    };
    (split(before, rest_a), split(after, rest_b))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAB: usize = 4;
    use core_domain::DiffLine;

    #[test]
    fn tabs_expand_to_tab_stops_and_control_characters_go() {
        assert_eq!(display_text("\t\tif (x)", TAB), "        if (x)");
        assert_eq!(display_text("ab\tc", TAB), "ab  c");
        assert_eq!(display_text("end;\r", TAB), "end;");
        assert_eq!(display_text("naïve\tx", TAB), "naïve   x");
        assert_eq!(display_text("\tif\tx", 2), "  if  x");
        assert_eq!(display_text("\tif\tx", 8), "        if      x");
    }

    #[test]
    fn laid_out_rows_never_carry_a_tab() {
        let patch = Patch {
            path: "a.ts".into(),
            binary: false,
            hunks: vec![hunk("@@ -1 +1 @@", &[(DiffLineKind::Removed, "\tsetA();"), (DiffLineKind::Added, "\tif (x) setA();")])],
            kind: core_domain::ChangeKind::Modified,
            old_path: None,
        };
        for split in [true, false] {
            let laid = layout(std::slice::from_ref(&patch), &shape(100, split));
            for line in &laid.lines {
                let texts: Vec<String> = match line {
                    Line::Split { left, right } => left.pieces.iter().chain(&right.pieces).map(|p| p.text.clone()).collect(),
                    Line::Unified { text, .. } => vec![text.clone()],
                    _ => vec![],
                };
                assert!(texts.iter().all(|t| !t.contains('\t')), "{texts:?}");
            }
        }
    }

    fn hunk(header: &str, lines: &[(DiffLineKind, &str)]) -> Hunk {
        Hunk {
            header: header.into(),
            lines: lines.iter().map(|(kind, text)| DiffLine::new(*kind, *text)).collect(),
        }
    }

    fn cells(rows: &[Line]) -> Vec<(Option<u32>, Cell, Option<u32>, Cell)> {
        rows.iter()
            .map(|row| match row {
                Line::Split { left, right } => (left.number, left.cell, right.number, right.cell),
                _ => panic!("split rows only"),
            })
            .collect()
    }

    use DiffLineKind::{Added as A, Context as C, Removed as R};

    #[test]
    fn removed_and_added_runs_pair_into_modified_rows() {
        let rows = split_rows(&hunk("@@ -10,4 +10,5 @@", &[(C, "a"), (R, "b"), (R, "c"), (A, "B"), (A, "C"), (A, "D"), (C, "e")]));
        assert_eq!(
            cells(&rows),
            [
                (Some(10), Cell::Context, Some(10), Cell::Context),
                (Some(11), Cell::Changed, Some(11), Cell::Changed),
                (Some(12), Cell::Changed, Some(12), Cell::Changed),
                (None, Cell::Empty, Some(13), Cell::Added),
                (Some(13), Cell::Context, Some(14), Cell::Context),
            ]
        );
    }

    #[test]
    fn a_lone_removal_leaves_the_new_side_empty() {
        let rows = split_rows(&hunk("@@ -1,2 +1,1 @@", &[(C, "a"), (R, "b")]));
        assert_eq!(cells(&rows)[1], (Some(2), Cell::Removed, None, Cell::Empty));
    }

    #[test]
    fn a_removal_after_an_addition_starts_a_new_run() {
        let rows = split_rows(&hunk("@@ -1,2 +1,2 @@", &[(A, "x"), (R, "y")]));
        assert_eq!(
            cells(&rows),
            [(None, Cell::Empty, Some(1), Cell::Added), (Some(1), Cell::Removed, None, Cell::Empty)]
        );
    }

    #[test]
    fn only_the_changed_words_are_marked() {
        let (left, right) = changed_pieces(r#"<PackageReference Include="RestSharp" />"#, r#"<PackageReference Include="NPOI" />"#);
        let changed = |pieces: &[Piece]| pieces.iter().filter(|p| p.changed).map(|p| p.text.clone()).collect::<Vec<_>>();
        assert_eq!(changed(&left), ["RestSharp"]);
        assert_eq!(changed(&right), ["NPOI"]);
        let joined: String = right.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(joined, r#"<PackageReference Include="NPOI" />"#);
    }

    #[test]
    fn long_lines_fall_back_to_prefix_and_suffix() {
        let before = format!("{}A{}", "x ".repeat(300), " y".repeat(300));
        let after = format!("{}B{}", "x ".repeat(300), " y".repeat(300));
        let (left, right) = changed_pieces(&before, &after);
        assert_eq!(left.iter().filter(|p| p.changed).map(|p| p.text.as_str()).collect::<Vec<_>>(), ["A"]);
        assert_eq!(right.iter().filter(|p| p.changed).map(|p| p.text.as_str()).collect::<Vec<_>>(), ["B"]);
    }

    fn patch(path: &str, hunks: Vec<Hunk>) -> Patch {
        Patch { path: path.into(), hunks, binary: false, kind: core_domain::ChangeKind::Modified, old_path: None }
    }

    #[test]
    fn each_run_of_changes_is_one_difference() {
        let patches = [patch(
            "a.rs",
            vec![
                hunk("@@ -1,5 +1,5 @@", &[(C, "a"), (R, "b"), (A, "B"), (C, "c"), (A, "d"), (C, "e")]),
                hunk("@@ -20,1 +20,1 @@", &[(R, "x"), (A, "y")]),
            ],
        )];
        let layout = layout(&patches, &shape(1_000, true));
        // a, b|B, c, |d, e, fold, x|y
        assert_eq!(layout.changes(), [1, 3, 6]);
        assert_eq!(layout.offset_of(0), 0.0);
        assert_eq!(layout.offset_of(6), 3.0 * ROW, "three rows are kept above it");
    }

    #[test]
    fn hunk_headers_parse_full_and_short_forms() {
        assert_eq!(starts("@@ -10,5 +12,7 @@ fn main"), (10, 12));
        assert_eq!(starts("@@ -8 +9 @@"), (8, 9));
        assert_eq!(starts("@@ -1 +0,0 @@"), (1, 0));
        assert_eq!(starts("not a hunk"), (1, 1));
    }

    #[test]
    fn stepping_stops_at_either_end() {
        assert_eq!(step(None, 3, true), Some(0));
        assert_eq!(step(None, 3, false), Some(2));
        assert_eq!(step(Some(2), 3, true), None);
        assert_eq!(step(Some(0), 3, false), None);
        assert_eq!(step(None, 0, true), None);
    }

    #[test]
    fn the_budget_counts_text_rows_and_reports_the_rest() {
        let patches = [patch("a.rs", vec![hunk("@@ -1,3 +1,3 @@", &[(C, "a"), (C, "b"), (C, "c")])])];
        let layout = layout(&patches, &shape(2, false));
        assert_eq!(layout.hidden, 1);
        assert_eq!(layout.lines.len(), 2);
    }

    const ROW: f32 = 18.0;

    fn shape(budget: usize, split: bool) -> Shape<'static> {
        static NONE: std::sync::LazyLock<DiffFolds> = std::sync::LazyLock::new(DiffFolds::default);
        Shape { focus: None, budget, split, row: ROW, folds: &NONE, all: false, tab: TAB }
    }

    /// Lines 1 to 30 of a file whose lines 5 and 20 changed, with one line of context round each.
    fn two_changes() -> (Patch, String) {
        let file = (1..=30).map(|n| format!("line {n}\n")).collect();
        let hunks = vec![
            hunk("@@ -4,3 +4,3 @@", &[(C, "line 4"), (R, "old 5"), (A, "line 5"), (C, "line 6")]),
            hunk("@@ -19,3 +19,3 @@ fn main", &[(C, "line 19"), (R, "old 20"), (A, "line 20"), (C, "line 21")]),
        ];
        (patch("a.rs", hunks), file)
    }

    /// The layout as short words: a fold as its first line and count, a row as its new number.
    fn outline(layout: &Layout) -> Vec<String> {
        layout
            .lines
            .iter()
            .map(|line| match line {
                Line::Fold { first, count, .. } => format!("{first}+{count}"),
                Line::Split { right, .. } => right.number.map_or("-".into(), |n| n.to_string()),
                Line::Unified { new, .. } => new.map_or("-".into(), |n| n.to_string()),
                Line::File { path, .. } => path.clone(),
                Line::Note { text } => text.clone(),
            })
            .collect()
    }

    #[test]
    fn unchanged_lines_between_changes_are_one_fold_that_counts_them() {
        let (patch, file) = two_changes();
        let mut folds = DiffFolds::default();
        let patches = [patch];
        let laid = layout(&patches, &shape(100, true));
        assert_eq!(outline(&laid), ["1+3", "4", "5", "6", "7+12", "19", "20", "21"], "the end is not known without the file");

        assert!(folds.read(&patches[0], &file));
        let laid = layout(&patches, &Shape { folds: &folds, ..shape(100, true) });
        assert_eq!(outline(&laid), ["1+3", "4", "5", "6", "7+12", "19", "20", "21", "22+9"]);
    }

    #[test]
    fn an_opened_fold_shows_its_lines_with_both_numbers() {
        let hunks = vec![hunk("@@ -2 +2,2 @@", &[(C, "b"), (A, "new")]), hunk("@@ -5 +6 @@", &[(R, "e"), (A, "E")])];
        let patches = [patch("a.rs", hunks)];
        let mut folds = DiffFolds::default();
        assert!(folds.read(&patches[0], "a\nb\nnew\n\tc\nd\nE\n"));
        folds.open("a.rs", 4);
        for split in [true, false] {
            let laid = layout(&patches, &Shape { folds: &folds, ..shape(100, split) });
            assert_eq!(laid.lines.iter().filter(|line| matches!(line, Line::Fold { .. })).count(), 1, "the first stays shut");
            let opened = laid.lines.iter().filter(|line| !line.is_change()).nth(2).expect("line c");
            match opened {
                Line::Split { left, right } => {
                    assert_eq!((left.number, right.number), (Some(3), Some(4)));
                    assert_eq!(left.pieces[0].text, "    c", "its tab is drawn as spaces");
                }
                Line::Unified { old, new, .. } => assert_eq!((*old, *new), (Some(3), Some(4))),
                other => panic!("{other:?}"),
            }
        }
        let all = layout(&patches, &Shape { folds: &folds, all: true, ..shape(100, true) });
        assert!(!all.lines.iter().any(|line| matches!(line, Line::Fold { .. })), "everything shown");
    }

    #[test]
    fn opened_lines_do_not_use_up_the_rows_of_the_changes() {
        let (patch, file) = two_changes();
        let patches = [patch];
        let mut folds = DiffFolds::default();
        folds.read(&patches[0], &file);
        let laid = layout(&patches, &Shape { folds: &folds, all: true, ..shape(6, true) });
        assert_eq!((laid.lines.len(), laid.hidden), (30, 0), "both changes are there to jump to");
    }

    #[test]
    fn text_that_is_not_the_diffs_is_not_shown_in_it() {
        let (patch, file) = two_changes();
        let mut folds = DiffFolds::default();
        assert!(!folds.read(&patch, &file.replace("line 20", "edited since")), "the file changed between the two reads");
        folds.open("a.rs", 7);
        let laid = layout(std::slice::from_ref(&patch), &Shape { folds: &folds, ..shape(100, true) });
        assert_eq!(outline(&laid), ["1+3", "4", "5", "6", "7+12", "19", "20", "21"]);
    }

    #[test]
    fn a_fold_stays_open_when_staging_a_change_joins_it_to_the_next() {
        let (whole, file) = two_changes();
        let mut folds = DiffFolds::default();
        folds.read(&whole, &file);
        folds.open("a.rs", 7);
        let rest = patch("a.rs", vec![whole.hunks[0].clone()]);
        folds.keep_for(std::slice::from_ref(&rest));
        let laid = layout(std::slice::from_ref(&rest), &Shape { folds: &folds, ..shape(100, true) });
        assert_eq!(laid.lines.len(), 1 + 3 + 24);
        folds.keep_for(&[]);
        assert_eq!(folds, DiffFolds::default(), "a file no longer in the diff is forgotten");
    }

    #[test]
    fn a_removed_or_new_first_line_leaves_no_fold_before_it() {
        for header in ["@@ -0,0 +1 @@", "@@ -1 +0,0 @@"] {
            let kind = if header.starts_with("@@ -0") { A } else { R };
            let laid = layout(&[patch("a.rs", vec![hunk(header, &[(kind, "x")])])], &shape(100, true));
            assert_eq!(laid.lines.len(), 1, "{header}");
        }
        let removed = [patch("a.rs", vec![hunk("@@ -3 +2,0 @@", &[(R, "x")])])];
        assert_eq!(outline(&layout(&removed, &shape(100, true))), ["1+2", "-"], "the two lines above the one that went");
    }

    #[test]
    fn a_file_is_named_only_where_several_are_shown() {
        let one = || patch("a.rs", vec![hunk("@@ -1 +1 @@", &[(R, "x"), (A, "y")])]);
        let two = [one(), Patch { path: "b.rs".into(), ..one() }];
        assert_eq!(outline(&layout(&two, &shape(100, true))), ["a.rs", "1", "b.rs", "1"]);
        assert_eq!(outline(&layout(&two, &Shape { focus: Some("b.rs"), ..shape(100, true) })), ["1"]);
        assert_eq!(outline(&layout(&two[..1], &shape(100, true))), ["1"]);
    }

    #[test]
    fn a_closed_file_keeps_its_title_and_shows_none_of_its_lines() {
        let one = || patch("a.rs", vec![hunk("@@ -1,2 +1 @@", &[(R, "x"), (R, "w"), (A, "y")])]);
        let two = [one(), Patch { path: "b.rs".into(), ..one() }];
        let mut folds = DiffFolds::default();
        folds.toggle_file("a.rs");
        let laid = layout(&two, &Shape { folds: &folds, ..shape(100, true) });
        assert_eq!(outline(&laid), ["a.rs", "b.rs", "1", "-"]);
        // What it holds is still said on its row, and it has no hunk to stage or step to.
        assert_eq!(laid.lines[0], Line::File { path: "a.rs".into(), shut: true, added: 1, removed: 2 });
        assert_eq!(laid.lines[1], Line::File { path: "b.rs".into(), shut: false, added: 1, removed: 2 });
        assert_eq!((laid.hunks.len(), laid.changes().len(), laid.hidden), (1, 1, 0));
    }

    #[test]
    fn a_closed_file_does_not_use_up_the_rows_of_the_others() {
        let one = || patch("a.rs", vec![hunk("@@ -1 +1 @@", &[(R, "x"), (A, "y")])]);
        let two = [one(), Patch { path: "b.rs".into(), ..one() }];
        let mut folds = DiffFolds::default();
        assert_eq!(layout(&two, &Shape { folds: &folds, ..shape(1, true) }).hidden, 1, "the budget is one row");
        folds.toggle_file("a.rs");
        let laid = layout(&two, &Shape { folds: &folds, ..shape(1, true) });
        assert_eq!((outline(&laid), laid.hidden), (vec!["a.rs".to_string(), "b.rs".into(), "1".into()], 0));
    }

    #[test]
    fn a_file_shown_alone_is_open_whatever_was_closed() {
        let one = || patch("a.rs", vec![hunk("@@ -1 +1 @@", &[(R, "x"), (A, "y")])]);
        let two = [one(), Patch { path: "b.rs".into(), ..one() }];
        let mut folds = DiffFolds::default();
        folds.toggle_file("b.rs");
        // It has no title row there to open it by.
        assert_eq!(outline(&layout(&two, &Shape { focus: Some("b.rs"), folds: &folds, ..shape(100, true) })), ["1"]);
        assert_eq!(outline(&layout(&two[1..], &Shape { folds: &folds, ..shape(100, true) })), ["1"]);
    }

    #[test]
    fn each_row_knows_its_hunk_and_a_hunk_its_changes() {
        let (patch, _) = two_changes();
        let laid = layout(&[patch], &shape(100, false));
        // fold, 4, -5, +5, 6, fold, 19, -20, +20, 21
        let of = |line| laid.hunk_at(line).map(|hunk| (hunk.path.as_str(), hunk.index));
        assert_eq!([of(0), of(1), of(4), of(5), of(6), of(9), of(10)], [None, Some(("a.rs", 0)), Some(("a.rs", 0)), None, Some(("a.rs", 1)), Some(("a.rs", 1)), None]);
        assert_eq!(laid.hunks.iter().map(|hunk| hunk.changes.clone()).collect::<Vec<_>>(), [[2], [7]]);

        // Two changes near enough for git to make one hunk of them.
        let near = self::patch("a.rs", vec![hunk("@@ -1,3 +1,3 @@", &[(R, "a"), (A, "A"), (C, "b"), (R, "c"), (A, "C")])]);
        for split in [true, false] {
            let laid = layout(std::slice::from_ref(&near), &shape(100, split));
            assert_eq!(laid.hunks[0].changes, laid.changes(), "split: {split}");
            assert_eq!(laid.hunks[0].changes.len(), near.hunks[0].changes().len());
        }
    }

    #[test]
    fn a_row_is_as_tall_as_its_text_needs() {
        assert_eq!([6.0, 9.0, 13.0, 18.0].map(row_height), [10.0, 13.0, 18.0, 24.0]);
    }

    /// Two files: a 25-character line changed to one of 7 in the first, a short line in the second.
    fn long_and_short(split: bool) -> Layout {
        let long = "abcdefghijklmnopqrstuvwxy";
        let patches = [
            patch("a.rs", vec![hunk("@@ -1,2 +1,2 @@", &[(C, "short"), (R, long), (A, "shorter")])]),
            patch("b.rs", vec![hunk("@@ -1 +1 @@", &[(C, "")])]),
        ];
        layout(&patches, &shape(100, split))
    }

    #[test]
    fn a_wrapped_line_is_as_tall_as_the_rows_its_longer_side_needs() {
        // a.rs, short, long|shorter, b.rs, an empty line.
        let laid = long_and_short(true).wrapped(Some(10));
        let rows: Vec<usize> = laid.lines.iter().map(|line| laid.rows_of(line)).collect();
        assert_eq!(rows, [1, 1, 3, 1, 1], "25 characters at 10 a row; an empty line still has a row");
        let heights: Vec<f32> = laid.lines.iter().map(|line| laid.height_of(line)).collect();
        assert_eq!(heights, [FILE_HEIGHT, ROW, 3.0 * ROW, FILE_HEIGHT, ROW]);

        // short, -long, +shorter in one column: each line by its own length.
        let unified = long_and_short(false).wrapped(Some(10));
        let rows: Vec<usize> = unified.lines.iter().map(|line| unified.rows_of(line)).collect();
        assert_eq!(rows, [1, 1, 3, 1, 1, 1]);
        assert_eq!(unified.wrapped(Some(25)).rows_of(&Line::Unified { old: None, new: None, kind: C, text: "x".repeat(25) }), 1, "it just fits");
        let fold = Line::Fold { path: "a.rs".into(), first: 1, count: 400 };
        assert_eq!(long_and_short(true).wrapped(Some(1)).height_of(&fold), ROW, "a fold is one row");
    }

    #[test]
    fn lines_below_a_wrapped_one_start_lower() {
        let laid = long_and_short(true).wrapped(Some(10));
        // Line 4 is under the file row, a row, three rows and a file row.
        assert_eq!(laid.offset_of(4), FILE_HEIGHT + ROW + 3.0 * ROW + FILE_HEIGHT - 3.0 * ROW);
        assert_eq!(laid.offset_of(3), FILE_HEIGHT + ROW + 3.0 * ROW - 3.0 * ROW);
    }

    #[test]
    fn with_no_wrap_every_line_is_one_row_as_it_was() {
        for laid in [long_and_short(true), long_and_short(true).wrapped(None), long_and_short(true).wrapped(Some(0))] {
            assert_eq!(laid.wrap, None, "no room known is no wrap");
            assert!(laid.lines.iter().all(|line| laid.rows_of(line) == 1));
            let heights: Vec<f32> = laid.lines.iter().map(|line| laid.height_of(line)).collect();
            assert_eq!(heights, [FILE_HEIGHT, ROW, ROW, FILE_HEIGHT, ROW]);
            assert_eq!(laid.offset_of(4), FILE_HEIGHT + ROW + ROW + FILE_HEIGHT - 3.0 * ROW);
        }
    }

    #[test]
    fn a_column_of_a_wrapped_line_has_a_row_and_a_place_on_it() {
        assert_eq!([rows_for(0, 10), rows_for(10, 10), rows_for(11, 10)], [1, 1, 2]);
        assert_eq!(wrapped_at(0, 25, 10), (0, 0));
        assert_eq!(wrapped_at(9, 25, 10), (0, 9));
        assert_eq!(wrapped_at(10, 25, 10), (1, 0), "the first character of the second row");
        assert_eq!(wrapped_at(25, 25, 10), (2, 5), "the end of the line");
        assert_eq!(wrapped_at(20, 20, 10), (1, 10), "the end of a line that fills its last row");
        assert_eq!(wrapped_at(0, 0, 10), (0, 0));
    }

    #[test]
    fn unified_rows_number_both_sides() {
        let rows = unified_rows(&hunk("@@ -8,2 +9,2 @@", &[(C, "a"), (R, "b"), (A, "c")]));
        let numbers: Vec<_> = rows
            .iter()
            .map(|row| match row {
                Line::Unified { old, new, .. } => (*old, *new),
                _ => panic!(),
            })
            .collect();
        assert_eq!(numbers, [(Some(8), Some(9)), (Some(9), None), (None, Some(10))]);
    }
}
