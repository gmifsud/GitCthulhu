//! The dialogs that make and delete a tag.

use crate::app::{GitApp, Message};
use crate::ref_admin::{RefMessage, RefPrompt, TAG_NAME_ID};
use crate::selection::short_hash;
use crate::theme::DesignTokens;
use iced::widget::{column, row, text, text_input};
use iced::{Alignment, Color, Element};

use super::chrome::{accent_button, command_button, field_style, tick_box, Reading};
use super::confirm::{heading, modal};

pub(super) fn ref_prompt<'a>(app: &GitApp, prompt: &RefPrompt, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let remote = app.publish_box_remote();
    let (card, confirm, ready) = match prompt {
        RefPrompt::NewTag { commit_id, name, message, push } => {
            let fault = app.new_tag_fault();
            let ready = fault.is_none() && !name.trim().is_empty();
            let card = column![
                heading("New tag".to_string(), tokens, reading),
                words(format!("At commit {}.", short_hash(commit_id)), tokens.text_secondary, reading),
                field("Tag name", name, RefMessage::NameChanged, tokens, reading).id(TAG_NAME_ID),
                field("Message (optional)", message, RefMessage::TextChanged, tokens, reading),
            ]
            .push_maybe(fault.map(|fault| words(fault, tokens.removed, reading)))
            .push(words(
                "With a message, the tag also records who made it and when.".to_string(),
                tokens.text_secondary,
                reading,
            ))
            .push_maybe(remote.map(|remote| tick(format!("Push to {remote}"), *push, tokens, reading)));
            (card, "Create", ready)
        }
        RefPrompt::DeleteTag { name, everywhere } => {
            let card = column![
                heading("Delete this tag?".to_string(), tokens, reading),
                text(name.clone())
                    .font(reading.mono)
                    .size(reading.size)
                    .style(move |_| text::Style { color: Some(tokens.accent_primary) }),
                words("Its commit is not touched.".to_string(), tokens.text_secondary, reading),
            ]
            .push_maybe(remote.map(|remote| tick(format!("Also delete it on {remote}"), *everywhere, tokens, reading)));
            (card, "Delete", true)
        }
    };
    let buttons = row![
        accent_button(confirm, Message::Refs(RefMessage::Confirm), ready, tokens, reading),
        command_button("Cancel", Message::Refs(RefMessage::Cancel), true, tokens, reading),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    modal(card.push(buttons), tokens)
}

fn words<'a>(value: String, ink: Color, reading: Reading) -> Element<'a, Message> {
    text(value).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(ink) }).into()
}

fn tick<'a>(label: String, on: bool, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    tick_box(label, on, tokens, reading).on_toggle(|on| Message::Refs(RefMessage::BoxToggled(on))).into()
}

fn field<'a>(
    hint: &str,
    value: &str,
    changed: fn(String) -> RefMessage,
    tokens: DesignTokens,
    reading: Reading,
) -> text_input::TextInput<'a, Message> {
    text_input(hint, value)
        .on_input(move |typed| Message::Refs(changed(typed)))
        .on_submit(Message::Refs(RefMessage::Confirm))
        .font(reading.font)
        .size(reading.size)
        .padding(6)
        .style(field_style(tokens))
}
