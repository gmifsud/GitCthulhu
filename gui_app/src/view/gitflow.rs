//! The Git flow dialog: set up, start a branch, finish the one that is checked out.
//! Design: `docs/superpowers/specs/2026-12-25-git-flow-design.md`.

use crate::app::{GitApp, Message};
use crate::gitflow::{FlowField, FlowMessage, FlowPrompt, FlowUse};
use crate::ref_admin::{RefMessage, REF_NAME_ID};
use crate::theme::DesignTokens;
use core_domain::{FlowKind, FlowSetup, FlowStep};
use iced::widget::{column, row, text, text_input, Column, Row};
use iced::{Alignment, Color, Element, Length};

use super::chrome::{accent_button, command_button, field_style, tick_box, Reading};
use super::confirm::{heading, hung_modal};

const CARD_WIDTH: f32 = 560.0;
const FIELD_PADDING: f32 = 6.0;
const KEPT_WHERE: &str = "The names are kept in this repository's git configuration, where the git flow tool looks for them too.";
const SET_UP_DOES: &str = "The develop branch is made from the main one if it is not there. Nothing is checked out and nothing is pushed.";

pub(super) fn flow_dialog<'a>(app: &GitApp, prompt: &'a FlowPrompt, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let fault = app.ref_prompt_fault().map(|fault| words(fault, tokens.removed, reading));
    let ready = app.ref_prompt_ready();
    let cancel = || command_button("Cancel", Message::Refs(RefMessage::Cancel), true, tokens, reading);
    let card = match prompt {
        FlowPrompt::SetUp(setup) => set_up(setup, tokens, reading).push_maybe(fault).push(words(SET_UP_DOES.to_string(), tokens.text_secondary, reading)).push(
            row![accent_button("Set up", Message::Refs(RefMessage::Confirm), ready, tokens, reading), cancel()]
                .spacing(8)
                .align_y(Alignment::Center),
        ),
        FlowPrompt::Use(used) => {
            let mut card = column![heading("Git flow".to_string(), tokens, reading)];
            if let Some(finish) = finish_part(app, used, tokens, reading) {
                card = card.push(finish);
            }
            let start = match used.kind {
                FlowKind::Feature => "Start feature",
                FlowKind::Release => "Start release",
                FlowKind::Hotfix => "Start hotfix",
            };
            card.push(start_part(used, tokens, reading)).push_maybe(fault).push(
                row![accent_button(start, Message::Refs(RefMessage::Confirm), ready, tokens, reading), cancel()]
                    .spacing(8)
                    .align_y(Alignment::Center),
            )
        }
    };
    hung_modal(CARD_WIDTH, card, tokens)
}

fn set_up<'a>(setup: &'a FlowSetup, tokens: DesignTokens, reading: Reading) -> Column<'a, Message> {
    let part = |label: &'static str, value: &'a str, which: FlowField| labelled(label, field("", value, which, tokens, reading), tokens, reading);
    column![
        heading("Set up Git flow".to_string(), tokens, reading),
        words(KEPT_WHERE.to_string(), tokens.text_secondary, reading),
        row![
            labelled("Main branch", field("", &setup.main, FlowField::Main, tokens, reading).id(REF_NAME_ID), tokens, reading),
            part("Develop branch", &setup.develop, FlowField::Develop),
        ]
        .spacing(8),
        row![
            part("Feature prefix", &setup.feature, FlowField::Feature),
            part("Release prefix", &setup.release, FlowField::Release),
            part("Hotfix prefix", &setup.hotfix, FlowField::Hotfix),
            part("Tag prefix (optional)", &setup.tag, FlowField::Tag),
        ]
        .spacing(8),
    ]
}

/// Finish, for the branch that is checked out when it is one of Git flow's.
fn finish_part<'a>(app: &GitApp, used: &'a FlowUse, tokens: DesignTokens, reading: Reading) -> Option<Column<'a, Message>> {
    let finish = used.finish.as_ref()?;
    let fault = app.flow_finish_fault();
    let label = match finish.kind {
        FlowKind::Feature => "Finish feature",
        FlowKind::Release => "Finish release",
        FlowKind::Hotfix => "Finish hotfix",
    };
    // The switches between them are how it is done, not what is done.
    let does = finish.steps(&used.setup).into_iter().filter(|step| !matches!(step, FlowStep::Switch(_))).fold(
        column![words(format!("You are on {}. Finishing it will:", finish.branch), tokens.text_primary, reading)].spacing(4),
        |does, step| does.push(in_mono(format!("  {}", step.words()), tokens.accent_primary, reading)),
    );
    let after = if finish.delete {
        format!("You end on {}. Nothing is pushed.", used.setup.develop)
    } else {
        format!("You end on {}. Nothing is pushed, and {} is kept.", used.setup.develop, finish.branch)
    };
    let delete = tick_box("Delete the branch afterwards".to_string(), finish.delete, tokens, reading)
        .on_toggle(|on| Message::Refs(RefMessage::Flow(FlowMessage::DeleteToggled(on))));
    let part = column![does, words(after, tokens.text_secondary, reading), delete]
        .spacing(8)
        .push_maybe(fault.clone().map(|fault| words(fault, tokens.removed, reading)))
        .push(command_button(label, Message::Refs(RefMessage::Flow(FlowMessage::Finish)), fault.is_none(), tokens, reading));
    Some(part)
}

fn start_part<'a>(used: &'a FlowUse, tokens: DesignTokens, reading: Reading) -> Column<'a, Message> {
    let kinds = FlowKind::ALL.into_iter().fold(Row::new().spacing(6).align_y(Alignment::Center), |kinds, kind| {
        let pick = Message::Refs(RefMessage::Flow(FlowMessage::KindChosen(kind)));
        kinds.push(if kind == used.kind {
            accent_button(kind.label(), pick, true, tokens, reading)
        } else {
            command_button(kind.label(), pick, true, tokens, reading)
        })
    });
    let from = used.setup.starts_from(used.kind);
    let preview = match used.name.trim() {
        "" => words(format!("A {} starts from {from}.", used.kind.label().to_lowercase()), tokens.text_secondary, reading),
        name => in_mono(format!("{} from {from}", used.setup.branch(used.kind, name)), tokens.accent_primary, reading),
    };
    column![
        words("Start a new branch:".to_string(), tokens.text_primary, reading),
        kinds,
        labelled("Name", field("", &used.name, FlowField::Name, tokens, reading).id(REF_NAME_ID), tokens, reading),
        preview,
    ]
    .spacing(8)
}

fn labelled<'a>(label: &'static str, field: text_input::TextInput<'a, Message>, tokens: DesignTokens, reading: Reading) -> Column<'a, Message> {
    column![words(label.to_string(), tokens.text_secondary, reading), field].spacing(4).width(Length::Fill)
}

fn field<'a>(hint: &str, value: &str, which: FlowField, tokens: DesignTokens, reading: Reading) -> text_input::TextInput<'a, Message> {
    text_input(hint, value)
        .on_input(move |typed| Message::Refs(RefMessage::Flow(FlowMessage::Typed(which, typed))))
        .on_submit(Message::Refs(RefMessage::Confirm))
        .font(reading.font)
        .size(reading.size)
        .padding(FIELD_PADDING)
        .style(field_style(tokens))
}

fn words<'a>(value: String, ink: Color, reading: Reading) -> Element<'a, Message> {
    text(value).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(ink) }).into()
}

fn in_mono<'a>(value: String, ink: Color, reading: Reading) -> Element<'a, Message> {
    text(value).font(reading.mono).size(reading.mono_size).style(move |_| text::Style { color: Some(ink) }).into()
}
