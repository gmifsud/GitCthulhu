//! The floating dock: Fetch, Pull, Push and Stash with the terminal's switch, on a card over the
//! bottom of the window, or where its grip was dragged to. A pin puts the buttons back in the header and an eye hides the dock.

use crate::app::{GitApp, Message};
use crate::icons::Icon;
use crate::theme::DesignTokens;
use crate::dock_drag::{CARD_ID, MARGIN};
use core_domain::{DockPlace, DockSpot};
use iced::widget::{column, container, mouse_area, opaque, row, Space};
use iced::{mouse, Alignment, Background, Border, Color, Element, Length, Shadow, Theme, Vector};

use super::chrome::{icon_button, padded_button, upright_hairline, Reading};

/// How far the dock stands above the window's bottom edge: clear of the status bar and of the
/// folded terminal's header.
const DOCK_LIFT: f32 = 64.0;
const DOCK_PADDING: [f32; 2] = [6.0, 10.0];
const DOCK_SPACING: f32 = 6.0;
const RULE_HEIGHT: f32 = 18.0;
/// Around the grip's dots, so there is enough to take hold of.
const GRIP_PADDING: [f32; 2] = [8.0, 4.0];
const SHADOW_ALPHA: f32 = 0.35;
const SHADOW_DROP: f32 = 4.0;
const SHADOW_BLUR: f32 = 16.0;
const PIN_TIP_KEY: &str = "dock-pin";
const HIDE_TIP_KEY: &str = "dock-hide";

/// A short upright rule between two groups of buttons.
pub(super) fn rule<'a>(tokens: DesignTokens) -> Element<'a, Message> {
    container(upright_hairline(tokens)).height(Length::Fixed(RULE_HEIGHT)).into()
}

/// Create branch, Git flow, Git LFS, Bisect, Custom actions and Clean up, each an icon with its
/// name under the pointer. The same group in the header and on the floating dock; empty where
/// the tools are not shown.
pub(super) fn tools<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let mut group = row![].spacing(DOCK_SPACING).align_y(Alignment::Center);
    let shown = crate::dock_tools::DockTool::shown(app.settings.sync_dock);
    for tool in crate::dock_tools::DockTool::ALL.into_iter().filter(|_| shown) {
        let message = tool.message();
        let enabled = message.is_some();
        group = group.push(icon_button(
            tool.icon(),
            tool.tip(),
            tool.tip_key(),
            app.tip_ready(tool.tip_key()),
            // Never sent while the tool is disabled.
            message.unwrap_or(Message::SyncDockPlaced(DockPlace::Floating)),
            enabled,
            false,
            tokens,
            reading,
        ));
    }
    group.into()
}

/// The dots the dock is dragged by.
fn handle<'a>(app: &'a GitApp, tokens: DesignTokens) -> Element<'a, Message> {
    mouse_area(container(super::settings::grip(tokens)).padding(GRIP_PADDING))
        .on_press(Message::DockDragStarted)
        .interaction(if app.dock.is_held() { mouse::Interaction::Grabbing } else { mouse::Interaction::Grab })
        .into()
}

/// The room before and after the card along one axis, for a share of it. Never a portion of 0,
/// which iced takes for "all of it".
fn around(share: u16) -> [Length; 2] {
    let before = share.min(DockSpot::WHOLE);
    [before, DockSpot::WHOLE - before].map(|portion| Length::FillPortion(portion.max(1)))
}

/// The dock's layer over the window: empty unless the buttons float.
pub(super) fn dock_layer<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    if app.settings.sync_dock != DockPlace::Floating {
        return Space::new(Length::Shrink, Length::Shrink).into();
    }
    let rule = || rule(tokens);
    let card = container(
        row![
            handle(app, tokens),
            super::top_bar::sync_group(app, tokens, reading),
            rule(),
            padded_button(
                Icon::Terminal,
                "Terminal".to_string(),
                super::top_bar::SYNC_PADDING,
                Message::ToggleTerminal,
                true,
                app.terminal_open,
                tokens,
                reading,
            ),
            rule(),
            tools(app, tokens, reading),
            rule(),
            icon_button(
                Icon::Pin,
                "Pin these buttons in the header",
                PIN_TIP_KEY,
                app.tip_ready(PIN_TIP_KEY),
                Message::SyncDockPlaced(DockPlace::Bar),
                true,
                false,
                tokens,
                reading,
            ),
            icon_button(
                Icon::EyeClosed,
                "Hide the dock (a button in the header shows it again)",
                HIDE_TIP_KEY,
                app.tip_ready(HIDE_TIP_KEY),
                Message::SyncDockPlaced(DockPlace::Hidden),
                true,
                false,
                tokens,
                reading,
            ),
        ]
        .spacing(DOCK_SPACING)
        .align_y(Alignment::Center),
    )
    .id(container::Id::new(CARD_ID))
    .padding(DOCK_PADDING)
    .style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(tokens.bg_raised)),
        text_color: Some(tokens.text_secondary),
        border: Border { color: tokens.border, width: 1.0, radius: tokens.radius.card.into() },
        shadow: Shadow {
            color: Color { a: SHADOW_ALPHA, ..Color::BLACK },
            offset: Vector::new(0.0, SHADOW_DROP),
            blur_radius: SHADOW_BLUR,
        },
    });
    let ([left, right], [above, below]) = match app.dock.place {
        Some(spot) => (around(spot.across), around(spot.down)),
        None => ([Length::Fill; 2], [Length::Fill, Length::Fixed(DOCK_LIFT - MARGIN)]),
    };
    let beside = |width| Space::new(width, Length::Shrink);
    let over = |height| Space::new(Length::Shrink, height);
    // The card takes the clicks on it, gaps included; everywhere else they reach the window.
    container(column![over(above), row![beside(left), opaque(card), beside(right)], over(below)])
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(MARGIN)
        .into()
}
