//! The lines that offer back a deleted branch, and the commits before they were rewritten.

use crate::app::{GitApp, Message};
use crate::branch_removal::BranchRemovalMessage;
use crate::selection::short_hash;
use crate::theme::DesignTokens;
use crate::tidy::{commits, TidyMessage};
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
    let send = Message::BranchRemoval;
    notice(told, ("Restore", send(BranchRemovalMessage::Restore), idle), send(BranchRemovalMessage::Dismiss), tokens, reading)
}

pub(super) fn tidied_notice<'a>(app: &GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let Some(was) = app.tidied() else {
        return Space::new(Length::Fill, Length::Fixed(0.0)).into();
    };
    let session = app.session();
    let idle = !session.state.loading && app.current_operation().is_none();
    let told = format!("Rewrote {}.", commits(was.count));
    notice(told, ("Undo", Message::Tidy(TidyMessage::Undo), idle), Message::Tidy(TidyMessage::Dismiss), tokens, reading)
}

fn notice<'a>(
    told: String,
    (label, back, enabled): (&'static str, Message, bool),
    dismiss: Message,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    container(
        row![
            one_line(
                text(told).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(tokens.text_primary) }),
                reading.size,
                Length::Fill,
            ),
            accent_button(label, back, enabled, tokens, reading),
            command_button("Dismiss", dismiss, true, tokens, reading),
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
