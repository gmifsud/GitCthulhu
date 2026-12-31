//! The history of one file, or the reflog, drawn in the history pane in place of the filter bar and the graph.

use crate::app::{GitApp, HistoryColumn, Message};
use crate::commit_graph::ROW_HEIGHT;
use crate::context_menu::ContextTarget;
use crate::file_history::{FileHistory, FileHistoryMessage, HistoryOf, HistoryRow, FILE_HISTORY_SCROLL_ID};
use crate::history_index::{ColumnFit, Columns};
use crate::icons::Icon;
use crate::selection::{short_hash, Selection};
use crate::theme::DesignTokens;
use core_domain::HistoryColumnWidths;
use iced::widget::scrollable::{self, Direction, Scrollbar};
use iced::widget::text::Wrapping;
use iced::widget::{button, canvas, column, container, mouse_area, row, text, Space};
use iced::{Alignment, Background, Border, Element, Length, Shadow, Theme};

use super::chrome::{glyph, hairline, Reading};
use super::history::{
    author_cell, commit_style, description_cell, divider, hash_cell, header_cell, hover_tip, plain_cell, subject_of, widths_with_room,
    CELL_PAD, HEADER_HEIGHT, LIST_PAD_X, LIST_PAD_Y, OVERSCAN_PX,
};
use super::history_scrollbar::{HistoryScrollbar, ScrolledTo, BAR_WIDTH};

/// The height assumed until the list has said how tall it is.
const ASSUMED_HEIGHT: f32 = 1_200.0;
/// Most of the Description column the note about a rename may take.
const RENAME_SHARE: f32 = 0.5;
/// The part of the Description column that says what moved a branch, and the most it takes.
const MOVE_SHARE: f32 = 0.4;
const MOVE_WIDTH: f32 = 280.0;
const ON_NO_BRANCH: &str = "on no branch";
const HEAD_PADDING: [f32; 2] = [4.0, 8.0];

pub(super) fn file_history_pane<'a>(
    app: &'a GitApp,
    history: &'a FileHistory,
    selection: &Selection,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let selection = selection.clone();
    let rows = iced::widget::responsive(move |size| {
        table(app, history, &selection, size.width, tokens, reading.for_graph(&app.settings))
    });
    column![
        container(head(history, tokens, reading)).padding(HEAD_PADDING).width(Length::Fill),
        hairline(tokens),
        rows,
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// "History of Order.cs" or "Reflog of main" with a cross, and how far the reading has got.
fn head<'a>(history: &'a FileHistory, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let (title, about) = match &history.of {
        HistoryOf::File { path, .. } => (format!("History of {}", file_name(path)), path.as_str()),
        HistoryOf::Reflog { branch: Some(name) } => (format!("Reflog of {name}"), "Where this branch has been"),
        HistoryOf::Reflog { branch: None } => ("Reflog of this checkout".to_string(), "Where this checkout has been"),
    };
    let chip = button(
        row![
            text(title)
                .font(reading.font)
                .size(reading.size)
                .wrapping(Wrapping::None),
            glyph(Icon::Close, reading.size, tokens.text_secondary, &reading),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([4, 10])
    .on_press(Message::FileHistory(FileHistoryMessage::Close))
    .style(move |_theme, status| {
        let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(if hot { tokens.border } else { tokens.bg_app })),
            text_color: tokens.text_primary,
            border: Border { color: tokens.chip_border, width: 1.0, radius: tokens.radius.control.into() },
            shadow: Shadow::default(),
        }
    });
    let tip = format!("{about}\nBack to all commits (Esc)");
    row![hover_tip(chip.into(), tip, tokens, reading), muted(status_note(history), tokens, reading)]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
}

