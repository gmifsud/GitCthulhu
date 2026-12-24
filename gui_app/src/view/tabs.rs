//! The tab strip: a column of lines that wrap. The pinned row first (a star, then one tab per pinned
//! worktree, any repository, each naming its repository), then one wrapping line of boxes, one box per
//! group of the other tabs (one group per repository): its name small and muted over its tabs, on one tint. Under All the groups hold the
//! open repository's tabs; under a picked workspace, its rows and the tabs he opened himself
//! (`sidebar::Strip`). Every tab is one line: its repository's badge and its branch, cut so that the
//! tab is never wider than [`MAX_TAB`]. The strip never scrolls sideways.
//!
//! `×` closes the session only; the worktree on disk is never touched from here. A row has no
//! `×`: it leaves the strip by leaving the workspace. A pinned tab's `×` closes its open tab and
//! keeps the pin.
//! `+` lists the catalogue entries that are not open yet and are no row, and the open tabs the strip
//! does not draw (marked "open").

use crate::app::{GitApp, Message};
use crate::session::{basename, same_path, shown_path};
use crate::icons::Icon;
use crate::context_menu::{ContextTarget, WorktreeMarks};
use crate::sidebar::{landing_side, Landing, ListClick, ListDrag, ListId, StripTab, TabFacts, DETACHED};
use crate::theme::DesignTokens;
use iced::widget::button::Status;
use iced::widget::text::Wrapping;
use iced::widget::{button, column, container, mouse_area, row, scrollable, stack, text, Column, Row, Space};
use iced::{alignment, Alignment, Background, Border, Color, Element, Length, Padding, Shadow, Theme};

use super::chrome::{glyph, hairline, Reading};
use super::history::hover_tip_whole;
use super::hover_row::hover_row;

const PICKER_MAX_HEIGHT: f32 = 200.0;
/// What the `+` list says of a tab that is open already.
const OPEN_MARK: &str = "open";
/// The width of the line that shows where a dropped tab will land.
const LANDING_WIDTH: f32 = 6.0;
/// Between two tabs of the strip, and between its lines.
const TAB_SPACING: f32 = 4.0;
/// Inside a tab's border, left and right; and between its badge, its label and its `×`.
const TAB_INSET: f32 = 8.0;
const TAB_GAP: f32 = 6.0;
/// Round a tab's face.
const TAB_PADDING: Padding = Padding { top: 0.0, right: TAB_INSET, bottom: 0.0, left: 0.0 };
/// The emblem's side in a tab.
const TAB_TILE: f32 = 20.0;
/// Left and right of the `×` glyph inside its button.
const CLOSE_INSET: f32 = 6.0;
/// The widest a tab is, whatever its branch: a longer one is cut with an ellipsis.
pub(crate) const MAX_TAB: f32 = 280.0;
/// Left over when a label is cut, against rounding in the text engine.
const LABEL_MARGIN: f32 = 4.0;
/// The room the busy chip has after `+`, drawn or not: the chip is never wider, and when nothing is
/// running the same room is kept empty, so the line it ends does not gain or lose a wrap when work
/// starts or stops.
const BUSY_SLOT: f32 = 240.0;
/// The most of the window's height the strip may take; beyond it the lines scroll.
pub(crate) const STRIP_MAX_SHARE: f32 = 0.4;
/// The strip's scroll bar: thinner than [`STRIP_SIDE`], so it never covers a tab's close cross.
const STRIP_BAR: f32 = 6.0;
/// The margin right and left of the lines.
const STRIP_SIDE: f32 = 8.0;
/// Above and below the lines inside the strip's bar.
const STRIP_PAD: f32 = 6.0;

