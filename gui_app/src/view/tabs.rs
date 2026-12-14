//! The tab strip: one tab per open worktree session, and nothing else.
//!
//! `×` closes the session only; the worktree on disk is never touched from here.
//! `+` lists the catalogue entries that are not open yet.

use crate::app::{GitApp, Message};
use crate::session::{basename, same_path, shown_path, WorktreeSession};
use crate::icons::Icon;
use crate::sidebar::{landing_side, Landing, ListClick, ListDrag, ListId, TabFacts, DETACHED};
use crate::theme::DesignTokens;
use iced::widget::button::Status;
use iced::widget::text::Wrapping;
use iced::widget::scrollable::{Direction, Scrollbar};
use iced::widget::{button, column, container, mouse_area, row, scrollable, stack, text, tooltip, Space};
use iced::{alignment, Alignment, Background, Border, Color, Element, Length, Padding, Shadow, Theme};

use super::chrome::{glyph, hairline, Reading};
use super::hover_row::hover_row;

const PICKER_MAX_HEIGHT: f32 = 200.0;
/// The width of the line that shows where a dropped tab will land.
const LANDING_WIDTH: f32 = 6.0;
/// Room under the tabs for the sideways scroll bar (4 px) and a gap above it (2 px).
const BAR_ROOM: f32 = 6.0;

pub(super) fn tab_strip<'a>(
    app: &'a GitApp,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    // A drag counts here only while the worktrees can reorder.
    let drag = app.list_drag.as_ref().filter(|drag| drag.list == ListId::Worktrees && app.can_drag(ListId::Worktrees));
    // The landing line needs the whole order, and is worked out only while a drag is on.
    let order: Vec<&str> = if drag.is_some() {
        app.worktree_catalogue.iter().map(|entry| entry.path.as_str()).collect()
    } else {
        Vec::new()
    };
    let mut strip = row![].align_y(Alignment::Center).spacing(4);
    // What each tab shows besides its name is worked out once per message, in the model.
    for (index, (session, facts)) in app.sessions.iter().zip(&app.sidebar.tabs).enumerate() {
        let landing = drag.and_then(|drag| landing_side(&order, drag, &session.path));
        strip = strip.push(tab(app, index, session, facts, drag, landing, tokens, reading));
    }
    strip = strip.push(add_button(app.tab_picker_open, tokens, reading));
    // Leaving the strip while dragging means "not here": letting go then drops nothing.
    let strip: Element<'a, Message> = if drag.is_some() {
        mouse_area(strip).on_exit(Message::ListDragLeft).interaction(super::repositories::drag_pointer(drag)).into()
    } else {
        strip.into()
    };

    // Full-width chrome bar; tabs stay content-sized chips on the left, and what the window
    // is working on is named on the right, where it never moves the tabs or the panes.
    // More tabs than fit scroll sideways. Squeezed instead, a tab wrapped its name one letter
    // per line, and that height took the whole window from the workspace.
    //
    // The bar is not given a `spacing`: iced reads that as "reserve the bar's place and draw it
    // whether or not the content overflows" (audit W5). Without it the bar is drawn only when
    // the tabs are wider than the strip, over the strip's own bottom padding, which is where the
    // reserved place used to be.
    let tabs = scrollable(container(strip).padding(Padding { bottom: BAR_ROOM, ..Padding::ZERO }))
        .direction(Direction::Horizontal(Scrollbar::new().width(4).scroller_width(4)))
        .width(Length::Fill);
    let mut top = row![tabs].align_y(Alignment::Center).spacing(12);
    if let Some(label) = app.busy_label() {
        top = top.push(busy_chip(label, tokens, reading));
    }
    let mut bar = column![container(top)
        .padding(Padding { top: 6.0, right: 8.0, bottom: 0.0, left: 8.0 })
        .width(Length::Fill)];
    if app.tab_picker_open {
        bar = bar.push(hairline(tokens));
        bar = bar.push(picker(app, tokens, reading));
    }
    bar = bar.push(hairline(tokens));

    container(bar)
        .width(Length::Fill)
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_chrome)),
            text_color: Some(tokens.text_primary),
            border: Border::default(),
            shadow: Shadow::default(),
        })
        .into()
}

