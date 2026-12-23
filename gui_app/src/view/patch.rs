//! The Diff pane. Side by side by default, after the JetBrains diff viewer: line numbers in
//! each gutter, modified pairs on a blue wash with the changed words marked, added lines on
//! green, removed on red, and an empty filler opposite an unpaired line. Unified is one
//! column with both line numbers. The rows come from [`crate::diff_view::layout`].

use crate::app::{GitApp, Message, DIFF_SCROLL_ID};
use crate::diff_view::{self, Cell, Line, Side, FILE_HEIGHT, HUNK_HEIGHT, NOTE_HEIGHT, ROW_HEIGHT};
use crate::icons::Icon;
use crate::theme::DesignTokens;
use core_domain::{DiffLineKind, FileDisposition, HunkBase, LineChoice, Patch};
use std::collections::HashMap;
use iced::widget::{canvas, column, container, horizontal_space, row, scrollable, stack, text, text_input, Space};

use super::diff_overlay::{Columns, DiffOverlay};
use crate::diff_select::{Pane, Surface};

/// Measured to find how wide one character of the diff's font is.
const CHAR_SAMPLE: &str = "MMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM";
use iced::{Alignment, Background, Border, Color, Element, Length, Shadow, Theme};

use super::chrome::{command_button, glyph, Reading};

const SHOW_MORE_LABEL: &str = "Show more lines";
const LINE_NO_WIDTH: f32 = 44.0;
const MARK_WIDTH: f32 = 14.0;
const DIVIDER_WIDTH: f32 = 1.0;
const TEXT_PAD_X: f32 = 6.0;

pub(super) fn patch_pane<'a>(
    app: &'a GitApp,
    layout: &diff_view::Layout,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let reading = reading.for_code(&app.settings);
    let session = app.session();
    if session.patch_pending {
        return note_pane("Loading…", tokens, reading);
    }
    if let Some(error) = &session.patch_error {
        return note_pane(error, tokens, reading);
    }
    if session.patches.is_empty() {
        return note_pane("Select a commit or a changed file to see its diff.", tokens, reading);
    }
    let busy = session.state.loading;
    // Stage and discard act on the working tree, so they belong to working-tree files only.
    let hunk_place = match session.selection.as_ref() {
        Some(crate::selection::Selection::File { place, .. }) => Some(*place),
        _ => None,
    };
    let chosen = hunk_place.map(|_| chosen_by_hunk(session, layout, app.diff_split)).unwrap_or_default();
    let mut body = diff_rows(layout, hunk_place, chosen, busy, session.diff_columns.first, tokens, reading);
    if layout.hidden > 0 {
        body = body.push(
            container(
                row![
                    command_button(SHOW_MORE_LABEL, Message::ShowMoreDiff, true, tokens, reading),
                    text(format!("{} more lines", layout.hidden))
                        .font(reading.font)
                        .size(reading.size)
                        .style(move |_| text::Style { color: Some(tokens.text_muted) }),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([6, 8]),
        );
    }
    let body = selectable(body, layout, Surface::Pane, session.diff_selection, app, tokens, reading);
    // Vertical only: iced panics if content fills the horizontal axis of a horizontally
    // scrolling scrollable. Long lines clip at the edge of their column.
    let list = scrollable(body)
        .id(scrollable::Id::new(DIFF_SCROLL_ID))
        .on_scroll(|viewport| Message::DiffViewport {
            offset: viewport.absolute_offset().y,
            height: viewport.bounds().height,
        })
        .width(Length::Fill)
        .height(Length::Fill);
    // Always a column of two, so the list keeps its scroll position when the bar opens.
    let bar: Element<'a, Message> =
        find_bar(app, Surface::Pane, tokens, reading).unwrap_or_else(|| Space::new(Length::Fill, Length::Fixed(0.0)).into());
    column![bar, list].width(Length::Fill).height(Length::Fill).into()
}

/// The find bar over a diff: the text, "3 of 12", previous, next and close.
pub(super) fn find_bar<'a>(app: &'a GitApp, surface: Surface, tokens: DesignTokens, reading: Reading) -> Option<Element<'a, Message>> {
    let find = app.diff_find.as_ref().filter(|find| find.surface == surface)?;
    let count = match (find.at, find.count) {
        (_, 0) if find.query.is_empty() => String::new(),
        (_, 0) => "No matches".to_string(),
        (Some(at), count) => format!("{at} of {count}"),
        (None, count) => format!("{count} matches"),
    };
    let found = find.count > 0;
    Some(
        container(
            row![
                glyph(Icon::Search, reading.size, tokens.text_muted, &reading),
                text_input("Find in diff", &find.query)
                    .id(text_input::Id::new(crate::app::DIFF_FIND_ID))
                    .on_input(Message::DiffFindChanged)
                    .on_submit(Message::DiffFindStep(true))
                    .font(reading.font)
                    .size(reading.size)
                    .padding([3, 6])
                    .width(Length::Fixed(FIND_WIDTH))
                    .style(super::chrome::field_style(tokens)),
                text(count)
                    .font(reading.font)
                    .size(crate::appearance::step_down(reading.size, 1.0, 11.0))
                    .style(move |_| text::Style {
                        color: Some(if found || find.query.is_empty() { tokens.text_muted } else { tokens.removed }),
                    }),
                horizontal_space(),
                command_button("Previous", Message::DiffFindStep(false), found, tokens, reading),
                command_button("Next", Message::DiffFindStep(true), found, tokens, reading),
                command_button("Close", Message::DiffFindClose, true, tokens, reading),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([4, 8])
        .width(Length::Fill)
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_raised)),
            border: Border { color: tokens.border, width: 1.0, radius: tokens.radius.pane.into() },
            ..container::Style::default()
        })
        .into(),
    )
}

