//! The action catalogue: every command the window can run by key, from the command palette
//! or from the shortcuts sheet. One table, so a new action is added in one place.
//!
//! Pure: no adapter calls and no window. `availability` says whether an action can run
//! right now and, when it cannot, why in a sentence the user can read.

use crate::tracking::{
    PushKind, BUSY_REASON, DIVERGED_REASON, HAS_UPSTREAM_REASON, LOADING_REASON, NOT_DIVERGED_REASON,
    NO_UPSTREAM_REASON,
};
use core_domain::RepoOperation;
use iced::keyboard::key::Named;
use iced::keyboard::{Key, Modifiers};
use std::collections::BTreeMap;

/// Everything the catalogue can run. Add a variant here and a row in [`ACTIONS`]; the
/// compiler then points at `ActionId::name`, `availability` and `GitApp::message_for` for the
/// rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ActionId {
    Fetch,
    FetchAll,
    Reflog,
    Pull,
    Push,
    /// Open the Outgoing window on what the checked-out branch would push. It only reads.
    ReviewOutgoing,
    /// Open the Incoming window on what a pull would bring the checked-out branch, as of the
    /// last fetch. It only reads.
    ReviewIncoming,
    /// Push a branch that has no upstream and track it.
    Publish,
    /// Ask, then force push with a lease. Never bound to a key that skips the dialog.
    ForcePush,
    Refresh,
    StageMarked,
    UnstageMarked,
    Stash,
    Commit,
    AmendLastCommit,
    UndoLastCommit,
    /// Search for stashes that were dropped and offer to apply them again.
    FindLostStashes,
    ToggleTerminal,
    CycleLayout,
    CycleHunkMode,
    QuickOpen,
    CommandPalette,
    FocusHistorySearch,
    ShowShortcuts,
    ToggleDiffSplit,
    ToggleFileTree,
    ToggleInspector,
    OpenSettings,
}

impl ActionId {
    /// The action's name in the `[keys]` table of the settings file. A name is never changed
    /// once released: the user's keys are stored under it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Fetch => "fetch",
            Self::FetchAll => "fetch_all",
            Self::Reflog => "reflog",
            Self::Pull => "pull",
            Self::Push => "push",
            Self::ReviewOutgoing => "review_outgoing",
            Self::ReviewIncoming => "review_incoming",
            Self::Publish => "publish",
            Self::ForcePush => "force_push",
            Self::Refresh => "refresh",
            Self::StageMarked => "stage_marked",
            Self::UnstageMarked => "unstage_marked",
            Self::Stash => "stash",
            Self::Commit => "commit",
            Self::AmendLastCommit => "amend_last_commit",
            Self::UndoLastCommit => "undo_last_commit",
            Self::FindLostStashes => "find_lost_stashes",
            Self::ToggleTerminal => "toggle_terminal",
            Self::CycleLayout => "cycle_layout",
            Self::CycleHunkMode => "cycle_hunk_mode",
            Self::QuickOpen => "quick_open",
            Self::CommandPalette => "command_palette",
            Self::FocusHistorySearch => "focus_history_search",
            Self::ShowShortcuts => "show_shortcuts",
            Self::ToggleDiffSplit => "toggle_diff_split",
            Self::ToggleFileTree => "toggle_file_tree",
            Self::ToggleInspector => "toggle_inspector",
            Self::OpenSettings => "open_settings",
        }
    }

    /// The action called `name`, or `None` for a name this build does not know.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        ACTIONS.iter().map(|spec| spec.id).find(|id| id.name() == name)
    }
}

/// The key of a chord. Letters are stored lower-case and match either case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChordKey {
    Char(char),
    /// A function key, F1 to F12, by its number.
    F(u8),
    Enter,
    Backquote,
    Slash,
    Delete,
    Insert,
    Tab,
    Space,
    // The keys that code with a caret owns. No action may have them; they are here so that such
    // a chord can be read, named and refused (`refusal`) rather than not understood.
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
}

/// Every key that has a name rather than a character, with the name it is written by.
const NAMED_KEYS: &[(ChordKey, &str, Named)] = &[
    (ChordKey::Enter, "Enter", Named::Enter),
    (ChordKey::Delete, "Delete", Named::Delete),
    (ChordKey::Insert, "Insert", Named::Insert),
    (ChordKey::Tab, "Tab", Named::Tab),
    (ChordKey::Space, "Space", Named::Space),
    (ChordKey::Up, "Up", Named::ArrowUp),
    (ChordKey::Down, "Down", Named::ArrowDown),
    (ChordKey::Left, "Left", Named::ArrowLeft),
    (ChordKey::Right, "Right", Named::ArrowRight),
    (ChordKey::Home, "Home", Named::Home),
    (ChordKey::End, "End", Named::End),
    (ChordKey::PageUp, "PageUp", Named::PageUp),
    (ChordKey::PageDown, "PageDown", Named::PageDown),
];

/// F1 to F12 as the toolkit names them, in order.
const FUNCTION_KEYS: [Named; 12] = [
    Named::F1,
    Named::F2,
    Named::F3,
    Named::F4,
    Named::F5,
    Named::F6,
    Named::F7,
    Named::F8,
    Named::F9,
    Named::F10,
    Named::F11,
    Named::F12,
];

impl ChordKey {
    fn label(self) -> String {
        match self {
            Self::Char(c) => c.to_ascii_uppercase().to_string(),
            Self::F(number) => format!("F{number}"),
            Self::Backquote => "`".to_string(),
            Self::Slash => "/".to_string(),
            named => NAMED_KEYS.iter().find(|(key, ..)| *key == named).map(|(_, name, _)| name.to_string()).unwrap_or_default(),
        }
    }

