//! The dialogs that change commits already made.

use crate::app::{GitApp, Message};
use crate::icons::Icon;
use crate::selection::short_hash;
use crate::theme::DesignTokens;
use crate::tidy::{commits, TidyAsk, TidyDialog, TidyMessage};
use iced::keyboard::{key::Named, Key};
use core_domain::TidyChoice;
use iced::widget::text::Wrapping;
use iced::widget::{button, column, container, mouse_area, row, scrollable, text, text_editor, Space};
use iced::{Alignment, Background, Border, Color, Element, Font, Length, Padding, Theme};

use super::chrome::{accent_button, command_button, editor_style, glyph, one_line, one_line_height, scroll_style, Reading};
use super::confirm::{heading, hung_modal, modal};

const EDITOR_LINES: f32 = 9.0;
const EDITOR_PADDING: f32 = 6.0;
const LIST_ID: &str = "tidy-list";
const LIST_WIDTH: f32 = 760.0;
const LIST_EDITOR_LINES: f32 = 5.0;
/// What the dialog has around its list, with every line of text it can have.
const AROUND_THE_LIST: f32 = 320.0;
const LEAST_LIST_HEIGHT: f32 = 120.0;
const EDIT_WIDTH: f32 = 52.0;
const MOVED: &str = "The branch moved while this was open, so nothing was changed. This is how it is now.";
const UNCOMMITTED: &str = "There are uncommitted changes. Git needs them committed or stashed first.";
/// Other branches named before "and N more".
const NAMED: usize = 3;

pub(super) fn tidy_dialog<'a>(app: &GitApp, dialog: &'a TidyDialog, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    if dialog.ask == TidyAsk::List {
        return tidy_list(app, dialog, tokens, reading);
    }
    let plain = |value: String| words(value, tokens.text_secondary, reading);
    let warn = |value: String| words(value, tokens.removed, reading);
    let busy = app.session().state.loading;
    let (title, confirm) = match dialog.ask {
        TidyAsk::Reword => ("Change this commit's message", "Change message"),
        TidyAsk::Combine => ("Combine with the one before", "Combine"),
        TidyAsk::Remove | TidyAsk::List => ("Remove this commit?", "Remove"),
    };
    let subject = dialog.commit().map(|commit| {
        let subject = commit.message.lines().next().unwrap_or_default();
        text(format!("{} {subject}", short_hash(&commit.id)))
            .font(reading.mono)
            .size(reading.mono_size)
            .style(move |_| text::Style { color: Some(tokens.accent_primary) })
    });
    let told = match dialog.ask {
        TidyAsk::Reword | TidyAsk::List => None,
        TidyAsk::Combine => Some("The two become one commit. Both messages are below, the older one first."),
        TidyAsk::Remove => Some("The commit and its changes leave the branch."),
    };
    let editor = dialog.editing.as_ref().map(|_| message_editor(dialog, EDITOR_LINES, tokens, reading));
    let card = column![heading(title.to_string(), tokens, reading)]
        .push_maybe(dialog.moved.then(|| plain(MOVED.to_string())))
        .push_maybe(subject)
        .push_maybe(told.map(|told| plain(told.to_string())))
        .push_maybe(editor)
        .push_maybe(dialog.fault().map(|fault| warn(fault.to_string())))
        .push_maybe(consequences(dialog).map(plain))
        .push_maybe(on_a_remote(dialog).map(warn))
        .push_maybe(dialog.found.uncommitted.then(|| warn(UNCOMMITTED.to_string())))
        .push(buttons(dialog, confirm.to_string(), busy, tokens, reading));
    modal(card, tokens)
}

fn buttons<'a>(dialog: &TidyDialog, confirm: String, busy: bool, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    row![accent_button(confirm, Message::Tidy(TidyMessage::Confirm), dialog.ready() && !busy, tokens, reading)]
        .push_maybe(
            dialog.found.uncommitted.then(|| command_button("Stash…", Message::Tidy(TidyMessage::Stash), !busy, tokens, reading)),
        )
        .push(command_button("Cancel", Message::Tidy(TidyMessage::Cancel), true, tokens, reading))
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
}