/// One tab. The worktree mark and branch are in the worktree's colour, as in the Explorer and
/// the history; the accent border alone says which tab is active. The whole tab, but its `×`, is
/// the handle: press to select it, or to drag it when the worktrees can reorder.
#[allow(clippy::too_many_arguments)]
fn tab<'a>(
    app: &'a GitApp,
    index: usize,
    session: &'a WorktreeSession,
    facts: &'a TabFacts,
    drag: Option<&ListDrag>,
    landing: Option<Landing>,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let active = index == app.active;
    let dragging = drag.is_some();
    let carried = drag.is_some_and(|drag| same_path(&drag.item, &session.path));
    let colour = facts.colour;
    // The last tab stays, and a tab with a job running has nowhere to land its finish.
    let can_close = app.sessions.len() > 1 && !session.state.loading;
    let branch = facts.branch.clone();
    let ink = if carried {
        tokens.text_muted
    } else if active {
        tokens.text_primary
    } else {
        tokens.text_secondary
    };
    let branch_ink = if carried { tokens.text_muted } else { colour };

    let label = column![
        text(basename(&session.path).to_string())
            .font(reading.font)
            .size(reading.size)
            .wrapping(Wrapping::None)
            .style(move |_| text::Style { color: Some(ink) }),
        text(branch)
            .font(reading.font)
            .size(crate::appearance::step_down(reading.size, 2.0, 10.0))
            .wrapping(Wrapping::None)
            .style(move |_| text::Style { color: Some(branch_ink) }),
    ]
    .spacing(1);
    let label = row![glyph(Icon::Worktree, crate::appearance::step_down(reading.size, 2.0, 9.0), colour, &reading), label]
        .spacing(6)
        .align_y(Alignment::Center);

    let close = button(glyph(
        Icon::Close,
        reading.size,
        if can_close {
            tokens.text_secondary
        } else {
            tokens.text_muted
        },
        &reading,
    ))
    .padding([2, 6])
    .on_press_maybe(can_close.then_some(Message::CloseWorktreeTab(index)))
    .style(move |_theme, status| {
        let hot = can_close && matches!(status, Status::Hovered | Status::Pressed);
        iced::widget::button::Style {
            background: Some(Background::Color(if hot {
                tokens.border
            } else {
                Color::TRANSPARENT
            })),
            text_color: tokens.text_secondary,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: tokens.radius.row.into(),
            },
            shadow: Shadow::default(),
        }
    });

    // The border is drawn over the fills: the resting fill below the row, the lit one in it.
    let body = container(row![label, close].spacing(6).align_y(Alignment::Center))
        .padding([5, 8])
        .style(move |_theme: &Theme| container::Style {
            border: Border {
                color: if active { tokens.accent_primary } else { tokens.chip_border },
                width: 1.0,
                radius: tokens.radius.tab.into(),
            },
            ..container::Style::default()
        });
    let mut lit = hover_row(body).still(app.pointer_is_carrying());
    if !active {
        lit = lit.fill(tokens.bg_raised, tokens.radius.tab);
    }
    let shade = if active { tokens.bg_raised } else { tokens.bg_sidebar };
    let cell = container(lit).style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(shade)),
        border: Border { radius: tokens.radius.tab.into(), ..Border::default() },
        ..container::Style::default()
    });

    // The worktree's menu on a right-click (copy its path or branch, open its folder…); a press
    // selects the tab, or holds it for a drag.
    let target = crate::context_menu::ContextTarget::Worktree {
        path: session.path.clone(),
        branch: Some(facts.branch.clone()).filter(|name| name != DETACHED).unwrap_or_default(),
        is_main: facts.is_default,
        repository: app.repository_root().unwrap_or_default(),
        marks: crate::context_menu::WorktreeMarks { pinned: facts.pinned, hidden: facts.hidden, ..Default::default() },
    };
    let draggable = app.can_drag(ListId::Worktrees);
    let mut area = mouse_area(cell).on_right_press(Message::OpenContextMenu { target });
    area = if draggable {
        area.on_press(Message::ListPressed {
            list: ListId::Worktrees,
            item: session.path.clone(),
            click: ListClick::SelectTab,
        })
    } else {
        area.on_press(Message::SelectWorktreeTab(index))
    };
    // Tabs report the pointer entering only while a drag is on: never a message per move.
    if dragging {
        area = area.on_enter(Message::ListDragOver(session.path.clone()));
    } else {
        // A click selects it. Windows has no open hand: the grab cursor shows there as the
        // four-way move arrow.
        area = area.interaction(iced::mouse::Interaction::Pointer);
    }

    let cell: Element<'a, Message> = match landing {
        // Over the tab's edge, not between tabs, so no tab moves under the pointer. The stack
        // keeps the tab's own size: the line is laid out inside it.
        Some(side) => stack![
            area,
            container(upright_rule(tokens)).width(Length::Fill).height(Length::Fill).align_x(
                if side == Landing::Before { alignment::Horizontal::Left } else { alignment::Horizontal::Right }
            ),
        ]
        .width(Length::Shrink)
        .height(Length::Shrink)
        .into(),
        None => area.into(),
    };
    if !shows_tip(app) {
        return cell;
    }
    tooltip(
        cell,
        container(
            text(tooltip_text(session, facts))
                .font(reading.mono)
                .size(crate::appearance::step_down(reading.size, 1.0, 10.0)),
        )
        .padding([4, 8])
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_app)),
            text_color: Some(tokens.text_primary),
            border: Border {
                color: tokens.border,
                width: 1.0,
                radius: tokens.radius.tooltip.into(),
            },
            shadow: Shadow::default(),
        }),
        tooltip::Position::Bottom,
    )
    .into()
}

