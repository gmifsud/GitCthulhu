//! The Worktrees section of the left column: the worktrees of every repository the user pinned,
//! and the open repository's own, in four foldable groups: Pinned, Open in the repository,
//! Other and Hidden. It only draws `app.sidebar` (ADR 0007): no row walks the tabs, the
//! worktree list or the pins to learn about itself.

use crate::app::{GitApp, Message};
use crate::icons::Icon;
use crate::session::{same_path, shown_path};
use crate::sidebar::{landing_side, Landing, ListClick, ListDrag, ListId, SidebarFold, WorktreeRow};
use crate::theme::DesignTokens;
use core_domain::{folder_name, ListSort};
use iced::widget::{button, column, container, horizontal_space, mouse_area, row, scrollable, text, Column, Space};
use iced::{Alignment, Background, Border, Color, Element, Length, Shadow, Theme};

use super::chrome::{glyph, icon_button, one_line, quiet_button, section_header_band_style, Reading};
use super::explorer::{wt_tag, wt_tag_width};
use super::hover_row::{hover_row, LANDING_HEIGHT};
use super::repositories::{
    badge, cut_line, drag_pointer, fold_toggle, grip_slot, group_header, hung, over_text, row_inner, rows_indent, tipped, Level, Line,
    DIMMED, GRIP_WIDTH, INSET, ROW_GAP, ROW_HEIGHT, TILE_SIZE,
};

/// The slot of a pinned row's star. Any other row keeps no room for one: its star shows under the
/// pointer, at the right, beside the eye.
const STAR_WIDTH: f32 = 20.0;

/// The most of a pinned row's second line its repository's name may take.
const REPOSITORY_SHARE: f32 = 0.45;
/// Either side of the dot between that name and the branch.
const DOT_GAP: f32 = 4.0;

/// The four groups. A row's press and tips depend on which it is in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Pinned,
    Open,
    Other,
    Hidden,
}

