//! The Diff pane, drawn as the Diff window is. Side by side by default: line numbers in a gutter
//! that brighten beside a change, what went on red and what came on green (a modified pair is
//! red on its old side and green on its new, with the changed words marked), and a filler
//! opposite an unpaired line. Unified is one
//! column with both line numbers. Unchanged lines between changes are folded into one row, and a
//! working-tree hunk has its buttons beside its first change. The rows come from
//! [`crate::diff_view::layout`], and only those near the view are drawn.

use crate::app::{GitApp, Message, COMPARE_DIFF_SCROLL_ID, DIFF_SCROLL_ID};
use crate::code_colours::{FileColours, Ink, Run};
use crate::diff_view::{self, Cell, Line, Side, FILE_HEIGHT, NOTE_HEIGHT};
use crate::icons::Icon;
use crate::theme::DesignTokens;
use core_domain::{DiffLineKind, FileDisposition, HunkBase, LineChoice, Patch};
use std::collections::HashMap;
use iced::widget::{button, canvas, column, container, horizontal_space, row, scrollable, stack, text, text_input, Space};

use super::diff_marks::{marks, DiffMarks, MARKS_WIDTH};
use super::diff_overlay::{Columns, DiffOverlay, SidewaysBar, SIDEWAYS_BAR_HEIGHT};
use crate::diff_select::{Pane, Surface};

/// Measured to find how wide one character of the diff's font is.
const CHAR_SAMPLE: &str = "MMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM";
use iced::{Alignment, Background, Border, Color, Element, Length, Shadow, Theme};

use super::chrome::{bordered_button, command_button, glyph, with_tip, Reading};

const SHOW_MORE_LABEL: &str = "Show more lines";
const MARK_WIDTH: f32 = 14.0;
/// Between the two sides of a diff with no buttons there.
const DIVIDER_WIDTH: f32 = 6.0;
const TEXT_PAD_X: f32 = 6.0;
/// Between a gutter and the text beside it.
const TEXT_GAP: f32 = 4.0;
/// The edge of a changed line, in the gap before its text, and the line under a changed word.
const EDGE_WIDTH: f32 = 3.0;
const UNDERLINE: f32 = 2.0;
/// Either side of a line number.
const NUMBER_PAD: f32 = 6.0;
/// Fewest digits a gutter has room for, so it does not change width from one short file to the next.
const NUMBER_DIGITS: usize = 3;
/// Between the buttons beside a change, and either side of them.
const BUTTON_GAP: f32 = 2.0;
/// Height of the head that says what each side is.
const SIDES_HEIGHT: f32 = 24.0;
/// Rows this far above and below the view are drawn too. More than a tall view, as the pane's
/// height is not known until it is first scrolled.
const OVERSCAN_PX: f32 = 2_000.0;
/// Fewest characters on a row of wrapped text, however narrow the pane.
const MIN_FIT: usize = 10;

/// The widths and heights a diff is drawn with.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Measures {
    split: bool,
    /// Height of a row of text.
    row: f32,
    /// Width of one column of line numbers.
    number: f32,
    /// Width of the buttons beside a change, 0 with none.
    buttons: f32,
}

impl Measures {
    /// For a `layout` whose hunks have `buttons` buttons each.
    fn of(layout: &diff_view::Layout, split: bool, buttons: usize, reading: Reading) -> Self {
        let numbers = layout.lines.iter().filter_map(|line| match line {
            Line::Split { left, right } => left.number.max(right.number),
            Line::Unified { old, new, .. } => (*old).max(*new),
            _ => None,
        });
        let highest = numbers.max();
        let digits = highest.unwrap_or(0).to_string().len().max(NUMBER_DIGITS);
        let sample = "0".repeat(digits);
        let count = buttons as f32;
        Self {
            split,
            row: layout.row,
            number: crate::text_measure::width(&sample, reading.mono, number_size(reading)).ceil() + NUMBER_PAD * 2.0,
            buttons: if buttons == 0 { 0.0 } else { count * layout.row + (count + 1.0) * BUTTON_GAP },
        }
    }

    /// Width of what is between the two sides.
    fn divider(self) -> f32 {
        self.buttons.max(DIVIDER_WIDTH)
    }

    fn columns(self) -> Columns {
        Columns {
            split: self.split,
            gutter: if self.split { self.number + TEXT_GAP } else { self.number * 2.0 + self.buttons + MARK_WIDTH },
            divider: self.divider(),
            buttons: self.buttons,
            mark: MARK_WIDTH,
        }
    }
}

fn number_size(reading: Reading) -> f32 {
    crate::appearance::step_down(reading.mono_size, 1.0, 11.0)
}

const ONLY_LINE_ENDS: &str =
    "No change in the text here. Changes in line ends alone are left out: Settings, Changes, Ignore line ends.";

pub(super) fn patch_pane<'a>(
    app: &'a GitApp,
    layout: diff_view::Layout,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let reading = reading.for_code(&app.settings).with_code_size(app.diff_code_size(Surface::Pane));
    let session = app.session();
    if session.marked_commits().is_some() {
        // Several commits: the one net diff of the file picked in the tree, or why there is none.
        match session.commit_span.as_ref().map(crate::commit_span::SpanView::pane_note) {
            Some(None) => {}
            Some(Some(note)) => return note_pane(note, tokens, reading),
            None => return note_pane("Loading…", tokens, reading),
        }
    } else {
        if session.patch_pending {
            return note_pane("Loading…", tokens, reading);
        }
        if let Some(error) = &session.patch_error {
            return note_pane(error, tokens, reading);
        }
        if session.patches.is_empty() {
            return note_pane("Select a commit or a changed file to see its diff.", tokens, reading);
        }
        let line_ends_left_out = app.settings.diffs.line_ends == core_domain::LineEnds::Ignore;
        if line_ends_left_out && matches!(&session.patches[..], [patch] if patch.hunks.is_empty() && !patch.binary) {
            return note_pane(ONLY_LINE_ENDS, tokens, reading);
        }
    }
    with_width(app, Surface::Pane, layout, move |layout| pane_body(app, layout, tokens, reading))
}

/// The most commits a line above a diff names one by one; the rest are counted after them.
const NAMED_COMMITS: usize = 24;

/// With several commits selected: the lines above a file's diff that say which unselected
/// commits its change includes (each a button that adds it to the selection), which selected
/// ones it leaves out, and when not all could be listed. `None` when the diff is exactly what
/// was selected.
pub(super) fn span_notices<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Option<Element<'a, Message>> {
    let session = app.session();
    session.marked_commits()?;
    let span = session.commit_span.as_ref()?;
    // No diff on show (still loading, or it failed): the pane says that, and nothing is folded in.
    span.shown.as_ref()?.patch.as_ref()?;
    let lines = span.notices();
    if lines.is_empty() {
        return None;
    }
    let said = |value: String| -> Element<'a, Message> {
        text(value).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(tokens.text_secondary) }).into()
    };
    let mut notes = column![].spacing(2);
    for line in lines {
        let mut parts = row![said(line.text.trim_end().to_string())].spacing(6).align_y(Alignment::Center);
        for id in line.ids.iter().take(NAMED_COMMITS) {
            let short = crate::selection::short_hash(id).to_string();
            parts = parts.push(if line.adds {
                command_button(short, Message::MarkCommit(id.clone()), true, tokens, reading)
            } else {
                super::chrome::select_text(short, reading.mono, reading.mono_size, tokens.text_primary, tokens).into()
            });
        }
        if line.ids.len() > NAMED_COMMITS {
            parts = parts.push(said(format!("and {} more", line.ids.len() - NAMED_COMMITS)));
        }
        notes = notes.push(parts.wrap());
    }
    Some(container(notes).padding([4.0, TEXT_PAD_X + 2.0]).width(Length::Fill).style(wash(tokens.diff_gutter)).into())
}