/// The line drawn where a dropped tab will go: 6 px wide, round ended, as tall as the tab.
fn upright_rule<'a>(tokens: DesignTokens) -> Element<'a, Message> {
    container(Space::new(Length::Fixed(LANDING_WIDTH), Length::Fill))
        .height(Length::Fill)
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.accent_primary)),
            border: Border { radius: (LANDING_WIDTH / 2.0).into(), ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

/// Whether a tab shows its hover tip: not while a menu is open (the tip covered it, audit W3)
/// and not while the pointer is carrying a row or the sidebar's edge.
pub(super) fn shows_tip(app: &GitApp) -> bool {
    app.context_menu.is_none() && !app.pointer_is_carrying()
}

/// What the window is working on, in words: "Opening worktree feature-x…".
fn busy_chip<'a>(label: String, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let size = crate::appearance::step_down(reading.size, 1.0, 11.0);
    container(
        row![
            glyph(Icon::Refresh, size, tokens.accent_primary, &reading),
            text(label)
                .font(reading.font)
                .size(size)
                .wrapping(Wrapping::None)
                .style(move |_| text::Style { color: Some(tokens.text_primary) }),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([4, 10])
    .style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(tokens.bg_raised)),
        text_color: Some(tokens.text_primary),
        border: Border {
            color: tokens.accent_primary,
            width: 1.0,
            radius: tokens.radius.tab.into(),
        },
        shadow: Shadow::default(),
    })
    .into()
}

/// Full path, then the branch checked out there.
fn tooltip_text(session: &WorktreeSession, facts: &TabFacts) -> String {
    format!("{}\n{}", shown_path(&session.path), facts.branch)
}