    /// The key written as `text`: one character, or a name in any case ("f7", "Enter").
    fn parse(text: &str) -> Option<Self> {
        let mut chars = text.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            return match c {
                '`' => Some(Self::Backquote),
                '/' => Some(Self::Slash),
                c if c.is_whitespace() || c.is_control() => None,
                c => Some(Self::Char(c.to_ascii_lowercase())),
            };
        }
        if let Some((key, ..)) = NAMED_KEYS.iter().find(|(_, name, _)| name.eq_ignore_ascii_case(text)) {
            return Some(*key);
        }
        // "F7". The number is compared as written back, so "F07" and "F+7" are not keys.
        let number = text.strip_prefix(['f', 'F'])?.parse::<u8>().ok()?;
        ((1..=12).contains(&number) && text[1..] == number.to_string()).then_some(Self::F(number))
    }

    /// The character this key types, for a key that has one.
    fn character(self) -> Option<char> {
        match self {
            Self::Char(c) => Some(c),
            Self::Backquote => Some('`'),
            Self::Slash => Some('/'),
            _ => None,
        }
    }

    /// The toolkit's name for this key, for a key that types no character.
    fn named(self) -> Option<Named> {
        match self {
            Self::F(number) => FUNCTION_KEYS.get(usize::from(number).checked_sub(1)?).copied(),
            other => NAMED_KEYS.iter().find(|(key, ..)| *key == other).map(|(.., named)| *named),
        }
    }

    fn matches(self, key: &Key) -> bool {
        match key {
            Key::Character(c) => {
                let mut chars = c.chars();
                let got = chars.next();
                chars.next().is_none() && got.zip(self.character()).is_some_and(|(got, wanted)| got.eq_ignore_ascii_case(&wanted))
            }
            Key::Named(named) => self.named() == Some(*named),
            Key::Unidentified => false,
        }
    }

    /// The key press this key answers to, the way the toolkit reports it.
    fn pressed(self) -> Option<Key> {
        match self.character() {
            Some(c) => Some(Key::Character(c.to_string().as_str().into())),
            None => self.named().map(Key::Named),
        }
    }
}

/// A key with the modifiers that must be held. Ctrl also means Cmd on macOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Chord {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: ChordKey,
}

impl Chord {
    /// "Ctrl+Shift+P", "Alt+F7". [`Self::parse`] reads it back.
    pub(crate) fn label(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        parts.push(self.key.label());
        parts.join("+")
    }

    /// The chord written as `text`, or `None` when it is not one. Case, the order of Ctrl, Alt
    /// and Shift, and spaces around `+` do not matter: " ctrl + shift+s" is "Ctrl+Shift+S".
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        // The key is what follows the last `+`, unless the key is `+` itself ("Ctrl++").
        let (modifiers, key) = if text == "+" {
            (None, text)
        } else if let Some(before) = text.strip_suffix('+') {
            (Some(before.trim_end().strip_suffix('+')?), "+")
        } else {
            match text.rsplit_once('+') {
                Some((modifiers, key)) => (Some(modifiers), key.trim()),
                None => (None, text),
            }
        };
        let mut chord = Self { ctrl: false, shift: false, alt: false, key: ChordKey::parse(key)? };
        for modifier in modifiers.into_iter().flat_map(|modifiers| modifiers.split('+')) {
            match modifier.trim().to_ascii_lowercase().as_str() {
                "ctrl" => chord.ctrl = true,
                "alt" => chord.alt = true,
                "shift" => chord.shift = true,
                _ => return None,
            }
        }
        Some(chord)
    }

    /// The chord that `key` pressed with `modifiers` is, or `None` for a key no chord can hold
    /// (Shift alone, Backspace, a key the toolkit could not name).
    pub(crate) fn from_key(key: &Key, modifiers: Modifiers) -> Option<Self> {
        let key = match key {
            Key::Character(c) => ChordKey::parse(c.as_str())?,
            Key::Named(named) => match FUNCTION_KEYS.iter().position(|function| function == named) {
                Some(at) => ChordKey::F(at as u8 + 1),
                None => NAMED_KEYS.iter().find(|(.., name)| name == named)?.0,
            },
            Key::Unidentified => return None,
        };
        Some(Self { ctrl: modifiers.control() || modifiers.logo(), shift: modifiers.shift(), alt: modifiers.alt(), key })
    }

    /// True when `key` pressed with `modifiers` is this chord. Ctrl, Shift and Alt must each be
    /// held or not exactly as the chord says, so Ctrl+Alt+S never runs what Ctrl+S does.
    fn matches(&self, key: &Key, modifiers: Modifiers) -> bool {
        self.ctrl == (modifiers.control() || modifiers.logo())
            && self.shift == modifiers.shift()
            && self.alt == modifiers.alt()
            && self.key.matches(key)
    }
}

/// Why an action may not be given a chord.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// Code with a caret uses it: arrows, Home, End, Page Up, Page Down, Ctrl+A, Ctrl+C, Ctrl+F,
    /// F3, and Ctrl with + and -.
    CodeAreaKey,
    /// Pressed in a box, it would be typed rather than run.
    TypingKey,
}