/// The section: its header (the open repository's worktree count, "New worktree…", the sort),
/// then the groups in a scroll of their own. With no repository open only Pinned is drawn.
pub(super) fn worktrees_section<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let model = &app.sidebar;
    let folds = &app.settings.sidebar.folds;
    let has_repository = !app.sessions.is_empty();

    let header: Option<Element<'a, Message>> = has_repository.then(|| {
        let toggle = fold_toggle(
            "WORKTREES".to_string(),
            (model.shown.len() + model.hidden.len()).to_string(),
            folds.worktrees_folded,
            SidebarFold::Worktrees,
            Level::Section,
            app.shown_sidebar_width(),
            tokens,
            reading,
        );
        let by_name = app.settings.sidebar.worktree_sort == ListSort::Name;
        let band = container(
            row![
                toggle,
                icon_button(
                    Icon::Add,
                    "New worktree…",
                    "worktree-new",
                    app.tip_ready("worktree-new"),
                    Message::AskCreateWorktree,
                    !app.worktree_busy,
                    false,
                    tokens,
                    reading,
                ),
                quiet_button(if by_name { "A–Z" } else { "Manual" }, Message::WorktreeSortToggled, true, tokens, reading),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .style(move |_theme| section_header_band_style(tokens));
        let band = container(band).padding(iced::Padding { top: 6.0, right: INSET, bottom: 0.0, left: INSET });
        // After a press the layout waits for the pointer to leave: see `worktrees_make_room`.
        let mut area = mouse_area(band);
        if app.worktrees_header_held() {
            area = area.on_exit(Message::WorktreesHeaderLeft);
        }
        area.into()
    });
    let mut section = column![].spacing(6).width(Length::Fill);
    if let Some(header) = header {
        section = section.push(header);
    }
    // Folded: the header only, with a repository open or not.
    if folds.worktrees_folded {
        return section.into();
    }

    // A drag counts in a list only while that list can reorder.
    let pin_drag = app.list_drag.as_ref().filter(|drag| drag.list == ListId::Pinned && app.can_drag(ListId::Pinned));
    let tree_drag =
        app.list_drag.as_ref().filter(|drag| drag.list == ListId::Worktrees && app.can_drag(ListId::Worktrees));
    // The landing line needs the whole order, and is worked out only while a drag is on.
    let pin_order: Vec<&str> =
        if pin_drag.is_some() { model.pinned.iter().map(|row| row.path.as_str()).collect() } else { Vec::new() };
    let tree_order: Vec<&str> = if tree_drag.is_some() {
        app.worktree_catalogue.iter().map(|entry| entry.path.as_str()).collect()
    } else {
        Vec::new()
    };

    let mut content = column![].spacing(ROW_GAP).width(Length::Fill).padding(iced::Padding {
        top: 4.0,
        right: INSET,
        bottom: 4.0,
        left: INSET,
    });
    let pinned: Vec<&WorktreeRow> = model.pinned.iter().collect();
    content = group(
        app,
        content,
        "Pinned".to_string(),
        &pinned,
        folds.pinned_folded,
        SidebarFold::Pinned,
        Group::Pinned,
        (pin_drag, &pin_order),
        tokens,
        reading,
    );
    if has_repository {
        let root = app.repository_root().unwrap_or_default();
        let open: Vec<&WorktreeRow> = model.open().collect();
        content = group(
            app,
            content,
            format!("Open in {}", app.settings.sidebar.name_of(&root)),
            &open,
            folds.open_folded,
            SidebarFold::Open,
            Group::Open,
            (tree_drag, &tree_order),
            tokens,
            reading,
        );
        let other: Vec<&WorktreeRow> = model.other().collect();
        content = group(
            app,
            content,
            "Other".to_string(),
            &other,
            !folds.other_open,
            SidebarFold::Other,
            Group::Other,
            (tree_drag, &tree_order),
            tokens,
            reading,
        );
        for worktree in &app.missing_worktrees {
            content = content.push(missing_row(app, worktree, root.clone(), tokens, reading));
        }
        let hidden: Vec<&WorktreeRow> = model.hidden.iter().collect();
        content = group(
            app,
            content,
            "Hidden".to_string(),
            &hidden,
            !folds.hidden_open,
            SidebarFold::Hidden,
            Group::Hidden,
            (tree_drag, &tree_order),
            tokens,
            reading,
        );
    }
    section.push(scrollable(content).height(Length::Fill)).into()
}

/// One group: its header with the count after the title, and its rows hung under it unless it is
/// folded. A group with no rows is not drawn.
#[allow(clippy::too_many_arguments)]
fn group<'a>(
    app: &'a GitApp,
    content: Column<'a, Message>,
    title: String,
    rows: &[&'a WorktreeRow],
    folded: bool,
    fold: SidebarFold,
    which: Group,
    (drag, order): (Option<&ListDrag>, &[&str]),
    tokens: DesignTokens,
    reading: Reading,
) -> Column<'a, Message> {
    if rows.is_empty() {
        return content;
    }
    let count = rows.len().to_string();
    let toggle = fold_toggle(title, count, folded, fold, Level::Group, app.shown_sidebar_width(), tokens, reading);
    let mut content = content.push(group_header(toggle));
    if folded {
        return content;
    }
    let list = if which == Group::Pinned { ListId::Pinned } else { ListId::Worktrees };
    let draggable = app.can_drag(list);
    let mut list_rows = column![].spacing(ROW_GAP).width(Length::Fill);
    for row in rows {
        let landing = drag.and_then(|drag| landing_side(order, drag, &row.path));
        list_rows = list_rows.push(worktree_row(app, row, which, drag, landing, draggable, tokens, reading));
    }
    // Leaving the group while dragging means "not here": letting go then drops nothing.
    let list_rows: Element<'a, Message> = if drag.is_some() {
        mouse_area(list_rows).on_exit(Message::ListDragLeft).interaction(drag_pointer(drag)).into()
    } else {
        list_rows.into()
    };
    content = content.push(hung(list_rows, tokens, reading));
    content
}

