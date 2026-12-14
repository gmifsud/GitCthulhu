//! The Repositories column: every repository opened in the app, one click from being opened
//! again. Pinned, it is a column of its own left of the Explorer. Unpinned, it folds to a rail
//! of initials, and the rail's top button shows the full list over the window.

use crate::app::{GitApp, Message, REPOSITORY_FILTER_ID};
use crate::context_menu::ContextTarget;
use crate::icons::Icon;
use crate::session::same_path;
use crate::sidebar::{landing_side, Landing, ListClick, ListDrag, ListId, RepositoryRow, SidebarFold};
use crate::theme::DesignTokens;
use core_domain::ListSort;
use iced::widget::{
    button, column, container, horizontal_space, mouse_area, row, scrollable, stack, text, text_input, Space,
};
use iced::{alignment, Alignment, Background, Border, Color, Element, Length, Shadow, Theme};

use super::chrome::{
    embedded_field_style, glyph, icon_button, one_line, quiet_button, section_header_band_style, section_header_style,
    Reading,
};
use super::history::hover_tip_at;
use super::sidebar_worktrees;
use super::hover_row::hover_row;

/// Width of the pinned column and of the flyout.
pub(super) const COLUMN_WIDTH: f32 = 236.0;
/// Width of the folded rail.
pub(super) const RAIL_WIDTH: f32 = 40.0;
pub(super) const TILE_SIZE: f32 = 24.0;
pub(super) const ROW_HEIGHT: f32 = 40.0;
/// The one left (and right) inset of the header, the filter and the rows.
pub(super) const INSET: f32 = 8.0;
/// The slot the grip sits in, so the badges line up.
pub(super) const GRIP_WIDTH: f32 = 12.0;
/// How much of its strength the grip keeps while the list cannot reorder.
pub(super) const DIMMED: f32 = 0.4;
/// The landing line's height; its ends are round.
const LANDING_HEIGHT: f32 = 6.0;
/// The status bar under the column, and the rows' gap, for sizing the two sections.
const STATUS_BAR: f32 = 24.0;
const ROW_GAP: f32 = 2.0;
/// The Repositories list never shows fewer rows than this while the Worktrees section is open.
const MIN_LIST_ROWS: f32 = 4.0;
/// What the Repositories header and filter take above the list.
const SECTION_CHROME: f32 = 82.0;

pub(super) fn repositories_column<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let body = if app.settings.repositories_pinned {
        container(panel(app, tokens, reading)).width(Length::Fixed(COLUMN_WIDTH))
    } else {
        container(rail(app, tokens, reading)).width(Length::Fixed(RAIL_WIDTH))
    };
    body.height(Length::Fill)
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_sidebar)),
            text_color: Some(tokens.text_secondary),
            border: Border {
                color: tokens.border,
                width: 1.0,
                radius: tokens.radius.pane.into(),
            },
            shadow: Shadow::default(),
        })
        .into()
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
    let card = container(panel(app, tokens, reading))
        .width(Length::Fixed(COLUMN_WIDTH))
        .height(Length::Fill)
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_sidebar)),
            text_color: Some(tokens.text_secondary),
            border: Border {
                color: tokens.accent_primary,
                width: 1.0,
                radius: tokens.radius.pane.into(),
            },
            shadow: tokens.shadow.drawer,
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
#[derive(Clone, Copy)]
enum Share {
    /// Only the header shows.
    Header,
    /// All the height there is.
    Fill,
    /// As tall as its rows, at least four and at most this much.
    Rows { most: f32 },
}

fn panel<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let folds = &app.settings.sidebar.folds;
    let share = if folds.repositories_folded {
        Share::Header
    } else if folds.worktrees_folded {
        Share::Fill
    } else {
        // Half of the column: the window less the header above it and the status bar under it.
        let column = app.window_size().height - super::HEADER_HEIGHT - STATUS_BAR;
        Share::Rows { most: if column > 0.0 { column / 2.0 - SECTION_CHROME } else { f32::MAX } }
    };
    let repositories = repositories_section(app, share, tokens, reading);
    let worktrees = sidebar_worktrees::worktrees_section(app, tokens, reading);
    // Each section scrolls on its own: the one that is not sized by its rows takes the rest.
    let (top, bottom) = match share {
        Share::Header => (Length::Shrink, Length::Fill),
        Share::Fill => (Length::Fill, Length::Shrink),
        Share::Rows { .. } => (Length::Shrink, Length::Fill),
    };
    column![container(repositories).width(Length::Fill).height(top), container(worktrees).width(Length::Fill).height(bottom)]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// A section's or a group's header: the chevron, `title` and `count` in muted. A press folds it.