fn message_editor<'a>(dialog: &'a TidyDialog, lines: f32, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    text_editor(&dialog.message)
        .on_action(|action| Message::Tidy(TidyMessage::Edited(action)))
        .key_binding(editor_keys)
        .font(reading.font)
        .size(reading.size)
        .padding(EDITOR_PADDING)
        .height(Length::Fixed(one_line_height(reading.size) * lines + EDITOR_PADDING * 2.0))
        .style(editor_style(tokens))
        .into()
}

/// Bring the row that far down the list, 0 to 1, into view.
pub(crate) fn show_tidy_row(down: f32) -> iced::Task<Message> {
    scrollable::snap_to(scrollable::Id::new(LIST_ID), scrollable::RelativeOffset { x: 0.0, y: down })
}

fn tidy_list<'a>(app: &GitApp, dialog: &'a TidyDialog, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let plain = |value: String| words(value, tokens.text_secondary, reading);
    let warn = |value: String| words(value, tokens.removed, reading);
    let busy = app.session().state.loading;
    let rows = (0..dialog.rows.len()).fold(column![].spacing(2), |list, at| {
        list.push(list_row(dialog, at, tokens, reading))
            .push_maybe(
                (dialog.editing.as_deref() == Some(dialog.rows[at].id.as_str()))
                    .then(|| container(message_editor(dialog, LIST_EDITOR_LINES, tokens, reading)).padding(Padding { left: 26.0, ..Padding::ZERO })),
            )
    });
    let room = (app.window_size().height - AROUND_THE_LIST).max(LEAST_LIST_HEIGHT);
    // Beside the bar, not under it.
    let rows = container(rows).padding(Padding { right: 12.0, ..Padding::ZERO });
    let list = container(scrollable(rows).id(scrollable::Id::new(LIST_ID)).style(scroll_style(tokens))).max_height(room);
    let confirm = match dialog.touched().len() {
        0 => "Rewrite".to_string(),
        count => format!("Rewrite {}", commits(count)),
    };
    let card = column![heading(format!("Tidy up {}", commits(dialog.rows.len())), tokens, reading)]
        .push_maybe(dialog.moved.then(|| plain(MOVED.to_string())))
        .push(plain("Newest first. Drag a row to move it, or press Alt+Up or Alt+Down. Nothing happens until you press Rewrite.".to_string()))
        .push(list)
        .push_maybe(dialog.fault().map(|fault| warn(fault.to_string())))
        .push_maybe(consequences(dialog).map(plain))
        .push_maybe(on_a_remote(dialog).map(warn))
        .push_maybe(dialog.found.uncommitted.then(|| warn(UNCOMMITTED.to_string())))
        .push(buttons(dialog, confirm, busy, tokens, reading));
    hung_modal(LIST_WIDTH, card, tokens)
}

