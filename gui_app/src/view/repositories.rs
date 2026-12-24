//! The Repositories column: every repository opened in the app, one click from being opened
//! again. Pinned, it is a column of its own left of the Explorer. Unpinned, it folds to a rail
//! of initials, and the rail's top button shows the full list over the window.

use crate::app::{GitApp, Message, REPOSITORY_FILTER_ID};
use crate::context_menu::ContextTarget;
use crate::icons::Icon;
use crate::session::same_path;
use crate::sidebar::{landing_side, KindGroup, Landing, ListClick, ListDrag, ListId, RepositoryBlock, RepositoryRow, SidebarFold, SidebarModel};
use crate::theme::DesignTokens;
use core_domain::ListSort;
use iced::widget::{
    button, column, container, horizontal_space, mouse_area, row, scrollable, stack, text, text_input, Space,
};
use iced::{Alignment, Background, Border, Color, Element, Length, Shadow, Theme};

use super::chrome::{
    embedded_field_style, glyph, group_header_style, icon_button, one_line, one_line_height, quiet_button,
    section_header_band_style, section_header_style,
    Reading,
};
use super::history::{hover_tip_at, hover_tip_whole};
use super::sidebar_worktrees;
use super::hover_row::{hover_row, LANDING_HEIGHT};

/// Width of the folded rail.
pub(crate) const RAIL_WIDTH: f32 = 40.0;
pub(super) const TILE_SIZE: f32 = 24.0;
pub(super) const ROW_HEIGHT: f32 = 40.0;
/// The one left (and right) inset of the header, the filter and the rows.
pub(super) const INSET: f32 = 8.0;
/// The slot the grip sits in, so the badges line up.
pub(super) const GRIP_WIDTH: f32 = 12.0;
/// How much of its strength the grip keeps while the list cannot reorder.
pub(super) const DIMMED: f32 = 0.4;
/// The gap between rows, here and in the Worktrees section.
pub(super) const ROW_GAP: f32 = 2.0;
/// The padding over and under the rows of a list.
const LIST_PAD: f32 = 4.0;
/// The Repositories list is never squeezed below this many rows.
const MIN_LIST_ROWS: usize = 4;
/// Between the two panes of the column: the Repositories (or a workspace's rows) and the Worktrees.
const SECTION_GAP: f32 = 6.0;
/// What the Repositories header and filter take above the list, and the gap after its pane.
const SECTION_CHROME: f32 = 82.0 + SECTION_GAP;
/// How far a group's header is in from its section's.
const GROUP_INDENT: f32 = 6.0;
/// Left of a group's chevron, inside its button.
const GROUP_PAD: f32 = 2.0;
/// Between a group's guide line and its rows: little, as the line does the telling.
const GUIDE_GAP: f32 = 2.0;
/// What a workspace's name in the header leaves out of the column, besides the count: the band's
/// padding (16), the fold button's padding (16) and two gaps (12), the chevron (a glyph, `size`),
/// the two buttons beside it (a glyph and 10 of padding each, 8 between), and 4 to spare. It follows
/// the text size, as everything in it does.
fn header_fixed(reading: Reading) -> f32 {
    16.0 + 16.0 + 12.0 + reading.size + 2.0 * (reading.size + 1.0 + 10.0) + 8.0 + 4.0
}
/// What the filter box leaves out of a row's width besides its glyph: the sort button (its label
/// and 12 of padding), the box's own padding and edge (14, and 8 round the text), the gaps (8), and
/// 4 to spare.
fn filter_fixed(sort_label_width: f32) -> f32 {
    sort_label_width + 12.0 + 14.0 + 8.0 + 8.0 + 4.0
}
/// What an empty workspace says.
const EMPTY_SET: &str = "Nothing here yet. Add a repository or a worktree with +.";
/// What the Worktrees section takes when only its header shows.
const FOLDED_WORKTREES: f32 = 40.0;
/// What an open Worktrees section is never squeezed below: its header, a group's and one row.
const OPEN_WORKTREES: f32 = FOLDED_WORKTREES + 26.0 + ROW_HEIGHT + ROW_GAP;

/// The width inside a row's own padding, in a column as wide as it is drawn now.
pub(super) fn row_inner(app: &GitApp) -> f32 {
    app.shown_sidebar_width() - INSET * 2.0 - 12.0
}

/// Where a group's guide line is: under the middle of its chevron.
fn guide_at(reading: Reading) -> f32 {
    (GROUP_INDENT + GROUP_PAD + reading.size / 2.0).round()
}

/// How far a group's rows are in from the section's edge. Their text has that much less room.
pub(super) fn rows_indent(reading: Reading) -> f32 {
    guide_at(reading) + 1.0 + GUIDE_GAP
}

/// A group's rows, hung from a thin line under the group's chevron, so it is plain which header
/// they belong to and where the group ends.
pub(super) fn hung<'a>(rows: Element<'a, Message>, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let line = container(Space::new(Length::Fixed(1.0), Length::Fill))
        .style(move |_theme: &Theme| container::background(tokens.chip_border));
    // The rows come first, so they give the height and the line takes it. The whole is as high as
    // its rows: it is drawn in a list that scrolls.
    stack![
        container(rows).width(Length::Fill).padding(iced::Padding { left: rows_indent(reading), ..iced::Padding::ZERO }),
        row![Space::new(Length::Fixed(guide_at(reading)), Length::Shrink), line],
    ]
    .width(Length::Fill)
    .height(Length::Shrink)
    .into()
}

/// The strip at the right of the pinned column: drag it to size the column, double-click it for
/// the standard width. It lights under the pointer, and is the accent while it is held.
pub(super) fn edge<'a>(app: &'a GitApp, tokens: DesignTokens) -> Element<'a, Message> {
    if !app.settings.repositories_pinned {
        return Space::new(Length::Fixed(0.0), Length::Fill).into();
    }
    let held = app.sidebar_drag.is_some();
    let strip = container(Space::new(Length::Fixed(crate::layout::SIDEBAR_EDGE), Length::Fill)).style(
        move |_theme: &Theme| container::Style {
            background: held.then_some(Background::Color(tokens.accent_primary)),
            ..container::Style::default()
        },
    );
    mouse_area(hover_row(strip).fill(tokens.chip_border, 0.0).still(held))
        .on_press(Message::SidebarEdgePressed)
        .interaction(iced::mouse::Interaction::ResizingHorizontally)
        .into()
}

pub(super) fn repositories_column<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    if app.settings.repositories_pinned {
        return container(panel(app, tokens.border, tokens, reading))
            .width(Length::Fixed(app.shown_sidebar_width()))
            .height(Length::Fill)
            .into();
    }
    container(rail(app, tokens, reading))
        .width(Length::Fixed(RAIL_WIDTH))
        .height(Length::Fill)
        .style(move |_theme: &Theme| pane_style(tokens.border, tokens))
        .into()
}

