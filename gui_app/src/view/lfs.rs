//! The Git LFS dialog: how LFS stands here, the patterns tracked, and the files still to come.
//! Design: `docs/superpowers/specs/2026-12-25-git-lfs-design.md`.

use crate::app::{GitApp, Message};
use crate::lfs::{files_words, LfsMessage, LfsPrompt};
use crate::ref_admin::{RefMessage, REF_NAME_ID};
use crate::theme::DesignTokens;
use iced::widget::{column, row, text, text_input, Column};
use iced::{Alignment, Color, Element, Length};

use super::chrome::{accent_button, command_button, field_style, Reading};
use super::confirm::{heading, hung_modal};

const CARD_WIDTH: f32 = 560.0;
const FIELD_PADDING: f32 = 6.0;
const NOT_INSTALLED: &str = "git-lfs is not installed on this machine, so there is nothing to show. \
     Install it from git-lfs.com, then open this again.";
const NOT_SET_UP: &str = "This repository is not set up for LFS: tracked files would be committed whole, \
     or pushed without their content.";
const SET_UP_DOES: &str = "Set up changes this repository only, not your own git settings.";
const TRACK_DOES: &str = "Track only writes .gitattributes, which you then review and commit. Nothing is committed for you.";
const ELSEWHERE: &str = "named by a file in a folder; edit that file to stop it";

pub(super) fn lfs_dialog<'a>(app: &GitApp, prompt: &'a LfsPrompt, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let plain = |value: &str| words(value.to_string(), tokens.text_secondary, reading);
    let send = |message: LfsMessage| Message::Refs(RefMessage::Lfs(message));
    let close = |label| command_button(label, Message::Refs(RefMessage::Cancel), true, tokens, reading);
    let Some(version) = &prompt.found.version else {
        return hung_modal(CARD_WIDTH, column![heading("Git LFS".to_string(), tokens, reading), plain(NOT_INSTALLED), close("Close")], tokens);
    };
    let mut card = column![heading("Git LFS".to_string(), tokens, reading), plain(&format!("git-lfs {version} is installed."))];
    if !prompt.found.set_up {
        card = card.push(words(NOT_SET_UP.to_string(), tokens.removed, reading)).push(
            row![command_button("Set up for this repository", send(LfsMessage::SetUp), true, tokens, reading), plain(SET_UP_DOES)]
                .spacing(8)
                .align_y(Alignment::Center),
        );
    }
    card = card.push(words(files_words(&prompt.found), tokens.text_primary, reading));
    if prompt.found.waiting > 0 {
        card = card.push(command_button("Download files", send(LfsMessage::Download), true, tokens, reading));
    }
    let fault = app.ref_prompt_fault().map(|fault| words(fault, tokens.removed, reading));
    let pattern = text_input("*.psd", &prompt.pattern)
        .id(REF_NAME_ID)
        .on_input(move |typed| Message::Refs(RefMessage::Lfs(LfsMessage::Typed(typed))))
        .on_submit(Message::Refs(RefMessage::Confirm))
        .font(reading.font)
        .size(reading.size)
        .padding(FIELD_PADDING)
        .style(field_style(tokens));
    let card = card
        .push(patterns(prompt, tokens, reading))
        .push(column![plain("Track a new pattern:"), pattern].spacing(4))
        .push_maybe(fault)
        .push(plain(TRACK_DOES))
        .push(
            row![accent_button("Track", Message::Refs(RefMessage::Confirm), app.ref_prompt_ready(), tokens, reading), close("Close")]
                .spacing(8)
                .align_y(Alignment::Center),
        );
    hung_modal(CARD_WIDTH, card, tokens)
}

fn patterns<'a>(prompt: &'a LfsPrompt, tokens: DesignTokens, reading: Reading) -> Column<'a, Message> {
    if prompt.found.patterns.is_empty() {
        return column![words("No pattern is tracked yet.".to_string(), tokens.text_secondary, reading)];
    }
    prompt.found.patterns.iter().fold(
        column![words("Tracked patterns:".to_string(), tokens.text_primary, reading)].spacing(4),
        |list, known| {
            let name = in_mono(known.pattern.clone(), tokens.accent_primary, reading);
            let after: Element<'a, Message> = if known.at_the_top() {
                let stop = Message::Refs(RefMessage::Lfs(LfsMessage::Stop(known.pattern.clone())));
                command_button("Stop tracking", stop, true, tokens, reading)
            } else {
                words(format!("{}: {ELSEWHERE}", known.source), tokens.text_secondary, reading)
            };
            list.push(row![iced::widget::container(name).width(Length::FillPortion(1)), after].spacing(8).align_y(Alignment::Center))
        },
    )
}

fn words<'a>(value: String, ink: Color, reading: Reading) -> Element<'a, Message> {
    text(value).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(ink) }).into()
}

fn in_mono<'a>(value: String, ink: Color, reading: Reading) -> Element<'a, Message> {
    text(value).font(reading.mono).size(reading.mono_size).style(move |_| text::Style { color: Some(ink) }).into()
}
