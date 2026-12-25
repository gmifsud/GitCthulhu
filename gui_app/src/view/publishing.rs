//! The Publish and Upstream dialogs.
//! Design: `docs/superpowers/specs/2026-12-25-first-push-and-upstream-names-design.md`.

use crate::app::{GitApp, Message};
use crate::publishing::{PublishField, PublishPrompt, UpstreamPrompt};
use crate::ref_admin::{RefMessage, REF_NAME_ID};
use crate::theme::DesignTokens;
use core_domain::{Host, Transport, Visibility};
use iced::widget::{column, pick_list, row, text, text_input, Column, Row};
use iced::{Alignment, Color, Element, Length};

use super::chrome::{accent_button, command_button, field_style, pick_menu_style, pick_style, quiet_button, tick_box, Reading};
use super::confirm::{heading, hung_modal};

/// Wide enough for the five hosts on one line at the usual text size.
const CARD_WIDTH: f32 = 560.0;
/// The room round a field's text.
const FIELD_PADDING: f32 = 6.0;
/// The most names of the remote's branches offered under the field.
const OFFERED_NAMES: usize = 6;

pub(super) fn publish_dialog<'a>(app: &GitApp, prompt: &'a PublishPrompt, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let muted = |value: String| words(value, tokens.text_secondary, reading);
    let hosts = Host::ALL.into_iter().fold(Row::new().spacing(6), |hosts, host| {
        hosts.push(choice(host.label(), host == prompt.host, RefMessage::HostChosen(host), tokens, reading))
    });
    let typed = |field: PublishField| move |text: String| RefMessage::PublishTyped(field, text);
    let mut card = column![
        heading("Publish repository".to_string(), tokens, reading),
        muted(format!("Adds a remote and pushes {} to it. This repository has no remote yet.", prompt.branch)),
        hosts.wrap(),
    ];
    card = match prompt.host {
        Host::Other => card.push(labelled(
            "Address",
            field("https://… or git@…", &prompt.address, typed(PublishField::Address), tokens, reading).id(REF_NAME_ID),
            tokens,
            reading,
        )),
        host => {
            let owner = labelled(
                host.owner_label(),
                field("", &prompt.owner, typed(PublishField::Owner), tokens, reading).id(REF_NAME_ID),
                tokens,
                reading,
            );
            let project = host
                .has_project()
                .then(|| labelled("Project", field("", &prompt.project, typed(PublishField::Project), tokens, reading), tokens, reading));
            let repository =
                labelled("Repository", field("", &prompt.repository, typed(PublishField::Repository), tokens, reading), tokens, reading);
            let ways = Transport::ALL.into_iter().fold(Row::new().spacing(6).align_y(Alignment::Center), |ways, way| {
                ways.push(choice(way.label(), way == prompt.transport, RefMessage::TransportChosen(way), tokens, reading))
            });
            let address = match prompt.built_address() {
                Some(address) => in_mono(address, tokens.accent_primary, reading),
                None => muted("The address shows here once the fields above are filled in. A pasted address fills them in.".to_string()),
            };
            card.push(Row::new().spacing(8).push(owner).push_maybe(project).push(repository)).push(ways).push(address)
        }
    };
    card = card.push(
        row![
            labelled("Remote's name", field("", &prompt.remote, typed(PublishField::Remote), tokens, reading), tokens, reading),
            labelled("Branch's name on the remote", field("", &prompt.name, typed(PublishField::Name), tokens, reading), tokens, reading),
        ]
        .spacing(8),
    );
    card = card.push_maybe(prompt.fault().map(|fault| words(fault, tokens.removed, reading)));
    let host = prompt.host.label();
    if let Some(tool) = prompt.host.tool() {
        let label = if prompt.creating { "Creating…" } else { "Create the repository" };
        let mut create = Row::new()
            .spacing(6)
            .align_y(Alignment::Center)
            .push(command_button(label, Message::Refs(RefMessage::CreateHosted), prompt.can_create(), tokens, reading));
        if prompt.chooses_visibility() {
            create = Visibility::ALL.into_iter().fold(create, |create, seen| {
                create.push(choice(seen.label(), seen == prompt.visibility, RefMessage::VisibilityChosen(seen), tokens, reading))
            });
        }
        card = card
            .push(muted(format!("Publish needs the repository to be on {host}. If it is not there yet, {tool} can make it, signed in as it is on this computer:")))
            .push(create);
    }
    if let Some(page) = prompt.page() {
        let lead = if prompt.host.tool().is_some() {
            format!("Or make it on {host}'s page:")
        } else {
            format!("Publish needs the repository to be on {host}. Its page for a new one:")
        };
        // The address on a line of its own: a long one would push the buttons off the card.
        card = card
            .push(
                row![
                    muted(lead),
                    command_button("Open in browser", Message::Refs(RefMessage::OpenHostPage), true, tokens, reading),
                    quiet_button("Copy", Message::Refs(RefMessage::CopyHostPage), true, tokens, reading),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .push(in_mono(page, tokens.text_secondary, reading));
    }
    card = card.push_maybe(prompt.note.as_ref().map(|note| {
        let colour = if note.failed { tokens.removed } else { tokens.text_primary };
        words(note.text.clone(), colour, reading)
    }));
    card = card.push(muted("GitCthulhu keeps no password and no token: signing in is git's own.".to_string()));
    let buttons = row![
        accent_button("Publish", Message::Refs(RefMessage::Confirm), app.ref_prompt_ready(), tokens, reading),
        command_button("Cancel", Message::Refs(RefMessage::Cancel), true, tokens, reading),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    hung_modal(CARD_WIDTH, card.push(buttons), tokens)
}

pub(super) fn upstream_dialog<'a>(app: &GitApp, prompt: &'a UpstreamPrompt, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let muted = |value: String| words(value, tokens.text_secondary, reading);
    let upstream = prompt.upstream();
    let has = app.has_remote_branch(&upstream);
    let now = match (&prompt.had, prompt.gone) {
        (Some(had), _) => format!("It tracks {had} now."),
        (None, true) => "The branch it tracked is gone from the remote.".to_string(),
        (None, false) => "It tracks nothing yet.".to_string(),
    };
    let remote: Element<'a, Message> = if prompt.remotes.len() > 1 {
        pick_list(prompt.remotes.as_slice(), Some(&prompt.remote), |remote: String| Message::Refs(RefMessage::UpstreamRemoteChosen(remote)))
            .font(reading.font)
            .text_size(reading.size)
            .padding([6.0, 8.0])
            .style(pick_style(tokens))
            .menu_style(pick_menu_style(tokens))
            .into()
    } else {
        // As tall as the field beside it, so the two names sit on one line.
        iced::widget::container(in_mono(prompt.remote.clone(), tokens.text_primary, reading)).padding([FIELD_PADDING, 0.0]).into()
    };
    let name = field("", &prompt.name, RefMessage::UpstreamNameTyped, tokens, reading).id(REF_NAME_ID);
    let mut card = column![
        heading(format!("Upstream of {}", prompt.branch), tokens, reading),
        muted(now),
        row![
            column![words("Remote".to_string(), tokens.text_secondary, reading), remote].spacing(4),
            labelled("Branch on the remote", name, tokens, reading),
        ]
        .spacing(8),
    ];
    let offered = offered_names(app, prompt);
    if !offered.is_empty() {
        let names = offered.into_iter().fold(Row::new().spacing(6), |names, name| {
            let pick = Message::Refs(RefMessage::UpstreamNameTyped(name.clone()));
            names.push(command_button(name, pick, true, tokens, reading))
        });
        card = card.push(names.wrap());
    }
    card = card.push_maybe(prompt.fault().map(|fault| words(fault, tokens.removed, reading)));
    card = if has {
        let tick = tick_box("Push now".to_string(), prompt.push, tokens, reading).on_toggle(|on| Message::Refs(RefMessage::BoxToggled(on)));
        card.push(tick).push_maybe(prompt.push.then(|| {
            muted(format!("Nothing is forced: git refuses the push if {upstream} holds commits this branch lacks."))
        }))
    } else if prompt.name.trim().is_empty() {
        card
    } else {
        card.push(muted(format!("{} has no branch of that name yet, so {} is pushed there now.", prompt.remote, prompt.branch)))
    };
    let save = if prompt.pushes(has) { "Push and track" } else { "Track" };
    let buttons = Row::new()
        .spacing(8)
        .align_y(Alignment::Center)
        .push(accent_button(save, Message::Refs(RefMessage::Confirm), app.ref_prompt_ready(), tokens, reading))
        .push_maybe(prompt.tracks().then(|| command_button("Stop tracking", Message::Refs(RefMessage::StopTracking), true, tokens, reading)))
        .push(command_button("Cancel", Message::Refs(RefMessage::Cancel), true, tokens, reading));
    hung_modal(CARD_WIDTH, card.push(buttons), tokens)
}