/// The Diff pane's head and rows. `reading` is the code's.
fn pane_body<'a>(app: &'a GitApp, layout: &diff_view::Layout, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let session = app.session();
    // Stage and discard act on the working tree, so they belong to working-tree files only.
    let hunk_place = session.hunk_place();
    let hunks = hunk_place.map(|place| Hunks {
        place,
        chosen: chosen_by_hunk(session, layout, app.diff_split),
        busy: session.state.loading,
    });
    let measures = Measures::of(layout, app.diff_split, hunk_place.map_or(0, button_count), reading);
    let more = (layout.hidden > 0).then(|| {
        container(
            row![
                command_button(SHOW_MORE_LABEL, Message::ShowMoreDiff, true, tokens, reading),
                text(format!("{} more lines", layout.hidden))
                    .font(reading.font)
                    .size(reading.size)
                    .style(move |_| text::Style { color: Some(tokens.code_note()) }),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([6, 8])
        .into()
    });
    column![
        sides_head(session, layout, measures, tokens, reading),
        diff_list(app, Surface::Pane, layout, measures, hunks, more, tokens, reading),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// A diff to read only, in the Compare window.
pub(super) fn compared<'a>(app: &'a GitApp, layout: diff_view::Layout, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let reading = reading.for_code(&app.settings).with_code_size(app.diff_code_size(Surface::Compare));
    with_width(app, Surface::Compare, layout, move |layout| {
        let measures = Measures::of(layout, app.diff_split, 0, reading);
        diff_list(app, Surface::Compare, layout, measures, None, None, tokens, reading)
    })
}

/// `draw` with a diff's lines. Where long lines wrap, how many characters fit on a row depends
/// on how wide the diff is, and that is known only as it is laid out. The width is kept for the
/// reducer ([`GitApp::diff_layout`]), so the rows drawn and the scrolling count the same
/// heights, and the lines are laid out again here when it is not the one they were made for.
/// Nothing is sent: the next message finds the width already there (ADR 0007).
fn with_width<'a>(
    app: &'a GitApp,
    surface: Surface,
    layout: diff_view::Layout,
    draw: impl Fn(&diff_view::Layout) -> Element<'a, Message> + 'a,
) -> Element<'a, Message> {
    if !app.settings.look.wrap_code {
        return draw(&layout);
    }
    iced::widget::responsive(move |size| {
        if app.note_diff_width(surface, size.width - MARKS_WIDTH) {
            draw(&app.diff_layout(surface))
        } else {
            draw(&layout)
        }
    })
    .into()
}

/// Characters on a row of text of a diff whose long lines wrap, with rows `width` wide. The rows
/// are drawn and scrolled by this one number, worked out from the widths they are drawn with.
pub(crate) fn wrap_fit(app: &GitApp, surface: Surface, layout: &diff_view::Layout, width: f32) -> usize {
    let reading = super::chrome::reading(&app.settings).for_code(&app.settings).with_code_size(app.diff_code_size(surface));
    let place = app.active_session().filter(|_| surface == Surface::Pane).and_then(|session| session.hunk_place());
    let measures = Measures::of(layout, app.diff_split, place.map_or(0, button_count), reading);
    fit(measures.columns(), char_width(reading), width)
}

/// Characters that fit across one column of text in rows `width` wide. The scroll bar lies over
/// the right edge of the rows, so its width is left free; side by side both columns wrap alike.
fn fit(columns: Columns, char_width: f32, width: f32) -> usize {
    let (from, to) = columns.span(if columns.split { Pane::Left } else { Pane::Unified }, width);
    if char_width <= 0.0 {
        return MIN_FIT;
    }
    (((to - from - SCROLL_BAR_WIDTH) / char_width).floor().max(0.0) as usize).max(MIN_FIT)
}

/// What each side of the diff is: its branch, its version and, where one file is shown, its path.
fn sides_head<'a>(
    session: &crate::session::WorktreeSession,
    layout: &diff_view::Layout,
    measures: Measures,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let several = layout.lines.iter().any(|line| matches!(line, Line::File { .. }));
    // What each side is: its branch, its version and its file's name there.
    let (branch, left, right, path, old_path): (Option<String>, String, String, String, Option<String>);
    if session.marked_commits().is_some() {
        // Several commits: from just before the oldest that changed the file to the newest.
        let Some([before, after]) = session.span_sides() else {
            return Space::new(Length::Fill, Length::Fixed(0.0)).into();
        };
        let none = || (core_domain::REVISION_NONE.to_string(), String::new());
        let named = after.clone().or_else(|| before.clone()).map(|side| side.1).unwrap_or_default();
        let (before, after) = (before.unwrap_or_else(none), after.unwrap_or_else(none));
        (branch, left, right) = (None, before.0, after.0);
        old_path = Some(before.1).filter(|old| !old.is_empty() && *old != named);
        path = named;
    } else {
        let Some(source) = crate::diff_window::diff_source(session) else {
            return Space::new(Length::Fill, Length::Fixed(0.0)).into();
        };
        let (core_domain::DiffSource::File { path: shown, .. } | core_domain::DiffSource::Commit { path: shown, .. }) = &source;
        old_path = session.patches.iter().find(|patch| patch.path == *shown).and_then(|patch| patch.old_path.clone());
        path = shown.clone();
        branch = crate::diff_window::branch_for(session, &source);
        (left, right) = crate::diff_window::revisions(&source);
    }
    let (path, old_path) = (path.as_str(), old_path.as_deref());
    let part = |value: String, ink: Color| {
        text(value)
            .font(reading.font)
            .size(reading.size)
            .wrapping(text::Wrapping::None)
            .style(move |_| text::Style { color: Some(ink) })
    };
    let side = |version: String, path: &str| {
        let mut said = row![].spacing(8).align_y(Alignment::Center);
        if let Some(branch) = &branch {
            said = said.push(part(branch.clone(), tokens.diff_quiet));
        }
        said = said.push(part(version, tokens.code_strong()));
        if !several {
            said = said.push(part(path.to_string(), tokens.diff_quiet));
        }
        container(said).width(Length::FillPortion(1)).padding([0.0, TEXT_PAD_X + 2.0]).clip(true)
    };
    let sides = if measures.split {
        row![
            side(left, old_path.unwrap_or(path)),
            Space::with_width(Length::Fixed(measures.divider())),
            side(right, path),
            Space::with_width(Length::Fixed(MARKS_WIDTH)),
        ]
    } else {
        row![side(format!("{left} → {right}"), path)]
    };
    container(sides.align_y(Alignment::Center))
        .width(Length::Fill)
        .height(Length::Fixed(SIDES_HEIGHT.max(reading.size * 1.3 + 6.0)))
        .align_y(Alignment::Center)
        .clip(true)
        .style(wash(tokens.diff_gutter))
        .into()
}