pub(super) fn tab_strip<'a>(
    app: &'a GitApp,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let strip = &app.sidebar.strip;
    let workspace = app.sidebar.picked_set.as_ref().map(|(id, name)| (*id, name.as_str()));
    // A drag counts here only while the list it began in can reorder.
    let drag = app.list_drag.as_ref().filter(|drag| app.can_drag(drag.list));
    // The landing line needs the whole order of the held row's list, and is worked out only while
    // a drag is on.
    let order: Vec<&str> = match drag.map(|drag| drag.list) {
        Some(ListId::Worktrees) => app.worktree_catalogue.iter().map(|entry| entry.path.as_str()).collect(),
        Some(ListId::Pinned) => app.settings.sidebar.pinned.iter().map(|pin| pin.path.as_str()).collect(),
        Some(ListId::Set(id)) => app
            .settings
            .sidebar
            .set(id)
            .map(|set| set.items.iter().map(|item| item.folder()).collect())
            .unwrap_or_default(),
        _ => Vec::new(),
    };

    let mut lines: Vec<Row<'a, Message>> = Vec::new();
    // What each tab shows, and what its menu offers, is worked out once per message, in the model.
    if !strip.pinned.is_empty() {
        let mut line = tab_line();
        let mut head = tab_line().push(glyph(Icon::StarFull, reading.size, tokens.accent_primary, &reading));
        for (at, tab) in strip.pinned.iter().enumerate() {
            let drawn = strip_tab(app, tab, pin_menu(tab), drag, &order, tokens, reading);
            // The star stays with the first pin: one child of the wrapped line.
            if at == 0 {
                head = head.push(drawn);
                line = line.push(head);
                head = tab_line();
            } else {
                line = line.push(drawn);
            }
        }
        lines.push(line);
    }
    // One box per repository, side by side in one wrapping line: a box moves to the next line whole.
    let mut boxes = tab_line();
    for group in &strip.groups {
        // The title sits over the tabs inside the box, so it is never apart from them. The tabs wrap
        // inside the box when they are wider than the strip.
        let mut tabs = tab_line();
        for tab in &group.tabs {
            tabs = tabs.push(strip_tab(app, tab, tab_menu(app, tab, workspace), drag, &order, tokens, reading));
        }
        let mut inside = Column::new().spacing(BOX_TITLE_GAP);
        if strip.labels {
            // The box that holds the tab in front has its name in white too.
            let ink = if group.tabs.iter().any(|tab| tab.in_front) { tokens.text_primary } else { tokens.text_muted };
            inside = inside.push(
                text(group.label.clone())
                    .font(crate::appearance::weighted(reading.font, iced::font::Weight::Semibold))
                    .size(label_size(reading))
                    .wrapping(Wrapping::None)
                    .style(move |_| text::Style { color: Some(ink) }),
            );
        }
        inside = inside.push(tabs.wrap());
        boxes = boxes.push(container(inside).padding(BOX_PADDING).style(move |_theme: &Theme| box_style(tokens)));
    }
    if !strip.groups.is_empty() {
        lines.push(boxes);
    }
    // `+` ends the last line, so it wraps with the boxes and never runs past the edge. What the window
    // is working on follows it, in the flow: it takes real room, hides no tab and swallows no click.
    // Its room is [`BUSY_SLOT`] wide busy or not (an empty `Space` in the same container), so the strip's
    // widgets keep their shape and the line count never changes when work starts or stops.
    let add = add_button(app.tab_picker_open, tokens, reading);
    let inside: Element<'a, Message> = match app.busy_label() {
        Some(label) => busy_chip(label, tokens, reading),
        None => Space::new(0, 0).into(),
    };
    let busy: Element<'a, Message> = container(inside).width(Length::Fixed(BUSY_SLOT)).into();
    match lines.pop() {
        Some(last) => lines.push(last.push(add).push(busy)),
        None => lines.push(tab_line().push(add).push(busy)),
    }
    let strip = Column::with_children(lines.into_iter().map(|line| line.wrap().into())).spacing(TAB_SPACING);
    // Leaving the strip while dragging means "not here": letting go then drops nothing.
    let strip: Element<'a, Message> = if drag.is_some() {
        mouse_area(strip)
            .on_exit(Message::ListDragLeft)
            .interaction(super::repositories::drag_pointer(drag))
            .into()
    } else {
        strip.into()
    };

    // The lines sit in a vertical scrollable that is never taller than the cap, whether or not they
    // reach it: the tree keeps one shape, so the scroll is kept across resizes, and the scroll bar
    // is drawn only when the lines are taller than the room. The window's side margin is moved
    // inside the scrollable, so the lines are as wide as ever and the bar, thinner than the margin,
    // lies in it and covers no tab.
    let lines = scrollable(
        container(strip).width(Length::Fill).padding(Padding { top: 0.0, right: STRIP_SIDE, bottom: 0.0, left: 0.0 }),
    )
    .id(scrollable::Id::new(crate::app::TAB_STRIP_SCROLL_ID))
    .direction(scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(STRIP_BAR).scroller_width(STRIP_BAR)));
    // Full-width chrome bar; tabs stay content-sized chips on the left.
    let mut room = container(lines)
        .padding(Padding { top: STRIP_PAD, right: 0.0, bottom: STRIP_PAD, left: STRIP_SIDE })
        .width(Length::Fill);
    if let Some(cap) = strip_cap(app.window_size().height) {
        room = room.max_height(cap);
    }
    let mut bar = column![room];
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