pub(super) fn fold_toggle<'a>(
    title: String,
    count: String,
    folded: bool,
    fold: SidebarFold,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let small = crate::appearance::step_down(reading.size, 2.0, 10.0);
    button(
        row![
            glyph(Icon::fold(!folded), reading.size, tokens.text_muted, &reading),
            container(
                text(title)
                    .font(crate::appearance::weighted(reading.font, iced::font::Weight::Semibold))
                    .size(small)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .style(move |_| text::Style { color: Some(tokens.text_muted) }),
            )
            .max_width(COLUMN_WIDTH - 90.0)
            .clip(true),
            text(count).font(reading.font).size(small).style(move |_| text::Style { color: Some(tokens.text_muted) }),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([3, 8])
    .width(Length::Fill)
    .on_press(Message::SidebarFoldToggled(fold))
    .style(move |_theme, status| section_header_style(tokens, status))
    .into()
}

fn repositories_section<'a>(app: &'a GitApp, share: Share, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let pinned = app.settings.repositories_pinned;
    let small = crate::appearance::step_down(reading.size, 2.0, 10.0);
    let folded = app.settings.sidebar.folds.repositories_folded;
    // The band folds the list; the buttons beside it keep their own presses.
    let toggle = fold_toggle(
        "REPOSITORIES".to_string(),
        app.settings.recent_repositories.len().to_string(),
        folded,
        SidebarFold::Repositories,
        tokens,
        reading,
    );
    let band = container(
        row![
            toggle,
            icon_button(
                Icon::Add,
                "Open a repository…",
                "repositories-open",
                app.tip_ready("repositories-open"),
                Message::ChooseRepositoryFolder,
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
    let header = container(band).padding(iced::Padding { top: 6.0, right: INSET, bottom: 0.0, left: INSET });
    if folded {
        return column![header].width(Length::Fill).into();
    }

    let filter = container(
        row![
            glyph(Icon::Search, reading.size, tokens.text_muted, &reading),
            text_input("Filter repositories", &app.repository_filter)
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
    let by_name = app.settings.sidebar.repository_sort == ListSort::Name;
    let controls = row![
        filter,
        quiet_button(if by_name { "A–Z" } else { "Manual" }, Message::RepositorySortToggled, true, tokens, reading),
    ]
    .spacing(4)
    .align_y(Alignment::Center);

    let shown = visible_repositories(&app.sidebar.repositories, &app.repository_filter);
    let rows_shown = shown.len();
    let mut list = column![].spacing(2).padding(iced::Padding { top: 4.0, right: INSET, bottom: 4.0, left: INSET });
    if shown.is_empty() {
        list = list.push(
            text(if app.settings.recent_repositories.is_empty() {
                "Repositories you open appear here."
            } else {
                "No repository matches."
            })
            .font(reading.font)
            .size(small)
            .style(move |_| text::Style { color: Some(tokens.text_muted) }),
        );
    }
    let draggable = app.can_drag(ListId::Repositories);
    // A drag only counts here while the list can reorder: with a filter typed or A–Z chosen a
    // press must only ever open.
    let drag = app.list_drag.as_ref().filter(|drag| drag.list == ListId::Repositories && draggable);
    // The landing line needs the whole order, not the filtered one (only while a drag is on).
    let order: Vec<&str> = if drag.is_some() {
        app.settings.recent_repositories.iter().map(String::as_str).collect()
    } else {
        Vec::new()
    };
    for repository in shown {
        let landing = drag.and_then(|drag| landing_side(&order, drag, &repository.path));
        list = list.push(repository_row(app, repository, drag, landing, draggable, tokens, reading));
    }
    // Leaving the list while dragging means "not here": letting go then drops nothing.
    let list: Element<'a, Message> = if drag.is_some() {
        mouse_area(list)
            .on_exit(Message::ListDragLeft)
            .interaction(iced::mouse::Interaction::Grabbing)
            .into()
    } else {
        list.into()
    };

    let height = match share {
        Share::Rows { most } => {
            let rows = rows_shown as f32;
            let natural = rows * ROW_HEIGHT + (rows - 1.0).max(0.0) * ROW_GAP + 8.0;
            let least = MIN_LIST_ROWS * ROW_HEIGHT + (MIN_LIST_ROWS - 1.0) * ROW_GAP + 8.0;
            Length::Fixed(natural.max(least).min(most))
        }
        Share::Fill | Share::Header => Length::Fill,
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

/// `content` with `tip` under it on hover, unless a drag or a menu is on.
pub(super) fn tipped<'a>(
    app: &GitApp,
    content: Element<'a, Message>,
    tip: String,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    if app.list_drag.is_some() || app.context_menu.is_some() {
        content
    } else {
        hover_tip_at(content, tip, iced::widget::tooltip::Position::Bottom, tokens, reading)
    }
}

/// One repository: a grip, a badge, its name over its branch, and the worktree count. The `×`
/// shows only under the pointer. Press anywhere to open it, or to drag it when the list can reorder.
fn repository_row<'a>(
    app: &'a GitApp,
    repository: &'a RepositoryRow,
    drag: Option<&ListDrag>,
    landing: Option<Landing>,
    draggable: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let small = crate::appearance::step_down(reading.size, 2.0, 10.0);
    let current = repository.current;
    let dragging = drag.is_some();
    let carried = drag.is_some_and(|drag| same_path(&drag.item, &repository.path));
    let name_ink = if carried {
        tokens.text_muted
    } else if current {
        tokens.accent_primary
    } else {
        tokens.text_primary
    };

    let mut second = row![one_line(
        text(repository.second_line.as_str())
            .font(reading.mono)
            .size(small)
            .wrapping(iced::widget::text::Wrapping::None)
            .style(move |_| text::Style { color: Some(tokens.text_muted) }),
        small,
        Length::Fill,
    )]
    .spacing(4)
    .align_y(Alignment::Center);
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
    // The path tip covers the badge and the name line only: the count has a tip of its own, and
    // a tip is never nested inside another.
    let name_line = one_line(
            text(repository.name.as_str())
                .font(if current {
                    crate::appearance::weighted(reading.font, iced::font::Weight::Semibold)
                } else {
                    reading.font
                })
                .size(reading.size)
                .wrapping(iced::widget::text::Wrapping::None)
                .style(move |_| text::Style { color: Some(name_ink) }),
            reading.size,
            Length::Fill,
        );
    let labels = column![tipped(app, name_line, repository.path.clone(), tokens, reading), second].width(Length::Fill);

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
        tipped(app, badge(&repository.badge, current, carried, tokens, reading), repository.path.clone(), tokens, reading),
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

    // Under the pointer: a brighter grip over the one at rest, and the `×` (never on the open one).
    let mut layer = row![].width(Length::Fill).height(Length::Fill).padding([0, 6]).align_y(Alignment::Start);
    layer = layer.push(if draggable {
        grip_slot(tokens.text_secondary, small, &reading)
    } else {
        Space::new(Length::Fixed(GRIP_WIDTH), Length::Shrink).into()
    });
    layer = layer.push(horizontal_space());
    if !current {
        layer = layer.push(
            container(
                button(glyph(Icon::Close, small, tokens.text_muted, &reading))
                    .padding([2, 4])
                    .on_press(Message::ForgetRepository(repository.path.clone()))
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
            )
            // On the name's line: the count is at the right of the line below.
            .padding(iced::Padding { top: 4.0, ..iced::Padding::ZERO }),
        );
    }
    let mut lit = hover_row(base).hover(layer).still(dragging);
    if !current {
        lit = lit.fill(tokens.bg_raised, tokens.radius.item);
    }

    // The whole row is the handle: press to open, or to drag when the list can reorder. The
    // open repository's row still starts a drag, but a click on it does nothing.
    let mut area = mouse_area(lit).on_right_press(Message::OpenContextMenu {
        target: ContextTarget::Repository { path: repository.path.clone(), current },
    });
    if draggable {
        area = area.on_press(Message::ListPressed {
            list: ListId::Repositories,
            item: repository.path.clone(),
            click: ListClick::OpenRepository,
        });
    } else if !current && !app.opening {
        area = area.on_press(Message::OpenRepository(repository.path.clone()));
    }
    // Rows report the pointer entering only while a drag is on: never a message per move.
    if dragging {
        area = area.on_enter(Message::ListDragOver(repository.path.clone()));
    } else if draggable {
        area = area.interaction(iced::mouse::Interaction::Grab);
    } else if !current && !app.opening {
        area = area.interaction(iced::mouse::Interaction::Pointer);
    }

    match landing {
        // Over the row, not between rows, so the rows never move under the pointer.
        Some(side) => stack![
            area,
            container(drop_rule(tokens))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_y(if side == Landing::Before { alignment::Vertical::Top } else { alignment::Vertical::Bottom }),
        ]
        .into(),
        None => area.into(),
    }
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

/// The line drawn where a dropped repository will go: 6 px high, round ended.
pub(super) fn drop_rule<'a>(tokens: DesignTokens) -> Element<'a, Message> {
    container(Space::new(Length::Fill, Length::Fixed(LANDING_HEIGHT)))
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.accent_primary)),
            border: Border { radius: (LANDING_HEIGHT / 2.0).into(), ..Border::default() },
            ..container::Style::default()
        })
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
    for repository in &app.sidebar.repositories {
        tiles = tiles.push(
            button(badge(&repository.badge, repository.current, false, tokens, reading))
                .padding(0)
                .on_press_maybe((!repository.current && !app.opening).then(|| Message::OpenRepository(repository.path.clone())))
                .style(|_theme, _status| button::Style::default()),
        );
    }
    scrollable(tiles).height(Length::Fill).into()
}

/// A square with the repository's two letters. The open one is filled with the accent, in dark
/// letters; the one being carried is all muted.
pub(super) fn badge<'a>(letters: &str, current: bool, carried: bool, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let ink = if carried {
        tokens.text_muted
    } else if current {
        Color::BLACK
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
    .width(Length::Fixed(TILE_SIZE))
    .height(Length::Fixed(TILE_SIZE))
    .center_x(Length::Fixed(TILE_SIZE))
    .center_y(Length::Fixed(TILE_SIZE))
    .style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(fill)),
        border: Border {
            color: if current && !carried { tokens.accent_primary } else { tokens.chip_border },
            width: 1.0,
            radius: tokens.radius.tile.into(),
        },
        ..container::Style::default()
    })
    .into()
}

