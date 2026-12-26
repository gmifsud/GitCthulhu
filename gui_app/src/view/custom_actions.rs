//! The Custom actions dialog: the saved commands, the form that adds or changes one, the two
//! questions (remove, and run for the first time), and what the last run printed.
//! Design: `docs/superpowers/specs/2026-12-26-custom-actions-design.md`.

use crate::app::{GitApp, Message};
use crate::custom_actions::{CustomActions, CustomMessage, Page, NAME_FIELD_ID};
use crate::theme::DesignTokens;
use core_domain::{ActionPlaceholder, ActionShell, CustomAction};
use iced::widget::{column, container, row, scrollable, text, text_input, Column};
use iced::{Alignment, Color, Element, Length};

use super::chrome::{accent_button, command_button, field_style, Reading};
use super::confirm::{heading, hung_modal};

const CARD_WIDTH: f32 = 640.0;
const FIELD_PADDING: f32 = 6.0;
/// How tall the output may grow before it scrolls.
const OUTPUT_HEIGHT: f32 = 220.0;
const TITLE: &str = "Custom actions";
const NONE_YET: &str = "No action is saved yet. An action is a command you save once, under a name, and run from here.";
const KEPT_WHERE: &str = "Actions are kept in your own settings, the same in every repository.";
const REMOVE_KEEPS: &str = "The command is written to Activity, so it can be typed in again.";
const FIRST_RUN: &str = "It has not been run since it was added or last changed, so here is what it runs:";
const VALUES_ARE_SAFE: &str = "The values are handed to the command as environment variables and are never run themselves.";
const LAST_OUTPUT: &str = "Last output";
const NO_OUTPUT_YET: &str = "Nothing printed yet.";

pub(super) fn custom_actions_dialog<'a>(app: &'a GitApp, page: &'a Page, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let state = &app.custom_actions;
    let actions = &app.settings.custom_actions;
    let card = match page {
        Page::List => list(state, actions, tokens, reading),
        Page::Form { editing, name, command } => form(app, editing.is_some(), name, command, tokens, reading),
        Page::Remove(index) => match actions.get(*index) {
            Some(action) => remove(action, tokens, reading),
            None => list(state, actions, tokens, reading),
        },
        Page::ConfirmRun(index) => match actions.get(*index) {
            Some(action) => confirm_run(app, *index, action, tokens, reading),
            None => list(state, actions, tokens, reading),
        },
    };
    hung_modal(CARD_WIDTH, card, tokens)
}

fn send(message: CustomMessage) -> Message {
    Message::Custom(message)
}

fn list<'a>(state: &'a CustomActions, actions: &'a [CustomAction], tokens: DesignTokens, reading: Reading) -> Column<'a, Message> {
    let plain = |value: &str| words(value.to_string(), tokens.text_secondary, reading);
    let close = command_button("Close", send(CustomMessage::Close), true, tokens, reading);
    let add = |label| accent_button(label, send(CustomMessage::Add), true, tokens, reading);
    if actions.is_empty() {
        return column![
            heading(TITLE.to_string(), tokens, reading),
            plain(NONE_YET),
            row![add("Add action"), close].spacing(8).align_y(Alignment::Center),
        ];
    }
    let busy = state.running.is_some();
    let rows = actions.iter().enumerate().fold(column![].spacing(8), |rows, (index, action)| {
        let running = state.is_running(&action.name);
        // One runs at a time: the running one offers Stop, and the others wait.
        let first = if running {
            command_button("Stop", send(CustomMessage::Stop), true, tokens, reading)
        } else {
            command_button("Run", send(CustomMessage::Run(index)), !busy, tokens, reading)
        };
        let named = column![
            words(action.name.clone(), tokens.text_primary, reading),
            in_mono(action.command.clone(), tokens.accent_primary, reading),
        ]
        .spacing(2)
        .width(Length::Fill);
        rows.push(
            row![
                named,
                first,
                command_button("Edit", send(CustomMessage::Edit(index)), !running, tokens, reading),
                command_button("Remove", send(CustomMessage::AskRemove(index)), !running, tokens, reading),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
    });
    column![heading(TITLE.to_string(), tokens, reading), rows]
        .push_maybe(state.fault.clone().map(|fault| words(fault, tokens.removed, reading)))
        .push(plain(KEPT_WHERE))
        .push(row![add("Add action"), close].spacing(8).align_y(Alignment::Center))
        .push_maybe(last_output(state, tokens, reading))
}

/// What the running action, or the last one, printed. Nothing before the first run.
fn last_output<'a>(state: &'a CustomActions, tokens: DesignTokens, reading: Reading) -> Option<Column<'a, Message>> {
    let whose = state.last.as_ref()?;
    let title = words(format!("{LAST_OUTPUT}: {whose}"), tokens.text_primary, reading);
    if state.output.is_empty() {
        return Some(column![title, words(NO_OUTPUT_YET.to_string(), tokens.text_secondary, reading)].spacing(4));
    }
    let mut lines = column![].spacing(1).width(Length::Fill);
    if state.output.was_cut() {
        lines = lines.push(in_mono(crate::custom_actions::CUT_MARK.to_string(), tokens.text_muted, reading));
    }
    for line in state.output.lines() {
        let ink = if line.error { tokens.removed } else { tokens.text_secondary };
        lines = lines.push(in_mono(line.text.clone(), ink, reading));
    }
    // The newest line is the one wanted, so the list is held at its end.
    let shown = scrollable(lines).anchor_bottom().width(Length::Fill);
    Some(column![title, container(shown).max_height(OUTPUT_HEIGHT)].spacing(4))
}