fn list_row<'a>(dialog: &'a TidyDialog, at: usize, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let this = &dialog.rows[at];
    let send = |message: TidyMessage| Message::Tidy(message);
    let kept = this.choice == TidyChoice::Keep;
    let ink = if kept { tokens.text_primary } else { tokens.text_muted };
    let line = |value: String, font: Font, size: f32, ink: Color, width: Length| {
        one_line(text(value).font(font).size(size).wrapping(Wrapping::None).style(move |_| text::Style { color: Some(ink) }), size, width)
    };
    let written = if kept { dialog.message_at(at) } else { dialog.own_message(&this.id).to_string() };
    let subject = written.lines().next().unwrap_or_default().to_string();
    let mark: Element<'a, Message> = match this.choice {
        // Into the one under it.
        TidyChoice::Combine => glyph(Icon::ArrowSmallDown, reading.size, tokens.accent_primary, &reading),
        _ => Space::new(Length::Shrink, Length::Shrink).into(),
    };
    let more = match dialog.combined_into(at) {
        count if kept && count > 0 => Some(line(format!("+{count}"), reading.mono, reading.mono_size, tokens.accent_primary, Length::Shrink)),
        _ => None,
    };
    let on_a_remote = dialog.found.commits.iter().any(|commit| commit.id == this.id && commit.on_a_remote);
    let choice = |label: &'static str, choice: TidyChoice, enabled: bool| {
        let on = this.choice == choice;
        let ink = match (on, enabled) {
            (true, _) => tokens.accent_primary,
            (false, true) => tokens.text_secondary,
            (false, false) => tokens.text_muted,
        };
        button(text(label).font(reading.font).size(reading.size))
            .padding([2, 8])
            .on_press_maybe((enabled && !on).then(|| send(TidyMessage::Choose(this.id.clone(), choice))))
            .style(move |_: &Theme, status| button::Style {
                background: matches!(status, button::Status::Hovered).then_some(Background::Color(tokens.bg_raised)),
                text_color: ink,
                border: Border {
                    color: if on { tokens.accent_primary } else { Color::TRANSPARENT },
                    width: 1.0,
                    radius: tokens.radius.item.into(),
                },
                ..button::Style::default()
            })
    };
    let edit = kept.then(|| {
        let open = dialog.editing.as_deref() == Some(this.id.as_str());
        command_button(if open { "Done" } else { "Edit" }, send(TidyMessage::EditMessage(this.id.clone())), true, tokens, reading)
    });
    let content = row![
        glyph(Icon::Gripper, reading.size, tokens.text_muted, &reading),
        line(short_hash(&this.id).to_string(), reading.mono, reading.mono_size, tokens.text_muted, Length::Fixed(reading.mono_size * 5.0)),
    ]
    .push(container(mark).width(Length::Fixed(if this.choice == TidyChoice::Combine { reading.size + 4.0 } else { 0.0 })))
    .push(line(subject, reading.font, reading.size, ink, Length::Fill))
    .push_maybe(more)
    .push_maybe(on_a_remote.then(|| glyph(Icon::Cloud, reading.size, tokens.text_muted, &reading)))
    .push(
        row![
            choice("Keep", TidyChoice::Keep, true),
            choice("Combine", TidyChoice::Combine, dialog.can_combine(at)),
            choice("Remove", TidyChoice::Remove, true),
        ]
        .spacing(2),
    )
    .push(container(edit.unwrap_or_else(|| Space::new(Length::Shrink, Length::Shrink).into())).width(Length::Fixed(EDIT_WIDTH)).align_right(Length::Fixed(EDIT_WIDTH)))
    .spacing(8)
    .align_y(Alignment::Center);
    let selected = dialog.selected == this.id;
    let held = dialog.dragging.as_deref() == Some(this.id.as_str());
    let strip = container(content)
        .height(Length::Fixed(one_line_height(reading.size) + 12.0))
        .align_y(Alignment::Center)
        .padding([0, 8])
        .width(Length::Fill)
        .style(move |_: &Theme| container::Style {
            background: (selected || held).then_some(Background::Color(tokens.bg_raised)),
            border: Border {
                color: if held { tokens.accent_primary } else { Color::TRANSPARENT },
                width: 1.0,
                radius: tokens.radius.item.into(),
            },
            ..container::Style::default()
        });
    let area = mouse_area(strip).on_press(send(TidyMessage::Press(this.id.clone())));
    // Only while one is held: else every row the pointer crosses would draw the window again.
    if dialog.dragging.is_some() { area.on_enter(send(TidyMessage::DragOver(this.id.clone()))).into() } else { area.into() }
}