/// One pane of the column (or the rail), with an edge of its own.
fn pane_style(edge: Color, tokens: DesignTokens) -> container::Style {
    container::Style {
        background: Some(Background::Color(tokens.bg_sidebar)),
        text_color: Some(tokens.text_secondary),
        border: Border { color: edge, width: 1.0, radius: tokens.radius.pane.into() },
        shadow: Shadow::default(),
    }
}

/// The list drawn over the window from the rail, while the column is unpinned.
/// A click anywhere outside it closes it.
pub(super) fn repositories_flyout<'a>(
    app: &'a GitApp,
    top: f32,
    tokens: DesignTokens,
    reading: Reading,
) -> Option<Element<'a, Message>> {
    if app.settings.repositories_pinned || !app.repositories_flyout {
        return None;
    }
    // Each pane has the accent edge; the card behind them fills the gap, so the window under it
    // does not show through.
    let card = container(panel(app, tokens.accent_primary, tokens, reading))
        .width(Length::Fixed(app.shown_sidebar_width()))
        .height(Length::Fill)
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_app)),
            border: Border { radius: tokens.radius.pane.into(), ..Border::default() },
            shadow: tokens.shadow.drawer,
            ..container::Style::default()
        });
    let outside = mouse_area(Space::new(Length::Fill, Length::Fill)).on_press(Message::ToggleRepositoriesFlyout);
    Some(
        column![
            Space::new(Length::Fill, Length::Fixed(top)),
            row![Space::new(Length::Fixed(RAIL_WIDTH), Length::Fill), card, outside].height(Length::Fill),
        ]
        .into(),
    )
}

/// How the Repositories list is sized against the Worktrees section below it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Share {
    /// Only the header shows.
    Header,
    /// This high, and the Worktrees section has the rest.
    Rows { height: f32 },
}

/// The height of a list of `rows` rows (at least one: an empty list says why it is empty) under
/// `headers` of group headers (their height and the gaps after them, as `headers_height` says).
fn list_height(rows: usize, headers: f32) -> f32 {
    // A list in groups has its headers to show when it has no row: no empty row is kept for a note.
    let rows = rows.max(usize::from(headers == 0.0)) as f32;
    rows * ROW_HEIGHT + (rows - 1.0).max(0.0) * ROW_GAP + headers + LIST_PAD * 2.0
}

/// What `groups` headers take: a line of the chevron and the title in the button's padding, and the
/// gap before the next.
fn headers_height(groups: usize, reading: Reading) -> f32 {
    let small = crate::appearance::step_down(reading.size, 2.0, 10.0);
    groups as f32 * (reading.size.max(one_line_height(small)) + 6.0 + ROW_GAP)
}

/// The list is as high as its rows, so no empty band is left under a short one. Beside an open
/// Worktrees section it is held to half the `column`, or to four rows where half is less. When
/// that section makes room, the list grows, but only as far as its rows need. Either way the
/// Worktrees header stays in the column, where it can be pressed.
fn share(repositories_folded: bool, worktrees_make_room: bool, rows: usize, headers: f32, column: f32) -> Share {
    if repositories_folded {
        return Share::Header;
    }
    // The window has not said how high it is yet.
    if column <= 0.0 {
        return Share::Rows { height: list_height(rows, headers) };
    }
    let most = if worktrees_make_room {
        column - SECTION_CHROME - FOLDED_WORKTREES
    } else {
        (column / 2.0 - SECTION_CHROME)
            .max(list_height(MIN_LIST_ROWS, 0.0))
            .min(column - SECTION_CHROME - OPEN_WORKTREES)
    };
    Share::Rows { height: list_height(rows, headers).min(most.max(0.0)) }
}

/// Whether the layout waits for the pointer to leave a Worktrees header that was just pressed
/// (`held`). Not when the section was opened and a long list would leave it no row to show:
/// the press would seem to have done nothing.
fn waits(held: bool, worktrees_folded: bool, rows: usize, headers: f32, column: f32) -> bool {
    held && (worktrees_folded || list_height(rows, headers) + SECTION_CHROME + OPEN_WORKTREES <= column)
}

/// How many rows and how many headers the first pane's list draws with no filter: a folded group
/// is its header alone.
fn drawn_counts(model: &SidebarModel) -> (usize, usize) {
    let kinds = &model.kind_groups;
    if model.repository_blocks.is_empty() {
        let folded: usize = kinds.iter().filter(|group| group.folded).map(|group| group.rows.len()).sum();
        return (model.repositories.len() - folded, kinds.len());
    }
    let in_folded_kind = |block: &RepositoryBlock| kinds.iter().any(|kind| kind.folded && kind.rows.contains(&block.rows.start));
    let blocks: Vec<&RepositoryBlock> = model.repository_blocks.iter().filter(|block| !in_folded_kind(block)).collect();
    let rows = blocks.iter().filter(|block| !block.folded).map(|block| block.rows.len()).sum();
    (rows, kinds.len() + blocks.len())
}

/// The column: two panes, each with the edge `edge`, one above the other.
fn panel<'a>(app: &'a GitApp, edge: Color, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let folds = &app.settings.sidebar.folds;
    // The window less the header above the column and the status bar under it.
    let column = app.window_size().height - super::HEADER_HEIGHT - super::status_bar::height(app);
    // Every repository counts, not those the filter lets through: typing moves nothing below.
    let (rows, headers) = drawn_counts(&app.sidebar);
    let headers = headers_height(headers, reading);
    let make_room = if waits(app.worktrees_header_held(), folds.worktrees_folded, rows, headers, column) {
        app.worktrees_make_room()
    } else {
        folds.worktrees_folded
    };
    let share = share(folds.repositories_folded, make_room, rows, headers, column);
    let repositories = repositories_section(app, share, tokens, reading);
    let worktrees = sidebar_worktrees::worktrees_section(app, tokens, reading);
    // Each section scrolls on its own: the repositories are sized, the worktrees take the rest.
    let style = move |_theme: &Theme| pane_style(edge, tokens);
    column![
        container(repositories).width(Length::Fill).style(style),
        container(worktrees).width(Length::Fill).height(Length::Fill).style(style),
    ]
    .spacing(SECTION_GAP)
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// The pointer over a list while a row is held: the grabbing hand once the row is carried off
/// its place. Until then it is a press like any other, and most end as a click.
pub(super) fn drag_pointer(drag: Option<&ListDrag>) -> iced::mouse::Interaction {
    if drag.is_some_and(|drag| drag.moved) {
        iced::mouse::Interaction::Grabbing
    } else {
        iced::mouse::Interaction::Pointer
    }
}