/// A worktree whose folder is missing. A press opens the menu that puts it right.
fn missing_row<'a>(
    app: &'a GitApp,
    worktree: &core_domain::MissingWorktree,
    repository: String,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let small = crate::appearance::step_down(reading.size, 2.0, 10.0);
    let indent = GRIP_WIDTH + 6.0;
    let room = row_inner(app) - rows_indent(reading) - indent;
    let lines = column![
        cut_line(folder_name(&worktree.path), reading.font, reading.size, tokens.text_muted, room),
        cut_line(&crate::new_worktree::missing_note(worktree), reading.font, small, tokens.text_muted, room),
    ]
    .width(Length::Fill);
    let lines = tipped(app, lines.into(), shown_path(&worktree.path), tokens, reading);
    let base = container(row![Space::with_width(Length::Fixed(indent)), lines].align_y(Alignment::Center))
        .width(Length::Fill)
        .height(Length::Fixed(ROW_HEIGHT))
        .center_y(Length::Fixed(ROW_HEIGHT))
        .padding([0, 6]);
    let menu = Message::OpenContextMenu {
        target: crate::context_menu::ContextTarget::MissingWorktree { repository, worktree: worktree.clone() },
    };
    hung(
        mouse_area(hover_row(base).fill(tokens.bg_raised, tokens.radius.item))
            .on_press(menu.clone())
            .on_right_press(menu)
            .interaction(iced::mouse::Interaction::Pointer)
            .into(),
        tokens,
        reading,
    )
}

/// A flat control for the hover layer: clear at rest, raised under the pointer.
fn layer_button<'a>(
    icon: Icon,
    ink: Color,
    size: f32,
    message: Message,
    tokens: DesignTokens,
    reading: &Reading,
) -> Element<'a, Message> {
    button(glyph(icon, size, ink, reading))
        .padding([2, 3])
        .on_press(message)
        .style(move |_theme, status| {
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(Background::Color(if hot { tokens.border } else { Color::TRANSPARENT })),
                text_color: ink,
                border: Border { radius: tokens.radius.control.into(), ..Border::default() },
                shadow: Shadow::default(),
            }
        })
        .into()
}