/// Width of the find bar's text field.
const FIND_WIDTH: f32 = 260.0;

/// `rows` with the layer over them that makes a diff read like a read-only editor: selection,
/// caret and copy. `surface` says which diff it is, so each keeps its own selection.
pub(super) fn selectable<'a>(
    rows: iced::widget::Column<'a, Message>,
    layout: &diff_view::Layout,
    surface: Surface,
    selection: Option<crate::diff_select::DiffSelection>,
    app: &GitApp,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let columns = Columns {
        split: app.diff_split,
        gutter: if app.diff_split { LINE_NO_WIDTH } else { LINE_NO_WIDTH * 2.0 + MARK_WIDTH },
        divider: DIVIDER_WIDTH,
    };
    let mode = |pane: Pane| (pane == Pane::Unified) != app.diff_split;
    let overlay = DiffOverlay {
        surface,
        tops: crate::diff_select::tops(layout),
        text_rows: layout.lines.iter().map(|line| matches!(line, Line::Split { .. } | Line::Unified { .. })).collect(),
        columns,
        char_width: crate::text_measure::width(CHAR_SAMPLE, reading.mono, reading.mono_size) / CHAR_SAMPLE.len() as f32,
        widths: (!crate::appearance::is_monospaced(reading.mono)).then(|| line_widths(layout, reading)),
        // A selection made in the other mode names columns this one does not have.
        selection: selection.filter(|held| mode(held.pane)),
        focused: app.diff_focus == Some(surface),
        page: app.diff_page(surface),
        first_col: app.diff_columns(surface).first,
        tokens,
    };
    stack![rows, canvas(overlay).width(Length::Fill).height(Length::Fill)].into()
}

/// How wide each character of a diff's lines is, for a font whose characters differ. Text is
/// drawn a character after another, with no kerning, so a line's places are sums of these.
fn line_widths(layout: &diff_view::Layout, reading: Reading) -> Vec<[Vec<f32>; 2]> {
    let mut known = std::collections::HashMap::new();
    let mut widths = |line: &Line, pane: Pane| -> Vec<f32> {
        let text = crate::diff_select::line_text(line, pane).unwrap_or_default();
        text.chars()
            .map(|c| {
                *known
                    .entry(c)
                    .or_insert_with(|| crate::text_measure::width(c.encode_utf8(&mut [0; 4]), reading.mono, reading.mono_size))
            })
            .collect()
    };
    layout
        .lines
        .iter()
        .map(|line| {
            let first = if matches!(line, Line::Split { .. }) { Pane::Left } else { Pane::Unified };
            [widths(line, first), widths(line, Pane::Right)]
        })
        .collect()
}