/// The tallest the strip is, its padding and the hairline under it included; `None` before the
/// window's first size is known.
fn strip_cap(window_height: f32) -> Option<f32> {
    (window_height > 0.0).then_some(window_height * STRIP_MAX_SHARE - 1.0)
}

/// Inside a repository's box, round its title and tabs; and between the title and the tabs.
const BOX_PADDING: [f32; 2] = [3.0, 5.0];
const BOX_TITLE_GAP: f32 = 2.0;

/// The one tint of every repository box: a step from the strip's fill towards the lit tab's, so it
/// reads lighter than the strip and unlike a resting tab (`bg_sidebar`) or a lit one (`bg_raised`).
fn box_fill(tokens: DesignTokens) -> Color {
    let (strip, lit) = (tokens.bg_chrome, tokens.bg_raised);
    let step = |from: f32, to: f32| from + (to - from) * 0.6;
    Color { r: step(strip.r, lit.r), g: step(strip.g, lit.g), b: step(strip.b, lit.b), a: 1.0 }
}

/// A repository's box: the one tint, a hairline border, the tab radius.
fn box_style(tokens: DesignTokens) -> container::Style {
    container::Style {
        background: Some(Background::Color(box_fill(tokens))),
        border: Border { color: tokens.border, width: 1.0, radius: tokens.radius.tab.into() },
        ..container::Style::default()
    }
}

/// One line of the strip, to be wrapped.
fn tab_line<'a>() -> Row<'a, Message> {
    row![].spacing(TAB_SPACING).align_y(Alignment::Center)
}

/// A group's label, and a pinned tab's repository name.
fn label_size(reading: Reading) -> f32 {
    crate::appearance::step_down(reading.size, 2.0, 10.0)
}

/// The most of a tab its repository's name may take in the pinned row, so the branch keeps room.
const PREFIX_SHARE: f32 = 0.4;

/// A pinned tab's repository name, cut with an ellipsis to at most [`PREFIX_SHARE`] of [`MAX_TAB`].
fn prefix_cut(name: &str, reading: Reading) -> String {
    crate::text_measure::ellipsize(name, reading.font, label_size(reading), PREFIX_SHARE * MAX_TAB)
}