/// Which of the column's two levels a header is of.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Level {
    /// REPOSITORIES, a workspace, WORKTREES: white on a band.
    Section,
    /// A group of rows inside a section: no band, and quieter words.
    Group,
}

/// A section's or a group's header in a column `column` wide: the chevron, `title`, and `count` in
/// muted. A press folds it.
#[allow(clippy::too_many_arguments)]
pub(super) fn fold_toggle<'a>(
    title: String,
    count: String,
    folded: bool,
    fold: SidebarFold,
    level: Level,
    column: f32,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    fold_toggle_with(title, count, folded, Message::SidebarFoldToggled(fold), level, column, tokens, reading)
}

/// [`fold_toggle`] for any message: a kind's group folds with its own.
#[allow(clippy::too_many_arguments)]
fn fold_toggle_with<'a>(
    title: String,
    count: String,
    folded: bool,
    press: Message,
    level: Level,
    column: f32,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let small = crate::appearance::step_down(reading.size, 2.0, 10.0);
    let (ink, pad) = match level {
        Level::Section => (tokens.text_primary, 8.0),
        Level::Group => (tokens.text_secondary, GROUP_PAD),
    };
    button(
        row![
            glyph(Icon::fold(!folded), reading.size, tokens.text_muted, &reading),
            container(
                text(title)
                    .font(crate::appearance::weighted(reading.font, iced::font::Weight::Semibold))
                    .size(small)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .style(move |_| text::Style { color: Some(ink) }),
            )
            .max_width(column - 90.0)
            .clip(true),
            text(count).font(reading.font).size(small).style(move |_| text::Style { color: Some(tokens.text_muted) }),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([3.0, pad])
    .width(Length::Fill)
    .on_press(press)
    .style(move |_theme, status| match level {
        Level::Section => section_header_style(tokens, status),
        Level::Group => group_header_style(tokens, status),
    })
    .into()
}

fn repositories_section<'a>(app: &'a GitApp, share: Share, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let pinned = app.settings.repositories_pinned;
    let small = crate::appearance::step_down(reading.size, 2.0, 10.0);
    let folded = app.settings.sidebar.folds.repositories_folded;
    // The band folds the list; the buttons beside it keep their own presses.
    let picked = app.sidebar.picked_set.as_ref();
    let count = match picked {
        Some(_) => app.sidebar.repositories.len(),
        None => app.settings.recent_repositories.len(),
    };
    // A workspace's name stands where "REPOSITORIES" does, cut to the room the band leaves it.
    let title = match picked {
        Some((_, name)) => crate::text_measure::ellipsize(
            &name.to_uppercase(),
            crate::appearance::weighted(reading.font, iced::font::Weight::Semibold),
            small,
            app.shown_sidebar_width() - header_fixed(reading) - crate::text_measure::width(&count.to_string(), reading.font, small),
        ),
        None => "REPOSITORIES".to_string(),
    };
    // A name cut to fit is read whole in a tip.
    let cut_name = picked.filter(|(_, name)| title != name.to_uppercase()).map(|(_, name)| name.clone());
    let toggle = fold_toggle(
        title,
        count.to_string(),
        folded,
        SidebarFold::Repositories,
        Level::Section,
        app.shown_sidebar_width(),
        tokens,
        reading,
    );
    let toggle = match cut_name {
        Some(name) if !app.pointer_is_carrying() && app.context_menu.is_none() => {
            hover_tip_whole(toggle, name, iced::widget::tooltip::Position::Bottom, tokens, reading)
        }
        _ => toggle,
    };
    let band = container(
        row![
            toggle,
            // Under a workspace the + adds to it; under All it opens a repository, as before.
            icon_button(
                Icon::Add,
                match picked {
                    Some((_, name)) => format!("Add to {name}…"),
                    None => "Open a repository…".to_string(),
                },
                "repositories-open",
                app.tip_ready("repositories-open"),
                match picked {
                    Some((id, _)) => Message::AskAddToSet(*id),
                    None => Message::ChooseRepositoryFolder,
                },
                !app.opening,
                false,
                tokens,
                reading,
            ),
            icon_button(
                if pinned { Icon::Pinned } else { Icon::Pin },
                if pinned { "Unpin: fold to a rail" } else { "Pin as a column" },
                "repositories-pin",
                app.tip_ready("repositories-pin"),
                Message::ToggleRepositoriesPinned,
                true,
                pinned,
                tokens,
                reading,
            ),
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    )
    .style(move |_theme| section_header_band_style(tokens));
    // Folded, the pane is the header alone, with as much under it as over it.
    let under = if folded { 6.0 } else { 0.0 };
    let header = container(band).padding(iced::Padding { top: 6.0, right: INSET, bottom: under, left: INSET });
    if folded {
        return column![header].width(Length::Fill).into();
    }

    let by_name = app.settings.sidebar.repository_sort == ListSort::Name;
    let sort_label = if by_name { "A–Z" } else { "Manual" };
    let hint = match picked {
        Some((_, name)) => crate::text_measure::ellipsize(
            &format!("Filter {name}"),
            reading.font,
            reading.size,
            row_inner(app)
                - filter_fixed(crate::text_measure::width(sort_label, reading.font, reading.size))
                - reading.size,
        ),
        None => "Filter repositories".to_string(),
    };
    let filter = container(
        row![
            glyph(Icon::Search, reading.size, tokens.text_muted, &reading),
            text_input(&hint, &app.repository_filter)
                .id(text_input::Id::new(REPOSITORY_FILTER_ID))
                .font(reading.font)
                .size(reading.size)
                .padding([3, 4])
                .on_input(Message::RepositoryFilterChanged)
                .style(embedded_field_style(tokens)),
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([0, 6])
    .style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(tokens.bg_app)),
        border: Border {
            color: tokens.chip_border,
            width: 1.0,
            radius: tokens.radius.control.into(),
        },
        ..container::Style::default()
    });
    let controls = row![
        filter,
        // The face says the order in force; the menu it opens lists Manual, A–Z and Group by kind.
        quiet_button(
            sort_label,
            Message::OpenContextMenu { target: ContextTarget::RepositoriesView },
            true,
            tokens,
            reading,
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center);

    let in_set = picked.map(|(id, _)| *id);
    let shown = match in_set {
        Some(_) => visible_set_rows(&app.sidebar.repositories, &app.repository_filter),
        None => visible_repositories(&app.sidebar.repositories, &app.repository_filter),
    };
    let mut list =
        column![].spacing(ROW_GAP).padding(iced::Padding { top: LIST_PAD, right: INSET, bottom: LIST_PAD, left: INSET });
    if shown.is_empty() {
        list = list.push(
            text(if in_set.is_some() && app.sidebar.repositories.is_empty() {
                EMPTY_SET
            } else if app.sidebar.repositories.is_empty() {
                "Repositories you open appear here."
            } else {
                "No repository matches."
            })
            .font(reading.font)
            .size(small)
            .style(move |_| text::Style { color: Some(tokens.text_muted) }),
        );
    }
    let list_id = in_set.map_or(ListId::Repositories, ListId::Set);
    let draggable = app.can_drag(list_id);
    // A drag only counts here while the list can reorder: with a filter typed or A–Z chosen a
    // press must only ever open.
    let drag = app.list_drag.as_ref().filter(|drag| drag.list == list_id && draggable);
    // The landing line needs the whole order, not the filtered one (only while a drag is on).
    let order: Vec<&str> = match (drag.is_some(), in_set) {
        (false, _) => Vec::new(),
        (true, Some(_)) => app.sidebar.repositories.iter().map(|row| row.path.as_str()).collect(),
        (true, None) => app.settings.recent_repositories.iter().map(String::as_str).collect(),
    };
    let groups = visible_groups(&app.sidebar.repositories, &app.sidebar.kind_groups, &app.repository_filter, in_set.is_some());
    // A workspace's rows are of several repositories, so they are always under their repository's
    // name, as the strip's tabs are: two worktrees on `main` are told apart.
    let block = |set: u32, block: &'a RepositoryBlock, indent: f32| -> Option<Element<'a, Message>> {
        let rows = visible_set_rows(&app.sidebar.repositories[block.rows.clone()], &app.repository_filter);
        if rows.is_empty() {
            return None;
        }
        let folded = block.folded && app.repository_filter.trim().is_empty();
        let mut drawn = column![group_header(fold_toggle_with(
            block.label.clone(),
            rows.len().to_string(),
            folded,
            Message::SetRepositoryFoldToggled { set, repository: block.repository.clone() },
            Level::Group,
            app.shown_sidebar_width() - indent,
            tokens,
            reading,
        ))]
        .spacing(ROW_GAP)
        .width(Length::Fill);
        if !folded {
            let mut inside = column![].spacing(ROW_GAP).width(Length::Fill);
            for repository in rows {
                let landing = drag.and_then(|drag| landing_side(&order, drag, &repository.path));
                inside = inside.push(repository_row(app, repository, drag, landing, draggable, indent + rows_indent(reading), tokens, reading));
            }
            drawn = drawn.push(hung(inside.into(), tokens, reading));
        }
        Some(drawn.into())
    };
    if let (Some(set), true) = (in_set, app.sidebar.kind_groups.is_empty()) {
        for repository in app.sidebar.repository_blocks.iter().filter_map(|one| block(set, one, 0.0)) {
            list = list.push(repository);
        }
    } else if !app.sidebar.kind_groups.is_empty() {
        // In groups: each group's header, and its rows unless it is folded. A group with nothing
        // left after the filter is not drawn; while the filter has text every group is drawn open.
        // A kind split by organisation folds each of its groups on its own.
        for (group, rows) in groups {
            let folded = drawn_folded(group, &app.repository_filter);
            let toggle = match in_set {
                Some(set) => Message::SetGroupFoldToggled { set, kind: group.kind, org: group.org.clone() },
                None if group.split => Message::OrgFoldToggled { kind: group.kind, org: group.org.clone() },
                None => Message::KindFoldToggled(group.kind),
            };
            list = list.push(group_header(fold_toggle_with(
                group.label.clone(),
                rows.len().to_string(),
                folded,
                toggle,
                Level::Group,
                app.shown_sidebar_width(),
                tokens,
                reading,
            )));
            if folded {
                continue;
            }
            let mut inside = column![].spacing(ROW_GAP).width(Length::Fill);
            if let Some(set) = in_set {
                let own = app.sidebar.repository_blocks.iter().filter(|block| group.rows.contains(&block.rows.start));
                for repository in own.filter_map(|one| block(set, one, rows_indent(reading))) {
                    inside = inside.push(repository);
                }
            } else {
                for repository in rows {
                    let landing = drag.and_then(|drag| landing_side(&order, drag, &repository.path));
                    inside = inside.push(repository_row(app, repository, drag, landing, draggable, rows_indent(reading), tokens, reading));
                }
            }
            list = list.push(hung(inside.into(), tokens, reading));
        }
    } else {
        for repository in shown {
            let landing = drag.and_then(|drag| landing_side(&order, drag, &repository.path));
            list = list.push(repository_row(app, repository, drag, landing, draggable, 0.0, tokens, reading));
        }
    }
    // Leaving the list while dragging means "not here": letting go then drops nothing.
    let list: Element<'a, Message> = if drag.is_some() {
        mouse_area(list)
            .on_exit(Message::ListDragLeft)
            .interaction(drag_pointer(drag))
            .into()
    } else {
        list.into()
    };

    let height = match share {
        Share::Rows { height } => Length::Fixed(height),
        Share::Header => Length::Shrink,
    };
    column![
        header,
        container(controls).padding(iced::Padding { top: 0.0, right: INSET, bottom: 0.0, left: INSET }),
        scrollable(list).height(height),
    ]
    .spacing(6)
    .width(Length::Fill)
    .into()
}