/// The chosen remote's branches whose names hold what is typed, without the one typed in full.
fn offered_names(app: &GitApp, prompt: &UpstreamPrompt) -> Vec<String> {
    let typed = prompt.name.trim();
    let prefix = format!("{}/", prompt.remote);
    app.session()
        .state
        .branches
        .iter()
        .filter(|branch| crate::palette::is_upstream_candidate(branch))
        .filter_map(|branch| branch.name.strip_prefix(&prefix))
        .filter(|name| *name != typed && name.contains(typed))
        .take(OFFERED_NAMES)
        .map(str::to_string)
        .collect()
}

/// One of a row of choices: the chosen one is the accent button.
fn choice<'a>(label: &'static str, chosen: bool, message: RefMessage, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    if chosen {
        accent_button(label, Message::Refs(message), true, tokens, reading)
    } else {
        command_button(label, Message::Refs(message), true, tokens, reading)
    }
}

/// A field under its name: a hint alone is gone once something is typed.
fn labelled<'a>(label: &'static str, field: text_input::TextInput<'a, Message>, tokens: DesignTokens, reading: Reading) -> Column<'a, Message> {
    column![words(label.to_string(), tokens.text_secondary, reading), field].spacing(4).width(Length::Fill)
}

fn field<'a>(
    hint: &str,
    value: &str,
    changed: impl Fn(String) -> RefMessage + 'a,
    tokens: DesignTokens,
    reading: Reading,
) -> text_input::TextInput<'a, Message> {
    text_input(hint, value)
        .on_input(move |typed| Message::Refs(changed(typed)))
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