/// What a tab takes besides its label: its insets, the badge, the repository's name before it in the
/// pinned row, the `×` after it, and the gaps between.
fn tab_chrome(repository_prefix: Option<&str>, close_drawn: bool, reading: Reading) -> f32 {
    let mut width = TAB_INSET + TAB_TILE + TAB_GAP;
    if let Some(name) = repository_prefix {
        width += TAB_GAP + crate::text_measure::width(&prefix_cut(name, reading), reading.font, label_size(reading));
    }
    if close_drawn {
        let cross = crate::text_measure::width(&Icon::Close.codepoint().to_string(), crate::icons::FONT, reading.size);
        width += TAB_GAP + 2.0 * CLOSE_INSET + cross;
    }
    width
}

/// The branch as the tab shows it: whole, or cut with an ellipsis so the tab is at most [`MAX_TAB`].
fn tab_label(label: &str, repository_prefix: Option<&str>, close_drawn: bool, reading: Reading) -> String {
    let room = MAX_TAB - tab_chrome(repository_prefix, close_drawn, reading) - LABEL_MARGIN;
    crate::text_measure::ellipsize(label, reading.font, reading.size, room)
}

/// How wide a tab is with `label` (already cut) on it.
#[cfg(test)]
fn tab_width(label: &str, repository_prefix: Option<&str>, close_drawn: bool, reading: Reading) -> f32 {
    tab_chrome(repository_prefix, close_drawn, reading) + crate::text_measure::width(label, reading.font, reading.size)
}

/// The inks of a tab's words: its branch, and its repository's name in the pinned row.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Inks {
    label: Color,
    name: Color,
}

/// The tab in front is white throughout, so it is the one that reads first; any other has its
/// worktree's colour and a quiet name. A tab being carried, or missing, is muted whichever it is.
fn inks(colour: Option<Color>, in_front: bool, faded: bool, tokens: DesignTokens) -> Inks {
    match (faded, in_front) {
        (true, _) => Inks { label: tokens.text_muted, name: tokens.text_muted },
        (false, true) => Inks { label: tokens.text_primary, name: tokens.text_primary },
        (false, false) => Inks { label: colour.unwrap_or(tokens.text_secondary), name: tokens.text_muted },
    }
}

/// What a tab says about itself, whatever kind of tab it is.
struct Look<'a> {
    /// The repository's two letters, after its name in the pinned row.
    badge: &'a str,
    repository_prefix: Option<&'a str>,
    label: &'a str,
    inks: Inks,
    active: bool,
    /// Drawn in muted ink: being carried, or missing.
    faded: bool,
    close: Close,
}

/// A tab's `×`.
enum Close {
    /// Not drawn: a row leaves the strip by leaving the workspace; a pin with no open tab.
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
    /// The row's name, the folder's, the whole path and the branch, under the pointer.
    tip: String,
}