/// A diff's rows with the find bar over them and the marks of its changes beside them. `more`
/// goes below the last row.
#[allow(clippy::too_many_arguments)]
fn diff_list<'a>(
    app: &'a GitApp,
    surface: Surface,
    layout: &diff_view::Layout,
    measures: Measures,
    hunks: Option<Hunks>,
    more: Option<Element<'a, Message>>,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let (selection, offset, viewport) = match (surface, &app.compare) {
        (Surface::Compare, Some(compare)) => (compare.selection, compare.offset, compare.viewport),
        _ => (app.session().diff_selection, app.session().diff_offset, app.diff_viewport),
    };
    let tops = crate::diff_select::tops(layout);
    let near = near_view(&tops, offset, viewport);
    let span = drawn_span(&tops, offset, viewport);
    let mut body = diff_rows(app, surface, layout, &tops, near, span, measures, hunks, tokens, reading);
    if let Some(more) = more {
        body = body.push(more);
    }
    let marked = marks(layout, &tops);
    // The bar that moves long lines sideways, under the rows and as wide as they are. It keeps
    // its place whether or not there is anything to scroll, so the rows do not jump. Wrapped
    // lines have nothing off to the side, and no bar.
    let sideways = (app.settings.look.static_scroll_bars && layout.wrap.is_none()).then(|| {
        let bar = SidewaysBar {
            surface,
            columns: measures.columns(),
            char_width: char_width(reading),
            longest: crate::diff_select::longest_line(layout),
            first_col: app.diff_columns(surface).first,
            tokens,
        };
        row![
            canvas(bar).width(Length::Fill).height(Length::Fixed(SIDEWAYS_BAR_HEIGHT)),
            Space::new(Length::Fixed(MARKS_WIDTH), Length::Fixed(SIDEWAYS_BAR_HEIGHT)),
        ]
    });
    let body = selectable(body, layout, tops, surface, selection, measures, app, tokens, reading);
    // Vertical only: iced panics if content fills the horizontal axis of a horizontally
    // scrolling scrollable. Long lines clip at the edge of their column.
    let id = match surface {
        Surface::Pane => DIFF_SCROLL_ID,
        Surface::Compare => COMPARE_DIFF_SCROLL_ID,
    };
    let list = scrollable(body)
        .id(scrollable::Id::new(id))
        .on_scroll(move |viewport| {
            let (offset, height) = (viewport.absolute_offset().y, viewport.bounds().height);
            match surface {
                Surface::Pane => Message::DiffViewport { offset, height },
                Surface::Compare => Message::CompareDiffScrolled { offset, height },
            }
        })
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new().width(SCROLL_BAR_WIDTH).scroller_width(SCROLL_BAR_WIDTH),
        ))
        .style(move |_theme, status| code_scroll_style(tokens, status))
        .width(Length::Fill)
        .height(Length::Fill);
    let marks = canvas(DiffMarks { surface, marks: marked, tokens }).width(Length::Fixed(MARKS_WIDTH)).height(Length::Fill);
    // Always a column of two, so the list keeps its scroll position when the bar opens.
    let bar: Element<'a, Message> =
        find_bar(app, surface, tokens, reading).unwrap_or_else(|| Space::new(Length::Fill, Length::Fixed(0.0)).into());
    let parts = column![bar, row![list, marks]].push_maybe(sideways);
    container(parts.width(Length::Fill).height(Length::Fill)).style(wash(tokens.diff_bg)).into()
}

/// The lines to draw: those in view and [`OVERSCAN_PX`] around it. An offset left from a longer
/// diff is held to the end of this one, as the list holds it.
fn near_view(tops: &[f32], offset: f32, viewport: f32) -> std::ops::Range<usize> {
    let count = tops.len() - 1;
    let (from, to) = drawn_span(tops, offset, viewport);
    let first = tops.partition_point(|top| *top <= from).saturating_sub(1);
    let last = tops.partition_point(|top| *top < to).min(count);
    first.min(last)..last
}

/// The heights between which rows are drawn: the view and [`OVERSCAN_PX`] around it.
fn drawn_span(tops: &[f32], offset: f32, viewport: f32) -> (f32, f32) {
    let offset = offset.min(tops[tops.len() - 1] - viewport).max(0.0);
    (offset - OVERSCAN_PX, offset + viewport + OVERSCAN_PX)
}

/// The rows of text to draw of a line that wraps onto `rows` of them from height `top` down:
/// those within `span`. One line can be many views tall (a minified file), and building all of
/// it would cost as much as the file is long, not as much as is on show.
fn near_rows(top: f32, rows: usize, row: f32, (from, to): (f32, f32)) -> std::ops::Range<usize> {
    let first = (((from - top) / row).floor().max(0.0) as usize).min(rows);
    let last = (((to - top) / row).ceil().max(0.0) as usize).clamp(first, rows);
    first..last
}

/// How a line is drawn where long lines wrap.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Wrap {
    /// Characters on a row of text.
    fit: usize,
    /// Rows of text the line takes: those of its longer side.
    rows: usize,
    /// The ones near the view, which are built.
    near: std::ops::Range<usize>,
}

/// The height of a line: a row of text, or as many as it wraps onto.
fn tall(wrap: Option<&Wrap>, measures: Measures) -> f32 {
    measures.row * wrap.map_or(1, |wrap| wrap.rows) as f32
}

/// The find bar over a diff: the text, "3 of 12", previous, next and close.
fn find_bar<'a>(app: &'a GitApp, surface: Surface, tokens: DesignTokens, reading: Reading) -> Option<Element<'a, Message>> {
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
#[allow(clippy::too_many_arguments)]
fn selectable<'a>(
    rows: iced::widget::Column<'a, Message>,
    layout: &diff_view::Layout,
    tops: Vec<f32>,
    surface: Surface,
    selection: Option<crate::diff_select::DiffSelection>,
    measures: Measures,
    app: &GitApp,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let mode = |pane: Pane| (pane == Pane::Unified) != app.diff_split;
    let overlay = DiffOverlay {
        surface,
        tops,
        text_rows: layout.lines.iter().map(Line::is_text).collect(),
        columns: measures.columns(),
        char_width: char_width(reading),
        widths: (!crate::appearance::is_monospaced(reading.mono)).then(|| line_widths(layout, reading)),
        // A selection made in the other mode names columns this one does not have.
        selection: selection.filter(|held| mode(held.pane)),
        focused: app.diff_focus == Some(surface),
        page: app.diff_page(surface),
        first_col: app.diff_columns(surface).first,
        wrap: layout.wrap,
        seen_width: Some(app.diff_width(surface).clone()),
        row: measures.row,
        tokens,
    };
    stack![rows, canvas(overlay).width(Length::Fill).height(Length::Fill)].into()
}