/// The rows of a laid-out diff. `hunk_place` adds Stage / Discard (or Unstage) hunk buttons for a
/// working-tree file, which act on the lines `chosen` in their hunk; `None` draws a read-only diff.
fn diff_rows<'a>(
    layout: &diff_view::Layout,
    hunk_place: Option<FileDisposition>,
    mut chosen: HashMap<(String, usize), ChosenLines>,
    busy: bool,
    first_col: usize,
    tokens: DesignTokens,
    reading: Reading,
) -> iced::widget::Column<'a, Message> {
    let mut body = column![].width(Length::Fill);
    for line in &layout.lines {
        body = body.push(match line {
            Line::File { path } => file_row(path, tokens, reading),
            Line::Note { text } => note_row(text, NOTE_HEIGHT, tokens, reading),
            Line::Hunk { path, index, header } => {
                let buttons = hunk_place.map(|place| (place, chosen.remove(&(path.clone(), *index))));
                hunk_row(path, *index, header, buttons, busy, tokens, reading)
            }
            Line::Split { left, right } => split_row(left, right, first_col, tokens, reading),
            Line::Unified { old, new, kind, text } => unified_row(*old, *new, *kind, text, first_col, tokens, reading),
        });
    }
    body
}

/// A diff to read only: a commit's, or the Compare window's.
pub(super) fn read_only_rows<'a>(
    layout: &diff_view::Layout,
    first_col: usize,
    tokens: DesignTokens,
    reading: Reading,
) -> iced::widget::Column<'a, Message> {
    diff_rows(layout, None, HashMap::new(), false, first_col, tokens, reading)
}

fn note_pane<'a>(value: &str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    container(note_row(value, NOTE_HEIGHT, tokens, reading)).padding([4, 8]).into()
}

fn note_row<'a>(value: &str, height: f32, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    container(
        text(value.to_string())
            .font(reading.font)
            .size(reading.size)
            .style(move |_| text::Style { color: Some(tokens.text_muted) }),
    )
    .height(Length::Fixed(height))
    .align_y(Alignment::Center)
    .padding([0.0, TEXT_PAD_X])
    .clip(true)
    .into()
}

fn wash(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        background: Some(Background::Color(color)),
        text_color: None,
        border: Border::default(),
        shadow: Shadow::default(),
    }
}

fn file_row<'a>(path: &str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    container(
        row![
            glyph(Icon::File, reading.size, tokens.text_muted, &reading),
            text(path.to_string())
                .font(reading.mono)
                .size(reading.mono_size)
                .style(move |_| text::Style { color: Some(tokens.accent_primary) }),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .height(Length::Fixed(FILE_HEIGHT))
    .width(Length::Fill)
    .align_y(Alignment::Center)
    .padding([0.0, TEXT_PAD_X])
    .clip(true)
    .style(wash(tokens.bg_raised))
    .into()
}

#[allow(clippy::too_many_arguments)]
fn hunk_row<'a>(
    path: &str,
    index: usize,
    header: &str,
    buttons: Option<(FileDisposition, Option<ChosenLines>)>,
    busy: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let mut line = row![
        text(header.to_string())
            .font(reading.mono)
            .size(crate::appearance::step_down(reading.mono_size, 1.0, 11.0))
            .style(move |_| text::Style { color: Some(tokens.text_muted) }),
        horizontal_space(),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if let Some((place, chosen)) = buttons {
        for (label, message) in hunk_buttons(path, index, place, chosen) {
            line = line.push(command_button(label, message, !busy, tokens, reading));
        }
    }
    container(line)
        .height(Length::Fixed(HUNK_HEIGHT))
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .padding([0.0, TEXT_PAD_X])
        .clip(true)
        .style(wash(tokens.bg_chrome))
        .into()
}