/// The tab's face, on one line: its emblem, the repository's name (pinned only), the label, and its `×`.
fn tab_cell<'a>(app: &GitApp, look: Look<'a>, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let Look { badge, repository_prefix, label, inks, active, faded, close } = look;
    let label = tab_label(label, repository_prefix, !matches!(close, Close::None), reading);
    // The emblem is the tab's left end: as high as the tab, round where the tab is round.
    let end = tokens.radius.tab;
    let emblem = super::repositories::tile(
        badge,
        active,
        faded && !active,
        TAB_TILE,
        iced::border::Radius { top_left: end, bottom_left: end, top_right: 0.0, bottom_right: 0.0 },
        tokens,
        reading,
    );
    let mut face = row![emblem].spacing(TAB_GAP).align_y(Alignment::Center);
    if let Some(name) = repository_prefix {
        face = face.push(
            text(prefix_cut(name, reading))
                .font(reading.font)
                .size(label_size(reading))
                .wrapping(Wrapping::None)
                .style(move |_| text::Style { color: Some(inks.name) }),
        );
    }
    face = face.push(
        text(label)
            .font(reading.font)
            .size(reading.size)
            .wrapping(Wrapping::None)
            .style(move |_| text::Style { color: Some(inks.label) }),
    );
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
    let body = container(face).padding(TAB_PADDING).style(move |_theme: &Theme| container::Style {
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
    // The whole of it: a long branch is cut on the tab, never in the tip.
    hover_tip_whole(cell, tip, iced::widget::tooltip::Position::Bottom, tokens, reading)
}

/// One tab of the strip. The label is in the worktree's colour for the open repository's folders,
/// as in the Explorer and the history; the tab in front has white words and the accent border. The
/// whole tab, but its `×`, is the handle: press to select or open it, or to drag it within its
/// group when its list can reorder. A missing row does nothing.
fn strip_tab<'a>(
    app: &'a GitApp,
    tab: &'a StripTab,
    menu: ContextTarget,
    drag: Option<&ListDrag>,
    order: &[&str],
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let held = drag.filter(|drag| drag.list == tab.drag);
    let carried = held.is_some_and(|drag| same_path(&drag.item, &tab.folder));
    let faded = carried || tab.missing;
    let close = match (tab.closable, tab.session.and_then(|index| app.sessions.get(index).map(|session| (index, session)))) {
        // The last tab stays, and a tab with a job running has nowhere to land its finish.
        (true, Some((index, session))) if app.sessions.len() > 1 && !session.state.loading => Close::Press(index),
        (true, Some(_)) => Close::Disabled,
        _ => Close::None,
    };
    let look = Look {
        badge: &tab.badge,
        repository_prefix: tab.repository_prefix.as_deref(),
        label: &tab.label,
        inks: inks(tab.colour, tab.in_front, faded, tokens),
        active: tab.in_front,
        faded,
        close,
    };
    let face = tab_cell(app, look, tokens, reading);

    let item = tab.folder.clone();
    let (press, hand) = match tab.drag {
        ListId::Pinned => {
            let click = ListClick::OpenWorktree { repository: tab.repository.clone() };
            (Some(Message::ListPressed { list: ListId::Pinned, item, click }), true)
        }
        ListId::Set(set) if !tab.missing => {
            let opens = !tab.in_front && !app.opening;
            if app.can_drag(ListId::Set(set)) {
                (Some(Message::ListPressed { list: ListId::Set(set), item, click: ListClick::OpenRowTab }), opens)
            } else {
                (opens.then(|| Message::SetRowClicked { folder: item }), opens)
            }
        }
        ListId::Set(_) => (None, false),
        _ => match tab.session {
            Some(_) if app.can_drag(ListId::Worktrees) => {
                (Some(Message::ListPressed { list: ListId::Worktrees, item, click: ListClick::SelectTab }), true)
            }
            Some(index) => (Some(Message::SelectWorktreeTab(index)), true),
            None => (None, false),
        },
    };
    let wiring = Wiring {
        press,
        hand,
        over: Message::ListDragOver(tab.folder.clone()),
        menu,
        landing: held.and_then(|drag| landing_side(order, drag, &tab.folder)),
        dragging: held.is_some(),
        tip: tab.tip.clone(),
    };
    wired(app, face, wiring, tokens, reading)
}

/// The menu of a tab below the pinned row. The open repository's tab keeps the worktree menu
/// (with the workspace's choices while one is picked); any other row has none to offer, and gets
/// the workspace row's.
fn tab_menu(app: &GitApp, tab: &StripTab, workspace: Option<(u32, &str)>) -> ContextTarget {
    let facts = tab.session.and_then(|index| app.sidebar.tabs.get(index));
    match (tab.drag, workspace, facts) {
        (ListId::Set(set), Some((_, name)), Some(facts)) if !tab.missing => ContextTarget::StripTab {
            tab: Box::new(worktree_menu(app, &tab.folder, facts)),
            set,
            set_name: name.to_string(),
            row: true,
        },
        (ListId::Set(set), Some((_, name)), _) => ContextTarget::SetRow {
            set,
            set_name: name.to_string(),
            item: core_domain::WorkingSetItem::new(&tab.repository, &tab.folder),
        },
        (_, Some((set, name)), Some(facts)) => ContextTarget::StripTab {
            tab: Box::new(worktree_menu(app, &tab.folder, facts)),
            set,
            set_name: name.to_string(),
            row: false,
        },
        (_, None, Some(facts)) => worktree_menu(app, &tab.folder, facts),
        _ => ContextTarget::Worktree {
            path: tab.folder.clone(),
            branch: tab.branch.clone(),
            is_main: tab.is_default,
            repository: tab.repository.clone(),
            marks: WorktreeMarks { foreign: tab.foreign, tab: true, ..Default::default() },
        },
    }
}