/// A group's header, in from its section's.
pub(super) fn group_header<'a>(toggle: Element<'a, Message>) -> Element<'a, Message> {
    container(toggle).width(Length::Fill).padding(iced::Padding { left: GROUP_INDENT, ..iced::Padding::ZERO }).into()
}

/// `content` with `tip` under it on hover, unless the pointer is carrying something or a menu is on.
pub(super) fn tipped<'a>(
    app: &GitApp,
    content: Element<'a, Message>,
    tip: String,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    if app.pointer_is_carrying() || app.context_menu.is_some() {
        content
    } else {
        hover_tip_at(content, tip, iced::widget::tooltip::Position::Bottom, tokens, reading)
    }
}

/// One repository: a grip, a badge, its name over its branch, and the worktree count. The `×`
/// shows only under the pointer. Press anywhere to open it, or to drag it when the list can reorder.
/// `indent` is how far the row is in from the list's edge.
#[allow(clippy::too_many_arguments)]
fn repository_row<'a>(
    app: &'a GitApp,
    repository: &'a RepositoryRow,
    drag: Option<&ListDrag>,
    landing: Option<Landing>,
    draggable: bool,
    indent: f32,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let small = crate::appearance::step_down(reading.size, 2.0, 10.0);
    let current = repository.current;
    let dragging = drag.is_some();
    let carried = drag.is_some_and(|drag| same_path(&drag.item, &repository.path));
    // A worktree that is gone is drawn muted, as a missing pin is, and does nothing when clicked.
    let missing = repository.missing;
    let in_set = app.sidebar.picked_set.as_ref().map(|(id, _)| *id);
    let list_id = in_set.map_or(ListId::Repositories, ListId::Set);
    let name_ink = if carried || missing {
        tokens.text_muted
    } else if current {
        tokens.accent_primary
    } else {
        tokens.text_primary
    };

    let path = repository.tip.clone();
    // What the grip, the badge and the gaps leave for the two lines of text.
    let room = row_inner(app) - indent - GRIP_WIDTH - 6.0 - TILE_SIZE - 8.0;
    let count_room = if repository.worktrees > 1 {
        4.0 + small + 2.0 + crate::text_measure::width(&repository.worktrees.to_string(), reading.font, small)
    } else {
        0.0
    };
    let second_line = if missing {
        cut_line("missing", reading.font, small, tokens.text_muted, room)
    } else {
        cut_line(&repository.second_line, reading.mono, crate::appearance::step_down(reading.mono_size, 2.0, 10.0), tokens.text_muted, room - count_room)
    };
    let mut second =
        row![tipped(app, second_line, path.clone(), tokens, reading)].spacing(4).align_y(Alignment::Center);
    if repository.worktrees > 1 {
        let count = row![
            glyph(Icon::Worktree, small, tokens.text_muted, &reading),
            text(repository.worktrees.to_string()).font(reading.font).size(small).style(move |_| text::Style {
                color: Some(tokens.text_muted),
            }),
        ]
        .spacing(2)
        .align_y(Alignment::Center);
        second = second.push(tipped(app, count.into(), format!("{} worktrees", repository.worktrees), tokens, reading));
    }
    // The path tip is on the badge and on each line, one beside the other: the count has a tip of
    // its own, and a tip is never nested inside another.
    let name_font =
        if current { crate::appearance::weighted(reading.font, iced::font::Weight::Semibold) } else { reading.font };
    let name_line = cut_line(&repository.name, name_font, reading.size, name_ink, room);
    let labels = column![tipped(app, name_line, path.clone(), tokens, reading), second].width(Length::Fill);

    // What the grip says when it cannot be used: the sort's reason wins over the filter's.
    let grip_tip = if draggable {
        "Drag to reorder"
    } else if app.settings.sidebar.repository_sort == ListSort::Name {
        "Sorted A–Z: switch to Manual to reorder"
    } else {
        "Clear the filter to reorder"
    };
    let grip_ink = if draggable {
        tokens.text_muted
    } else {
        Color { a: tokens.text_muted.a * DIMMED, ..tokens.text_muted }
    };
    let grip = tipped(app, grip_slot(grip_ink, small, &reading), grip_tip.to_string(), tokens, reading);

    let rest = row![
        tipped(app, badge(&repository.badge, current, carried || missing, tokens, reading), path, tokens, reading),
        labels
    ]
    .spacing(8)
    .width(Length::Fill)
    .height(Length::Fill)
    .align_y(Alignment::Center);
    let base = container(row![grip, rest].spacing(6).height(Length::Fill).align_y(Alignment::Center))
        .width(Length::Fill)
        .height(Length::Fixed(ROW_HEIGHT))
        .padding([0, 6])
        .style(move |_theme: &Theme| container::Style {
            background: current.then_some(Background::Color(tokens.bg_raised)),
            border: Border {
                color: if current { tokens.accent_primary } else { Color::TRANSPARENT },
                width: if current { 1.0 } else { 0.0 },
                radius: tokens.radius.item.into(),
            },
            ..container::Style::default()
        });

    // Under the pointer: a brighter grip over the one at rest, and the `×`: it forgets a repository
    // (never the open one), or takes a row out of its workspace (the outlined one too).
    let mut layer = row![].width(Length::Fill).height(Length::Fill).padding([0, 6]).align_y(Alignment::Start);
    layer = layer.push(if draggable {
        grip_slot(tokens.text_secondary, small, &reading)
    } else {
        Space::new(Length::Fixed(GRIP_WIDTH), Length::Shrink).into()
    });
    layer = layer.push(horizontal_space());
    if !current || in_set.is_some() {
        // On the name's line: the count is at the right of the line below.
        let cross = match in_set {
            Some(set) => Message::RemoveFromSet { set, folder: repository.path.clone() },
            None => Message::ForgetRepository(repository.path.clone()),
        };
        layer = layer.push(over_text(
            Line::Name,
            button(glyph(Icon::Close, small, tokens.text_muted, &reading))
                .padding([2, 4])
                .on_press(cross)
                .style(move |_theme, status| {
                    let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
                    button::Style {
                        background: Some(Background::Color(if hot { tokens.border } else { Color::TRANSPARENT })),
                        text_color: tokens.text_muted,
                        border: Border {
                            radius: tokens.radius.control.into(),
                            ..Border::default()
                        },
                        shadow: Shadow::default(),
                    }
                }),
            tokens,
            reading,
        ));
    }
    let mut lit = hover_row(base).hover(layer).still(app.pointer_is_carrying()).landing(landing, tokens.accent_primary, ROW_GAP, LANDING_HEIGHT);
    if !current {
        lit = lit.fill(tokens.bg_raised, tokens.radius.item);
    }

    // The whole row is the handle: press to open, or to drag when the list can reorder. The
    // open repository's row still starts a drag, but a click on it does nothing. A workspace's
    // rows have a menu of their own: the repository menu's Forget is for the Repositories list.
    let mut area = mouse_area(lit);
    let set_name = app.sidebar.picked_set.as_ref().map(|(_, name)| name);
    area = area.on_right_press(Message::OpenContextMenu {
        target: match (in_set, set_name) {
            (Some(set), Some(set_name)) => ContextTarget::SetRow {
                set,
                set_name: set_name.clone(),
                item: core_domain::WorkingSetItem::new(&repository.repository, &repository.path),
            },
            _ => ContextTarget::Repository { path: repository.path.clone(), current },
        },
    });
    let click = if in_set.is_some() { ListClick::OpenSetRow } else { ListClick::OpenRepository };
    let opens = !current && !missing && !app.opening;
    if draggable {
        area = area.on_press(Message::ListPressed { list: list_id, item: repository.path.clone(), click });
    } else if opens {
        area = area.on_press(match in_set {
            Some(_) => Message::SetRowClicked { folder: repository.path.clone() },
            None => Message::OpenRepository(repository.path.clone()),
        });
    }
    // Rows report the pointer entering only while a drag is on: never a message per move.
    if dragging {
        area = area.on_enter(Message::ListDragOver(repository.path.clone()));
    } else if opens {
        // A click opens it. Not the grab hand, which Windows shows as a move arrow.
        area = area.interaction(iced::mouse::Interaction::Pointer);
    }
    area.into()
}

