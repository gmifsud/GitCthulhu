//! The tab strip. Under All: one tab per open worktree session. Under a picked workspace: one tab
//! per row of it, from whichever repositories, then past a divider the open repository's sessions
//! that are no row. Every tab starts with its repository's badge.
//!
//! `×` closes the session only; the worktree on disk is never touched from here. A row has no
//! `×`: it leaves the strip by leaving the workspace.
//! `+` lists the catalogue entries that are not open yet and are no row.

use crate::app::{GitApp, Message};
use crate::session::{basename, same_path, shown_path, WorktreeSession};
use crate::icons::Icon;
use crate::context_menu::{ContextTarget, WorktreeMarks};
use crate::sidebar::{landing_side, Landing, ListClick, ListDrag, ListId, RowTab, Strip, TabFacts, DETACHED};
use crate::theme::DesignTokens;
use iced::widget::button::Status;
use iced::widget::text::Wrapping;
use iced::widget::scrollable::{Direction, Scrollbar};
use iced::widget::{button, column, container, mouse_area, row, scrollable, stack, text, tooltip, Space};
use iced::{alignment, Alignment, Background, Border, Color, Element, Length, Padding, Shadow, Theme};

use super::chrome::{glyph, hairline, Reading};
use super::hover_row::hover_row;
use super::repositories::TILE_SIZE;

const PICKER_MAX_HEIGHT: f32 = 200.0;
/// The width of the line that shows where a dropped tab will land.
const LANDING_WIDTH: f32 = 6.0;
/// Room under the tabs for the sideways scroll bar (4 px) and a gap above it (2 px).
const BAR_ROOM: f32 = 6.0;
/// Between two tabs of the strip.
const TAB_SPACING: f32 = 4.0;
/// Inside a tab's border, left and right; and between its badge, its name and its `×`.
const TAB_INSET: f32 = 8.0;
const TAB_GAP: f32 = 6.0;
/// Left and right of the `×` glyph inside its button.
const CLOSE_INSET: f32 = 6.0;

pub(super) fn tab_strip<'a>(
    app: &'a GitApp,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let picked = app.sidebar.picked_set.as_ref().map(|(id, name)| (*id, name.as_str()));
    // A drag counts here only while the list it began in can reorder: the worktrees' tabs, or
    // the picked workspace's rows.
    let drag = app.list_drag.as_ref().filter(|drag| drag.list == ListId::Worktrees && app.can_drag(ListId::Worktrees));
    let row_drag = picked.and_then(|(id, _)| {
        app.list_drag.as_ref().filter(|drag| drag.list == ListId::Set(id) && app.can_drag(ListId::Set(id)))
    });
    // The landing line needs the whole order, and is worked out only while a drag is on.
    let order: Vec<&str> = if drag.is_some() {
        app.worktree_catalogue.iter().map(|entry| entry.path.as_str()).collect()
    } else {
        Vec::new()
    };
    let mut strip = row![].align_y(Alignment::Center).spacing(TAB_SPACING);
    // What each tab shows besides its name is worked out once per message, in the model.
    match (&app.sidebar.strip, picked) {
        (Strip::Set { rows, extras }, Some(workspace)) => {
            let row_order: Vec<&str> = if row_drag.is_some() {
                rows.iter().map(|row| row.folder.as_str()).collect()
            } else {
                Vec::new()
            };
            for row in rows {
                let landing = row_drag.and_then(|drag| landing_side(&row_order, drag, &row.folder));
                strip = strip.push(row_tab(app, row, workspace, row_drag, landing, tokens, reading));
            }
            // Past a thin divider, the open repository's tabs that are no row of the workspace.
            if !extras.is_empty() {
                strip = strip.push(divider(tokens));
            }
            for &index in extras {
                let (Some(session), Some(facts)) = (app.sessions.get(index), app.sidebar.tabs.get(index)) else {
                    continue;
                };
                let landing = drag.and_then(|drag| landing_side(&order, drag, &session.path));
                strip = strip.push(session_tab(app, index, session, facts, drag, landing, Some(workspace), tokens, reading));
            }
        }
        _ => {
            for (index, (session, facts)) in app.sessions.iter().zip(&app.sidebar.tabs).enumerate() {
                let landing = drag.and_then(|drag| landing_side(&order, drag, &session.path));
                strip = strip.push(session_tab(app, index, session, facts, drag, landing, None, tokens, reading));
            }
        }
    }
    strip = strip.push(add_button(app.tab_picker_open, tokens, reading));
    // Leaving the strip while dragging means "not here": letting go then drops nothing.
    let strip: Element<'a, Message> = if drag.is_some() || row_drag.is_some() {
        mouse_area(strip)
            .on_exit(Message::ListDragLeft)
            .interaction(super::repositories::drag_pointer(drag.or(row_drag)))
            .into()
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
    //
    // The strip says where it is scrolled and how wide it is whenever that changes (never per
    // pointer move), so `update` can bring the tab in front into view: see `front_tab_span`.
    let tabs = scrollable(container(strip).padding(Padding { bottom: BAR_ROOM, ..Padding::ZERO }))
        .direction(Direction::Horizontal(Scrollbar::new().width(4).scroller_width(4)))
        .id(scrollable::Id::new(crate::app::TAB_STRIP_SCROLL_ID))
        .on_scroll(|viewport| Message::TabStripScrolled {
            x: viewport.absolute_offset().x,
            width: viewport.bounds().width,
        })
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