/// `Some` when no action may have `chord`, with the reason. This is what keeps a key the Diff
/// pane uses from also running an action after the user changes the keys.
pub(crate) fn refusal(chord: &Chord) -> Option<Refusal> {
    let mut modifiers = Modifiers::empty();
    // COMMAND is Ctrl here and Cmd on macOS: what `code_area_owns` asks about.
    modifiers.set(Modifiers::COMMAND, chord.ctrl);
    modifiers.set(Modifiers::SHIFT, chord.shift);
    modifiers.set(Modifiers::ALT, chord.alt);
    if chord.key.pressed().is_some_and(|key| crate::view::code_area_owns(&key, modifiers)) {
        return Some(Refusal::CodeAreaKey);
    }
    let typed = chord.key.character().is_some() || matches!(chord.key, ChordKey::Space | ChordKey::Tab | ChordKey::Enter);
    (typed && !chord.ctrl && !chord.alt).then_some(Refusal::TypingKey)
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ActionSpec {
    pub id: ActionId,
    pub label: &'static str,
    /// Groups the rows of the shortcuts sheet.
    pub category: &'static str,
    pub chord: Option<Chord>,
}

const fn ctrl(key: ChordKey) -> Option<Chord> {
    Some(Chord {
        ctrl: true,
        shift: false,
        alt: false,
        key,
    })
}

const fn ctrl_shift(key: ChordKey) -> Option<Chord> {
    Some(Chord {
        ctrl: true,
        shift: true,
        alt: false,
        key,
    })
}

const fn bare(key: ChordKey) -> Option<Chord> {
    Some(Chord {
        ctrl: false,
        shift: false,
        alt: false,
        key,
    })
}

const fn spec(
    id: ActionId,
    label: &'static str,
    category: &'static str,
    chord: Option<Chord>,
) -> ActionSpec {
    ActionSpec {
        id,
        label,
        category,
        chord,
    }
}

/// Every action, in the order the palette and the shortcuts sheet list them.
/// Undo and force push have no default chord: a key that rewrites history must be chosen on
/// purpose.
pub(crate) const ACTIONS: &[ActionSpec] = &[
    spec(ActionId::Fetch, "Fetch", "Git", bare(ChordKey::F(5))),
    spec(ActionId::FetchAll, "Fetch every remote", "Git", None),
    spec(ActionId::Reflog, "Reflog of this checkout", "Git", None),
    spec(ActionId::Pull, "Pull", "Git", None),
    spec(ActionId::Push, "Push", "Git", None),
    spec(ActionId::ReviewOutgoing, crate::outgoing_window::REVIEW_LABEL, "Git", None),
    spec(ActionId::ReviewIncoming, crate::outgoing_window::REVIEW_INCOMING_LABEL, "Git", None),
    spec(ActionId::Publish, "Publish branch", "Git", None),
    spec(ActionId::ForcePush, "Force push", "Git", None),
    spec(
        ActionId::Refresh,
        "Refresh repository",
        "Git",
        ctrl(ChordKey::Char('r')),
    ),
    spec(
        ActionId::StageMarked,
        "Stage marked files",
        "Changes",
        ctrl(ChordKey::Char('s')),
    ),
    spec(ActionId::UnstageMarked, "Unstage marked files", "Changes", None),
    spec(
        ActionId::Stash,
        "Stash changes",
        "Changes",
        ctrl_shift(ChordKey::Char('s')),
    ),
    spec(
        ActionId::Commit,
        "Commit staged changes",
        "Changes",
        ctrl(ChordKey::Enter),
    ),
    spec(ActionId::AmendLastCommit, "Amend last commit", "Changes", None),
    spec(ActionId::UndoLastCommit, "Undo last commit", "Changes", None),
    spec(ActionId::FindLostStashes, "Find lost stashes", "Changes", None),
    spec(
        ActionId::QuickOpen,
        "Go to branch, file, commit…",
        "Navigate",
        ctrl(ChordKey::Char('p')),
    ),
    spec(
        ActionId::CommandPalette,
        "Command palette",
        "Navigate",
        ctrl_shift(ChordKey::Char('p')),
    ),
    spec(
        ActionId::FocusHistorySearch,
        "Search history",
        "Navigate",
        ctrl(ChordKey::Char('k')),
    ),
    spec(
        ActionId::ToggleTerminal,
        "Toggle terminal",
        "View",
        ctrl(ChordKey::Backquote),
    ),
    spec(
        ActionId::CycleLayout,
        "Cycle layout",
        "View",
        ctrl_shift(ChordKey::Char('l')),
    ),
    spec(
        ActionId::CycleHunkMode,
        "Cycle hunk view",
        "View",
        ctrl_shift(ChordKey::Char('h')),
    ),
    spec(ActionId::ToggleDiffSplit, "Toggle split diff", "View", None),
    spec(
        ActionId::ToggleFileTree,
        "Toggle changes as tree or list",
        "View",
        None,
    ),
    spec(
        ActionId::ToggleInspector,
        "Toggle Inspector",
        "View",
        ctrl_shift(ChordKey::Char('i')),
    ),
    spec(
        ActionId::ShowShortcuts,
        "Keyboard shortcuts",
        "App",
        ctrl(ChordKey::Slash),
    ),
    spec(ActionId::OpenSettings, "Settings", "App", None),
];

/// The action a key press stands for by the default keys, or `None`. Modifiers must match
/// exactly. The tests of the default keys ask this; the window asks a [`KeyMap`].
#[cfg(test)]
pub(crate) fn action_for(key: &Key, modifiers: Modifiers) -> Option<ActionId> {
    ACTIONS
        .iter()
        .find(|spec| spec.chord.is_some_and(|chord| chord.matches(key, modifiers)))
        .map(|spec| spec.id)
}

/// The keys of every action as the user has them: the defaults, changed by the `[keys]` table
/// of the settings file. Built from the settings where it is asked for: thirty short texts, so
/// there is no copy to fall out of step with them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KeyMap {
    /// One entry for each row of [`ACTIONS`], in its order.
    chords: Vec<Option<Chord>>,
    /// The entries of the table that changed nothing, as they were written.
    not_understood: Vec<(String, String)>,
}

impl KeyMap {
    /// `keys` is `AppSettings::keys`: an action's name to its keys, "" for none. An entry whose
    /// name this build does not know, whose text is no chord, or whose chord no action may have
    /// ([`refusal`]) changes nothing and is listed by [`Self::not_understood`]. It is never
    /// removed from `keys` here: only the user removes it.
    pub(crate) fn new(keys: &BTreeMap<String, String>) -> Self {
        let mut chords: Vec<Option<Chord>> = ACTIONS.iter().map(|spec| spec.chord).collect();
        let mut not_understood = Vec::new();
        for (name, text) in keys {
            let row = ActionId::from_name(name).and_then(|id| ACTIONS.iter().position(|spec| spec.id == id));
            let chord = match text.trim() {
                "" => Some(None),
                text => Chord::parse(text).filter(|chord| refusal(chord).is_none()).map(Some),
            };
            match (row.and_then(|row| chords.get_mut(row)), chord) {
                (Some(slot), Some(chord)) => *slot = chord,
                _ => not_understood.push((name.clone(), text.clone())),
            }
        }
        Self { chords, not_understood }
    }

    /// The keys `id` has now, or `None` when it has none.
    pub(crate) fn chord_of(&self, id: ActionId) -> Option<Chord> {
        let row = ACTIONS.iter().position(|spec| spec.id == id)?;
        self.chords.get(row).copied().flatten()
    }

    /// The action a key press stands for, or `None`. Modifiers must match exactly. When two
    /// actions have the same keys, the first in the catalogue's order runs ([`Self::clashes`]
    /// names the other).
    pub(crate) fn action_for(&self, key: &Key, modifiers: Modifiers) -> Option<ActionId> {
        ACTIONS
            .iter()
            .zip(&self.chords)
            .find(|(_, chord)| chord.is_some_and(|chord| chord.matches(key, modifiers)))
            .map(|(spec, _)| spec.id)
    }

    /// Every pair of actions with the same keys, which only a settings file edited by hand can
    /// hold: first the action that runs, then the one that does not.
    pub(crate) fn clashes(&self) -> Vec<(ActionId, ActionId)> {
        let bound = || ACTIONS.iter().zip(&self.chords).filter_map(|(spec, chord)| Some((spec.id, (*chord)?)));
        bound()
            .enumerate()
            .filter_map(|(at, (loser, chord))| {
                let (winner, _) = bound().take(at).find(|(_, earlier)| *earlier == chord)?;
                Some((winner, loser))
            })
            .collect()
    }