/// A working-tree hunk's buttons. A staged hunk's discard only unstages it (`git apply --cached
/// --reverse`), so it is called that.
/// With lines `chosen` the buttons act on those, and count them.
fn hunk_buttons(path: &str, index: usize, place: FileDisposition, chosen: Option<ChosenLines>) -> Vec<(String, Message)> {
    let what = |count: Option<usize>| match count {
        None => "hunk".to_string(),
        Some(1) => "1 line".to_string(),
        Some(count) => format!("{count} lines"),
    };
    let lines = chosen.as_ref().map(|chosen| chosen.lines.clone());
    let stage = what(chosen.as_ref().map(|chosen| chosen.stage));
    let take_back = what(chosen.as_ref().map(|chosen| chosen.take_back));
    let discard = Message::DiscardHunk { path: path.to_string(), index, lines: lines.clone() };
    match place {
        FileDisposition::Staged => vec![(format!("Unstage {take_back}"), discard)],
        FileDisposition::Unstaged | FileDisposition::Untracked => {
            vec![
                (format!("Stage {stage}"), Message::StageHunk { path: path.to_string(), index, lines }),
                (format!("Discard {take_back}"), discard),
            ]
        }
    }
}

/// The lines of one hunk the selection chose, and how many each button would change: the two
/// differ where a file's missing last newline ties lines together.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ChosenLines {
    lines: LineChoice,
    stage: usize,
    take_back: usize,
}

/// What the pane's selection chose, by hunk; empty for one made in the other mode, whose columns
/// are not on show.
fn chosen_by_hunk(session: &crate::session::WorktreeSession, layout: &diff_view::Layout, split: bool) -> HashMap<(String, usize), ChosenLines> {
    let Some(held) = session.diff_selection.filter(|held| (held.pane == Pane::Unified) != split) else {
        return HashMap::new();
    };
    crate::diff_select::chosen_lines(layout, &held)
        .into_iter()
        .filter_map(|((path, index), lines)| {
            let hunk = session.hunk_at(path, index)?;
            let count = |base| hunk.only(&lines, base).map(|chosen| if split { chosen.rows } else { chosen.lines });
            let (stage, take_back) = (count(HunkBase::Old)?, count(HunkBase::New)?);
            Some(((path.to_string(), index), ChosenLines { lines, stage, take_back }))
        })
        .collect()
}

fn line_number<'a>(number: Option<u32>, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    container(
        text(number.map(|n| n.to_string()).unwrap_or_default())
            .font(reading.mono)
            .size(crate::appearance::step_down(reading.mono_size, 1.0, 11.0))
            .style(move |_| text::Style { color: Some(tokens.text_muted) }),
    )
    .width(Length::Fixed(LINE_NO_WIDTH))
    .height(Length::Fixed(ROW_HEIGHT))
    .align_x(Alignment::End)
    .align_y(Alignment::Center)
    .padding([0.0, 6.0])
    .into()
}

/// Background of a side, and of its changed words.
fn cell_washes(cell: Cell, tokens: DesignTokens) -> (Color, Color) {
    match cell {
        Cell::Context => (Color::TRANSPARENT, Color::TRANSPARENT),
        Cell::Changed => (tokens.modified_bg, tokens.modified_word_bg),
        Cell::Added => (tokens.added_bg, tokens.added_word_bg),
        Cell::Removed => (tokens.removed_bg, tokens.removed_word_bg),
        Cell::Empty => (tokens.bg_sidebar, tokens.bg_sidebar),
    }
}

/// The pieces of a line from character `first` on: the text scrolled sideways. The font is
/// monospaced, so dropping characters is the same as moving the text left by their width.
pub(crate) fn from_column(pieces: &[diff_view::Piece], first: usize) -> Vec<diff_view::Piece> {
    let mut skip = first;
    let mut kept = Vec::with_capacity(pieces.len());
    for piece in pieces {
        let length = piece.text.chars().count();
        if skip >= length {
            skip -= length;
            continue;
        }
        kept.push(diff_view::Piece { text: piece.text.chars().skip(skip).collect(), changed: piece.changed });
        skip = 0;
    }
    kept
}

