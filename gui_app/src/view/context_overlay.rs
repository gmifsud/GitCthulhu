//! Floating context menu for commits, local branches, and WIP change rows.

use crate::app::{GitApp, Message};
use crate::context_menu::{context_actions, view_choice_ticked, ListFacts};
use crate::icons::Icon;
use crate::reachability::session_head_tip;
use crate::theme::DesignTokens;
use iced::widget::{button, column, container, mouse_area, opaque, row, text, Space};
use iced::{Alignment, Background, Border, Element, Length, Padding, Shadow, Size, Theme};

use super::chrome::{glyph, one_line_height, Reading};

const PANEL_WIDTH: f32 = 280.0;
const ITEM_SPACING: f32 = 2.0;
const ITEM_PADDING: [f32; 2] = [6.0, 10.0];

/// The panel's height for `items` rows: each row is one line plus its padding, inside the list's
/// `inset` (the popup inset, which keeps the rounded hover fills clear of the panel's corners).
fn panel_height(items: usize, inset: f32, reading: Reading) -> f32 {
    let row = one_line_height(reading.size) + ITEM_PADDING[0] * 2.0;
    let gaps = items.saturating_sub(1) as f32 * ITEM_SPACING;
    items as f32 * row + gaps + inset * 2.0 + 2.0
}

/// Where the panel's top-left goes: at the pointer, moved left to stay inside the window, and
/// opened upwards from the pointer when it would run off the bottom. A zero window size (no
/// resize event yet) leaves it at the pointer.
pub(super) fn menu_origin(pointer: (f32, f32), window: Size, panel: Size) -> (f32, f32) {
    let (x, y) = pointer;
    let left = if window.width > 0.0 { x.min(window.width - panel.width) } else { x };
    let top = if window.height > 0.0 && y + panel.height > window.height { y - panel.height } else { y };
    (left.max(0.0), top.max(0.0))
}