/// The width of one character of the diff's font; with a font whose characters differ, the widest's.
fn char_width(reading: Reading) -> f32 {
    crate::text_measure::width(CHAR_SAMPLE, reading.mono, reading.mono_size) / CHAR_SAMPLE.len() as f32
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

/// What the hunks of a working-tree file can have done to them.
struct Hunks {
    place: FileDisposition,
    /// The lines the selection chose, by hunk.
    chosen: HashMap<(String, usize), ChosenLines>,
    busy: bool,
}

/// The rows of a laid-out diff that are `near` the view, with the room the others take. `hunks`
/// adds the buttons that stage and discard; `None` draws a read-only diff.
#[allow(clippy::too_many_arguments)]
fn diff_rows<'a>(
    app: &GitApp,
    surface: Surface,
    layout: &diff_view::Layout,
    tops: &[f32],
    near: std::ops::Range<usize>,
    span: (f32, f32),
    measures: Measures,
    hunks: Option<Hunks>,
    tokens: DesignTokens,
    reading: Reading,
) -> iced::widget::Column<'a, Message> {
    let first_col = app.diff_columns(surface).first;
    let mut beside: HashMap<usize, Element<'a, Message>> = HashMap::new();
    if let Some(Hunks { place, mut chosen, busy }) = hunks {
        for hunk in &layout.hunks {
            let chosen = chosen.remove(&(hunk.path.clone(), hunk.index));
            if hunk.lines.end <= near.start || hunk.lines.start >= near.end {
                continue;
            }
            let changes = app.session().hunk_at(&hunk.path, hunk.index).map(|hunk| hunk.changes()).unwrap_or_default();
            for (at, target) in targets(&hunk.changes, changes, chosen) {
                if near.contains(&at) {
                    let buttons = hunk_buttons(&hunk.path, hunk.index, place, &target);
                    let accent = matches!(target, Target::Chosen(_));
                    let key = format!("diff-hunk-{}-{at}", hunk.path);
                    beside.insert(at, buttons_beside(app, buttons, &key, accent, busy, measures, tokens, reading));
                }
            }
        }
    }
    let gap = |height: f32| Space::with_height(Length::Fixed(height));
    let mut body = column![gap(tops[near.start])].width(Length::Fill);
    // The file the rows are of: the last one named, or the only one.
    let named = layout.lines[..near.start].iter().rev().find_map(|line| if let Line::File { path, .. } = line { Some(path) } else { None });
    let known = app.code_colours(surface);
    let colours_of = |path: &str| known.and_then(|known| known.of(path));
    let mut colours = named.or_else(|| layout.hunks.first().map(|hunk| &hunk.path)).and_then(|path| colours_of(path));
    for at in near.clone() {
        if let Line::File { path, .. } = &layout.lines[at] {
            colours = colours_of(path);
        }
        let buttons = beside.remove(&at);
        let wrap = layout.wrap.map(|fit| {
            let rows = layout.rows_of(&layout.lines[at]);
            Wrap { fit, rows, near: near_rows(tops[at], rows, measures.row, span) }
        });
        let wrap = wrap.as_ref();
        body = body.push(match &layout.lines[at] {
            Line::File { path, shut, added, removed } => file_row(surface, path, *shut, (*added, *removed), tokens, reading),
            Line::Note { text } => note_row(text, NOTE_HEIGHT, tokens, reading),
            Line::Fold { path, first, count } => fold_row(surface, path, *first, *count, measures.row, tokens, reading),
            Line::Split { left, right } => split_row(left, right, first_col, wrap, colours, buttons, measures, tokens, reading),
            Line::Unified { old, new, kind, text } => {
                unified_row((*old, *new), *kind, text, first_col, wrap, colours, buttons, measures, tokens, reading)
            }
        });
    }
    body.push(gap(tops[tops.len() - 1] - tops[near.end]))
}

fn note_pane<'a>(value: &str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    container(note_row(value, NOTE_HEIGHT, tokens, reading)).padding([4, 8]).into()
}

fn note_row<'a>(value: &str, height: f32, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    container(
        text(value.to_string())
            .font(reading.font)
            .size(reading.size)
            .style(move |_| text::Style { color: Some(tokens.code_note()) }),
    )
    .height(Length::Fixed(height))
    .align_y(Alignment::Center)
    .padding([0.0, TEXT_PAD_X])
    .clip(true)
    .into()
}

/// Wide enough to take hold of.
const SCROLL_BAR_WIDTH: f32 = 12.0;

/// The code's scroll bar: a thumb that stands out from the code's ground, more so under the
/// pointer or while it is dragged, on no rail.
fn code_scroll_style(tokens: DesignTokens, status: scrollable::Status) -> scrollable::Style {
    let hot = match status {
        scrollable::Status::Active => false,
        scrollable::Status::Hovered { is_vertical_scrollbar_hovered: on, .. }
        | scrollable::Status::Dragged { is_vertical_scrollbar_dragged: on, .. } => on,
    };
    let rail = scrollable::Rail {
        background: None,
        border: Border::default(),
        scroller: scrollable::Scroller {
            color: tokens.code_scroller(hot),
            border: Border { radius: tokens.radius.row.into(), ..Border::default() },
        },
    };
    scrollable::Style { container: container::Style::default(), vertical_rail: rail, horizontal_rail: rail, gap: None }
}

fn wash(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        background: Some(Background::Color(color)),
        text_color: None,
        border: Border::default(),
        shadow: Shadow::default(),
    }
}

/// Above and below a file's title row, and at its left end: the code's ground shows round it.
const FILE_ROW_INSET: f32 = 2.0;
const FILE_ROW_LEFT: f32 = 4.0;
/// At its right end, clear of the scroll bar and the marks beside it.
const FILE_ROW_RIGHT: f32 = SCROLL_BAR_WIDTH + MARKS_WIDTH + 4.0;

/// The title row of one file among several: its name, its folder beside it in quieter ink, and
/// the lines it added and removed. Pressed, it shuts the file to this row or shows its lines again.
fn file_row<'a>(
    surface: Surface,
    path: &str,
    shut: bool,
    (added, removed): (usize, usize),
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let said = |value: String, ink: Color| {
        text(value).font(reading.font).size(reading.size).wrapping(text::Wrapping::None).style(move |_| text::Style { color: Some(ink) })
    };
    let mut line = row![
        glyph(Icon::fold(!shut), reading.size, tokens.diff_quiet, &reading),
        glyph(Icon::File, reading.size, tokens.diff_quiet, &reading),
        super::chrome::one_line(said(name.to_string(), tokens.code_strong()), reading.size, Length::Shrink),
        super::chrome::one_line(said(folder.to_string(), tokens.code_note()), reading.size, Length::Fill),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    // Green and red are for added and removed lines, which is what these count.
    if added > 0 {
        line = line.push(said(format!("+{added}"), tokens.added));
    }
    if removed > 0 {
        line = line.push(said(format!("\u{2212}{removed}"), tokens.removed));
    }
    let title = button(container(line).height(Length::Fill).align_y(Alignment::Center).padding([0.0, TEXT_PAD_X]).clip(true))
        .padding(0)
        .width(Length::Fill)
        .height(Length::Fill)
        .on_press(Message::ToggleDiffFile { surface, path: path.to_string() })
        .style(move |_theme, status| {
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(Background::Color(tokens.file_row(hot))),
                text_color: tokens.diff_text,
                border: Border { radius: tokens.radius.item.into(), ..Border::default() },
                shadow: Shadow::default(),
            }
        });
    let inset = iced::Padding { top: FILE_ROW_INSET, right: FILE_ROW_RIGHT, bottom: FILE_ROW_INSET, left: FILE_ROW_LEFT };
    container(title).height(Length::Fixed(FILE_HEIGHT)).width(Length::Fill).padding(inset).style(wash(tokens.diff_bg)).into()
}