fn side_cell<'a>(side: &Side, first_col: usize, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let (line_wash, word_wash) = cell_washes(side.cell, tokens);
    let ink = if side.cell == Cell::Context { tokens.text_secondary } else { tokens.text_primary };
    // One text widget per piece, not `rich_text`: iced 0.13 ignores `Wrapping::None`, and a
    // rich paragraph broke at the first highlighted span, so the fixed-height row clipped
    // everything after the change.
    let mut pieces = row![].height(Length::Fixed(ROW_HEIGHT)).align_y(Alignment::Center);
    for piece in &from_column(&side.pieces, first_col) {
        let words = text(piece.text.clone())
            .font(reading.mono)
            .size(reading.mono_size)
            .wrapping(iced::widget::text::Wrapping::None)
            .style(move |_| text::Style { color: Some(ink) });
        pieces = pieces.push(if piece.changed {
            container(words).style(wash(word_wash)).into()
        } else {
            Element::from(words)
        });
    }
    container(
        row![
            line_number(side.number, tokens, reading),
            container(pieces)
                .width(Length::Fill)
                .height(Length::Fixed(ROW_HEIGHT))
                .align_y(Alignment::Center)
                .clip(true),
        ]
        .align_y(Alignment::Center),
    )
    .width(Length::FillPortion(1))
    .height(Length::Fixed(ROW_HEIGHT))
    .clip(true)
    .style(wash(line_wash))
    .into()
}

fn split_row<'a>(left: &Side, right: &Side, first_col: usize, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    row![
        side_cell(left, first_col, tokens, reading),
        container(Space::new(Length::Fixed(DIVIDER_WIDTH), Length::Fixed(ROW_HEIGHT))).style(wash(tokens.border)),
        side_cell(right, first_col, tokens, reading),
    ]
    .height(Length::Fixed(ROW_HEIGHT))
    .width(Length::Fill)
    .into()
}

fn unified_row<'a>(
    old: Option<u32>,
    new: Option<u32>,
    kind: DiffLineKind,
    value: &str,
    first_col: usize,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let (mark, ink, line_wash) = match kind {
        DiffLineKind::Added => ("+", tokens.added, tokens.added_bg),
        DiffLineKind::Removed => ("-", tokens.removed, tokens.removed_bg),
        DiffLineKind::Context => (" ", tokens.text_secondary, Color::TRANSPARENT),
    };
    container(
        row![
            line_number(old, tokens, reading),
            line_number(new, tokens, reading),
            container(
                text(mark)
                    .font(reading.mono)
                    .size(reading.mono_size)
                    .style(move |_| text::Style { color: Some(ink) }),
            )
            .width(Length::Fixed(MARK_WIDTH)),
            container(
                text(value.chars().skip(first_col).collect::<String>())
                    .font(reading.mono)
                    .size(reading.mono_size)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .style(move |_| text::Style {
                        color: Some(if kind == DiffLineKind::Context { tokens.text_secondary } else { tokens.text_primary }),
                    }),
            )
            .width(Length::Fill)
            .height(Length::Fixed(ROW_HEIGHT))
            .align_y(Alignment::Center)
            .clip(true),
        ]
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fixed(ROW_HEIGHT))
    .clip(true)
    .style(wash(line_wash))
    .into()
}

/// How a file changed in a commit, read from its hunks: a hunk from `-0,0` is a new file and
/// one to `+0,0` a deleted file. Git prints exactly those ranges for added and removed files.
pub(crate) fn patch_kind(patch: &Patch) -> core_domain::ChangeKind {
    use core_domain::ChangeKind;
    let header = patch.hunks.first().map(|hunk| hunk.header.as_str()).unwrap_or_default();
    if patch.hunks.len() == 1 && header.starts_with("@@ -0,0 ") {
        ChangeKind::Added
    } else if patch.hunks.len() == 1 && header.contains(" +0,0 @@") {
        ChangeKind::Deleted
    } else {
        ChangeKind::Modified
    }
}