fn add_button<'a>(open: bool, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    button(glyph(
        Icon::Add,
        reading.size + 2.0,
        if open {
            tokens.accent_primary
        } else {
            tokens.text_secondary
        },
        &reading,
    ))
    .padding([6, 10])
    .on_press(Message::ToggleTabPicker)
    .style(move |_theme, status| {
        let hot = matches!(status, Status::Hovered | Status::Pressed);
        iced::widget::button::Style {
            background: Some(Background::Color(if hot || open {
                tokens.chip
            } else {
                Color::TRANSPARENT
            })),
            text_color: tokens.text_secondary,
            border: Border {
                color: if open {
                    tokens.accent_primary
                } else {
                    tokens.chip_border
                },
                width: 1.0,
                radius: tokens.radius.tab.into(),
            },
            shadow: Shadow::default(),
        }
    })
    .into()
}

/// The `+` list: the worktrees the sidebar shows that have no tab yet.
fn picker<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let mut list = column![].spacing(2).padding([6, 12]);
    let mut closed = app.sidebar.unopened().peekable();
    if closed.peek().is_none() {
        let note = match &app.catalogue_error {
            Some(error) => format!("Could not list worktrees: {error}"),
            None => "Every worktree is already open.".to_string(),
        };
        list = list.push(
            text(note)
                .font(reading.font)
                .size(reading.size)
                .style(move |_| text::Style {
                    color: Some(tokens.text_muted),
                }),
        );
    }
    for entry in closed {
        let branch = entry.branch.clone();
        let colour = entry.colour.unwrap_or(tokens.text_secondary);
        list = list.push(
            button(
                row![
                    glyph(Icon::Worktree, crate::appearance::step_down(reading.size, 2.0, 9.0), colour, &reading),
                    text(basename(&entry.path).to_string())
                        .font(reading.font)
                        .size(reading.size)
                        .style(move |_| text::Style {
                            color: Some(tokens.text_primary),
                        }),
                    text(branch)
                        .font(reading.font)
                        .size(reading.size)
                        .style(move |_| text::Style { color: Some(colour) }),
                    text(shown_path(&entry.path))
                        .font(reading.mono)
                        .size(crate::appearance::step_down(reading.size, 2.0, 11.0))
                        .wrapping(Wrapping::None)
                        .style(move |_| text::Style {
                            color: Some(tokens.text_muted),
                        }),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .padding([3, 6])
            .width(Length::Fill)
            .on_press(Message::OpenWorktree(entry.path.clone()))
            .style(move |_theme, status| {
                let hot = matches!(status, Status::Hovered | Status::Pressed);
                iced::widget::button::Style {
                    background: Some(Background::Color(if hot {
                        tokens.bg_raised
                    } else {
                        Color::TRANSPARENT
                    })),
                    text_color: tokens.text_secondary,
                    border: Border::default(),
                    shadow: Shadow::default(),
                }
            }),
        );
    }
    container(scrollable(list))
        .max_height(PICKER_MAX_HEIGHT)
        .width(Length::Fill)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{catalogued_app, FIRST, SECOND};
    use crate::sidebar::{ListClick, ListId};

    #[test]
    fn a_tab_has_no_tip_while_a_menu_or_a_drag_is_on() {
        let mut app = catalogued_app();
        assert!(shows_tip(&app), "at rest a tab has its tip");

        let _ = app.update(Message::OpenContextMenu {
            target: crate::context_menu::ContextTarget::Worktree {
                path: SECOND.to_string(),
                branch: String::new(),
                is_main: false,
                repository: FIRST.to_string(),
                marks: Default::default(),
            },
        });
        assert!(app.context_menu.is_some());
        assert!(!shows_tip(&app), "a tip must not cover the menu");

        let mut app = catalogued_app();
        let _ = app.update(Message::ListPressed {
            list: ListId::Worktrees,
            item: FIRST.to_string(),
            click: ListClick::SelectTab,
        });
        assert!(!shows_tip(&app), "a tip must not follow a carried tab");
        let _ = app.update(Message::PointerReleased);
        assert!(shows_tip(&app));
        let _ = app.update(Message::SidebarEdgePressed);
        assert!(!shows_tip(&app), "nor the sidebar's edge");
        let _ = app.update(Message::PointerReleased);
        assert!(shows_tip(&app));
    }
}