pub(super) fn context_menu_overlay<'a>(
    app: &'a GitApp,
    tokens: DesignTokens,
    reading: Reading,
) -> Option<Element<'a, Message>> {
    let menu = app.context_menu.as_ref()?;
    let session = app.session();
    let head = session_head_tip(
        &session.state.branches,
        session
            .state
            .current_status
            .as_ref()
            .and_then(|status| status.head_commit_id.as_deref()),
    );
    // Where a chip's workspace stands among the others decides which way it can move.
    let sets = &app.settings.sidebar.sets;
    let set_at = match menu.target {
        crate::context_menu::ContextTarget::Set { id } => sets.iter().position(|set| set.id == id),
        _ => None,
    };
    let lists = ListFacts {
        repositories_manual: app.settings.sidebar.repository_sort == core_domain::ListSort::Manual,
        worktrees_manual: app.settings.sidebar.worktree_sort == core_domain::ListSort::Manual,
        // A workspace has a choice of its own.
        group_by_kind: app.settings.sidebar.picked_set().map_or(!app.settings.sidebar.group_by_kind_off, |set| set.grouped),
        set_is_first: set_at == Some(0),
        set_is_last: set_at.is_some_and(|at| at + 1 == sets.len()),
        row_pinned: match &menu.target {
            crate::context_menu::ContextTarget::SetRow { item, .. } => app.settings.sidebar.is_pinned(item.folder()),
            _ => false,
        },
        tidy: menu.tidy,
        // An organisation is for Backends and Frontends only.
        organisable: menu
            .target
            .repository()
            .is_some_and(|repository| matches!(app.repository_kind(repository), core_domain::RepoKind::Backend | core_domain::RepoKind::Frontend)),
    };
    let actions = context_actions(
        &menu.target,
        &app.worktree_catalogue,
        &session.state.branches,
        head.as_deref(),
        session.head_is_merge(),
        session.state.loading,
        session.state.current_status.as_ref().is_some_and(|status| status.tracking.is_none()),
        lists,
        &menu.page,
        &session.state.remotes,
    );
    let items = actions.len();
    let mut list = column![].spacing(ITEM_SPACING).padding(tokens.space.popup_inset);
    for action in actions {
        let kind = action.kind.clone();
        let enabled = action.enabled;
        let ink = if enabled { tokens.text_primary } else { tokens.text_muted };
        let label = text(action.label.clone())
            .font(reading.font)
            .size(reading.size)
            .style(move |_| text::Style { color: Some(ink) });
        // The menu of the list's order ticks the choices in force.
        let label: Element<'a, Message> = match view_choice_ticked(&kind, lists) {
            Some(ticked) => row![
                container(if ticked { glyph(Icon::Check, reading.size, tokens.accent_primary, &reading) } else { Space::new(0, 0).into() })
                    .width(Length::Fixed(reading.size + 4.0)),
                label,
            ]
            .align_y(Alignment::Center)
            .into(),
            None => label.into(),
        };
        list = list.push(
            button(label)
            .width(Length::Fill)
            .padding(ITEM_PADDING)
            .on_press_maybe(enabled.then_some(Message::ContextMenuAction(kind)))
            .style(move |_theme, status| {
                let hot = matches!(status, iced::widget::button::Status::Hovered) && enabled;
                iced::widget::button::Style {
                    background: hot.then_some(Background::Color(tokens.bg_raised)),
                    text_color: ink,
                    border: Border { radius: tokens.radius.item.into(), ..Border::default() },
                    shadow: Shadow::default(),
                }
            }),
        );
    }

    let panel = container(list)
        .width(Length::Fixed(PANEL_WIDTH))
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_chrome)),
            text_color: Some(tokens.text_primary),
            border: Border {
                color: tokens.chip_border,
                width: 1.0,
                radius: tokens.radius.popup.into(),
            },
            shadow: tokens.shadow.popup,
        });

    let (left, top) = menu_origin(
        (menu.x, menu.y),
        app.window_size(),
        Size::new(PANEL_WIDTH, panel_height(items, tokens.space.popup_inset, reading)),
    );

    // A left click or a wheel turn on the backdrop dismisses. A right press is left alone, so
    // it reaches the row underneath and opens that row's menu instead; one on empty space is
    // closed by `GitApp::subscription`. The panel is opaque: a press on it never falls through.
    Some(
        mouse_area(
            container(opaque(panel))
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(Padding {
                    top,
                    right: 0.0,
                    bottom: 0.0,
                    left,
                })
                .style(move |_theme: &Theme| container::Style {
                    background: Some(Background::Color(iced::Color {
                        a: 0.20,
                        ..tokens.bg_app
                    })),
                    text_color: None,
                    border: Border::default(),
                    shadow: Shadow::default(),
                }),
        )
        .on_press(Message::CloseContextMenu)
        .on_scroll(|_| Message::CloseContextMenu)
        .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::menu_origin;
    use iced::Size;

    const WINDOW: Size = Size::new(1200.0, 800.0);
    const PANEL: Size = Size::new(280.0, 300.0);

    #[test]
    fn a_menu_opens_at_the_pointer_when_it_fits() {
        assert_eq!(menu_origin((100.0, 120.0), WINDOW, PANEL), (100.0, 120.0));
    }

    #[test]
    fn a_menu_near_the_right_edge_moves_left_to_stay_inside() {
        assert_eq!(menu_origin((1100.0, 120.0), WINDOW, PANEL), (920.0, 120.0));
    }

    #[test]
    fn a_menu_near_the_bottom_opens_upwards_from_the_pointer() {
        assert_eq!(menu_origin((100.0, 700.0), WINDOW, PANEL), (100.0, 400.0));
        // Taller than the room above as well: it starts at the top.
        assert_eq!(menu_origin((100.0, 200.0), Size::new(1200.0, 250.0), PANEL), (100.0, 0.0));
    }

    #[test]
    fn before_the_window_size_is_known_the_menu_stays_at_the_pointer() {
        assert_eq!(menu_origin((1100.0, 700.0), Size::ZERO, PANEL), (1100.0, 700.0));
    }
}