fn form<'a>(app: &GitApp, editing: bool, name: &str, command: &str, tokens: DesignTokens, reading: Reading) -> Column<'a, Message> {
    let plain = |value: String| words(value, tokens.text_secondary, reading);
    let fault = app.custom_form_fault();
    let name_field = text_input("Build", name)
        .id(NAME_FIELD_ID)
        .on_input(|typed| send(CustomMessage::NameTyped(typed)))
        .on_submit(send(CustomMessage::Save))
        .font(reading.font)
        .size(reading.size)
        .padding(FIELD_PADDING)
        .style(field_style(tokens));
    let command_field = text_input("cargo build", command)
        .on_input(|typed| send(CustomMessage::CommandTyped(typed)))
        .on_submit(send(CustomMessage::Save))
        .font(reading.mono)
        .size(reading.mono_size)
        .padding(FIELD_PADDING)
        .style(field_style(tokens));
    // Nothing is said about a form that has not been typed in yet; Save is greyed all the same.
    let said = fault.clone().filter(|_| !name.trim().is_empty() || !command.trim().is_empty());
    column![
        heading(if editing { "Edit action" } else { "Add action" }.to_string(), tokens, reading),
        column![plain("Name".to_string()), name_field].spacing(4),
        column![plain("Command".to_string()), command_field].spacing(4),
        plain(runs_how(ActionShell::here())),
    ]
    .push_maybe(said.map(|fault| words(fault, tokens.removed, reading)))
    .push(
        row![
            accent_button("Save", send(CustomMessage::Save), fault.is_none(), tokens, reading),
            command_button("Cancel", send(CustomMessage::Back), true, tokens, reading),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
}

/// The line under the command: which shell runs it, and the three placeholders.
fn runs_how(shell: ActionShell) -> String {
    let [repo, branch, commit] = ActionPlaceholder::ALL.map(ActionPlaceholder::token);
    format!(
        "{} runs it, in the worktree's folder. {repo} stands for that folder, {branch} for the branch checked out and \
         {commit} for the commit selected. Write them outside quotes.",
        shell.name()
    )
}

fn remove<'a>(action: &CustomAction, tokens: DesignTokens, reading: Reading) -> Column<'a, Message> {
    column![
        heading("Remove this action?".to_string(), tokens, reading),
        words(action.name.clone(), tokens.text_primary, reading),
        in_mono(action.command.clone(), tokens.accent_primary, reading),
        words(REMOVE_KEEPS.to_string(), tokens.text_secondary, reading),
        row![
            accent_button("Remove", send(CustomMessage::Remove), true, tokens, reading),
            command_button("Cancel", send(CustomMessage::Back), true, tokens, reading),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
}

fn confirm_run<'a>(app: &GitApp, index: usize, action: &CustomAction, tokens: DesignTokens, reading: Reading) -> Column<'a, Message> {
    let plain = |value: String| words(value, tokens.text_secondary, reading);
    let card = column![heading(format!("Run {}?", action.name), tokens, reading), plain(FIRST_RUN.to_string())];
    let (card, ready) = match app.custom_action_run(index) {
        Ok((key, run)) => (
            card.push(in_mono(run.shown, tokens.accent_primary, reading))
                .push(plain(format!("{} runs it in {}.", ActionShell::here().name(), key.path)))
                .push(plain(VALUES_ARE_SAFE.to_string())),
            true,
        ),
        Err(fault) => (card.push(in_mono(action.command.clone(), tokens.accent_primary, reading)).push(words(fault, tokens.removed, reading)), false),
    };
    card.push(
        row![
            accent_button("Run", send(CustomMessage::RunConfirmed), ready, tokens, reading),
            command_button("Cancel", send(CustomMessage::Back), true, tokens, reading),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
}

fn words<'a>(value: String, ink: Color, reading: Reading) -> Element<'a, Message> {
    text(value).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(ink) }).into()
}

fn in_mono<'a>(value: String, ink: Color, reading: Reading) -> Element<'a, Message> {
    text(value).font(reading.mono).size(reading.mono_size).style(move |_| text::Style { color: Some(ink) }).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_under_the_custom_action_command_names_the_shell_and_the_three_placeholders() {
        let line = runs_how(ActionShell::PowerShell);
        assert!(line.starts_with("PowerShell runs it"), "{line}");
        assert!(runs_how(ActionShell::Sh).starts_with("sh runs it"));
        for placeholder in ActionPlaceholder::ALL {
            assert!(line.contains(placeholder.token()), "{line}");
        }
    }
}
