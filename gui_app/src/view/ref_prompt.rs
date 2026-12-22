//! The dialogs that change tags, remotes and the branches on them.

use crate::app::{GitApp, Message};
use crate::opening::redact;
use crate::ref_admin::{RefMessage, RefPrompt, REF_NAME_ID};
use crate::selection::short_hash;
use crate::theme::DesignTokens;
use iced::widget::{column, row, text, text_input};
use iced::{Alignment, Color, Element};

use super::chrome::{accent_button, command_button, field_style, tick_box, Reading};
use super::confirm::{heading, modal};

pub(super) fn ref_prompt<'a>(app: &GitApp, prompt: &RefPrompt, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let remote = app.publish_box_remote();
    let fault = app.ref_prompt_fault().map(|fault| words(fault, tokens.removed, reading));
    let plain = |value: String| words(value, tokens.text_secondary, reading);
    let named = |value: &str| in_mono(value, tokens.accent_primary, reading);
    let (card, confirm) = match prompt {
        RefPrompt::NewTag { commit_id, name, message, push } => {
            let card = column![
                heading("New tag".to_string(), tokens, reading),
                words(format!("At commit {}.", short_hash(commit_id)), tokens.text_secondary, reading),
                field("Tag name", name, RefMessage::NameChanged, tokens, reading).id(REF_NAME_ID),
                field("Message (optional)", message, RefMessage::TextChanged, tokens, reading),
            ]
            .push_maybe(fault)
            .push(words(
                "With a message, the tag also records who made it and when.".to_string(),
                tokens.text_secondary,
                reading,
            ))
            .push_maybe(remote.map(|remote| tick(format!("Push to {remote}"), *push, tokens, reading)));
            (card, "Create")
        }
        RefPrompt::DeleteTag { name, everywhere } => {
            let card = column![
                heading("Delete this tag?".to_string(), tokens, reading),
                named(name),
                words("Its commit is not touched.".to_string(), tokens.text_secondary, reading),
            ]
            .push_maybe(remote.map(|remote| tick(format!("Also delete it on {remote}"), *everywhere, tokens, reading)));
            (card, "Delete")
        }
        RefPrompt::DeleteRemoteBranch { found, local_too } => {
            let mut card = column![
                heading(format!("Delete this branch on {}?", found.remote), tokens, reading),
                named(&found.branch),
            ];
            card = match found.only_there_count {
                0 => card.push(plain("Every commit on it is also on another branch.".to_string())),
                count => {
                    let title = if count == 1 {
                        "1 commit is on no other branch here:".to_string()
                    } else {
                        format!("{count} commits are on no other branch here:")
                    };
                    let mut list = column![].spacing(4);
                    for line in &found.only_there {
                        list = list.push(in_mono(line, tokens.text_primary, reading));
                    }
                    let more = count.saturating_sub(found.only_there.len());
                    let list = list.push_maybe((more > 0).then(|| plain(format!("and {more} more"))));
                    card.push(words(title, tokens.removed, reading)).push(list)
                }
            };
            card = if found.local_can_go {
                card.push(tick("Also delete the local branch".to_string(), *local_too, tokens, reading))
            } else {
                card.push(plain("A local branch of that name stays.".to_string()))
            };
            (card, "Delete")
        }
        RefPrompt::AddRemote { name, address } => {
            let card = column![
                heading("Add remote".to_string(), tokens, reading),
                field("Name", name, RefMessage::NameChanged, tokens, reading).id(REF_NAME_ID),
                field("Address", address, RefMessage::TextChanged, tokens, reading),
            ]
            .push_maybe(fault)
            .push(plain("Its branches are fetched straight away.".to_string()));
            (card, "Add")
        }
        RefPrompt::EditRemote { was, name, address } => {
            let push = was.push_address.as_ref();
            let card = column![
                heading(format!("Edit {}", was.name), tokens, reading),
                field("Name", name, RefMessage::NameChanged, tokens, reading).id(REF_NAME_ID),
                field("Address", address, RefMessage::TextChanged, tokens, reading),
            ]
            .push_maybe(fault)
            .push_maybe((redact(&was.address) != was.address).then(|| {
                plain("*** stands for a user name, password or token. It is kept unless you type another address.".to_string())
            }))
            .push_maybe(push.map(|push| plain(format!("Pushes go to {}, which stays as it is.", redact(push)))));
            (card, "Save")
        }
        RefPrompt::RemoveRemote(was) => {
            let leaving = match was.branches {
                0 => "Nothing on the server changes.".to_string(),
                1 => "Its branch leaves the list. Nothing on the server changes.".to_string(),
                count => format!("Its {count} branches leave the list. Nothing on the server changes."),
            };
            let followers = (!was.followers.is_empty())
                .then(|| plain(format!("Local branches that will no longer have an upstream: {}.", was.followers.join(", "))));
            let card = column![
                heading("Remove this remote?".to_string(), tokens, reading),
                named(&was.name),
                plain(leaving),
            ]
            .push_maybe(followers);
            (card, "Remove")
        }
    };
    let buttons = row![
        accent_button(confirm, Message::Refs(RefMessage::Confirm), app.ref_prompt_ready(), tokens, reading),
        command_button("Cancel", Message::Refs(RefMessage::Cancel), true, tokens, reading),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    modal(card.push(buttons), tokens)
}

fn words<'a>(value: String, ink: Color, reading: Reading) -> Element<'a, Message> {
    text(value).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(ink) }).into()
}

fn in_mono<'a>(value: &str, ink: Color, reading: Reading) -> Element<'a, Message> {
    text(value.to_string()).font(reading.mono).size(reading.size).style(move |_| text::Style { color: Some(ink) }).into()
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