/// One worktree: a grip, (in Pinned its star and the repository's badge), its name over its branch,
/// and under the pointer the star and the eye. Press anywhere to open it, or to drag it when the list can
/// reorder.
#[allow(clippy::too_many_arguments)]
fn worktree_row<'a>(
    app: &'a GitApp,
    entry: &'a WorktreeRow,
    which: Group,
    drag: Option<&ListDrag>,
    landing: Option<Landing>,
    draggable: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let small = crate::appearance::step_down(reading.size, 2.0, 10.0);
    let dragging = drag.is_some();
    let carried = drag.is_some_and(|drag| same_path(&drag.item, &entry.path));
    let front = entry.in_front;
    let name_ink = if carried || entry.missing {
        tokens.text_muted
    } else if entry.has_tab || front {
        tokens.text_primary
    } else {
        tokens.text_secondary
    };
    let branch_ink = if carried || entry.missing {
        tokens.text_muted
    } else {
        entry.colour.unwrap_or(tokens.text_secondary)
    };

    // What the grip, the star, the badge and the gaps leave for the two lines of text.
    let star_room = if entry.pinned { STAR_WIDTH + 6.0 } else { 0.0 };
    let badge_room = if which == Group::Pinned { TILE_SIZE + 8.0 } else { 0.0 };
    let room = row_inner(app) - rows_indent(reading) - GRIP_WIDTH - 6.0 - star_room - badge_room;
    // The name line: a dot when the worktree has a tab, the name, "Default".
    let mut name_line = row![].spacing(4).align_y(Alignment::Center);
    let mut name_room = room;
    if entry.has_tab {
        name_line = name_line.push(glyph(Icon::CircleFilled, small - 3.0, tokens.text_muted, &reading));
        name_room -= small - 3.0 + 4.0;
    }
    if entry.is_default {
        name_room -= wt_tag_width("Default", reading) + 4.0;
    }
    name_line = name_line.push(cut_line(&entry.name, reading.font, reading.size, name_ink, name_room));
    if entry.is_default {
        name_line = name_line.push(wt_tag("Default", tokens, reading));
    }
    let branch_text = if entry.missing { "missing" } else { entry.branch.as_str() };
    // Pins are of any repository, so a pinned row names its own before the branch, unless it is the
    // repository's own folder and its name says so already.
    let repository = app.settings.sidebar.name_of(&entry.repository);
    let branch_line = if which == Group::Pinned && repository != entry.name {
        // Cut once, then drawn as wide as it is: the branch has all the rest.
        let named = crate::text_measure::ellipsize(repository, reading.font, small, room * REPOSITORY_SHARE);
        let dot = if branch_text.is_empty() { "" } else { "\u{b7}" };
        let taken = [named.as_str(), dot].map(|part| crate::text_measure::width(part, reading.font, small) + DOT_GAP).iter().sum::<f32>();
        let quiet = |part: String| {
            let part = text(part).font(reading.font).size(small).wrapping(iced::widget::text::Wrapping::None);
            one_line(part.style(move |_| text::Style { color: Some(tokens.text_muted) }), small, Length::Shrink)
        };
        row![quiet(named), quiet(dot.to_string()), cut_line(branch_text, reading.font, small, branch_ink, room - taken)]
            .spacing(DOT_GAP)
            .into()
    } else {
        cut_line(branch_text, reading.font, small, branch_ink, room)
    };
    // One tip for the labels: the whole folder and branch. No other tip is inside it.
    let path = shown_path(&entry.path);
    let tip = if entry.branch.is_empty() { path } else { format!("{path}\n{}", entry.branch) };
    let labels = tipped(app, column![name_line, branch_line].width(Length::Fill).into(), tip, tokens, reading);

    let grip_tip = if draggable { "Drag to reorder" } else { "Sorted A–Z: switch to Manual to reorder" };
    let grip_ink = if draggable {
        tokens.text_muted
    } else {
        Color { a: tokens.text_muted.a * DIMMED, ..tokens.text_muted }
    };
    let grip = tipped(app, grip_slot(grip_ink, small, &reading), grip_tip.to_string(), tokens, reading);

    let star = entry.pinned.then(|| {
        container(glyph(Icon::StarFull, small + 2.0, tokens.accent_primary, &reading))
            .center_x(Length::Fixed(STAR_WIDTH))
            .center_y(Length::Fill)
    });

    let mut rest = row![].spacing(8).width(Length::Fill).height(Length::Fill).align_y(Alignment::Center);
    if which == Group::Pinned {
        rest = rest.push(tipped(app, badge(&entry.badge, false, carried, tokens, reading), shown_path(&entry.repository), tokens, reading));
    }
    rest = rest.push(labels);
    let base = container(row![grip].push_maybe(star).push(rest).spacing(6).height(Length::Fill).align_y(Alignment::Center))
        .width(Length::Fill)
        .height(Length::Fixed(ROW_HEIGHT))
        .padding([0, 6])
        .style(move |_theme: &Theme| container::Style {
            background: front.then_some(Background::Color(tokens.bg_raised)),
            border: Border {
                color: if front { tokens.accent_primary } else { Color::TRANSPARENT },
                width: if front { 1.0 } else { 0.0 },
                radius: tokens.radius.item.into(),
            },
            ..container::Style::default()
        });

    // Under the pointer: a brighter grip over the one at rest, a pinned row's star as a button in
    // the slot the base's star holds, and at the right of the branch, clear of "Default", the star
    // of any other row and the eye.
    let mut layer = row![].width(Length::Fill).height(Length::Fill).padding([0, 6]).spacing(6).align_y(Alignment::Center);
    layer = layer.push(if draggable {
        grip_slot(tokens.text_secondary, small, &reading)
    } else {
        Space::new(Length::Fixed(GRIP_WIDTH), Length::Shrink).into()
    });
    let star_button = layer_button(
        if entry.pinned { Icon::StarFull } else { Icon::StarEmpty },
        if entry.pinned { tokens.accent_primary } else { tokens.text_muted },
        small + 2.0,
        Message::WorktreePinToggled { repository: entry.repository.clone(), path: entry.path.clone() },
        tokens,
        &reading,
    );
    let star_button = tipped(app, star_button, if entry.pinned { "Unpin" } else { "Pin" }.to_string(), tokens, reading);
    let mut actions = row![].align_y(Alignment::Center);
    if entry.pinned {
        layer = layer.push(container(star_button).center_x(Length::Fixed(STAR_WIDTH)));
    } else {
        actions = actions.push(star_button);
    }
    layer = layer.push(horizontal_space());
    // Hiding is per repository, and the open one's is the only one that can be changed here.
    if !entry.foreign {
        let hidden = which == Group::Hidden;
        let eye = layer_button(
            if hidden { Icon::Eye } else { Icon::EyeClosed },
            tokens.text_muted,
            small + 1.0,
            Message::WorktreeHiddenToggled { path: entry.path.clone() },
            tokens,
            &reading,
        );
        actions = actions.push(tipped(app, eye, if hidden { "Show" } else { "Hide" }.to_string(), tokens, reading));
    }
    if !entry.pinned || !entry.foreign {
        layer = layer.push(over_text(Line::Second, actions, tokens, reading));
    }
    let mut lit = hover_row(base).hover(layer).still(app.pointer_is_carrying()).landing(landing, tokens.accent_primary, ROW_GAP, LANDING_HEIGHT);
    if !front {
        lit = lit.fill(tokens.bg_raised, tokens.radius.item);
    }

    // The whole row is the handle. A list that cannot reorder presses straight to a click.
    let marks = crate::context_menu::WorktreeMarks {
        pinned: entry.pinned,
        hidden: which == Group::Hidden,
        in_pinned_list: which == Group::Pinned,
        foreign: entry.foreign,
        locked: entry.locked.is_some(),
        tab: false,
    };
    let mut area = mouse_area(lit).on_right_press(Message::OpenContextMenu {
        target: crate::context_menu::ContextTarget::Worktree {
            path: entry.path.clone(),
            branch: if entry.branch == crate::sidebar::DETACHED { String::new() } else { entry.branch.clone() },
            is_main: entry.is_default,
            repository: entry.repository.clone(),
            marks,
        },
    });
    if which == Group::Pinned {
        area = area.on_press(Message::ListPressed {
            list: ListId::Pinned,
            item: entry.path.clone(),
            click: ListClick::OpenWorktree { repository: entry.repository.clone() },
        });
    } else if draggable {
        area = area.on_press(Message::ListPressed {
            list: ListId::Worktrees,
            item: entry.path.clone(),
            click: ListClick::OpenWorktree { repository: entry.repository.clone() },
        });
    } else {
        area = area.on_press(Message::SidebarWorktreeClicked {
            repository: entry.repository.clone(),
            path: entry.path.clone(),
        });
    }
    // Rows report the pointer entering only while a drag is on: never a message per move.
    if dragging {
        area = area.on_enter(Message::ListDragOver(entry.path.clone()));
    } else {
        // A click opens it. Not the grab hand, which Windows shows as a move arrow.
        area = area.interaction(iced::mouse::Interaction::Pointer);
    }
    area.into()
}