/// Added and removed line counts in a unified patch (context lines ignored).
pub(crate) fn patch_stats(patch: &Patch) -> (usize, usize) {
    let mut added = 0;
    let mut removed = 0;
    for hunk in &patch.hunks {
        for line in &hunk.lines {
            match line.kind {
                DiffLineKind::Added => added += 1,
                DiffLineKind::Removed => removed += 1,
                DiffLineKind::Context => {}
            }
        }
    }
    (added, removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::{DiffLine, Hunk};

    #[test]
    fn new_and_deleted_files_are_read_from_their_hunk_ranges() {
        use core_domain::ChangeKind;
        let with_header = |header: &str| Patch {
            path: "a".into(),
            binary: false,
            hunks: vec![Hunk { header: header.into(), lines: vec![] }],
            kind: core_domain::ChangeKind::Modified,
            old_path: None,
        };
        assert_eq!(patch_kind(&with_header("@@ -0,0 +1,3 @@")), ChangeKind::Added);
        assert_eq!(patch_kind(&with_header("@@ -1,3 +0,0 @@")), ChangeKind::Deleted);
        assert_eq!(patch_kind(&with_header("@@ -4,2 +4,3 @@ fn")), ChangeKind::Modified);
    }

    #[test]
    fn patch_stats_count_added_and_removed() {
        let line = |kind, text: &str| DiffLine::new(kind, text);
        let sample = Patch {
            path: "a.rs".into(),
            binary: false,
            hunks: vec![Hunk {
                header: "@@ -1 +1 @@".into(),
                lines: vec![
                    line(DiffLineKind::Context, "keep"),
                    line(DiffLineKind::Added, "new"),
                    line(DiffLineKind::Added, "also"),
                    line(DiffLineKind::Removed, "old"),
                ],
            }],
            kind: core_domain::ChangeKind::Modified,
            old_path: None,
        };
        assert_eq!(patch_stats(&sample), (2, 1));
    }

    #[test]
    fn a_line_scrolled_sideways_starts_at_its_first_column_and_keeps_its_marks() {
        let piece = |text: &str, changed| diff_view::Piece { text: text.to_string(), changed };
        let pieces = vec![piece("let ", false), piece("total", true), piece(" = 1;", false)];
        assert_eq!(from_column(&pieces, 0), pieces);
        assert_eq!(from_column(&pieces, 6), vec![piece("tal", true), piece(" = 1;", false)]);
        assert_eq!(from_column(&pieces, 9), vec![piece(" = 1;", false)], "a piece scrolled away whole is dropped");
        assert_eq!(from_column(&pieces, 99), vec![]);
    }

    #[test]
    fn the_pane_says_unstage_on_a_staged_file() {
        let labels = |place| hunk_buttons("a.txt", 0, place, None).into_iter().map(|(label, _)| label).collect::<Vec<_>>();
        assert_eq!(labels(FileDisposition::Staged), vec!["Unstage hunk"]);
        assert_eq!(labels(FileDisposition::Unstaged), vec!["Stage hunk", "Discard hunk"]);
        assert_eq!(labels(FileDisposition::Untracked), vec!["Stage hunk", "Discard hunk"]);
        // Unstaging is the hunk discard, which for a staged file only unstages.
        let staged = hunk_buttons("a.txt", 2, FileDisposition::Staged, None);
        assert!(matches!(&staged[0].1, Message::DiscardHunk { path, index: 2, lines: None } if path == "a.txt"));
    }

    #[test]
    fn with_lines_chosen_the_buttons_count_them_and_carry_them() {
        let lines = core_domain::LineChoice { old: [3].into(), new: [3, 4].into() };
        let chosen = |stage, take_back| Some(ChosenLines { lines: lines.clone(), stage, take_back });
        let labels = |place, chosen| hunk_buttons("a.txt", 0, place, chosen).into_iter().map(|(label, _)| label).collect::<Vec<_>>();
        assert_eq!(labels(FileDisposition::Unstaged, chosen(3, 4)), vec!["Stage 3 lines", "Discard 4 lines"]);
        assert_eq!(labels(FileDisposition::Untracked, chosen(1, 1)), vec!["Stage 1 line", "Discard 1 line"]);
        assert_eq!(labels(FileDisposition::Staged, chosen(3, 2)), vec!["Unstage 2 lines"]);
        for (_, message) in hunk_buttons("a.txt", 0, FileDisposition::Unstaged, chosen(3, 3)) {
            let (Message::StageHunk { lines: sent, .. } | Message::DiscardHunk { lines: sent, .. }) = message else {
                panic!("not a hunk edit: {message:?}");
            };
            assert_eq!(sent.as_ref(), Some(&lines));
        }
    }

    #[test]
    fn every_side_of_a_change_has_a_wash() {
        let tokens = DesignTokens::deep_focus();
        for cell in [Cell::Changed, Cell::Added, Cell::Removed, Cell::Empty] {
            assert_ne!(cell_washes(cell, tokens).0, Color::TRANSPARENT, "{cell:?}");
        }
        assert_eq!(cell_washes(Cell::Context, tokens).0, Color::TRANSPARENT);
    }
}
