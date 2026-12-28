//! Keyboard in Settings: seeing the keys of every action and changing them.
//!
//! What is kept is `AppSettings::keys`, a table of an action's name to its keys that holds only
//! what differs from the defaults. Everything here changes that table and nothing else; the keys
//! in use are read from it each time ([`KeyMap`]).

use std::collections::BTreeMap;

use iced::keyboard::key::Named;
use iced::keyboard::{Key, Modifiers};
use iced::Task;

use crate::actions::{refusal, ActionId, ActionSpec, Chord, KeyMap, Refusal, ACTIONS};
use crate::app::{GitApp, Message};

/// What the Keyboard list sends.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum KeysMessage {
    /// A row's keys were clicked: the next key press is its new keys.
    Capture(ActionId),
    /// A key pressed while a row waits for its keys.
    Captured(Key, Modifiers),
    /// Leave the action with no keys.
    Clear(ActionId),
    /// Give the action its default keys back.
    Reset(ActionId),
    /// Give every action its default keys back.
    ResetAll,
    /// The keys belong to another action: take them from it.
    Replace,
    /// Leave things as they are and take the note away.
    Dismiss,
    /// Remove an entry of the settings file that changes nothing.
    Remove(String),
}

/// What a row says after a key press that did not simply become its keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyNote {
    /// No action may have these keys.
    Refused(Refusal),
    /// A key no chord can hold, such as Backspace.
    Unusable,
    /// Another action has these keys. Nothing changes until the user says so.
    Clash { chord: Chord, with: ActionId },
}

/// Said under a row whose keys were refused.
pub(crate) fn refusal_text(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::CodeAreaKey => {
            "Arrows, Home, End, Page Up, Page Down, Ctrl+A, Ctrl+C, Ctrl+F, F3 and Ctrl with + or - belong to code and text."
        }
        Refusal::TypingKey => "A plain key would be typed, not run. Hold Ctrl or Alt with it, or use a function key.",
    }
}

/// Why an entry of the settings file changes nothing.
pub(crate) fn not_understood_text(name: &str, text: &str) -> &'static str {
    if ActionId::from_name(name).is_none() {
        return "This version has no action of that name. It is kept for a version that has.";
    }
    match Chord::parse(text).and_then(|chord| refusal(&chord)) {
        Some(refusal) => refusal_text(refusal),
        None => "Not keys as they are written here, such as Ctrl+Shift+S or Alt+F7.",
    }
}

fn default_of(id: ActionId) -> Option<Chord> {
    ACTIONS.iter().find(|spec| spec.id == id).and_then(|spec| spec.chord)
}

/// Give `id` the keys `chord`, or none. The table holds only what differs from the defaults, so
/// the default keys are written as no entry at all.
pub(crate) fn set_keys(keys: &mut BTreeMap<String, String>, id: ActionId, chord: Option<Chord>) {
    if chord == default_of(id) {
        keys.remove(id.name());
    } else {
        keys.insert(id.name().to_string(), chord.map(|chord| chord.label()).unwrap_or_default());
    }
}

/// Every action back to its default keys. An entry for a name this build does not know is not
/// ours to remove: a newer version wrote it and will read it again.
pub(crate) fn reset_all(keys: &mut BTreeMap<String, String>) {
    keys.retain(|name, _| ActionId::from_name(name).is_none());
}

/// True when `id` has keys of the user's own choosing, "none" included.
pub(crate) fn is_changed(keys: &BTreeMap<String, String>, id: ActionId) -> bool {
    keys.contains_key(id.name())
}

/// The action other than `except` that has `chord` now.
pub(crate) fn holder(map: &KeyMap, chord: Chord, except: ActionId) -> Option<ActionId> {
    ACTIONS.iter().map(|spec| spec.id).find(|&id| id != except && map.chord_of(id) == Some(chord))
}

/// True for a press that can be an action's keys: it is sent on as a message. Everything else
/// (letters being typed, arrows) is not, so typing sends nothing more than it did.
pub(crate) fn may_be_keys(key: &Key, modifiers: Modifiers) -> bool {
    Chord::from_key(key, modifiers).is_some_and(|chord| refusal(&chord).is_none())
}

/// The actions the Keyboard list shows for what is typed in Settings' search box: every word
/// must be in the action's name, its category or its keys. Nothing typed shows them all.
pub(crate) fn rows<'a>(query: &str, map: &'a KeyMap) -> impl Iterator<Item = &'static ActionSpec> + 'a {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    ACTIONS.iter().filter(move |spec| {
        let keys = map.chord_of(spec.id).map(|chord| chord.label()).unwrap_or_default();
        let texts = [spec.label, spec.category, &keys].map(str::to_lowercase);
        words.iter().all(|word| texts.iter().any(|text| text.contains(word.as_str())))
    })
}