    /// The entries of the `[keys]` table that changed nothing, each as (name, text), in the
    /// table's order.
    pub(crate) fn not_understood(&self) -> Vec<(String, String)> {
        self.not_understood.clone()
    }
}

/// Actions that must also fire while a text field has focus, because a text field would
/// otherwise swallow the key. Everything else waits until no field has it.
pub(crate) fn works_while_typing(id: ActionId) -> bool {
    matches!(
        id,
        ActionId::QuickOpen
            | ActionId::CommandPalette
            | ActionId::FocusHistorySearch
            | ActionId::ToggleTerminal
            | ActionId::ShowShortcuts
            | ActionId::Commit
    )
}

/// Why a git action waits: a prompt or dialog is open, and it is what the user is acting on.
pub(crate) const MODAL_OPEN_REASON: &str = "Close the open dialog first";

/// Actions that run git or reload the repository. Busy, loading and an open dialog block
/// these only; UI actions (palette, terminal, layout, settings) stay available.
pub(crate) fn touches_git(id: ActionId) -> bool {
    matches!(
        id,
        ActionId::Fetch
            | ActionId::FetchAll
            | ActionId::Pull
            | ActionId::Push
            | ActionId::Publish
            | ActionId::ForcePush
            | ActionId::Refresh
            | ActionId::StageMarked
            | ActionId::UnstageMarked
            | ActionId::Stash
            | ActionId::Commit
            | ActionId::AmendLastCommit
            | ActionId::UndoLastCommit
            | ActionId::FindLostStashes
    )
}

/// Why a merge commit is not undone here: a soft reset to its first parent would stage
/// everything the merge brought in as one change.
pub(crate) const MERGE_HEAD_REASON: &str = "HEAD is a merge commit: undo it from the terminal";

/// Why undo waits while `operation` is in progress: moving the branch under it would corrupt
/// what `--continue` does. The adapter refuses with the same words.
pub(crate) fn finish_operation_reason(operation: RepoOperation) -> &'static str {
    match operation {
        RepoOperation::Merge => "Finish or abort the merge first.",
        RepoOperation::Rebase => "Finish or abort the rebase first.",
        RepoOperation::CherryPick => "Finish or abort the cherry-pick first.",
        RepoOperation::Revert => "Finish or abort the revert first.",
    }
}

/// What the window knows that decides whether an action can run now.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ActionContext {
    pub has_session: bool,
    /// The repository has not been read yet.
    pub loading: bool,
    /// A git action or a reload is running.
    pub busy: bool,
    pub head_born: bool,
    pub has_upstream: bool,
    pub has_staged: bool,
    /// The commit summary has some text; a body alone never makes a commit.
    pub has_summary: bool,
    pub has_marked: bool,
    /// Staged or unstaged tracked changes.
    pub has_changes: bool,
    /// The Inspector shows another worktree, so the commit box is not the one on screen.
    pub inspecting_other: bool,
    /// The palette is open: Ctrl+Enter belongs to it.
    pub palette_open: bool,
    /// A prompt, dialog, menu or sheet is open (`GitApp::modal_open`; the palette is not one).
    /// Git actions wait until it closes.
    pub modal_open: bool,
    /// The Diff window is on or starting: the Diff pane, and what acts on it, is not shown.
    pub diff_window_on: bool,
    /// The Amend box is ticked: committing replaces HEAD, so nothing need be staged.
    pub amending: bool,
    /// The HEAD commit has more than one parent (false while it is not loaded).
    pub head_is_merge: bool,
    /// The merge, rebase, cherry-pick or revert in progress, if any.
    pub operation: Option<RepoOperation>,
    /// Which push the branch is ready for, or why none: `tracking::push_kind`, which the top
    /// bar's Push button reads too.
    pub push: Result<PushKind, &'static str>,
}

impl Default for ActionContext {
    fn default() -> Self {
        Self {
            has_session: false,
            loading: false,
            busy: false,
            head_born: false,
            has_upstream: false,
            has_staged: false,
            has_summary: false,
            has_marked: false,
            has_changes: false,
            inspecting_other: false,
            palette_open: false,
            modal_open: false,
            diff_window_on: false,
            amending: false,
            head_is_merge: false,
            operation: None,
            push: Err(NO_UPSTREAM_REASON),
        }
    }
}