/// One line of a row's text, `room` wide: whole when it fits, else ended with "…" (its tip has
/// the whole). The cell still clips, for a font whose measure is a little out.
pub(super) fn cut_line<'a>(value: &str, font: iced::Font, size: f32, ink: Color, room: f32) -> Element<'a, Message> {
    one_line(
        text(crate::text_measure::ellipsize(value, font, size, room))
            .font(font)
            .size(size)
            .wrapping(iced::widget::text::Wrapping::None)
            .style(move |_| text::Style { color: Some(ink) }),
        size,
        Length::Fill,
    )
}

/// Which of a row's two lines a button of its hover layer sits on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Line {
    Name,
    Second,
}

/// A button of a row's hover layer, at the right of one of the row's two lines, on a patch of
/// the row's own fill: the end of a long text under it is covered, not written over.
pub(super) fn over_text<'a>(
    line: Line,
    content: impl Into<Element<'a, Message>>,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let name = one_line_height(reading.size);
    let second = one_line_height(crate::appearance::step_down(reading.mono_size, 2.0, 10.0));
    // The two lines are centred in the row, so what is over the first is also under the second.
    let edge = ((ROW_HEIGHT - name - second) / 2.0).max(0.0);
    let patch = container(content).padding(iced::Padding { left: 4.0, ..iced::Padding::ZERO }).style(
        move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_raised)),
            ..container::Style::default()
        },
    );
    // Held to a line by its place, not by a height: an icon given a hair less than it needs is
    // not drawn at all.
    let (side, padding) = match line {
        Line::Name => (Alignment::Start, iced::Padding { top: edge + 2.0, ..iced::Padding::ZERO }),
        Line::Second => (Alignment::End, iced::Padding { bottom: edge.max(1.0), ..iced::Padding::ZERO }),
    };
    container(patch).height(Length::Fill).align_y(side).padding(padding).into()
}

