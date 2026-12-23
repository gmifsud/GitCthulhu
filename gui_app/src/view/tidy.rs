//! The dialogs that change commits already made.

use crate::app::{GitApp, Message};
use crate::selection::short_hash;
use crate::theme::DesignTokens;
use crate::tidy::{commits, TidyAsk, TidyDialog, TidyMessage};
use iced::keyboard::{key::Named, Key};
use iced::widget::{column, row, text, text_editor};
use iced::{Alignment, Color, Element, Length};

use super::chrome::{accent_button, command_button, editor_style, one_line_height, Reading};
use super::confirm::{heading, modal};

const EDITOR_LINES: f32 = 9.0;
const EDITOR_PADDING: f32 = 6.0;
/// Other branches named before "and N more".
const NAMED: usize = 3;

pub(super) fn tidy_dialog<'a>(app: &GitApp, dialog: &'a TidyDialog, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let plain = |value: String| words(value, tokens.text_secondary, reading);
    let warn = |value: String| words(value, tokens.removed, reading);
    let busy = app.session().state.loading;
    let (title, confirm) = match dialog.ask {
        TidyAsk::Reword => ("Change this commit's message", "Change message"),
        TidyAsk::Combine => ("Combine with the one before", "Combine"),
        TidyAsk::Remove => ("Remove this commit?", "Remove"),
    };
    let subject = dialog.commit().map(|commit| {
        let subject = commit.message.lines().next().unwrap_or_default();
        text(format!("{} {subject}", short_hash(&commit.id)))
            .font(reading.mono)
            .size(reading.mono_size)
            .style(move |_| text::Style { color: Some(tokens.accent_primary) })
    });
    let told = match dialog.ask {
        TidyAsk::Reword => None,
        TidyAsk::Combine => Some("The two become one commit. Both messages are below, the older one first."),
        TidyAsk::Remove => Some("The commit and its changes leave the branch."),
    };
    let editor = dialog.editing.map(|_| {
        text_editor(&dialog.message)
            .on_action(|action| Message::Tidy(TidyMessage::Edited(action)))
            .key_binding(editor_keys)
            .font(reading.font)
            .size(reading.size)
            .padding(EDITOR_PADDING)
            .height(Length::Fixed(one_line_height(reading.size) * EDITOR_LINES + EDITOR_PADDING * 2.0))
            .style(editor_style(tokens))
    });
    let card = column![heading(title.to_string(), tokens, reading)]
        .push_maybe(dialog.moved.then(|| plain("The branch moved while this was open, so nothing was changed. This is how it is now.".to_string())))
        .push_maybe(subject)
        .push_maybe(told.map(|told| plain(told.to_string())))
        .push_maybe(editor)
        .push_maybe(dialog.fault().map(|fault| warn(fault.to_string())))
        .push_maybe(consequences(dialog).map(plain))
        .push_maybe(on_a_remote(dialog).map(warn))
        .push_maybe(dialog.found.uncommitted.then(|| warn("There are uncommitted changes. Git needs them committed or stashed first.".to_string())))
        .push(
            row![accent_button(confirm, Message::Tidy(TidyMessage::Confirm), dialog.ready() && !busy, tokens, reading)]
                .push_maybe(
                    dialog.found.uncommitted.then(|| command_button("Stash…", Message::Tidy(TidyMessage::Stash), !busy, tokens, reading)),
                )
                .push(command_button("Cancel", Message::Tidy(TidyMessage::Cancel), true, tokens, reading))
                .spacing(8)
                .align_y(Alignment::Center),
        );
    modal(card, tokens)
}

/// What else changes: the newer commits, and the branches that do not come along.
fn consequences(dialog: &TidyDialog) -> Option<String> {
    let changed = match dialog.ask {
        TidyAsk::Combine => 2,
        TidyAsk::Reword | TidyAsk::Remove => 1,
    };
    let newer = match dialog.touched().len().saturating_sub(changed) {
        0 => None,
        1 => Some("The newer commit is made again on top.".to_string()),
        count => Some(format!("The {count} newer commits are made again on top.")),
    };
    let others = &dialog.found.other_branches;
    let named = others.iter().take(NAMED).cloned().collect::<Vec<_>>().join(", ");
    let kept = match others.len() {
        0 => None,
        1 => Some(format!("{named} keeps the old commits.")),
        count if count <= NAMED => Some(format!("{named} keep the old commits.")),
        count => Some(format!("{named} and {} more keep the old commits.", count - NAMED)),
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

/// As in any editor, but Ctrl+Enter presses the dialog's button.
fn editor_keys(press: text_editor::KeyPress) -> Option<text_editor::Binding<Message>> {
    if matches!(press.key.as_ref(), Key::Named(Named::Enter)) && press.modifiers.command() {
        Some(text_editor::Binding::Custom(Message::Tidy(TidyMessage::Confirm)))
    } else {
        text_editor::Binding::from_key_press(press)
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
    }
}