/// The thin rule between the workspace's rows and the tabs that are none.
fn divider<'a>(tokens: DesignTokens) -> Element<'a, Message> {
    container(Space::new(Length::Fixed(1.0), Length::Fixed(TILE_SIZE)))
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.border)),
            ..container::Style::default()
        })
        .into()
}

/// What a tab says about itself, whatever kind of tab it is.
struct Look<'a> {
    /// The repository's two letters.
    badge: &'a str,
    name: String,
    /// The line under the name, and its ink.
    second: String,
    second_ink: Color,
    active: bool,
    /// Drawn in muted ink: being carried, missing, or a tab that is no row.
    faded: bool,
    close: Close,
}

/// A tab's `×`.
enum Close {
    /// Not drawn: a row leaves the strip by leaving the workspace.
    None,
    /// Drawn dim: this tab cannot be closed now.
    Disabled,
    /// Closes the open repository's tab at this index.
    Press(usize),
}

/// What a press, a right-click and the pointer do on a tab.
struct Wiring {
    /// What a press sends; `None` for a tab a press does nothing on.
    press: Option<Message>,
    /// A press does something the pointer should say with its hand.
    hand: bool,
    /// What the pointer entering sends while a drag is on.
    over: Message,
    menu: ContextTarget,
    landing: Option<Landing>,
    dragging: bool,
    /// The whole path and the branch, under the pointer.
    tip: String,
}