/// Push, Publish or Force push against the branch's one push decision. Each is available
/// only when it is what the Push button would do; otherwise the reason says what is.
fn push_availability(wanted: PushKind, plan: Result<PushKind, &'static str>) -> Result<(), &'static str> {
    match (wanted, plan?) {
        (wanted, ready) if wanted == ready => Ok(()),
        (_, PushKind::Publish) => Err(NO_UPSTREAM_REASON),
        (PushKind::Publish, _) => Err(HAS_UPSTREAM_REASON),
        (PushKind::Push, _) => Err(DIVERGED_REASON),
        (PushKind::ForcePush, _) => Err(NOT_DIVERGED_REASON),
    }
}

/// `Ok` when `id` can run, else the reason in words. The reasons for Fetch, Pull, Push,
/// Publish and Force push are the ones the top bar shows on its disabled buttons.
pub(crate) fn availability(id: ActionId, cx: &ActionContext) -> Result<(), &'static str> {
    if !cx.has_session {
        return Err("No repository open");
    }
    if touches_git(id) {
        if cx.modal_open {
            return Err(MODAL_OPEN_REASON);
        }
        if cx.busy {
            return Err(BUSY_REASON);
        }
        if cx.loading {
            return Err(LOADING_REASON);
        }
    }
    if let (ActionId::UndoLastCommit, Some(operation)) = (id, cx.operation) {
        return Err(finish_operation_reason(operation));
    }
    match id {
        ActionId::Pull if !cx.has_upstream => Err(NO_UPSTREAM_REASON),
        ActionId::ReviewIncoming if !cx.has_upstream => Err(crate::outgoing_window::NO_UPSTREAM_TO_REVIEW),
        ActionId::Push => push_availability(PushKind::Push, cx.push),
        ActionId::Publish => push_availability(PushKind::Publish, cx.push),
        ActionId::ForcePush => push_availability(PushKind::ForcePush, cx.push),
        ActionId::StageMarked | ActionId::UnstageMarked if !cx.has_marked => {
            Err("No files are marked")
        }
        ActionId::Stash if !cx.head_born => Err("Nothing to stash before the first commit"),
        ActionId::Stash if !cx.has_changes => Err("No tracked changes to stash"),
        ActionId::Commit if cx.palette_open => Err("Close the palette first"),
        ActionId::Commit if cx.inspecting_other => {
            Err("Showing another worktree: open its tab to commit")
        }
        ActionId::Commit if !cx.has_staged && !cx.amending => Err("Nothing is staged"),
        ActionId::Commit if !cx.has_summary => Err("Write a commit summary first"),
        ActionId::AmendLastCommit | ActionId::UndoLastCommit if !cx.head_born => {
            Err("No commits yet")
        }
        ActionId::AmendLastCommit if cx.amending => Err("Amend is already ticked"),
        ActionId::UndoLastCommit if cx.head_is_merge => Err(MERGE_HEAD_REASON),
        ActionId::ToggleDiffSplit | ActionId::CycleHunkMode if cx.diff_window_on => {
            Err(crate::diff_window::DIFF_IN_ITS_OWN_WINDOW)
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_actions_wait_for_an_open_dialog_and_ui_actions_do_not() {
        let ready = ActionContext {
            has_session: true,
            head_born: true,
            has_staged: true,
            has_summary: true,
            ..ActionContext::default()
        };
        assert_eq!(availability(ActionId::Commit, &ready), Ok(()));
        let behind_a_dialog = ActionContext { modal_open: true, ..ready };
        for spec in ACTIONS {
            if touches_git(spec.id) {
                assert_eq!(availability(spec.id, &behind_a_dialog), Err(MODAL_OPEN_REASON), "{:?}", spec.id);
            } else {
                assert_eq!(availability(spec.id, &behind_a_dialog), availability(spec.id, &ready), "{:?}", spec.id);
            }
        }
    }

    #[test]
    fn finding_lost_stashes_needs_a_repository_and_waits_for_git() {
        let none = ActionContext::default();
        assert_eq!(availability(ActionId::FindLostStashes, &none), Err("No repository open"));
        let open = ActionContext { has_session: true, ..ActionContext::default() };
        assert_eq!(availability(ActionId::FindLostStashes, &open), Ok(()));
        let busy = ActionContext { busy: true, ..open };
        assert_eq!(availability(ActionId::FindLostStashes, &busy), Err(BUSY_REASON));
        let loading = ActionContext { loading: true, ..open };
        assert_eq!(availability(ActionId::FindLostStashes, &loading), Err(LOADING_REASON));
        let spec = ACTIONS.iter().find(|spec| spec.id == ActionId::FindLostStashes).expect("listed");
        assert!(spec.chord.is_none(), "no default key");
    }

    #[test]
    fn reviewing_incoming_commits_needs_an_upstream_and_does_not_wait_for_git() {
        let followed = ActionContext { has_session: true, has_upstream: true, ..ActionContext::default() };
        assert_eq!(availability(ActionId::ReviewIncoming, &followed), Ok(()));
        // It only reads, so a running git action does not grey it.
        assert_eq!(availability(ActionId::ReviewIncoming, &ActionContext { busy: true, ..followed }), Ok(()));
        let alone = ActionContext { has_upstream: false, ..followed };
        assert_eq!(availability(ActionId::ReviewIncoming, &alone), Err(crate::outgoing_window::NO_UPSTREAM_TO_REVIEW));
        assert!(!touches_git(ActionId::ReviewIncoming));
    }

    #[test]
    fn every_action_is_listed_once_and_no_two_share_a_chord() {
        for (at, spec) in ACTIONS.iter().enumerate() {
            assert!(
                ACTIONS[..at].iter().all(|earlier| earlier.id != spec.id),
                "{:?} is listed twice",
                spec.id
            );
            if let Some(chord) = spec.chord {
                assert!(
                    ACTIONS[..at]
                        .iter()
                        .all(|earlier| earlier.chord != Some(chord)),
                    "{} is bound twice",
                    chord.label()
                );
            }
        }
    }

    #[test]
    fn todays_keys_still_resolve() {
        assert_eq!(
            action_for(&Key::Named(Named::F5), Modifiers::empty()),
            Some(ActionId::Fetch)
        );
        assert_eq!(
            action_for(&Key::Character("r".into()), Modifiers::CTRL),
            Some(ActionId::Refresh)
        );
        assert_eq!(
            action_for(&Key::Character("S".into()), Modifiers::CTRL | Modifiers::SHIFT),
            Some(ActionId::Stash)
        );
        assert_eq!(
            action_for(&Key::Character("p".into()), Modifiers::CTRL | Modifiers::SHIFT),
            Some(ActionId::CommandPalette)
        );
        assert_eq!(
            action_for(&Key::Character("s".into()), Modifiers::CTRL),
            Some(ActionId::StageMarked)
        );
        assert_eq!(
            action_for(&Key::Character("p".into()), Modifiers::CTRL),
            Some(ActionId::QuickOpen)
        );
        assert_eq!(
            action_for(&Key::Character("`".into()), Modifiers::CTRL),
            Some(ActionId::ToggleTerminal)
        );
        assert_eq!(
            action_for(&Key::Character("/".into()), Modifiers::CTRL),
            Some(ActionId::ShowShortcuts)
        );
        assert_eq!(
            action_for(&Key::Named(Named::Enter), Modifiers::CTRL),
            Some(ActionId::Commit)
        );
        assert_eq!(
            action_for(&Key::Character("p".into()), Modifiers::empty()),
            None
        );
    }

    fn keys(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries.iter().map(|(name, text)| (name.to_string(), text.to_string())).collect()
    }

    fn chord(text: &str) -> Chord {
        Chord::parse(text).unwrap_or_else(|| panic!("{text} is a chord"))
    }

    fn default_chord(id: ActionId) -> Option<Chord> {
        ACTIONS.iter().find(|spec| spec.id == id).expect("listed").chord
    }

    #[test]
    fn a_chord_is_read_back_as_it_is_written() {
        for spec in ACTIONS {
            if let Some(default) = spec.chord {
                assert_eq!(Chord::parse(&default.label()), Some(default), "{}", default.label());
            }
        }
        assert_eq!(chord("Alt+F7"), Chord { ctrl: false, shift: false, alt: true, key: ChordKey::F(7) });
        assert_eq!(chord("Ctrl+Shift+S"), Chord { ctrl: true, shift: true, alt: false, key: ChordKey::Char('s') });
        assert_eq!(chord("F5"), default_chord(ActionId::Fetch).unwrap());
        let written = [
            "Alt+F7", "Ctrl+Shift+S", "F5", "F1", "F12", "Ctrl+Alt+Shift+Delete", "Insert", "Shift+Tab", "Ctrl+Space", "Ctrl+Enter",
            "Ctrl+`", "Ctrl+/", "Ctrl++", "Ctrl+-", "Alt+1", "Up", "Shift+PageDown", "Ctrl+Home",
        ];
        for text in written {
            assert_eq!(chord(text).label(), text);
        }
        // Case, order and spaces around the plus do not matter on reading.
        for text in [" ctrl + SHIFT+s ", "shift+ctrl+S", "CTRL+Shift + s"] {
            assert_eq!(chord(text), chord("Ctrl+Shift+S"), "{text:?}");
        }
        assert_eq!(chord("alt + f7").label(), "Alt+F7");
        assert_eq!(chord("ctrl + +"), chord("Ctrl++"));
        assert_eq!(chord("+").label(), "+");
        let no_chords = [
            "", " ", "Ctrl", "Ctrl+", "+S", "++", "Ctrl++S", "F0", "F13", "F07", "F+7", "Hyper+S", "Ctrl+SS", "twice on the nose", "Ctrl S",
        ];
        for text in no_chords {
            assert_eq!(Chord::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn every_action_has_a_name_of_its_own_that_reads_back() {
        for (at, spec) in ACTIONS.iter().enumerate() {
            let name = spec.id.name();
            assert_eq!(ActionId::from_name(name), Some(spec.id), "{name}");
            assert!(ACTIONS[..at].iter().all(|earlier| earlier.id.name() != name), "{name} names two actions");
            assert!(!name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c == '_'), "{name} is not snake case");
        }
        assert_eq!(ActionId::StageMarked.name(), "stage_marked");
        assert_eq!(ActionId::from_name("launch_rocket"), None);
        assert_eq!(ActionId::from_name("Stage_Marked"), None, "a name is matched as written");
    }

    #[test]
    fn alt_is_matched_exactly() {
        let s = Key::Character("s".into());
        // Alt held where the chord has none: Ctrl+Alt+S is not Ctrl+S.
        assert_eq!(action_for(&s, Modifiers::CTRL), Some(ActionId::StageMarked));
        assert_eq!(action_for(&s, Modifiers::CTRL | Modifiers::ALT), None);
        assert_eq!(action_for(&Key::Named(Named::F5), Modifiers::ALT), None);

        let map = KeyMap::new(&keys(&[("pull", "Alt+F7"), ("push", "Ctrl+Alt+S")]));
        let f7 = Key::Named(Named::F7);
        assert_eq!(map.action_for(&f7, Modifiers::ALT), Some(ActionId::Pull));
        assert_eq!(map.action_for(&f7, Modifiers::empty()), None);
        assert_eq!(map.action_for(&f7, Modifiers::ALT | Modifiers::SHIFT), None);
        assert_eq!(map.action_for(&s, Modifiers::CTRL | Modifiers::ALT), Some(ActionId::Push));
        assert_eq!(map.action_for(&s, Modifiers::CTRL), Some(ActionId::StageMarked));
    }

    #[test]
    fn the_new_keys_answer_to_their_key_presses() {
        let table = keys(&[
            ("pull", "Ctrl+Delete"),
            ("push", "Ctrl+Insert"),
            ("publish", "Ctrl+Tab"),
            ("fetch_all", "Ctrl+Space"),
            ("reflog", "F12"),
            ("force_push", "Alt+1"),
        ]);
        let map = KeyMap::new(&table);
        assert_eq!(map.not_understood(), [], "all six are chords an action may have");
        let named = |named| Key::Named(named);
        assert_eq!(map.action_for(&named(Named::Delete), Modifiers::CTRL), Some(ActionId::Pull));
        assert_eq!(map.action_for(&named(Named::Insert), Modifiers::CTRL), Some(ActionId::Push));
        assert_eq!(map.action_for(&named(Named::Tab), Modifiers::CTRL), Some(ActionId::Publish));
        assert_eq!(map.action_for(&named(Named::Space), Modifiers::CTRL), Some(ActionId::FetchAll));
        assert_eq!(map.action_for(&named(Named::F12), Modifiers::empty()), Some(ActionId::Reflog));
        assert_eq!(map.action_for(&named(Named::F11), Modifiers::empty()), None);
        assert_eq!(map.action_for(&Key::Character("1".into()), Modifiers::ALT), Some(ActionId::ForcePush));
    }

    #[test]
    fn without_a_keys_table_every_action_has_its_default_keys() {
        let map = KeyMap::new(&BTreeMap::new());
        for spec in ACTIONS {
            assert_eq!(map.chord_of(spec.id), spec.chord, "{:?}", spec.id);
            assert_eq!(spec.chord.and_then(|chord| refusal(&chord)), None, "{:?} has keys no action may have", spec.id);
        }
        assert_eq!((map.clashes(), map.not_understood()), (vec![], vec![]));
        assert_eq!(map.action_for(&Key::Named(Named::F5), Modifiers::empty()), Some(ActionId::Fetch));
        assert_eq!(map.action_for(&Key::Character("P".into()), Modifiers::CTRL | Modifiers::SHIFT), Some(ActionId::CommandPalette));
    }

    #[test]
    fn a_changed_entry_moves_the_action_to_its_new_keys() {
        let map = KeyMap::new(&keys(&[("fetch", "Alt+F7"), ("undo_last_commit", " ctrl + shift + z ")]));
        assert_eq!(map.chord_of(ActionId::Fetch), Some(chord("Alt+F7")));
        assert_eq!(map.action_for(&Key::Named(Named::F7), Modifiers::ALT), Some(ActionId::Fetch));
        assert_eq!(map.action_for(&Key::Named(Named::F5), Modifiers::empty()), None, "the old keys run nothing");
        assert_eq!(map.chord_of(ActionId::UndoLastCommit).map(|chord| chord.label()).as_deref(), Some("Ctrl+Shift+Z"));
        assert_eq!(map.chord_of(ActionId::Refresh), default_chord(ActionId::Refresh), "the rest keep theirs");
        assert_eq!((map.clashes(), map.not_understood()), (vec![], vec![]));
    }

    #[test]
    fn an_empty_entry_unbinds() {
        let map = KeyMap::new(&keys(&[("fetch", ""), ("refresh", "  ")]));
        assert_eq!(map.chord_of(ActionId::Fetch), None);
        assert_eq!(map.chord_of(ActionId::Refresh), None);
        assert_eq!(map.action_for(&Key::Named(Named::F5), Modifiers::empty()), None);
        assert_eq!(map.action_for(&Key::Character("r".into()), Modifiers::CTRL), None);
        assert_eq!(map.chord_of(ActionId::StageMarked), default_chord(ActionId::StageMarked));
        assert_eq!(map.not_understood(), [], "none is a choice, not a mistake");
    }

    #[test]
    fn text_that_is_no_chord_keeps_the_default_and_is_reported() {
        let table = keys(&[
            ("refresh", "twice on the nose"),
            ("launch_rocket", "Alt+F7"),
            ("stash", "Ctrl+Alt+T"),
            // Chords, but ones no action may have: the Diff pane's own, and a key that types.
            ("fetch", "Ctrl+C"),
            ("pull", "P"),
        ]);
        let map = KeyMap::new(&table);
        assert_eq!(map.chord_of(ActionId::Refresh), default_chord(ActionId::Refresh));
        assert_eq!(map.action_for(&Key::Character("r".into()), Modifiers::CTRL), Some(ActionId::Refresh));
        assert_eq!(map.chord_of(ActionId::Fetch), default_chord(ActionId::Fetch));
        assert_eq!(map.chord_of(ActionId::Pull), None, "its default is no keys");
        assert_eq!(map.action_for(&Key::Named(Named::F7), Modifiers::ALT), None, "a name unknown here runs nothing");
        assert_eq!(map.chord_of(ActionId::Stash), Some(chord("Ctrl+Alt+T")), "the entry beside them still counts");
        let entry = |name: &str, text: &str| (name.to_string(), text.to_string());
        assert_eq!(
            map.not_understood(),
            [entry("fetch", "Ctrl+C"), entry("launch_rocket", "Alt+F7"), entry("pull", "P"), entry("refresh", "twice on the nose")],
            "each as it was written, in the table's order"
        );
        assert_eq!(table.len(), 5, "the table itself is left alone: saving keeps all five");
    }

    #[test]
    fn the_first_action_wins_a_clash_and_both_are_reported() {
        // By hand in the file: Stash and Pull both given the keys Refresh has by default.
        let map = KeyMap::new(&keys(&[("stash", "Ctrl+R"), ("pull", "ctrl+r"), ("fetch", "Ctrl+Shift+I")]));
        let ctrl_r = chord("Ctrl+R");
        for id in [ActionId::Pull, ActionId::Refresh, ActionId::Stash] {
            assert_eq!(map.chord_of(id), Some(ctrl_r), "{id:?} still shows the keys it was given");
        }
        // Pull comes before Refresh and Stash in the catalogue, Fetch before Toggle Inspector.
        assert_eq!(map.action_for(&Key::Character("r".into()), Modifiers::CTRL), Some(ActionId::Pull));
        assert_eq!(map.action_for(&Key::Character("i".into()), Modifiers::CTRL | Modifiers::SHIFT), Some(ActionId::Fetch));
        assert_eq!(
            map.clashes(),
            [
                (ActionId::Pull, ActionId::Refresh),
                (ActionId::Pull, ActionId::Stash),
                (ActionId::Fetch, ActionId::ToggleInspector),
            ],
            "the one that runs, then the one that does not, in the catalogue's order"
        );
        assert_eq!(map.not_understood(), []);
    }

    #[test]
    fn arrows_and_ctrl_c_are_refused() {
        let code = [
            "Up", "Down", "Left", "Right", "Home", "End", "PageUp", "PageDown", "Shift+Up", "Ctrl+Home", "Ctrl+Shift+End", "Alt+Left",
            "Ctrl+A", "Ctrl+C", "Ctrl+F", "Ctrl+Shift+C", "F3", "Shift+F3", "Ctrl++", "Ctrl+=", "Ctrl+-",
        ];
        for text in code {
            assert_eq!(refusal(&chord(text)), Some(Refusal::CodeAreaKey), "{text}");
        }
        for text in ["P", "Shift+P", "7", "Space", "Shift+Space", "Tab", "Shift+Tab", "Enter", "/", "`", "-"] {
            assert_eq!(refusal(&chord(text)), Some(Refusal::TypingKey), "{text}");
        }
        let free = [
            "F5", "Shift+F5", "F4", "Alt+F7", "Ctrl+P", "Ctrl+Shift+P", "Ctrl+S", "Alt+S", "Alt+1", "Ctrl+Enter", "Ctrl+Space", "Ctrl+Tab",
            "Alt+Enter", "Delete", "Insert", "Ctrl+`", "Ctrl+/", "Ctrl+B",
        ];
        for text in free {
            assert_eq!(refusal(&chord(text)), None, "{text}");
        }
    }

    #[test]
    fn a_chord_reads_as_its_keys() {
        let find = |id| ACTIONS.iter().find(|spec| spec.id == id).unwrap();
        assert_eq!(
            find(ActionId::CommandPalette).chord.unwrap().label(),
            "Ctrl+Shift+P"
        );
        assert_eq!(find(ActionId::Fetch).chord.unwrap().label(), "F5");
    }

    #[test]
    fn an_unavailable_action_says_why() {
        let idle = ActionContext {
            has_session: true,
            ..Default::default()
        };
        assert_eq!(availability(ActionId::Commit, &idle), Err("Nothing is staged"));
        let staged = ActionContext {
            has_staged: true,
            ..idle
        };
        assert_eq!(
            availability(ActionId::Commit, &staged),
            Err("Write a commit summary first")
        );
        let ready = ActionContext {
            has_summary: true,
            ..staged
        };
        assert_eq!(availability(ActionId::Commit, &ready), Ok(()));
        assert_eq!(
            availability(ActionId::Pull, &idle),
            Err("No upstream: this branch does not track a remote branch")
        );
        let busy = ActionContext { busy: true, ..idle };
        assert_eq!(
            availability(ActionId::Fetch, &busy),
            Err("Another git action is running")
        );
    }

    #[test]
    fn undo_and_amend_are_unavailable_before_the_first_commit() {
        let cx = ActionContext {
            has_session: true,
            head_born: false,
            ..Default::default()
        };
        assert_eq!(availability(ActionId::UndoLastCommit, &cx), Err("No commits yet"));
        assert_eq!(availability(ActionId::AmendLastCommit, &cx), Err("No commits yet"));
        let born = ActionContext {
            head_born: true,
            ..cx
        };
        assert_eq!(availability(ActionId::UndoLastCommit, &born), Ok(()));
        assert_eq!(availability(ActionId::AmendLastCommit, &born), Ok(()));
        let busy = ActionContext { busy: true, ..born };
        assert_eq!(availability(ActionId::UndoLastCommit, &busy), Err(BUSY_REASON));
        assert_eq!(availability(ActionId::AmendLastCommit, &busy), Err(BUSY_REASON));
    }

    #[test]
    fn a_merge_commit_is_not_undone_but_can_be_amended() {
        let merge = ActionContext {
            has_session: true,
            head_born: true,
            head_is_merge: true,
            ..Default::default()
        };
        assert_eq!(
            availability(ActionId::UndoLastCommit, &merge),
            Err("HEAD is a merge commit: undo it from the terminal")
        );
        assert_eq!(availability(ActionId::AmendLastCommit, &merge), Ok(()));
    }

    #[test]
    fn undo_waits_for_an_operation_in_progress() {
        let merging = ActionContext {
            has_session: true,
            head_born: true,
            operation: Some(RepoOperation::Merge),
            ..Default::default()
        };
        assert_eq!(
            availability(ActionId::UndoLastCommit, &merging),
            Err("Finish or abort the merge first.")
        );
        let rebasing = ActionContext {
            operation: Some(RepoOperation::Rebase),
            ..merging
        };
        assert_eq!(
            availability(ActionId::UndoLastCommit, &rebasing),
            Err("Finish or abort the rebase first.")
        );
        for operation in [RepoOperation::Merge, RepoOperation::Rebase, RepoOperation::CherryPick, RepoOperation::Revert] {
            assert_eq!(
                finish_operation_reason(operation),
                format!("Finish or abort the {} first.", operation.noun())
            );
        }
    }

    #[test]
    fn push_publish_and_force_push_agree_with_the_top_bar() {
        use crate::tracking::{push_kind, sync_buttons, SyncAction};
        use core_domain::{RepoStatus, TrackingStatus};
        let status = |tracking: Option<(usize, usize, bool)>, born: bool| RepoStatus {
            staged_files: vec![],
            unstaged_files: vec![],
            untracked_files: vec![],
            tracking: tracking.map(|(ahead, behind, rewritten_locally)| TrackingStatus {
                upstream: "origin/main".into(),
                ahead,
                behind,
                rewritten_locally,
            }),
            head_commit_id: born.then(|| "abc".to_string()),
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        };
        let remotes = |names: &[&str]| names.iter().map(|name| name.to_string()).collect::<Vec<_>>();
        let cases = [
            (status(None, true), remotes(&["origin"])),
            (status(None, true), remotes(&["fork"])),
            (status(None, true), remotes(&["fork", "upstream"])),
            (status(None, true), remotes(&[])),
            (status(None, false), remotes(&["origin"])),
            (status(Some((1, 2, true)), true), remotes(&["origin"])),
            (status(Some((1, 2, false)), true), remotes(&["origin"])),
            (status(Some((2, 0, false)), true), remotes(&["origin"])),
            (status(Some((0, 0, false)), true), remotes(&["origin"])),
        ];
        for (status, remotes) in cases {
            let [_, _, button] = sync_buttons(Some(&status), &remotes, None, true);
            let cx = ActionContext {
                has_session: true,
                head_born: status.head_commit_id.is_some(),
                has_upstream: status.tracking.is_some(),
                push: push_kind(Some(&status), &remotes),
                ..Default::default()
            };
            let pressed = match &button.action {
                // Without a remote the button opens the Publish dialog, which is no command:
                // none of the three is available.
                SyncAction::PublishNew => {
                    for id in [ActionId::Push, ActionId::Publish, ActionId::ForcePush] {
                        assert_eq!(availability(id, &cx), Err(crate::tracking::NO_REMOTE_REASON), "{id:?}");
                    }
                    continue;
                }
                SyncAction::Push => ActionId::Push,
                SyncAction::Publish(_) => ActionId::Publish,
                SyncAction::ForcePush => ActionId::ForcePush,
                other => panic!("the push button never does {other:?}"),
            };
            let expected = if button.enabled { Ok(()) } else { Err(button.reason.expect("a disabled button says why")) };
            assert_eq!(availability(pressed, &cx), expected, "{:?} {remotes:?}", status.tracking);
            // The other two are unavailable whenever the button does not do them.
            for other in [ActionId::Push, ActionId::Publish, ActionId::ForcePush] {
                if other != pressed {
                    assert!(availability(other, &cx).is_err(), "{other:?} with {:?} {remotes:?}", status.tracking);
                }
            }
        }
    }

    #[test]
    fn publish_and_force_push_wait_like_every_git_action() {
        let ready = ActionContext {
            has_session: true,
            head_born: true,
            push: Ok(crate::tracking::PushKind::ForcePush),
            ..Default::default()
        };
        assert_eq!(availability(ActionId::ForcePush, &ready), Ok(()));
        let busy = ActionContext { busy: true, ..ready };
        let loading = ActionContext { loading: true, ..ready };
        for id in [ActionId::Publish, ActionId::ForcePush] {
            assert_eq!(availability(id, &busy), Err(BUSY_REASON));
            assert_eq!(availability(id, &loading), Err(LOADING_REASON));
        }
    }

    #[test]
    fn no_rewrite_has_a_default_chord() {
        for id in [ActionId::AmendLastCommit, ActionId::UndoLastCommit, ActionId::ForcePush, ActionId::Publish] {
            let spec = ACTIONS.iter().find(|spec| spec.id == id).expect("listed");
            assert_eq!(spec.chord, None, "{id:?}");
        }
    }

    #[test]
    fn while_amending_a_commit_needs_nothing_staged() {
        let amending = ActionContext {
            has_session: true,
            head_born: true,
            has_summary: true,
            amending: true,
            ..Default::default()
        };
        assert_eq!(availability(ActionId::Commit, &amending), Ok(()));
        assert_eq!(
            availability(ActionId::AmendLastCommit, &amending),
            Err("Amend is already ticked")
        );
    }

    #[test]
    fn without_a_repository_nothing_runs_and_loading_is_said_before_the_action() {
        assert_eq!(
            availability(ActionId::QuickOpen, &ActionContext::default()),
            Err("No repository open")
        );
        let loading = ActionContext {
            has_session: true,
            loading: true,
            ..Default::default()
        };
        assert_eq!(
            availability(ActionId::Fetch, &loading),
            Err("Waiting for the repository to load")
        );
        assert_eq!(availability(ActionId::ToggleTerminal, &loading), Ok(()));
    }
}