/// The grip's place at the left of a row: a fixed slot, so the badges line up.
pub(super) fn grip_slot<'a>(ink: Color, size: f32, reading: &Reading) -> Element<'a, Message> {
    container(glyph(Icon::Gripper, size + 1.0, ink, reading))
        .width(Length::Fixed(GRIP_WIDTH))
        .height(Length::Fill)
        .center_x(Length::Fixed(GRIP_WIDTH))
        .center_y(Length::Fill)
        .into()
}

/// The folded rail: a button that shows the list, then one badge per repository.
fn rail<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let mut tiles = column![icon_button(
        Icon::Repo,
        "Repositories",
        "repositories-rail",
        app.tip_ready("repositories-rail"),
        Message::ToggleRepositoriesFlyout,
        true,
        app.repositories_flyout,
        tokens,
        reading,
    )]
    .spacing(6)
    .padding([8, 0])
    .align_x(Alignment::Center)
    .width(Length::Fill);
    let in_set = app.sidebar.picked_set.is_some();
    for repository in &app.sidebar.repositories {
        let opens = !repository.current && !repository.missing && !app.opening;
        let message = if in_set {
            Message::SetRowClicked { folder: repository.path.clone() }
        } else {
            Message::OpenRepository(repository.path.clone())
        };
        tiles = tiles.push(
            button(badge(&repository.badge, repository.current, repository.missing, tokens, reading))
                .padding(0)
                .on_press_maybe(opens.then_some(message))
                .style(|_theme, _status| button::Style::default()),
        );
    }
    scrollable(tiles).height(Length::Fill).into()
}

/// A square with the repository's two letters. The open one is filled with the accent, in dark
/// letters; the one being carried is all muted.
pub(super) fn badge<'a>(letters: &str, current: bool, carried: bool, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    tile(letters, current, carried, TILE_SIZE, tokens.radius.tile.into(), tokens, reading)
}

/// [`badge`] with a side and corners of its own.
pub(super) fn tile<'a>(
    letters: &str,
    current: bool,
    carried: bool,
    side: f32,
    radius: iced::border::Radius,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let ink = if carried {
        tokens.text_muted
    } else if current {
        tokens.on_accent
    } else {
        tokens.text_primary
    };
    let fill = if carried {
        Color { a: tokens.text_muted.a * 0.25, ..tokens.text_muted }
    } else if current {
        tokens.accent_primary
    } else {
        tokens.chip
    };
    container(
        text(letters.to_string())
            .font(crate::appearance::weighted(reading.font, iced::font::Weight::Bold))
            .size(crate::appearance::step_down(reading.size, 2.0, 9.0))
            .style(move |_| text::Style { color: Some(ink) }),
    )
    .width(Length::Fixed(side))
    .height(Length::Fixed(side))
    .center_x(Length::Fixed(side))
    .center_y(Length::Fixed(side))
    .style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(fill)),
        border: Border {
            color: if current && !carried { tokens.accent_primary } else { tokens.chip_border },
            width: 1.0,
            radius,
        },
        ..container::Style::default()
    })
    .into()
}

/// The rows whose path contains every typed term, ignoring case.
pub(super) fn visible_repositories<'a>(rows: &'a [RepositoryRow], filter: &str) -> Vec<&'a RepositoryRow> {
    let terms: Vec<String> = filter.split_whitespace().map(|term| term.to_lowercase().replace('\\', "/")).collect();
    if terms.is_empty() {
        return rows.iter().collect();
    }
    rows.iter()
        .filter(|row| {
            let lower = row.path.to_lowercase().replace('\\', "/");
            terms.iter().all(|term| lower.contains(term.as_str()))
        })
        .collect()
}

/// Each group with the rows of it that the filter lets through, as it filters the list without
/// groups (a workspace's, with `in_set`, by more than the path); a group with none is left out.
pub(super) fn visible_groups<'a>(
    rows: &'a [RepositoryRow],
    groups: &'a [KindGroup],
    filter: &str,
    in_set: bool,
) -> Vec<(&'a KindGroup, Vec<&'a RepositoryRow>)> {
    let visible = if in_set { visible_set_rows } else { visible_repositories };
    groups
        .iter()
        .map(|group| (group, visible(&rows[group.rows.clone()], filter)))
        .filter(|(_, shown)| !shown.is_empty())
        .collect()
}

/// Whether a kind group is drawn folded: as saved, but never while the filter has a term, so what
/// it found shows under the header. The saved fold is not touched: clearing the filter brings it back.
pub(super) fn drawn_folded(group: &KindGroup, filter: &str) -> bool {
    group.folded && filter.split_whitespace().next().is_none()
}