/// The tab's face: the repository's badge, the name over a second line, and its `×`.
fn tab_cell<'a>(app: &GitApp, look: Look<'a>, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let Look { badge, name, second, second_ink, active, faded, close } = look;
    let ink = if faded && !active {
        tokens.text_muted
    } else if active {
        tokens.text_primary
    } else {
        tokens.text_secondary
    };
    let label = column![
        text(name)
            .font(reading.font)
            .size(reading.size)
            .wrapping(Wrapping::None)
            .style(move |_| text::Style { color: Some(ink) }),
        text(second)
            .font(reading.font)
            .size(crate::appearance::step_down(reading.size, 2.0, 10.0))
            .wrapping(Wrapping::None)
            .style(move |_| text::Style { color: Some(second_ink) }),
    ]
    .spacing(1);
    let label = row![super::repositories::badge(badge, active, faded && !active, tokens, reading), label]
        .spacing(TAB_GAP)
        .align_y(Alignment::Center);

    let mut face = row![label].spacing(TAB_GAP).align_y(Alignment::Center);
    let can_close = matches!(close, Close::Press(_));
    match close {
        Close::None => {}
        Close::Disabled | Close::Press(_) => {
            let on_press = match close {
                Close::Press(index) => Some(Message::CloseWorktreeTab(index)),
                _ => None,
            };
            face = face.push(
                button(glyph(
                    Icon::Close,
                    reading.size,
                    if can_close { tokens.text_secondary } else { tokens.text_muted },
                    &reading,
                ))
                .padding([2.0, CLOSE_INSET])
                .on_press_maybe(on_press)
                .style(move |_theme, status| {
                    let hot = can_close && matches!(status, Status::Hovered | Status::Pressed);
                    iced::widget::button::Style {
                        background: Some(Background::Color(if hot { tokens.border } else { Color::TRANSPARENT })),
                        text_color: tokens.text_secondary,
                        border: Border {
                            color: Color::TRANSPARENT,
                            width: 0.0,
                            radius: tokens.radius.row.into(),
                        },
                        shadow: Shadow::default(),
                    }
                }),
            );
        }
    }

    // The border is drawn over the fills: the resting fill below the row, the lit one in it.
    let body = container(face).padding([5.0, TAB_INSET]).style(move |_theme: &Theme| container::Style {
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
    container(lit)
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(shade)),
            border: Border { radius: tokens.radius.tab.into(), ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

/// A tab's face with what a pointer does on it: the menu on a right-click, a press that selects it
/// or holds it for a drag, the landing line over a drop, and the tip.
fn wired<'a>(
    app: &GitApp,
    face: Element<'a, Message>,
    wiring: Wiring,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let Wiring { press, hand, over, menu, landing, dragging, tip } = wiring;
    let mut area = mouse_area(face).on_right_press(Message::OpenContextMenu { target: menu });
    if let Some(message) = press {
        area = area.on_press(message);
    }
    // Tabs report the pointer entering only while a drag is on: never a message per move.
    if dragging {
        area = area.on_enter(over);
    } else if hand {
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
            text(tip)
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

/// One session's tab. The branch is in the worktree's colour, as in the Explorer and the history;
/// the accent border alone says which tab is active. The whole tab, but its `×`, is the handle:
/// press to select it, or to drag it when the worktrees can reorder. `workspace` is the picked
/// workspace when the tab is one of the open repository's that is no row of it: drawn muted, with
/// "Add to ‹workspace›" in its menu.
#[allow(clippy::too_many_arguments)]
fn session_tab<'a>(
    app: &'a GitApp,
    index: usize,
    session: &'a WorktreeSession,
    facts: &'a TabFacts,
    drag: Option<&ListDrag>,
    landing: Option<Landing>,
    workspace: Option<(u32, &'a str)>,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let active = index == app.active;
    let carried = drag.is_some_and(|drag| same_path(&drag.item, &session.path));
    // The last tab stays, and a tab with a job running has nowhere to land its finish.
    let can_close = app.sessions.len() > 1 && !session.state.loading;
    let muted = workspace.is_some() && !active;
    let look = Look {
        badge: &facts.badge,
        name: basename(&session.path).to_string(),
        second: facts.branch.clone(),
        second_ink: if carried || muted { tokens.text_muted } else { facts.colour },
        active,
        faded: carried || muted,
        close: if can_close { Close::Press(index) } else { Close::Disabled },
    };
    let face = tab_cell(app, look, tokens, reading);

    // The worktree's menu on a right-click (copy its path or branch, open its folder…); a press
    // selects the tab, or holds it for a drag.
    let worktree = worktree_menu(app, &session.path, facts);
    let menu = match workspace {
        Some((set, name)) => ContextTarget::StripTab {
            tab: Box::new(worktree),
            set,
            set_name: name.to_string(),
            row: false,
        },
        None => worktree,
    };
    let press = if app.can_drag(ListId::Worktrees) {
        Message::ListPressed { list: ListId::Worktrees, item: session.path.clone(), click: ListClick::SelectTab }
    } else {
        Message::SelectWorktreeTab(index)
    };
    let wiring = Wiring {
        press: Some(press),
        hand: true,
        over: Message::ListDragOver(session.path.clone()),
        menu,
        landing,
        dragging: drag.is_some(),
        tip: tooltip_text(&session.path, &facts.branch),
    };
    wired(app, face, wiring, tokens, reading)
}

/// How wide a tab is drawn, from the sizes [`tab_cell`] uses: its badge, the wider of its name and
/// its second line, and its `×` when it has one. A codicon is as wide as its size.
fn tab_width(name: &str, second: &str, closes: bool, reading: Reading) -> f32 {
    let small = crate::appearance::step_down(reading.size, 2.0, 10.0);
    let label = crate::text_measure::width(name, reading.font, reading.size)
        .max(crate::text_measure::width(second, reading.font, small));
    let close = if closes { TAB_GAP + reading.size + 2.0 * CLOSE_INSET } else { 0.0 };
    2.0 * TAB_INSET + TILE_SIZE + TAB_GAP + label + close
}

/// Where the tab in front sits along the strip, in px from its start: its left and right edges,
/// worked out from what the strip draws. `None` when no tab is in front. Asked by `update` only
/// when the tab in front changes, so the strip can be scrolled to show it.
pub(crate) fn front_tab_span(app: &GitApp) -> Option<(f32, f32)> {
    let reading = super::chrome::reading(&app.settings);
    let mut cells: Vec<(f32, bool)> = Vec::new();
    let session_cell = |index: usize, session: &WorktreeSession, facts: &TabFacts| {
        (tab_width(basename(&session.path), &facts.branch, true, reading), index == app.active)
    };
    match (&app.sidebar.strip, &app.sidebar.picked_set) {
        (Strip::Set { rows, extras }, Some(_)) => {
            for row in rows {
                let second = if row.missing { "missing" } else { row.branch.as_str() };
                cells.push((tab_width(&row.name, second, false, reading), row.in_front));
            }
            if !extras.is_empty() {
                cells.push((1.0, false));
            }
            for &index in extras {
                if let (Some(session), Some(facts)) = (app.sessions.get(index), app.sidebar.tabs.get(index)) {
                    cells.push(session_cell(index, session, facts));
                }
            }
        }
        _ => {
            for (index, (session, facts)) in app.sessions.iter().zip(&app.sidebar.tabs).enumerate() {
                cells.push(session_cell(index, session, facts));
            }
        }
    }
    let mut left = 0.0;
    for (width, front) in cells {
        if front {
            return Some((left, left + width));
        }
        left += width + TAB_SPACING;
    }
    None
}

/// The worktree menu of the open repository's tab at `path`.
fn worktree_menu(app: &GitApp, path: &str, facts: &TabFacts) -> ContextTarget {
    ContextTarget::Worktree {
        path: path.to_string(),
        branch: Some(facts.branch.clone()).filter(|name| name != DETACHED).unwrap_or_default(),
        is_main: facts.is_default,
        repository: app.repository_root().unwrap_or_default(),
        marks: WorktreeMarks { pinned: facts.pinned, hidden: facts.hidden, ..Default::default() },
    }
}

/// One row of the picked workspace. A press brings its folder's tab forward (opening the
/// repository first when it is another one), or drags the row when the rows can reorder; there is
/// no `×`, since a row leaves the strip by leaving the workspace. A missing row does nothing.
fn row_tab<'a>(
    app: &'a GitApp,
    row: &'a RowTab,
    workspace: (u32, &'a str),
    drag: Option<&ListDrag>,
    landing: Option<Landing>,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let carried = drag.is_some_and(|drag| same_path(&drag.item, &row.folder));
    let faded = carried || row.missing;
    let look = Look {
        badge: &row.badge,
        name: row.name.clone(),
        second: if row.missing { "missing".to_string() } else { row.branch.clone() },
        second_ink: if faded { tokens.text_muted } else { row.colour.unwrap_or(tokens.text_secondary) },
        active: row.in_front,
        faded,
        close: Close::None,
    };
    let face = tab_cell(app, look, tokens, reading);

    // The open repository's tab keeps the worktree menu; any other row has none to offer, and
    // gets the workspace row's.
    let facts = row.session.and_then(|index| app.sidebar.tabs.get(index));
    let (set, set_name) = workspace;
    let menu = match facts {
        Some(facts) if !row.missing => ContextTarget::StripTab {
            tab: Box::new(worktree_menu(app, &row.folder, facts)),
            set,
            set_name: set_name.to_string(),
            row: true,
        },
        _ => ContextTarget::SetRow {
            set,
            set_name: set_name.to_string(),
            item: core_domain::WorkingSetItem::new(&row.repository, &row.folder),
        },
    };
    let opens = !row.in_front && !row.missing && !app.opening;
    let press = if row.missing {
        None
    } else if app.can_drag(ListId::Set(set)) {
        Some(Message::ListPressed { list: ListId::Set(set), item: row.folder.clone(), click: ListClick::OpenSetRow })
    } else {
        opens.then(|| Message::SetRowClicked { folder: row.folder.clone() })
    };
    let tip = if row.missing {
        format!("{}\nmissing", shown_path(&row.folder))
    } else {
        tooltip_text(&row.folder, &row.branch)
    };
    let wiring = Wiring {
        press,
        hand: opens,
        over: Message::ListDragOver(row.folder.clone()),
        menu,
        landing,
        dragging: drag.is_some(),
        tip,
    };
    wired(app, face, wiring, tokens, reading)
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
fn tooltip_text(path: &str, branch: &str) -> String {
    format!("{}\n{branch}", shown_path(path))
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