/// Unchanged lines folded into one row, which opens them.
fn fold_row<'a>(
    surface: Surface,
    path: &str,
    first: u32,
    count: u32,
    height: f32,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let said = if count == 1 { "1 unchanged line".to_string() } else { format!("{count} unchanged lines") };
    let label = row![
        glyph(Icon::UnfoldLines, number_size(reading), tokens.diff_quiet, &reading),
        text(said).font(reading.mono).size(number_size(reading)),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    button(container(label).center(Length::Fill))
        .padding(0)
        .width(Length::Fill)
        .height(Length::Fixed(height))
        .on_press(Message::OpenDiffFold { surface, path: path.to_string(), first })
        .style(move |_theme, status| {
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(Background::Color(if hot { tokens.fold_hover() } else { tokens.diff_gutter })),
                text_color: if hot { tokens.diff_text } else { tokens.diff_quiet },
                border: Border::default(),
                shadow: Shadow::default(),
            }
        })
        .into()
}

fn button_count(place: FileDisposition) -> usize {
    hunk_buttons("", 0, place, &Target::Change(None)).len()
}

/// What the buttons on a row act on.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Target {
    /// The change they are beside: these lines of its hunk, or all of a hunk that has one change.
    Change(Option<LineChoice>),
    /// The lines the selection chose.
    Chosen(ChosenLines),
}

/// Where the buttons of a hunk go, and what those act on. Git puts changes that are near each
/// other in one hunk, and nothing on screen says where a hunk ends, so each change has its own.
/// `rows` is where each of the hunk's `changes` starts.
fn targets(rows: &[usize], changes: Vec<LineChoice>, chosen: Option<ChosenLines>) -> Vec<(usize, Target)> {
    if let Some(chosen) = chosen {
        return vec![(chosen.row, Target::Chosen(chosen))];
    }
    let one = changes.len() == 1;
    rows.iter().copied().zip(changes).map(|(row, lines)| (row, Target::Change((!one).then_some(lines)))).collect()
}

/// The buttons on a row, small enough for it. They light up while they act on chosen lines.
#[allow(clippy::too_many_arguments)]
fn buttons_beside<'a>(
    app: &GitApp,
    buttons: Vec<(Icon, String, Message)>,
    key: &str,
    accent: bool,
    busy: bool,
    measures: Measures,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let mut line = row![].spacing(BUTTON_GAP).align_y(Alignment::Center);
    for (at, (icon, title, message)) in buttons.into_iter().enumerate() {
        let ink = if busy { tokens.text_muted } else if accent { tokens.on_accent } else { tokens.text_primary };
        let control = button(container(glyph(icon, (measures.row * 0.7).round(), ink, &reading)).center(Length::Fill))
            .padding(0)
            .width(Length::Fixed(measures.row))
            .height(Length::Fixed(measures.row - 1.0))
            .on_press_maybe((!busy).then_some(message))
            .style(move |_theme, status| bordered_button(tokens, status, !busy, accent));
        let key = format!("{key}-{at}");
        let ready = app.tip_ready(&key);
        line = line.push(with_tip(control, title, key, ready, tokens, reading));
    }
    line.into()
}

/// The buttons for `target` in hunk `index` of a working-tree file. A staged change's discard only
/// unstages it (`git apply --cached --reverse`), so it is called that. Chosen lines are counted.
fn hunk_buttons(path: &str, index: usize, place: FileDisposition, target: &Target) -> Vec<(Icon, String, Message)> {
    let what = |count: Option<usize>| match count {
        None => "change".to_string(),
        Some(1) => "1 line".to_string(),
        Some(count) => format!("{count} lines"),
    };
    let (lines, stage, take_back) = match target {
        Target::Change(lines) => (lines.clone(), what(None), what(None)),
        Target::Chosen(chosen) => (Some(chosen.lines.clone()), what(Some(chosen.stage)), what(Some(chosen.take_back))),
    };
    let discard = Message::DiscardHunk { path: path.to_string(), index, lines: lines.clone() };
    match place {
        FileDisposition::Staged => vec![(Icon::Remove, format!("Unstage {take_back}"), discard)],
        FileDisposition::Unstaged | FileDisposition::Untracked => {
            vec![
                (Icon::Add, format!("Stage {stage}"), Message::StageHunk { path: path.to_string(), index, lines }),
                (Icon::Discard, format!("Discard {take_back}"), discard),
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
    /// The first row chosen: the buttons go there.
    row: usize,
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
            let from = held.range().0.line;
            let rows = layout.hunks.iter().find(|rows| rows.path == path && rows.index == index)?;
            let row = rows.lines.clone().find(|at| *at >= from && layout.lines[*at].is_change())?;
            Some(((path.to_string(), index), ChosenLines { lines, stage, take_back, row }))
        })
        .collect()
}

/// A line's number in its gutter, `tall` high: on the first row of a line that wraps.
fn line_number<'a>(number: Option<u32>, changed: bool, tall: f32, measures: Measures, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let ink = if changed { tokens.diff_number_changed } else { tokens.diff_number };
    let number = container(
        text(number.map(|n| n.to_string()).unwrap_or_default())
            .font(reading.mono)
            .size(number_size(reading))
            .wrapping(text::Wrapping::None)
            .style(move |_| text::Style { color: Some(ink) }),
    )
    .width(Length::Fixed(measures.number))
    .height(Length::Fixed(measures.row))
    .align_x(Alignment::End)
    .align_y(Alignment::Center)
    .padding([0.0, NUMBER_PAD]);
    if tall > measures.row {
        container(number).height(Length::Fixed(tall)).style(wash(tokens.diff_gutter)).into()
    } else {
        number.style(wash(tokens.diff_gutter)).into()
    }
}

/// The strip the buttons are in, on the rows that have them and on those that do not, `tall`
/// high: the buttons are beside the first row of a line that wraps.
fn button_strip<'a>(buttons: Option<Element<'a, Message>>, width: f32, tall: f32, measures: Measures, tokens: DesignTokens) -> Element<'a, Message> {
    let buttons = buttons.unwrap_or_else(|| Space::new(Length::Shrink, Length::Shrink).into());
    let strip = container(buttons).center_x(Length::Fixed(width)).center_y(Length::Fixed(measures.row));
    if tall > measures.row {
        container(strip).height(Length::Fixed(tall)).style(wash(tokens.diff_gutter)).into()
    } else {
        strip.style(wash(tokens.diff_gutter)).into()
    }
}

/// Background of a side, and the colour of its edge and of the line under its changed words.
/// The background of a change is a band of no colour, so the code keeps its own colours on it;
/// the edge says which change it is. Red is what went and green what came: a changed line is
/// both, so its old side (`old_side`) is red and its new side green.
fn cell_washes(cell: Cell, old_side: bool, tokens: DesignTokens) -> (Color, Color) {
    match cell {
        Cell::Context => (Color::TRANSPARENT, Color::TRANSPARENT),
        Cell::Removed => (tokens.change_band(), tokens.change_edge(true)),
        Cell::Added => (tokens.change_band(), tokens.change_edge(false)),
        Cell::Changed => (tokens.change_band(), tokens.change_edge(old_side)),
        Cell::Empty => (tokens.diff_filler, Color::TRANSPARENT),
    }
}

/// The edge of a line `tall` high, in the gap before its text: `colour` for a changed line,
/// nothing to see for another, which keeps its room so the text of every line starts level.
fn edge<'a>(colour: Color, tall: f32) -> Element<'a, Message> {
    container(Space::new(Length::Fixed(EDGE_WIDTH), Length::Fixed(tall))).style(wash(colour)).into()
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

/// Text drawn in one go.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Word {
    text: String,
    changed: bool,
    ink: Option<Ink>,
}