/// The rows whose path contains every typed term, ignoring case.
pub(super) fn visible_repositories<'a>(rows: &'a [RepositoryRow], filter: &str) -> Vec<&'a RepositoryRow> {
    let terms: Vec<String> = filter.split_whitespace().map(str::to_lowercase).collect();
    if terms.is_empty() {
        return rows.iter().collect();
    }
    rows.iter()
        .filter(|row| {
            let lower = row.path.to_lowercase();
            terms.iter().all(|term| lower.contains(term.as_str()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(paths: &[&str]) -> Vec<RepositoryRow> {
        paths
            .iter()
            .map(|path| RepositoryRow {
                path: path.to_string(),
                name: String::new(),
                badge: String::new(),
                second_line: String::new(),
                worktrees: 0,
                current: false,
            })
            .collect()
    }

    fn paths<'a>(found: &[&'a RepositoryRow]) -> Vec<&'a str> {
        found.iter().map(|row| row.path.as_str()).collect()
    }

    #[test]
    fn the_filter_matches_every_term_anywhere_in_the_path() {
        let rows = rows(&[r"D:\Repos\ISL-Backend", r"D:\Repos\GitCthulhu"]);
        assert_eq!(paths(&visible_repositories(&rows, "")), vec![r"D:\Repos\ISL-Backend", r"D:\Repos\GitCthulhu"]);
        assert_eq!(paths(&visible_repositories(&rows, "repos isl")), vec![r"D:\Repos\ISL-Backend"]);
        assert!(visible_repositories(&rows, "nothing").is_empty());
    }
}