/// What stands beside the title.
fn status_note(history: &FileHistory) -> String {
    let (one, many, from) = match &history.of {
        HistoryOf::File { from, .. } => ("commit", "commits", from.as_deref()),
        HistoryOf::Reflog { .. } => ("entry", "entries", None),
    };
    let count = match history.rows.len() {
        1 => format!("1 {one}"),
        count => format!("{count} {many}"),
    };
    let since = from.map(|from| format!(" up to {}", short_hash(from))).unwrap_or_default();
    match (history.reading, history.rows.is_empty()) {
        (true, true) => "Reading…".to_string(),
        (true, false) => format!("{count}{since}, reading more…"),
        (false, _) => format!("{count}{since}"),
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn muted<'a>(note: String, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    text(note)
        .font(reading.font)
        .size(reading.size)
        .style(move |_| text::Style { color: Some(tokens.text_muted) })
        .into()
}

/// The graph's columns without Refs and Graph; Description takes what the others leave.
fn columns_for(app: &GitApp, space: f32, reading: Reading) -> Columns {
    let dragged =
        HistoryColumnWidths { refs: None, graph: None, description: None, ..widths_with_room(&app.settings.history_columns, reading) };
    let mut columns = Columns::for_space(space, ColumnFit { refs: 0.0, graph: 0.0 }, &dragged);
    columns.refs = 0.0;
    columns.graph = 0.0;
    columns
}

fn table<'a>(
    app: &'a GitApp,
    history: &'a FileHistory,
    selection: &Selection,
    width: f32,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let columns = columns_for(app, (width - BAR_WIDTH - LIST_PAD_X * 2.0).max(0.0), reading);
    let titles = container(line(
        header_cell(HistoryColumn::Description.title(reading.dates.zone), Length::Fixed(columns.description), tokens, reading),
        header_cell(HistoryColumn::Date.title(reading.dates.zone), Length::Fixed(columns.when), tokens, reading),
        header_cell(HistoryColumn::Author.title(reading.dates.zone), Length::Fixed(columns.author), tokens, reading),
        header_cell(HistoryColumn::Commit.title(reading.dates.zone), Length::Fixed(columns.hash), tokens, reading),
        HEADER_HEIGHT,
        tokens,
    ))
    .padding([0.0, LIST_PAD_X]);

    let height = if history.height > 0.0 { history.height } else { ASSUMED_HEIGHT };
    let (first, last) = history.window(OVERSCAN_PX, height);
    let mut rows = column![Space::with_height(Length::Fixed(first as f32 * ROW_HEIGHT))].width(Length::Fill);
    let picked = match selection {
        Selection::Commit { id } => history.place_of(id),
        _ => None,
    };
    for (at, line) in history.rows.iter().enumerate().take(last).skip(first) {
        let unpushed = app.session().state.unpushed.contains(&line.commit().id);
        rows = rows.push(commit_row(at, line, picked == Some(at), unpushed, columns, tokens, reading));
    }
    rows = rows.push(Space::with_height(Length::Fixed((history.rows.len() - last) as f32 * ROW_HEIGHT)));
    if let Some(error) = &history.error {
        rows = rows.push(muted(format!("The history could not be read: {error}"), tokens, reading));
    } else if history.rows.is_empty() && !history.reading {
        let nothing = match history.of {
            HistoryOf::File { .. } => "No commit changed this file under this name.",
            HistoryOf::Reflog { .. } => "Git has kept no entries here.",
        };
        rows = rows.push(muted(nothing.to_string(), tokens, reading));
    }

    let content = history.total() + LIST_PAD_Y * 2.0;
    let list = scrollable::Scrollable::with_direction(
        rows.padding([LIST_PAD_Y, LIST_PAD_X]),
        Direction::Vertical(Scrollbar::new().width(0).scroller_width(0)),
    )
    .id(scrollable::Id::new(FILE_HISTORY_SCROLL_ID))
    .width(Length::Fill)
    .height(Length::Fill)
    .on_scroll(|viewport| {
        Message::FileHistory(FileHistoryMessage::Scrolled {
            offset: viewport.absolute_offset().y,
            height: viewport.bounds().height,
        })
    });
    let on_scroll =
        |to: ScrolledTo| Message::FileHistory(FileHistoryMessage::ScrollTo { offset: to.offset, height: to.height });
    let bar = column![
        Space::with_height(Length::Fixed(HEADER_HEIGHT)),
        canvas(HistoryScrollbar { content, scroll: history.offset, tokens, on_scroll })
            .width(Length::Fixed(BAR_WIDTH))
            .height(Length::Fill),
    ]
    .width(Length::Fixed(BAR_WIDTH));
    container(row![column![titles, list].width(Length::Fill).height(Length::Fill), bar])
        .width(Length::Fill)
        .height(Length::Fill)
        .clip(true)
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_sidebar)),
            ..container::Style::default()
        })
        .into()
}