/// `pieces`, which start at character `first` of their line, cut where the colour of the code
/// changes too.
fn words(pieces: &[diff_view::Piece], first: usize, runs: &[Run]) -> Vec<Word> {
    let mut words = Vec::with_capacity(pieces.len() + runs.len() * 2);
    let mut runs = runs.iter().peekable();
    let mut at = first;
    for piece in pieces {
        let mut left = piece.text.chars();
        let end = at + piece.text.chars().count();
        while at < end {
            while runs.next_if(|run| run.to <= at).is_some() {}
            let (to, ink) = match runs.peek() {
                Some(run) if run.from <= at => (run.to, Some(run.ink)),
                Some(run) => (run.from, None),
                None => (end, None),
            };
            let to = to.min(end);
            words.push(Word { text: left.by_ref().take(to - at).collect(), changed: piece.changed, ink });
            at = to;
        }
    }
    words
}

/// A line of code, from character `first_col` on. `word_mark` is the line under its changed words.
#[allow(clippy::too_many_arguments)]
fn code<'a>(
    pieces: &[diff_view::Piece],
    first_col: usize,
    runs: &[Run],
    word_mark: Color,
    measures: Measures,
    tokens: DesignTokens,
    reading: Reading,
) -> iced::widget::Row<'a, Message> {
    drawn_words(words(&from_column(pieces, first_col), first_col, runs), word_mark, measures, tokens, reading)
}

/// The pieces of a line that wraps at `fit` characters, a row of text at a time, for its rows
/// `rows` only. The line is read once, up to the last row asked for.
fn wrapped_pieces(pieces: &[diff_view::Piece], fit: usize, rows: std::ops::Range<usize>) -> Vec<Vec<diff_view::Piece>> {
    let mut cut = vec![Vec::new(); rows.len()];
    let (from, to) = (rows.start * fit, rows.end * fit);
    let mut at = 0;
    for piece in pieces {
        let length = piece.text.chars().count();
        let (start, end) = (at.max(from), (at + length).min(to));
        if start < end {
            let mut left = piece.text.chars().skip(start - at);
            let mut col = start;
            while col < end {
                let stop = ((col / fit + 1) * fit).min(end);
                let text = left.by_ref().take(stop - col).collect();
                cut[col / fit - rows.start].push(diff_view::Piece { text, changed: piece.changed });
                col = stop;
            }
        }
        at += length;
        if at >= to {
            break;
        }
    }
    cut
}

/// A line of code that wraps: its rows near the view, one under the other, and room for the
/// others. iced's own wrapping would break each word's text apart from the rest, so the line is
/// cut at a character count instead. A character wider than the font's cell (CJK, emoji) may be
/// clipped at the end of a row.
#[allow(clippy::too_many_arguments)]
fn wrapped_code<'a>(
    pieces: &[diff_view::Piece],
    runs: &[Run],
    word_mark: Color,
    wrap: &Wrap,
    measures: Measures,
    tokens: DesignTokens,
    reading: Reading,
) -> iced::widget::Column<'a, Message> {
    let room = |rows: usize| Space::with_height(Length::Fixed(rows as f32 * measures.row));
    let mut drawn = column![];
    if wrap.near.start > 0 {
        drawn = drawn.push(room(wrap.near.start));
    }
    for (row, pieces) in wrap.near.clone().zip(wrapped_pieces(pieces, wrap.fit, wrap.near.clone())) {
        let first = row * wrap.fit;
        // The colours from this row on: looked up, not walked from the start of a long line.
        let runs = &runs[runs.partition_point(|run| run.to <= first)..];
        drawn = drawn.push(drawn_words(words(&pieces, first, runs), word_mark, measures, tokens, reading));
    }
    if wrap.near.end < wrap.rows {
        drawn = drawn.push(room(wrap.rows - wrap.near.end));
    }
    drawn
}

/// One row of code. Every word is in the theme's own colour; a changed one has a line of
/// `word_mark` under it, at the foot of the row.
fn drawn_words<'a>(
    words: Vec<Word>,
    word_mark: Color,
    measures: Measures,
    tokens: DesignTokens,
    reading: Reading,
) -> iced::widget::Row<'a, Message> {
    let height = Length::Fixed(measures.row);
    // One text widget per word, not `rich_text`: iced 0.13 ignores `Wrapping::None`, and a
    // rich paragraph broke at the first highlighted span, so the fixed-height row clipped
    // everything after the change.
    let mut drawn = row![].height(height).align_y(Alignment::Center);
    for word in words {
        let ink = tokens.ink(word.ink);
        let words = text(word.text)
            .font(reading.mono)
            .size(reading.mono_size)
            .wrapping(text::Wrapping::None)
            .style(move |_| text::Style { color: Some(ink) });
        drawn = drawn.push(if word.changed {
            // A stack is as big as its first layer, the word: the line is laid over its foot.
            let line = container(Space::new(Length::Fill, Length::Fixed(UNDERLINE))).style(wash(word_mark));
            stack![container(words).center_y(height), container(line).height(Length::Fill).align_y(Alignment::End)].into()
        } else {
            Element::from(words)
        });
    }
    drawn
}

#[allow(clippy::too_many_arguments)]
fn side_cell<'a>(
    side: &Side,
    old_side: bool,
    first_col: usize,
    wrap: Option<&Wrap>,
    runs: &[Run],
    measures: Measures,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let (line_wash, mark) = cell_washes(side.cell, old_side, tokens);
    let tall = tall(wrap, measures);
    let height = Length::Fixed(tall);
    let changed = side.cell != Cell::Context;
    let code: Element<'a, Message> = match wrap {
        Some(wrap) => wrapped_code(&side.pieces, runs, mark, wrap, measures, tokens, reading).into(),
        None => code(&side.pieces, first_col, runs, mark, measures, tokens, reading).into(),
    };
    row![
        line_number(side.number, changed, tall, measures, tokens, reading),
        container(row![
            edge(mark, tall),
            container(code)
                .width(Length::Fill)
                .height(height)
                .align_y(Alignment::Center)
                .padding(iced::Padding::ZERO.left(TEXT_GAP - EDGE_WIDTH))
                .clip(true),
        ])
        .width(Length::Fill)
        .height(height)
        .style(wash(line_wash)),
    ]
    .width(Length::FillPortion(1))
    .height(height)
    .into()
}

#[allow(clippy::too_many_arguments)]
fn split_row<'a>(
    left: &Side,
    right: &Side,
    first_col: usize,
    wrap: Option<&Wrap>,
    colours: Option<&FileColours>,
    buttons: Option<Element<'a, Message>>,
    measures: Measures,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let runs = |number, old_side| colours.map_or(&[][..], |colours| colours.line(number, old_side));
    // An unchanged line is known by its new number, on both sides.
    let old = if left.cell == Cell::Context { runs(right.number, false) } else { runs(left.number, true) };
    let tall = tall(wrap, measures);
    row![
        side_cell(left, true, first_col, wrap, old, measures, tokens, reading),
        button_strip(buttons, measures.divider(), tall, measures, tokens),
        side_cell(right, false, first_col, wrap, runs(right.number, false), measures, tokens, reading),
    ]
    .height(Length::Fixed(tall))
    .width(Length::Fill)
    .into()
}

