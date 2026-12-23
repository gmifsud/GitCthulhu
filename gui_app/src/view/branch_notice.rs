//! The line that offers a deleted branch back.

use crate::app::{GitApp, Message};
use crate::branch_removal::BranchRemovalMessage;
use crate::selection::short_hash;
use crate::theme::DesignTokens;
use iced::widget::{container, row, text, Space};
use iced::{Alignment, Background, Border, Element, Length, Theme};

use super::chrome::{accent_button, command_button, one_line, Reading};

/// The line, or an empty strip. Always one widget, so the tree under it keeps its state.
pub(super) fn deleted_branch_notice<'a>(app: &GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let Some(was) = app.deleted_branch() else {
        return Space::new(Length::Fill, Length::Fixed(0.0)).into();
    };
    let idle = !app.session().state.loading;
    let told = format!("Deleted {}, which was at {}.", was.name, short_hash(&was.tip));
    container(
        row![
            one_line(
                text(told).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(tokens.text_primary) }),
                reading.size,
                Length::Fill,
            ),
            accent_button("Restore", Message::BranchRemoval(BranchRemovalMessage::Restore), idle, tokens, reading),
            command_button("Dismiss", Message::BranchRemoval(BranchRemovalMessage::Dismiss), true, tokens, reading),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([4, 12])
    .style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(tokens.bg_raised)),
        border: Border { color: tokens.border, width: 1.0, radius: tokens.radius.pane.into() },
        ..container::Style::default()
    })
    .into()
}
