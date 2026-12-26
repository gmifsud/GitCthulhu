//! The Bisect dialog: start one, mark the commit checked out, or stop and go back.
//! Design: `docs/superpowers/specs/2026-12-26-bisect-design.md`.

use crate::app::{GitApp, Message};
use crate::bisect::{commit_words, steps_words, BisectMessage, BisectPrompt};
use crate::ref_admin::{RefMessage, REF_NAME_ID};
use crate::theme::DesignTokens;
use core_domain::{BisectMark, BisectRun};
use iced::widget::{column, row, text, text_input, Column};
use iced::{Alignment, Color, Element};

use super::chrome::{accent_button, command_button, field_style, Reading};
use super::confirm::{heading, hung_modal};

const CARD_WIDTH: f32 = 560.0;
const FIELD_PADDING: f32 = 6.0;
/// How many marks the dialog lists, newest last, before it counts the rest.
const MARKS_LISTED: usize = 6;
const WHAT_IT_IS: &str = "Bisect finds the commit that broke something. Git checks out commits half way between one that \
     worked and the broken one; you test each and say which it is.";
const START_DOES: &str = "Nothing is stashed for you, and you are taken back to where you are now when you stop.";
const STOP_DOES: &str = "Stop keeps the bisect's log in the git folder, then goes back to where you started.";

pub(super) fn bisect_dialog<'a>(app: &GitApp, prompt: &'a BisectPrompt, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let card = match &prompt.run {
        None => start_card(app, prompt, tokens, reading),
        Some(run) => run_card(run, tokens, reading),
    };
    hung_modal(CARD_WIDTH, card, tokens)
}

fn send(message: BisectMessage) -> Message {
    Message::Refs(RefMessage::Bisect(message))
}

fn start_card<'a>(app: &GitApp, prompt: &'a BisectPrompt, tokens: DesignTokens, reading: Reading) -> Column<'a, Message> {
    let plain = |value: &str| words(value.to_string(), tokens.text_secondary, reading);
    let here = app.flow_here().current.map_or_else(|| "the commit checked out".to_string(), |branch| format!("{branch}, as it is now"));
    let good = text_input("a commit, tag or branch", &prompt.good)
        .id(REF_NAME_ID)
        .on_input(|typed| send(BisectMessage::Typed(typed)))
        .on_submit(Message::Refs(RefMessage::Confirm))
        .font(reading.font)
        .size(reading.size)
        .padding(FIELD_PADDING)
        .style(field_style(tokens));
    column![
        heading("Bisect".to_string(), tokens, reading),
        plain(WHAT_IT_IS),
        row![plain("Broken:"), in_mono(here, tokens.accent_primary, reading)].spacing(8).align_y(Alignment::Center),
        column![plain("Still worked:"), good].spacing(4),
    ]
    .push_maybe(app.ref_prompt_fault().map(|fault| words(fault, tokens.removed, reading)))
    .push(plain(START_DOES))
    .push(
        row![
            accent_button("Start", Message::Refs(RefMessage::Confirm), app.ref_prompt_ready(), tokens, reading),
            command_button("Cancel", Message::Refs(RefMessage::Cancel), true, tokens, reading),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
}

fn run_card<'a>(run: &'a BisectRun, tokens: DesignTokens, reading: Reading) -> Column<'a, Message> {
    let plain = |value: String| words(value, tokens.text_secondary, reading);
    let close = command_button("Close", Message::Refs(RefMessage::Cancel), true, tokens, reading);
    let stop = command_button("Stop", send(BisectMessage::Stop), true, tokens, reading);
    let card = column![heading("Bisect".to_string(), tokens, reading), plain(format!("Started on {}.", run.started_on))];
    let card = match &run.first_bad {
        Some(found) => card
            .push(words("The first bad commit is:".to_string(), tokens.text_primary, reading))
            .push(in_mono(found.id.clone(), tokens.accent_primary, reading))
            .push(words(found.subject.clone(), tokens.text_primary, reading))
            .push(command_button("Copy hash", send(BisectMessage::CopyFound), true, tokens, reading)),
        None => {
            let mark = |mark: BisectMark| command_button(mark.label(), send(BisectMessage::Mark(mark)), true, tokens, reading);
            card.push(words("Test this commit, then say which it is:".to_string(), tokens.text_primary, reading))
                .push(in_mono(commit_words(&run.testing), tokens.accent_primary, reading))
                .push(plain(steps_words(run.steps_left)))
                .push(row![mark(BisectMark::Good), mark(BisectMark::Bad), mark(BisectMark::Skip)].spacing(8).align_y(Alignment::Center))
        }
    };
    card.push(marks(run, tokens, reading)).push(plain(STOP_DOES.to_string())).push(row![stop, close].spacing(8).align_y(Alignment::Center))
}

fn marks<'a>(run: &'a BisectRun, tokens: DesignTokens, reading: Reading) -> Column<'a, Message> {
    let earlier = run.marked.len().saturating_sub(MARKS_LISTED);
    let list = column![words("Marked so far:".to_string(), tokens.text_secondary, reading)].spacing(2);
    let list = if earlier > 0 { list.push(words(format!("  … and {earlier} earlier"), tokens.text_secondary, reading)) } else { list };
    run.marked.iter().skip(earlier).fold(list, |list, (mark, commit)| {
        list.push(in_mono(format!("  {:<5}{}", mark.label().to_lowercase(), commit_words(commit)), tokens.text_secondary, reading))
    })
}

fn words<'a>(value: String, ink: Color, reading: Reading) -> Element<'a, Message> {
    text(value).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(ink) }).into()
}

fn in_mono<'a>(value: String, ink: Color, reading: Reading) -> Element<'a, Message> {
    text(value).font(reading.mono).size(reading.mono_size).style(move |_| text::Style { color: Some(ink) }).into()
}