#[allow(clippy::too_many_arguments)]
fn unified_row<'a>(
    (old, new): (Option<u32>, Option<u32>),
    kind: DiffLineKind,
    value: &str,
    first_col: usize,
    wrap: Option<&Wrap>,
    colours: Option<&FileColours>,
    buttons: Option<Element<'a, Message>>,
    measures: Measures,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let (mark, line_wash, line_edge) = match kind {
        DiffLineKind::Added => ("+", tokens.change_band(), tokens.change_edge(false)),
        DiffLineKind::Removed => ("-", tokens.change_band(), tokens.change_edge(true)),
        DiffLineKind::Context => (" ", Color::TRANSPARENT, Color::TRANSPARENT),
    };
    let tall = tall(wrap, measures);
    let height = Length::Fixed(tall);
    let changed = kind != DiffLineKind::Context;
    let removed = kind == DiffLineKind::Removed;
    let runs = colours.map_or(&[][..], |colours| colours.line(if removed { old } else { new }, removed));
    let pieces = [diff_view::Piece { text: value.to_string(), changed: false }];
    let mark = text(mark)
        .font(reading.mono)
        .size(reading.mono_size)
        .style(move |_| text::Style { color: Some(tokens.diff_text) });
    let mut line = row![
        line_number(old, changed, tall, measures, tokens, reading),
        line_number(new, changed, tall, measures, tokens, reading),
    ];
    if measures.buttons > 0.0 {
        line = line.push(button_strip(buttons, measures.buttons, tall, measures, tokens));
    }
    let code: Element<'a, Message> = match wrap {
        Some(wrap) => wrapped_code(&pieces, runs, Color::TRANSPARENT, wrap, measures, tokens, reading).into(),
        None => code(&pieces, first_col, runs, Color::TRANSPARENT, measures, tokens, reading).into(),
    };
    line.push(
        container(row![
            edge(line_edge, tall),
            // At the top: beside the first row of a line that wraps.
            container(mark).width(Length::Fixed(MARK_WIDTH - EDGE_WIDTH)).align_x(Alignment::Center),
            code,
        ])
        .width(Length::Fill)
        .height(height)
        .align_y(Alignment::Center)
        .clip(true)
        .style(wash(line_wash)),
    )
    .width(Length::Fill)
    .height(height)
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
        let labels = |place| hunk_buttons("a.txt", 0, place, &Target::Change(None)).into_iter().map(|(_, label, _)| label).collect::<Vec<_>>();
        assert_eq!(labels(FileDisposition::Staged), vec!["Unstage change"]);
        assert_eq!(labels(FileDisposition::Unstaged), vec!["Stage change", "Discard change"]);
        assert_eq!(labels(FileDisposition::Untracked), vec!["Stage change", "Discard change"]);
        // Unstaging is the hunk discard, which for a staged file only unstages.
        let staged = hunk_buttons("a.txt", 2, FileDisposition::Staged, &Target::Change(None));
        assert!(matches!(&staged[0].2, Message::DiscardHunk { path, index: 2, lines: None } if path == "a.txt"));
    }

    #[test]
    fn with_lines_chosen_the_buttons_count_them_and_carry_them() {
        let lines = core_domain::LineChoice { old: [3].into(), new: [3, 4].into() };
        let chosen = |stage, take_back| Target::Chosen(ChosenLines { lines: lines.clone(), stage, take_back, row: 0 });
        let labels = |place, chosen| hunk_buttons("a.txt", 0, place, &chosen).into_iter().map(|(_, label, _)| label).collect::<Vec<_>>();
        assert_eq!(labels(FileDisposition::Unstaged, chosen(3, 4)), vec!["Stage 3 lines", "Discard 4 lines"]);
        assert_eq!(labels(FileDisposition::Untracked, chosen(1, 1)), vec!["Stage 1 line", "Discard 1 line"]);
        assert_eq!(labels(FileDisposition::Staged, chosen(3, 2)), vec!["Unstage 2 lines"]);
        for (_, _, message) in hunk_buttons("a.txt", 0, FileDisposition::Unstaged, &chosen(3, 3)) {
            let (Message::StageHunk { lines: sent, .. } | Message::DiscardHunk { lines: sent, .. }) = message else {
                panic!("not a hunk edit: {message:?}");
            };
            assert_eq!(sent.as_ref(), Some(&lines));
        }
    }

    #[test]
    fn each_change_of_a_hunk_has_buttons_that_leave_the_others_alone() {
        let lines = |new: u32| LineChoice { old: [].into(), new: [new].into() };
        let two = targets(&[3, 8], vec![lines(14), lines(18)], None);
        assert_eq!(two, [(3, Target::Change(Some(lines(14)))), (8, Target::Change(Some(lines(18))))]);
        for (_, label, message) in hunk_buttons("a.txt", 0, FileDisposition::Unstaged, &two[0].1) {
            assert!(label.ends_with("change"), "{label}");
            let (Message::StageHunk { lines: sent, .. } | Message::DiscardHunk { lines: sent, .. }) = message else {
                panic!("not a hunk edit: {message:?}");
            };
            assert_eq!(sent, Some(lines(14)));
        }
        assert_eq!(targets(&[3], vec![lines(14)], None), [(3, Target::Change(None))], "all of the hunk");
        let chosen = ChosenLines { lines: lines(18), stage: 1, take_back: 1, row: 9 };
        assert_eq!(targets(&[3, 8], vec![lines(14), lines(18)], Some(chosen.clone())), [(9, Target::Chosen(chosen))]);
    }

    #[test]
    fn a_line_is_cut_where_its_colour_or_its_change_begins() {
        let piece = |text: &str, changed| diff_view::Piece { text: text.into(), changed };
        let word = |text: &str, changed, ink| Word { text: text.into(), changed, ink };
        let run = |from, to, ink| Run { from, to, ink };
        // `let é = "ab";` with `= "a` changed.
        let pieces = [piece("let é ", false), piece("= \"a", true), piece("b\";", false)];
        let runs = [run(0, 4, Ink::Keyword), run(8, 12, Ink::Text)];
        let all = [
            word("let ", false, Some(Ink::Keyword)),
            word("é ", false, None),
            word("= ", true, None),
            word("\"a", true, Some(Ink::Text)),
            word("b\"", false, Some(Ink::Text)),
            word(";", false, None),
        ];
        assert_eq!(words(&pieces, 0, &runs), all);
        assert_eq!(words(&pieces, 0, &[]).len(), 3, "no colours known: as it was");
        // Scrolled sideways by nine characters, into the string.
        let scrolled = words(&from_column(&pieces, 9), 9, &runs);
        assert_eq!(scrolled, [word("a", true, Some(Ink::Text)), all[4].clone(), all[5].clone()]);
        assert_eq!(words(&pieces[2..], 10, &[run(0, 99, Ink::Comment)]), [word("b\";", false, Some(Ink::Comment))], "a run past the end");
    }

    #[test]
    fn only_rows_near_the_view_are_drawn() {
        let tops: Vec<f32> = (0..=10_000).map(|at| at as f32 * 20.0).collect();
        assert_eq!(near_view(&tops, 0.0, 400.0), 0..120);
        assert_eq!(near_view(&tops, 100_000.0, 400.0), 4_900..5_120);
        assert_eq!(near_view(&tops, 900_000.0, 400.0), 9_880..10_000, "held to the end");
        assert_eq!(near_view(&[0.0], 0.0, 400.0), 0..0, "nothing to show");
    }

    #[test]
    fn a_wrapped_line_is_cut_a_row_of_text_at_a_time_and_keeps_its_marks() {
        let piece = |text: &str, changed| diff_view::Piece { text: text.to_string(), changed };
        let pieces = vec![piece("let ", false), piece("total", true), piece(" = 1;", false)];
        // Fourteen characters, five a row.
        let all = wrapped_pieces(&pieces, 5, 0..3);
        assert_eq!(all, [
            vec![piece("let ", false), piece("t", true)],
            vec![piece("otal", true), piece(" ", false)],
            vec![piece("= 1;", false)],
        ]);
        let joined: String = all.iter().flatten().map(|piece| piece.text.as_str()).collect();
        assert_eq!(joined, "let total = 1;", "nothing is left out");
        assert_eq!(wrapped_pieces(&pieces, 5, 1..2), [all[1].clone()], "one row asked for");
        assert_eq!(wrapped_pieces(&pieces, 5, 2..4), [all[2].clone(), vec![]], "the other side of the row is longer");
        assert_eq!(wrapped_pieces(&[], 5, 0..1), [vec![]], "an empty line has a row");
        assert_eq!(wrapped_pieces(&pieces, 14, 0..1), std::slice::from_ref(&pieces), "it just fits");
    }

    #[test]
    fn a_very_long_line_builds_only_its_rows_near_the_view() {
        // A minified file: one line of 200,000 characters, a hundred to a row of 18 px.
        let (characters, fit, row, viewport) = (200_000, 100, 18.0, 400.0);
        let rows = diff_view::rows_for(characters, fit);
        assert_eq!(rows, 2_000);
        let tops = [0.0, rows as f32 * row];
        let pieces = [diff_view::Piece { text: "x".repeat(characters), changed: false }];
        let most = ((viewport + OVERSCAN_PX * 2.0) / row) as usize + 2;
        for offset in [0.0, 18_000.0, 35_600.0, 900_000.0] {
            assert_eq!(near_view(&tops, offset, viewport), 0..1, "the line is in view");
            let near = near_rows(tops[0], rows, row, drawn_span(&tops, offset, viewport));
            assert!(!near.is_empty() && near.len() <= most, "{} rows built at {offset}", near.len());
            let built = wrapped_pieces(&pieces, fit, near.clone());
            assert_eq!(built.len(), near.len());
            assert!(built.iter().all(|row| row.iter().map(|piece| piece.text.len()).sum::<usize>() == fit));
        }
        assert_eq!(near_rows(0.0, rows, row, drawn_span(&tops, 0.0, viewport)).start, 0, "from its first row");
        assert_eq!(near_rows(0.0, rows, row, drawn_span(&tops, 900_000.0, viewport)).end, rows, "to its last");
        let middle = near_rows(0.0, rows, row, drawn_span(&tops, 18_000.0, viewport));
        assert!(middle.contains(&1_000) && middle.contains(&1_022), "what is in view is among them: {middle:?}");
        // A line of one row is all there is to build.
        assert_eq!(near_rows(500.0, 1, row, drawn_span(&[0.0, 5_000.0], 0.0, viewport)), 0..1);
    }

    #[test]
    fn as_many_characters_wrap_as_fit_beside_the_scroll_bar() {
        let measures = Measures { split: true, row: 18.0, number: 30.0, buttons: 40.0 };
        // Each side is 400 wide with a gutter of 34: 366 less the bar's 12, at 8 a character.
        assert_eq!(fit(measures.columns(), 8.0, 840.0), 44);
        let unified = Measures { split: false, ..measures }.columns();
        assert_eq!(fit(unified, 8.0, 840.0), ((840.0 - unified.gutter - SCROLL_BAR_WIDTH) / 8.0) as usize);
        assert_eq!(fit(measures.columns(), 8.0, 60.0), MIN_FIT, "a pane too narrow for its gutters");
        assert_eq!(fit(measures.columns(), 0.0, 840.0), MIN_FIT, "no width known");
    }

    #[test]
    fn the_text_starts_where_the_selection_is_drawn() {
        let measures = Measures { split: true, row: 18.0, number: 30.0, buttons: 40.0 };
        let split = measures.columns();
        assert_eq!(split.span(Pane::Left, 840.0), (34.0, 400.0));
        assert_eq!(split.span(Pane::Right, 840.0), (474.0, 840.0));
        assert_eq!(Measures { split: false, ..measures }.columns().gutter, 30.0 * 2.0 + 40.0 + MARK_WIDTH);
        assert_eq!(Measures { buttons: 0.0, ..measures }.columns().divider, DIVIDER_WIDTH);
    }

    #[test]
    fn every_side_of_a_change_has_a_band_and_only_a_change_has_an_edge() {
        let tokens = DesignTokens::deep_focus();
        for cell in [Cell::Changed, Cell::Added, Cell::Removed, Cell::Empty] {
            for old_side in [true, false] {
                assert_ne!(cell_washes(cell, old_side, tokens).0, Color::TRANSPARENT, "{cell:?}");
            }
        }
        for cell in [Cell::Context, Cell::Empty] {
            assert_eq!(cell_washes(cell, true, tokens).1, Color::TRANSPARENT, "{cell:?} has no edge");
        }
        assert_eq!(cell_washes(Cell::Context, true, tokens).0, Color::TRANSPARENT);
        // The edge is in the gap the text already had: the text has not moved.
        const { assert!(EDGE_WIDTH < TEXT_GAP && EDGE_WIDTH < MARK_WIDTH) };
    }

    #[test]
    fn what_went_has_a_red_edge_and_what_came_a_green_one_on_a_band_of_neither() {
        use core_domain::{CodeTheme, LookChoices, ThemeChoice};
        let themes = [ThemeChoice::Dark, ThemeChoice::Slate, ThemeChoice::Smoke, ThemeChoice::Light, ThemeChoice::WarmLight];
        for (theme, code_theme) in themes.into_iter().chain(ThemeChoice::DARK_GREYS).flat_map(|theme| CodeTheme::ALL.map(|code| (theme, code))) {
            let look = LookChoices { theme, ..Default::default() };
            let tokens = DesignTokens::for_look(&look.clone().with_code_theme(false, code_theme).with_code_theme(true, code_theme), false);
            let red = |colour: Color| colour.r > colour.g && colour.r > colour.b;
            let green = |colour: Color| colour.g > colour.r && colour.g > colour.b;
            let (old_line, old_mark) = cell_washes(Cell::Changed, true, tokens);
            let (new_line, new_mark) = cell_washes(Cell::Changed, false, tokens);
            assert!(red(old_mark), "{theme:?} {code_theme:?}: the old side of a changed line");
            assert!(green(new_mark), "{theme:?} {code_theme:?}: the new side of a changed line");
            // One band whatever the change, so no code colour meets a red or a green behind it.
            assert_eq!(old_line, new_line, "{theme:?} {code_theme:?}");
            assert_eq!(old_line, tokens.change_band(), "{theme:?} {code_theme:?}");
            assert_eq!(cell_washes(Cell::Removed, false, tokens), (old_line, old_mark), "{theme:?}");
            assert_eq!(cell_washes(Cell::Added, true, tokens), (new_line, new_mark), "{theme:?}");
        }
    }

}