/// A key held with others, which is not a key press of its own.
fn is_modifier(key: &Key) -> bool {
    matches!(
        key,
        Key::Named(Named::Shift | Named::Control | Named::Alt | Named::AltGraph | Named::Super | Named::Meta | Named::CapsLock)
    )
}

impl GitApp {
    /// The keys in use, as the settings have them.
    pub(crate) fn key_map(&self) -> KeyMap {
        KeyMap::new(&self.settings.keys)
    }

    /// A key that may be an action's keys was pressed; `typing` when a box had it first.
    pub(crate) fn on_key_pressed(&mut self, key: &Key, modifiers: Modifiers, typing: bool) -> Task<Message> {
        // A row is waiting for its keys: the press is that row's, and runs nothing.
        if self.settings_panel.key_capture.is_some() {
            return Task::none();
        }
        match self.key_map().action_for(key, modifiers) {
            Some(id) if !typing || crate::actions::works_while_typing(id) => self.update(Message::RunAction(id)),
            _ => Task::none(),
        }
    }

    fn keys_changed(&mut self) -> Task<Message> {
        self.persist_settings(self.settings.clone())
    }

    pub(crate) fn on_keys(&mut self, message: KeysMessage) -> Task<Message> {
        match message {
            KeysMessage::Capture(id) => {
                self.settings_panel.key_capture = Some(id);
                self.settings_panel.key_note = None;
                // A box with the caret would type the keys as well.
                Task::batch([
                    iced::advanced::widget::operate(crate::settings_panel::Unfocus::app()),
                    iced::advanced::widget::operate(crate::settings_panel::Unfocus::panel()),
                ])
            }
            KeysMessage::Captured(key, modifiers) => {
                let Some(id) = self.settings_panel.key_capture else {
                    return Task::none();
                };
                // Escape cancels, and is heard as Escape. A held Shift or Ctrl is not a press.
                if matches!(key, Key::Named(Named::Escape)) || is_modifier(&key) {
                    return Task::none();
                }
                self.settings_panel.key_capture = None;
                let Some(chord) = Chord::from_key(&key, modifiers) else {
                    self.settings_panel.key_note = Some((id, KeyNote::Unusable));
                    return Task::none();
                };
                if let Some(refusal) = refusal(&chord) {
                    self.settings_panel.key_note = Some((id, KeyNote::Refused(refusal)));
                    return Task::none();
                }
                if let Some(with) = holder(&self.key_map(), chord, id) {
                    self.settings_panel.key_note = Some((id, KeyNote::Clash { chord, with }));
                    return Task::none();
                }
                set_keys(&mut self.settings.keys, id, Some(chord));
                self.keys_changed()
            }
            KeysMessage::Clear(id) => {
                self.settings_panel.key_note = None;
                set_keys(&mut self.settings.keys, id, None);
                self.keys_changed()
            }
            KeysMessage::Reset(id) => {
                self.settings_panel.key_note = None;
                self.settings.keys.remove(id.name());
                self.keys_changed()
            }
            KeysMessage::ResetAll => {
                self.settings_panel.key_note = None;
                reset_all(&mut self.settings.keys);
                self.keys_changed()
            }
            KeysMessage::Replace => {
                let Some((id, KeyNote::Clash { chord, with })) = self.settings_panel.key_note.take() else {
                    return Task::none();
                };
                // The other action is left with none, and its row says so.
                set_keys(&mut self.settings.keys, with, None);
                set_keys(&mut self.settings.keys, id, Some(chord));
                self.keys_changed()
            }
            KeysMessage::Dismiss => {
                self.settings_panel.key_note = None;
                self.settings_panel.key_capture = None;
                Task::none()
            }
            KeysMessage::Remove(name) => {
                self.settings.keys.remove(&name);
                self.keys_changed()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use test_support::FakeGitRepository;

    fn app() -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::WindowResized(iced::Size::new(1_282.0, 832.0)));
        let _ = app.update(Message::OpenSettings);
        app
    }

    fn letter(c: &str) -> Key {
        Key::Character(c.into())
    }

    fn capture(app: &mut GitApp, id: ActionId, key: Key, modifiers: Modifiers) {
        let _ = app.update(Message::Keys(KeysMessage::Capture(id)));
        let _ = app.update(Message::Keys(KeysMessage::Captured(key, modifiers)));
    }

    fn keys_of(app: &GitApp, id: ActionId) -> Option<String> {
        app.key_map().chord_of(id).map(|chord| chord.label())
    }

    #[test]
    fn capturing_a_free_chord_sets_it() {
        let mut app = app();
        capture(&mut app, ActionId::Pull, Key::Named(Named::F7), Modifiers::ALT);
        assert_eq!(keys_of(&app, ActionId::Pull).as_deref(), Some("Alt+F7"));
        assert_eq!(app.settings.keys.get("pull").map(String::as_str), Some("Alt+F7"));
        assert_eq!(app.settings_panel.key_capture, None);
        assert_eq!(app.settings_panel.key_note, None);
    }

    #[test]
    fn a_held_modifier_is_not_the_keys_and_the_row_keeps_waiting() {
        let mut app = app();
        capture(&mut app, ActionId::Pull, Key::Named(Named::Shift), Modifiers::SHIFT);
        assert_eq!(app.settings_panel.key_capture, Some(ActionId::Pull));
        let _ = app.update(Message::Keys(KeysMessage::Captured(letter("Y"), Modifiers::CTRL | Modifiers::SHIFT)));
        assert_eq!(keys_of(&app, ActionId::Pull).as_deref(), Some("Ctrl+Shift+Y"));
    }

    #[test]
    fn a_clash_asks_and_replace_unbinds_the_other() {
        let mut app = app();
        // Ctrl+R is Refresh's.
        capture(&mut app, ActionId::Pull, letter("r"), Modifiers::CTRL);
        let Some((ActionId::Pull, KeyNote::Clash { with: ActionId::Refresh, .. })) = app.settings_panel.key_note else {
            panic!("the row names the action that has the keys: {:?}", app.settings_panel.key_note);
        };
        assert_eq!(keys_of(&app, ActionId::Pull), None, "nothing changes until asked");
        assert_eq!(keys_of(&app, ActionId::Refresh).as_deref(), Some("Ctrl+R"));

        let _ = app.update(Message::Keys(KeysMessage::Replace));
        assert_eq!(keys_of(&app, ActionId::Pull).as_deref(), Some("Ctrl+R"));
        assert_eq!(keys_of(&app, ActionId::Refresh), None);
        assert_eq!(app.settings.keys.get("refresh").map(String::as_str), Some(""), "none, written down");
        assert!(app.key_map().clashes().is_empty());
    }

    #[test]
    fn cancelling_a_clash_changes_nothing() {
        let mut app = app();
        capture(&mut app, ActionId::Pull, letter("r"), Modifiers::CTRL);
        let _ = app.update(Message::Keys(KeysMessage::Dismiss));
        assert!(app.settings.keys.is_empty());
        assert_eq!(app.settings_panel.key_note, None);
    }

    #[test]
    fn a_code_area_key_is_refused() {
        let mut app = app();
        capture(&mut app, ActionId::Pull, Key::Named(Named::ArrowUp), Modifiers::SHIFT);
        assert_eq!(app.settings_panel.key_note, Some((ActionId::Pull, KeyNote::Refused(Refusal::CodeAreaKey))));
        capture(&mut app, ActionId::Pull, letter("c"), Modifiers::CTRL);
        assert_eq!(app.settings_panel.key_note, Some((ActionId::Pull, KeyNote::Refused(Refusal::CodeAreaKey))));
        capture(&mut app, ActionId::Pull, letter("p"), Modifiers::empty());
        assert_eq!(app.settings_panel.key_note, Some((ActionId::Pull, KeyNote::Refused(Refusal::TypingKey))));
        capture(&mut app, ActionId::Pull, Key::Named(Named::Backspace), Modifiers::empty());
        assert_eq!(app.settings_panel.key_note, Some((ActionId::Pull, KeyNote::Unusable)));
        assert!(app.settings.keys.is_empty());
    }

    #[test]
    fn escape_cancels_the_wait_and_keeps_settings_open() {
        let mut app = app();
        let _ = app.update(Message::Keys(KeysMessage::Capture(ActionId::Pull)));
        let _ = app.update(Message::Keys(KeysMessage::Captured(Key::Named(Named::Escape), Modifiers::empty())));
        let _ = app.update(Message::Escape);
        assert_eq!(app.settings_panel.key_capture, None);
        assert!(app.settings_panel.open, "Escape was the row's");
        assert!(app.settings.keys.is_empty());
    }

    #[test]
    fn clear_and_reset_write_only_what_differs_from_the_defaults() {
        let mut app = app();
        let _ = app.update(Message::Keys(KeysMessage::Clear(ActionId::Refresh)));
        assert_eq!(keys_of(&app, ActionId::Refresh), None);
        assert!(is_changed(&app.settings.keys, ActionId::Refresh));
        let _ = app.update(Message::Keys(KeysMessage::Reset(ActionId::Refresh)));
        assert_eq!(keys_of(&app, ActionId::Refresh).as_deref(), Some("Ctrl+R"));
        assert!(app.settings.keys.is_empty());
        // Pull has none by default: clearing it writes nothing.
        let _ = app.update(Message::Keys(KeysMessage::Clear(ActionId::Pull)));
        assert!(app.settings.keys.is_empty());
    }

    #[test]
    fn reset_all_empties_the_table_but_keeps_unknown_names() {
        let mut app = app();
        app.settings.keys.insert("squash_selected".into(), "Ctrl+Alt+Q".into());
        capture(&mut app, ActionId::Pull, Key::Named(Named::F7), Modifiers::ALT);
        let _ = app.update(Message::Keys(KeysMessage::Clear(ActionId::Refresh)));
        let _ = app.update(Message::Keys(KeysMessage::ResetAll));
        let left: Vec<(&str, &str)> = app.settings.keys.iter().map(|(name, text)| (name.as_str(), text.as_str())).collect();
        assert_eq!(left, [("squash_selected", "Ctrl+Alt+Q")]);
        // Only the user takes it out.
        let _ = app.update(Message::Keys(KeysMessage::Remove("squash_selected".into())));
        assert!(app.settings.keys.is_empty());
    }

    #[test]
    fn a_rebound_key_runs_its_action_and_the_old_key_does_not() {
        let mut app = app();
        let _ = app.update(Message::CloseSettings);
        assert!(!app.shortcuts_open);
        capture(&mut app, ActionId::ShowShortcuts, Key::Named(Named::F1), Modifiers::empty());
        let _ = app.update(Message::KeyPressed { key: letter("/"), modifiers: Modifiers::CTRL, typing: false });
        assert!(!app.shortcuts_open, "Ctrl+/ is no longer its keys");
        let _ = app.update(Message::KeyPressed { key: Key::Named(Named::F1), modifiers: Modifiers::empty(), typing: true });
        assert!(app.shortcuts_open, "and it still works from a box");
    }

    #[test]
    fn a_key_runs_nothing_while_a_row_waits_for_its_keys() {
        let mut app = app();
        let _ = app.update(Message::Keys(KeysMessage::Capture(ActionId::Pull)));
        let _ = app.update(Message::KeyPressed { key: letter("/"), modifiers: Modifiers::CTRL, typing: false });
        assert!(!app.shortcuts_open);
    }

    #[test]
    fn only_a_press_that_can_be_keys_is_sent_on() {
        assert!(may_be_keys(&letter("s"), Modifiers::CTRL));
        assert!(may_be_keys(&Key::Named(Named::F5), Modifiers::empty()));
        assert!(!may_be_keys(&letter("s"), Modifiers::empty()), "typing sends nothing");
        assert!(!may_be_keys(&letter("S"), Modifiers::SHIFT));
        assert!(!may_be_keys(&Key::Named(Named::ArrowUp), Modifiers::SHIFT), "the lists and the code have the arrows");
        assert!(!may_be_keys(&Key::Named(Named::Backspace), Modifiers::empty()));
    }

    #[test]
    fn the_list_is_searched_by_name_category_and_keys() {
        let map = KeyMap::new(&BTreeMap::new());
        let found = |query: &str| rows(query, &map).map(|spec| spec.id).collect::<Vec<_>>();
        assert_eq!(found("").len(), ACTIONS.len());
        assert_eq!(found("ctrl+r"), [ActionId::Refresh]);
        assert!(found("stash").contains(&ActionId::Stash));
        assert!(found("no such thing").is_empty());
    }

    #[test]
    fn an_entry_that_changes_nothing_says_why() {
        assert!(not_understood_text("squash_selected", "Ctrl+Q").contains("no action of that name"));
        assert!(not_understood_text("pull", "Ctrl+C").contains("belong to code"));
        assert!(not_understood_text("pull", "P").contains("would be typed"));
        assert!(not_understood_text("pull", "Hyper+P").contains("Not keys"));
    }
}
