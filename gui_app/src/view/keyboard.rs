//! The Keyboard list in Settings: every action with its keys, and the keys nobody can change.

use iced::widget::{column, row, Space};
use iced::{Alignment, Element, Length};

use super::chrome::{command_button, Reading};
use crate::actions::{ActionId, ActionSpec, KeyMap, ACTIONS};
use crate::app::{GitApp, Message};
use crate::keyboard_settings::{is_changed, not_understood_text, refusal_text, rows, KeyNote, KeysMessage};
use crate::theme::DesignTokens;

/// Room for the longest keys, so the buttons line up.
const KEYS_WIDTH: f32 = 170.0;
const WAITING: &str = "Press keys… Esc cancels";
const NONE: &str = "none";
const UNUSABLE: &str = "That key cannot be used.";

/// Keys that belong to code and text. No action may take them, and they cannot be changed.
const IN_CODE: &[(&str, &str)] = &[
    ("Move the caret", "Arrows, Home, End, Page Up, Page Down"),
    ("Extend the selection", "Shift with the keys above"),
    ("Select all", "Ctrl+A"),
    ("Copy", "Ctrl+C"),
    ("Find", "Ctrl+F"),
    ("Next match, previous match", "F3, Shift+F3"),
    ("Larger, smaller text", "Ctrl with + or -"),
];

/// Keys of the separate Diff window and the Outgoing window, which have their own.
const OTHER_WINDOWS: &[(&str, &str)] = &[
    ("Next change, previous change", "F7, Shift+F7"),
    ("Next file, previous file", "F8, Shift+F8"),
    ("Open in the editor", "F4"),
    ("Side by side", "Alt+S"),
    ("Details", "Alt+D"),
    ("Find", "Ctrl+F"),
    ("Next match, previous match", "F3, Shift+F3"),
];

fn words<'a>(value: impl iced::widget::text::IntoFragment<'a>, color: iced::Color, reading: Reading) -> Element<'a, Message> {
    iced::widget::text(value)
        .font(reading.font)
        .size(reading.size)
        .style(move |_| iced::widget::text::Style { color: Some(color) })
        .into()
}

fn label_of(id: ActionId) -> &'static str {
    ACTIONS.iter().find(|spec| spec.id == id).map_or("", |spec| spec.label)
}

pub(super) fn keyboard_list<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let map = app.key_map();
    let query = app.settings_panel.query.as_str();
    let mut shown: Vec<&'static ActionSpec> = rows(query, &map).collect();
    if shown.is_empty() {
        // The search found this setting by its own words, not by an action: show them all.
        shown = ACTIONS.iter().collect();
    }

    let changed = ACTIONS.iter().any(|spec| is_changed(&app.settings.keys, spec.id));
    let mut list = column![command_button("Reset all", Message::Keys(KeysMessage::ResetAll), changed, tokens, reading)].spacing(6);

    for (name, text) in map.not_understood() {
        let line = format!("{name} = \"{text}\" in the settings file changes nothing. {}", not_understood_text(&name, &text));
        list = list.push(
            row![
                iced::widget::container(words(line, tokens.text_secondary, reading)).width(Length::Fill),
                command_button("Remove", Message::Keys(KeysMessage::Remove(name)), true, tokens, reading),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    for (first, second) in map.clashes() {
        let keys = map.chord_of(first).map(|chord| chord.label()).unwrap_or_default();
        let line = format!("{keys} is set for both {} and {}. It runs the first.", label_of(first), label_of(second));
        list = list.push(words(line, tokens.text_secondary, reading));
    }

    let mut category = "";
    for spec in shown {
        if spec.category != category {
            category = spec.category;
            list = list.push(Space::with_height(4));
            list = list.push(words(category, tokens.text_muted, reading));
        }
        list = list.push(action_row(app, spec, &map, tokens, reading));
    }

    list = list.push(fixed("In code and text", IN_CODE, tokens, reading));
    list = list.push(fixed("Diff window and Outgoing window", OTHER_WINDOWS, tokens, reading));
    list.width(Length::Fill).into()
}

fn action_row<'a>(app: &'a GitApp, spec: &'static ActionSpec, map: &KeyMap, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let id = spec.id;
    let chord = map.chord_of(id);
    let waiting = app.settings_panel.key_capture == Some(id);
    let keys = if waiting { WAITING.to_string() } else { chord.map_or_else(|| NONE.to_string(), |chord| chord.label()) };
    let mut line = row![
        iced::widget::container(words(spec.label, tokens.text_primary, reading)).width(Length::Fill),
        iced::widget::container(command_button(keys, Message::Keys(KeysMessage::Capture(id)), true, tokens, reading)).width(KEYS_WIDTH),
        command_button("Clear", Message::Keys(KeysMessage::Clear(id)), chord.is_some(), tokens, reading),
        command_button("Reset", Message::Keys(KeysMessage::Reset(id)), is_changed(&app.settings.keys, id), tokens, reading),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    line = line.width(Length::Fill);

    let note: Option<Element<'a, Message>> = match app.settings_panel.key_note {
        Some((of, note)) if of == id => Some(match note {
            KeyNote::Refused(refusal) => words(refusal_text(refusal), tokens.text_secondary, reading),
            KeyNote::Unusable => words(UNUSABLE, tokens.text_secondary, reading),
            KeyNote::Clash { chord, with } => row![
                words(format!("{} is used by: {}", chord.label(), label_of(with)), tokens.text_secondary, reading),
                command_button("Replace", Message::Keys(KeysMessage::Replace), true, tokens, reading),
                command_button("Cancel", Message::Keys(KeysMessage::Dismiss), true, tokens, reading),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
        }),
        _ => None,
    };
    match note {
        Some(note) => column![line, note].spacing(2).into(),
        None => line.into(),
    }
}

/// A group of keys that are shown and cannot be changed.
fn fixed<'a>(title: &'static str, keys: &'static [(&'static str, &'static str)], tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let mut list = column![Space::with_height(4), words(format!("{title} (cannot be changed)"), tokens.text_muted, reading)].spacing(6);
    for (what, which) in keys {
        list = list.push(
            row![
                iced::widget::container(words(*what, tokens.text_primary, reading)).width(Length::Fill),
                words(*which, tokens.text_secondary, reading),
            ]
            .spacing(8),
        );
    }
    list.into()
}