/// The rows of a workspace whose name shown, folder, branch or repository contains every typed term,
/// ignoring case. The tip holds the folder and, when it is known, the branch.
pub(super) fn visible_set_rows<'a>(rows: &'a [RepositoryRow], filter: &str) -> Vec<&'a RepositoryRow> {
    let terms: Vec<String> = filter.split_whitespace().map(|term| term.to_lowercase().replace('\\', "/")).collect();
    if terms.is_empty() {
        return rows.iter().collect();
    }
    rows.iter()
        .filter(|row| {
            let lower = format!("{}\n{}\n{}\n{}", row.name, row.path, row.tip, row.repository).to_lowercase().replace('\\', "/");
            terms.iter().all(|term| lower.contains(term.as_str()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::RepoKind;

    fn rows(paths: &[&str]) -> Vec<RepositoryRow> {
        paths
            .iter()
            .map(|path| RepositoryRow {
                path: path.to_string(),
                name: String::new(),
                badge: String::new(),
                second_line: String::new(),
                tip: String::new(),
                worktrees: 0,
                current: false,
                repository: path.to_string(),
                is_worktree: false,
                missing: false,
                kind: RepoKind::Other,
            })
            .collect()
    }

    #[test]
    fn the_filter_hides_empty_groups() {
        let mut listed = rows(&[r"D:\Repos\ISL\ISL-Backend", r"D:\Repos\Backend", r"D:\Repos\Frontend", r"D:\Repos\plain"]);
        for (row, kind) in listed.iter_mut().zip([RepoKind::Backend, RepoKind::Backend, RepoKind::Frontend, RepoKind::Other]) {
            row.kind = kind;
        }
        let group = |kind: RepoKind, rows: std::ops::Range<usize>, folded: bool| KindGroup {
            kind,
            org: None,
            split: false,
            label: kind.label().to_uppercase(),
            rows,
            folded,
        };
        let groups = vec![
            group(RepoKind::Backend, 0..2, false),
            group(RepoKind::Frontend, 2..3, true),
            group(RepoKind::Other, 3..4, false),
        ];
        let seen = |filter: &str| -> Vec<(RepoKind, usize)> {
            visible_groups(&listed, &groups, filter, false).iter().map(|(group, rows)| (group.kind, rows.len())).collect()
        };

        assert_eq!(seen(""), [(RepoKind::Backend, 2), (RepoKind::Frontend, 1), (RepoKind::Other, 1)]);
        assert_eq!(seen("backend"), [(RepoKind::Backend, 2)], "the others have nothing left and are not drawn");
        assert_eq!(seen("isl"), [(RepoKind::Backend, 1)], "a count is of what is shown");
        assert_eq!(seen("front"), [(RepoKind::Frontend, 1)], "a folded group still matches: it is drawn open");
        assert!(seen("nothing").is_empty());

        // A workspace's rows are found by the name shown too, grouped or not.
        listed[3].name = "Docs".to_string();
        assert!(visible_groups(&listed, &groups, "docs", false).is_empty());
        assert_eq!(visible_groups(&listed, &groups, "docs", true).len(), 1);
    }

    /// Typing "back" with Backend folded shows Backend's two rows under its header; the fold is
    /// still saved, and comes back when the filter is cleared.
    #[test]
    fn a_filter_draws_a_folded_group_open_and_keeps_its_fold() {
        let mut app = crate::app::tests::catalogued_app();
        app.settings.recent_repositories =
            [r"D:\Repos\Backend", r"D:\Repos\ISL\ISL-Backend", r"D:\Repos\Frontend"].map(str::to_string).to_vec();
        // No organisation for ISL-Backend either: one Backend group, not split.
        app.settings.sidebar.choose_org(r"D:\Repos\ISL\ISL-Backend", Some(None));
        let _ = app.update(Message::KindFoldToggled(RepoKind::Backend));
        let _ = app.update(Message::RepositoryFilterChanged("back".to_string()));

        let groups = visible_groups(&app.sidebar.repositories, &app.sidebar.kind_groups, &app.repository_filter, false);
        let (backend, rows) = groups.iter().find(|(group, _)| group.kind == RepoKind::Backend).expect("Backend matches");
        assert_eq!(rows.len(), 2);
        assert!(!drawn_folded(backend, &app.repository_filter), "drawn open: what the filter found shows");
        assert_eq!(app.settings.sidebar.folded_kinds, [RepoKind::Backend], "the fold is still saved");

        let _ = app.update(Message::RepositoryFilterChanged(String::new()));
        let backend = app.sidebar.kind_groups.iter().find(|group| group.kind == RepoKind::Backend).expect("Backend");
        assert!(drawn_folded(backend, &app.repository_filter), "the filter cleared, it is folded again");
        assert!(drawn_folded(backend, "   "), "a blank filter finds nothing to show");
    }

    /// Only drawing it shows a pane that cannot be laid out: a list that fills what it scrolls in.
    #[test]
    fn the_column_draws_with_its_groups_open_and_as_a_flyout() {
        let mut app = crate::app::tests::catalogued_app();
        app.settings.repositories_pinned = true;
        app.settings.recent_repositories = [r"D:\Repos\Backend", r"D:\Repos\Frontend"].map(str::to_string).to_vec();
        app.settings.sidebar.folds.other_open = true;
        app.rebuild_sidebar();
        assert!(!app.sidebar.kind_groups.is_empty() && app.sidebar.open().next().is_some(), "groups in both panes");
        let _ = app.view();
        app.settings.repositories_pinned = false;
        app.repositories_flyout = true;
        let _ = app.view();
    }

    #[test]
    fn a_folded_repository_or_kind_is_its_header_alone() {
        use core_domain::{SetColour, SetIcon, WorkingSetItem};
        const BACK: &str = r"D:\Repos\Backend";
        const FRONT: &str = r"D:\Repos\Frontend";
        let mut app = crate::app::tests::catalogued_app();
        app.settings.repositories_pinned = true;
        app.settings.recent_repositories = [BACK, FRONT].map(str::to_string).to_vec();
        let id = app.settings.sidebar.create_set("QISL", SetColour::Violet, SetIcon::Bolt).expect("a free name");
        for item in [WorkingSetItem::new(BACK, BACK), WorkingSetItem::new(BACK, r"D:\wt\b\main"), WorkingSetItem::new(FRONT, r"D:\wt\f\main")] {
            app.settings.sidebar.add_to_set(id, item);
        }
        app.settings.sidebar.pick_set(Some(id));
        let mut counts = |change: &dyn Fn(&mut core_domain::SidebarSettings)| {
            change(&mut app.settings.sidebar);
            app.rebuild_sidebar();
            let _ = app.view();
            drawn_counts(&app.sidebar)
        };
        assert_eq!(counts(&|_| {}), (3, 2), "two repositories");
        assert_eq!(counts(&|sidebar| { sidebar.toggle_set_repository_fold(id, BACK); }), (1, 2));
        assert_eq!(counts(&|sidebar| { sidebar.toggle_set_grouping(id); }), (1, 4), "and their two kinds");
        assert_eq!(counts(&|sidebar| { sidebar.toggle_set_fold(id, RepoKind::Frontend, None); }), (0, 3), "a folded kind hides its repository");
    }

    fn paths<'a>(found: &[&'a RepositoryRow]) -> Vec<&'a str> {
        found.iter().map(|row| row.path.as_str()).collect()
    }

    #[test]
    fn the_worktrees_header_stays_put_when_folded_if_the_repositories_fit() {
        // Two rows, four, then as many as half the column holds: folding changes nothing above.
        for rows in [2, 4, 6] {
            assert_eq!(share(false, true, rows, 0.0, 776.0), share(false, false, rows, 0.0, 776.0), "{rows} rows");
        }
    }

    #[test]
    fn a_short_list_leaves_no_empty_band() {
        assert_eq!(share(false, false, 2, 0.0, 776.0), Share::Rows { height: 2.0 * 40.0 + 2.0 + 8.0 });
        assert_eq!(share(false, false, 0, 0.0, 776.0), Share::Rows { height: 40.0 + 8.0 }, "room for the note in an empty list");
    }

    #[test]
    fn a_long_list_is_held_to_half_the_column_until_the_worktrees_make_room() {
        let half = 776.0 / 2.0 - SECTION_CHROME;
        assert_eq!(share(false, false, 11, 0.0, 776.0), Share::Rows { height: half });
        // Making room, the list takes what its rows need and the header follows them.
        assert_eq!(share(false, true, 11, 0.0, 776.0), Share::Rows { height: 11.0 * 40.0 + 10.0 * 2.0 + 8.0 });
        // More rows than the column holds: the header is still there to press.
        assert_eq!(share(false, true, 40, 0.0, 776.0), Share::Rows { height: 776.0 - SECTION_CHROME - FOLDED_WORKTREES });
    }

    #[test]
    fn four_repositories_show_in_a_low_window_but_never_at_the_cost_of_the_worktrees_header() {
        let four = 4.0 * 40.0 + 3.0 * 2.0 + 8.0;
        assert_eq!(share(false, false, 11, 0.0, 480.0), Share::Rows { height: four });
        for column in [300.0, 200.0, 100.0, 1.0] {
            for room in [false, true] {
                let Share::Rows { height } = share(false, room, 11, 0.0, column) else { panic!("rows") };
                assert!(height >= 0.0 && (height == 0.0 || height + SECTION_CHROME + FOLDED_WORKTREES <= column), "{column}");
            }
        }
        assert_eq!(share(true, false, 11, 0.0, 776.0), Share::Header);
    }

    #[test]
    fn an_unfolded_section_is_never_left_without_a_row() {
        // Pressed open again, the section waits for the pointer to leave before the list gives
        // way, but only while that leaves it a row: otherwise the press seems to do nothing.
        assert!(waits(true, false, 11, 0.0, 776.0));
        assert!(!waits(true, false, 14, 0.0, 776.0));
        // A folded section needs no row, and one that is not held does not wait.
        assert!(waits(true, true, 14, 0.0, 776.0));
        assert!(!waits(false, false, 2, 0.0, 776.0));
    }

    #[test]
    fn the_list_has_its_height_before_the_window_says_how_high_it_is() {
        assert_eq!(share(false, false, 3, 0.0, -95.0), Share::Rows { height: list_height(3, 0.0) });
    }

    #[test]
    fn the_filter_takes_either_separator() {
        let listed = rows(&[r"D:\Repos\ISL\ISL-Backend", "D:/Repos/wt/docs"]);
        assert_eq!(paths(&visible_repositories(&listed, r"wt\docs")), ["D:/Repos/wt/docs"]);
        assert_eq!(paths(&visible_repositories(&listed, "repos/isl")), [r"D:\Repos\ISL\ISL-Backend"]);
    }

    #[test]
    fn a_sets_filter_matches_name_branch_and_folder() {
        let mut listed = rows(&[r"D:\Repos\ISL\ISL-Backend\wt", r"D:\Repos\GitCthulhu"]);
        listed[0].name = "CIM Backend".to_string();
        listed[0].tip = "D:\\Repos\\ISL\\ISL-Backend\\wt\nfeature/eyesel".to_string();
        listed[1].name = "GitCthulhu".to_string();
        let found = |filter: &str| paths(&visible_set_rows(&listed, filter));

        assert_eq!(found(""), vec![r"D:\Repos\ISL\ISL-Backend\wt", r"D:\Repos\GitCthulhu"]);
        assert_eq!(found("cim"), vec![r"D:\Repos\ISL\ISL-Backend\wt"], "the name he gave it");
        assert_eq!(found("EYESEL"), vec![r"D:\Repos\ISL\ISL-Backend\wt"], "the branch, ignoring case");
        assert_eq!(found("repos/isl"), vec![r"D:\Repos\ISL\ISL-Backend\wt"], "the folder, either separator");
        assert_eq!(found("cim eyesel"), vec![r"D:\Repos\ISL\ISL-Backend\wt"], "every term, in any of them");
        assert_eq!(found("cthulhu"), vec![r"D:\Repos\GitCthulhu"]);
        assert!(found("nothing").is_empty());
    }

    #[test]
    fn the_repositories_filter_is_unchanged() {
        // Under All a row is found by its path alone, as before workspaces: not by a name or a branch.
        let mut listed = rows(&[r"D:\Repos\ISL-Backend"]);
        listed[0].name = "CIM Backend".to_string();
        listed[0].tip = "D:\\Repos\\ISL-Backend\nfeature/eyesel".to_string();
        assert!(visible_repositories(&listed, "cim").is_empty());
        assert!(visible_repositories(&listed, "eyesel").is_empty());
        assert_eq!(paths(&visible_repositories(&listed, "isl-back")), [r"D:\Repos\ISL-Backend"]);
    }

    #[test]
    fn the_filter_matches_every_term_anywhere_in_the_path() {
        let rows = rows(&[r"D:\Repos\ISL-Backend", r"D:\Repos\GitCthulhu"]);
        assert_eq!(paths(&visible_repositories(&rows, "")), vec![r"D:\Repos\ISL-Backend", r"D:\Repos\GitCthulhu"]);
        assert_eq!(paths(&visible_repositories(&rows, "repos isl")), vec![r"D:\Repos\ISL-Backend"]);
        assert!(visible_repositories(&rows, "nothing").is_empty());
    }
}