fn line<'a>(
    description: Element<'a, Message>,
    when: Element<'a, Message>,
    author: Element<'a, Message>,
    hash: Element<'a, Message>,
    height: f32,
    tokens: DesignTokens,
) -> Element<'a, Message> {
    row![description, divider(tokens), when, divider(tokens), author, divider(tokens), hash]
        .height(Length::Fixed(height))
        .align_y(Alignment::Center)
        .into()
}

fn commit_row<'a>(
    at: usize,
    row: &HistoryRow,
    selected: bool,
    unpushed: bool,
    columns: Columns,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let commit = row.commit();
    let subject = subject_of(&commit.message);
    let width = columns.description;
    let (about, when, tip) = match row {
        HistoryRow::File(row) => {
            let note = row.renamed_from.as_deref().map(|old| format!("renamed from {}", file_name(old)));
            let tip = row.renamed_from.as_ref().map(|old| format!("{old}\nbecame {}", row.path));
            (description(subject, note, tokens.accent_primary, width, tokens, reading), commit.timestamp, tip)
        }
        HistoryRow::Reflog(entry) => {
            let what = (width * MOVE_SHARE).min(MOVE_WIDTH);
            let mark = entry.on_no_branch.then(|| ON_NO_BRANCH.to_string());
            let about = row![
                description_cell(&entry.in_words(), what, tokens.text_primary, reading),
                description(subject, mark, tokens.vcs_conflicted, width - what, tokens, reading),
            ];
            (about.align_y(Alignment::Center).into(), entry.moved_at, None)
        }
    };
    let cells = line(
        about,
        plain_cell(&reading.dates().log_datetime(when), columns.when, tokens, reading),
        author_cell(&commit.author, columns.author, tokens, reading),
        hash_cell(short_hash(&commit.id), unpushed.then_some(crate::tracking::Flow::Outgoing), columns.hash, tokens, reading),
        ROW_HEIGHT,
        tokens,
    );
    let target =
        ContextTarget::Commit { id: commit.id.clone(), subject: subject.to_string(), parents: commit.parent_ids.len() };
    let body = mouse_area(
        button(cells)
            .width(Length::Fill)
            .padding(0)
            .on_press(Message::FileHistory(FileHistoryMessage::Pick(at)))
            .style(move |_theme, status| commit_style(tokens, status, selected, None)),
    )
    .on_right_press(Message::OpenContextMenu { target });
    match tip {
        Some(tip) => hover_tip(body.into(), tip, tokens, reading),
        None => body.into(),
    }
}

/// The subject, then a note such as "renamed from Orders.cs".
fn description<'a>(
    subject: &str,
    note: Option<String>,
    ink: iced::Color,
    width: f32,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let Some(note) = note else {
        return description_cell(subject, width, tokens.text_primary, reading);
    };
    let needed = crate::text_measure::room_for(&note, reading.font, reading.size) + CELL_PAD * 2.0;
    let room = needed.min(width * RENAME_SHARE);
    let shown = crate::text_measure::ellipsize(&note, reading.font, reading.size, room - CELL_PAD * 2.0);
    row![
        description_cell(subject, width - room, tokens.text_primary, reading),
        container(
            text(shown)
                .font(reading.font)
                .size(reading.size)
                .wrapping(Wrapping::None)
                .style(move |_| text::Style { color: Some(ink) }),
        )
        .width(Length::Fixed(room))
        .padding([0.0, CELL_PAD])
        .clip(true),
    ]
    .align_y(Alignment::Center)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_named_without_its_folders() {
        assert_eq!(file_name("src/Orders/Order.cs"), "Order.cs");
        assert_eq!(file_name("Order.cs"), "Order.cs");
    }
}