/// A pinned tab's menu: what the sidebar's pinned row offers.
fn pin_menu(tab: &StripTab) -> ContextTarget {
    ContextTarget::Worktree {
        path: tab.folder.clone(),
        branch: tab.branch.clone(),
        is_main: tab.is_default,
        repository: tab.repository.clone(),
        marks: WorktreeMarks { pinned: true, in_pinned_list: true, foreign: tab.foreign, tab: true, ..Default::default() },
    }
}

/// The worktree menu of the open repository's tab at `path`.
fn worktree_menu(app: &GitApp, path: &str, facts: &TabFacts) -> ContextTarget {
    ContextTarget::Worktree {
        path: path.to_string(),
        branch: Some(facts.branch.clone()).filter(|name| name != DETACHED).unwrap_or_default(),
        is_main: facts.is_default,
        repository: app.repository_root().unwrap_or_default(),
        marks: WorktreeMarks { pinned: facts.pinned, hidden: facts.hidden, tab: true, ..Default::default() },
    }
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
    // Cut to the slot: the chip's padding, border and gap, and the icon.
    let icon = crate::text_measure::width(&Icon::Refresh.codepoint().to_string(), crate::icons::FONT, size);
    let label = crate::text_measure::ellipsize(&label, reading.font, size, BUSY_SLOT - 2.0 * 10.0 - 2.0 - 6.0 - icon - LABEL_MARGIN);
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

/// The `+` list: the worktrees the sidebar shows that have no tab yet, then the tabs that are open
/// but not in the strip (marked "open"): a pick brings the tab forward and the strip draws it.
fn picker<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let mut list = column![].spacing(2).padding([6, 12]);
    let mut closed = app
        .sidebar
        .unopened()
        .map(|entry| (entry, false))
        .chain(app.sidebar.hidden_tabs().map(|entry| (entry, true)))
        .peekable();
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
    for (entry, open) in closed {
        let branch = entry.branch.clone();
        let colour = entry.colour.unwrap_or(tokens.text_secondary);
        let mut line = row![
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
                .size(crate::appearance::step_down(reading.mono_size, 2.0, 11.0))
                .wrapping(Wrapping::None)
                .style(move |_| text::Style {
                    color: Some(tokens.text_muted),
                }),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if open {
            line = line.push(
                text(OPEN_MARK)
                    .font(reading.font)
                    .size(label_size(reading))
                    .wrapping(Wrapping::None)
                    .style(move |_| text::Style { color: Some(tokens.text_muted) }),
            );
        }
        list = list.push(
            button(line)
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
    fn a_tab_is_as_high_as_its_emblem_which_sits_against_its_left_edge() {
        assert_eq!(TAB_PADDING.top, 0.0);
        assert_eq!(TAB_PADDING.bottom, 0.0);
        assert_eq!(TAB_PADDING.left, 0.0, "nothing between the tab's edge and the emblem");
        // Leaner than a repository's row. Checked when this is compiled, as both are constants.
        const { assert!(TAB_TILE < crate::view::repositories::TILE_SIZE) };
    }

    #[test]
    fn the_strip_is_capped_at_two_fifths_of_the_window_once_its_height_is_known() {
        assert_eq!(strip_cap(0.0), None, "before the first resize");
        let cap = strip_cap(600.0).expect("a cap");
        assert!(cap <= 600.0 * STRIP_MAX_SHARE && cap > 600.0 * STRIP_MAX_SHARE - 2.0);
        assert_eq!(STRIP_MAX_SHARE, 0.4);
    }

    #[test]
    fn the_tab_in_front_is_white_and_the_others_keep_their_colour() {
        let tokens = DesignTokens::deep_focus();
        let violet = Color::from_rgb(0.6, 0.4, 1.0);
        let white = Inks { label: tokens.text_primary, name: tokens.text_primary };
        assert_eq!(inks(Some(violet), true, false, tokens), white, "whatever its worktree's colour");
        assert_eq!(inks(None, true, false, tokens), white);
        assert_eq!(inks(Some(violet), false, false, tokens), Inks { label: violet, name: tokens.text_muted });
        assert_eq!(inks(None, false, false, tokens), Inks { label: tokens.text_secondary, name: tokens.text_muted });
        let muted = Inks { label: tokens.text_muted, name: tokens.text_muted };
        assert_eq!(inks(Some(violet), true, true, tokens), muted, "carried");
    }

    #[test]
    fn a_repository_box_is_lighter_than_the_strip_and_unlike_a_resting_tab() {
        let tokens = DesignTokens::deep_focus();
        let fill = box_fill(tokens);
        let luma = |c: Color| c.r + c.g + c.b;
        assert_ne!(fill, tokens.bg_chrome, "told from the strip");
        assert!(luma(fill) > luma(tokens.bg_chrome), "lighter than the strip");
        assert_ne!(fill, tokens.bg_sidebar, "unlike a resting tab's fill");
        assert_ne!(fill, tokens.bg_raised, "unlike the lit tab's fill");
        let style = box_style(tokens);
        assert_eq!(style.background, Some(Background::Color(fill)));
        assert_eq!(style.border.width, 1.0, "a hairline border");
        assert_eq!(style.border.radius, tokens.radius.tab.into(), "the tab radius");
    }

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

    #[test]
    fn a_long_branch_is_cut() {
        let branch = format!("feature/{}", "long-branch-name-".repeat(8));
        assert!(branch.chars().count() >= 120);
        for size in [12.0, 14.0, 18.0] {
            let reading = Reading { font: iced::Font::DEFAULT, mono: iced::Font::MONOSPACE, size, mono_size: size, dates: Default::default() };
            for (org, closable) in [(None, false), (None, true), (Some("QWK"), true), (Some("QISL.Platform.Integration"), true)] {
                let cut = tab_label(&branch, org, closable, reading);
                assert!(cut.ends_with('\u{2026}'), "{cut}");
                assert!(cut.chars().count() < branch.chars().count());
                let wide = tab_width(&cut, org, closable, reading);
                assert!(wide <= MAX_TAB, "{wide} at size {size}, org {org:?}, close {closable}");
                assert!(wide > MAX_TAB - 30.0, "cut no more than it must: {wide}");
            }
            // A long repository name is cut to two fifths of the tab, with an ellipsis, and a branch
            // that fits stays whole beside it.
            let name = "QISL.Platform.Integration";
            let cut = prefix_cut(name, reading);
            assert!(cut.ends_with('\u{2026}'), "{cut}");
            let share = crate::text_measure::width(&cut, reading.font, label_size(reading));
            assert!(share <= PREFIX_SHARE * MAX_TAB, "{share} at size {size}");
            assert_eq!(tab_label("main", Some(name), true, reading), "main", "the branch stays readable");
            assert_eq!(prefix_cut("ISL-Backend", reading), "ISL-Backend", "a short name is whole");
            // One that fits is whole, and the tab is as wide as it needs.
            let short = tab_label("main", None, true, reading);
            assert_eq!(short, "main");
            assert!(tab_width(&short, None, true, reading) < 160.0);
        }
    }
}