/// What else changes: the newer commits, and the branches that do not come along.
fn consequences(dialog: &TidyDialog) -> Option<String> {
    let changed = match dialog.ask {
        TidyAsk::Combine => 2,
        TidyAsk::Reword | TidyAsk::Remove => 1,
        // The button counts them all.
        TidyAsk::List => usize::MAX,
    };
    let newer = match dialog.touched().len().saturating_sub(changed) {
        0 => None,
        1 => Some("The newer commit is made again on top.".to_string()),
        count => Some(format!("The {count} newer commits are made again on top.")),
    };
    let others = &dialog.found.other_branches;
    // In the list they may point below all that changes.
    let (one, more) = match dialog.ask {
        TidyAsk::List if dialog.touched().is_empty() => return None,
        TidyAsk::List => ("stays as it is", "stay as they are"),
        _ => ("keeps the old commits", "keep the old commits"),
    };
    let named = others.iter().take(NAMED).cloned().collect::<Vec<_>>().join(", ");
    let kept = match others.len() {
        0 => None,
        1 => Some(format!("{named} {one}.")),
        count if count <= NAMED => Some(format!("{named} {more}.")),
        count => Some(format!("{named} and {} more {more}.", count - NAMED)),
    };
    let told: Vec<String> = newer.into_iter().chain(kept).collect();
    (!told.is_empty()).then(|| told.join(" "))
}

fn on_a_remote(dialog: &TidyDialog) -> Option<String> {
    let count = dialog.touched().iter().filter(|commit| commit.on_a_remote).count();
    let (are, them) = if count == 1 { ("is", "it") } else { ("are", "them") };
    (count > 0).then(|| {
        format!("{} {are} already on a remote, so others may have {them}. The branch then needs a force push, which is not done here.", commits(count))
    })
}

/// As in any editor, but Ctrl+Enter presses the dialog's button and Alt with an arrow moves the row.
fn editor_keys(press: text_editor::KeyPress) -> Option<text_editor::Binding<Message>> {
    let send = |message| Some(text_editor::Binding::Custom(Message::Tidy(message)));
    match press.key.as_ref() {
        Key::Named(Named::Enter) if press.modifiers.command() => send(TidyMessage::Confirm),
        Key::Named(Named::ArrowUp) if press.modifiers.alt() => send(TidyMessage::Carry(-1)),
        Key::Named(Named::ArrowDown) if press.modifiers.alt() => send(TidyMessage::Carry(1)),
        _ => text_editor::Binding::from_key_press(press),
    }
}

fn words<'a>(value: String, ink: Color, reading: Reading) -> Element<'a, Message> {
    text(value).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(ink) }).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::{TidyCommit, TidyRange};

    #[test]
    fn the_dialog_says_what_else_changes() {
        let commit = |id: &str, on_a_remote: bool| TidyCommit { id: id.into(), message: id.into(), on_a_remote };
        let found = TidyRange {
            head: "c".into(),
            base: Some("o".into()),
            commits: vec![commit("c", false), commit("b", true), commit("a", true)],
            other_branches: vec!["one".into(), "two".into()],
            uncommitted: false,
        };
        let open = |ask, id: &str| TidyDialog::new(ask, id.into(), found.clone(), false).expect("opens");
        let last = open(TidyAsk::Remove, "c");
        assert_eq!(consequences(&last).as_deref(), Some("one, two keep the old commits."));
        assert_eq!(on_a_remote(&last), None);
        let first = open(TidyAsk::Remove, "a");
        assert_eq!(consequences(&first).as_deref(), Some("The 2 newer commits are made again on top. one, two keep the old commits."));
        assert!(on_a_remote(&first).is_some_and(|told| told.starts_with("2 commits are already on a remote")));
        assert!(on_a_remote(&open(TidyAsk::Remove, "b")).is_some_and(|told| told.starts_with("1 commit is already on a remote, so others may have it.")));
        let combined = consequences(&open(TidyAsk::Combine, "b"));
        assert!(combined.is_some_and(|told| told.starts_with("The newer commit is made again")));
        let mut list = open(TidyAsk::List, "a");
        assert_eq!(consequences(&list), None, "nothing is changed yet");
        list.choose("c", TidyChoice::Remove);
        assert_eq!(consequences(&list).as_deref(), Some("one, two stay as they are."), "they may be below what changes");
    }
}
