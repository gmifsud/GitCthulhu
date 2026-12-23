//! Changing commits that are already made: the questions, the rewriting, and taking it back.
//! Design: `docs/superpowers/specs/2026-12-23-interactive-rebase-design.md`.

use crate::activity::Action;
use crate::app::{GitApp, Message, WAIT_FOR_GIT};
use crate::jobs::{error_message, in_background};
use crate::selection::short_hash;
use crate::session::{SessionKey, WorktreeSession};
use core_domain::{
    ActivityOutcome, Commit, DomainError, GitRepository, TidyChoice, TidyCommit, TidyOutcome, TidyPlan, TidyRange, TidyStep,
};
use iced::widget::text_editor;
use iced::Task;

const MOVED: &str = "The branch moved while this was open, so nothing was changed.";
/// In no field's id, so asking for it takes the keyboard from whatever has it.
const NO_FIELD: &str = "tidy-no-field";

/// Whether the commit a menu is for can be changed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum TidyReach {
    /// It is not on the branch that is checked out.
    #[default]
    NotHere,
    /// It is a merge, or one is newer than it.
    Merge,
    /// `has_older`: there is a commit before it to be combined with.
    Free { has_older: bool },
}

/// Reads the loaded history once, from `head` down to `id` or to the first merge.
pub(crate) fn reach(head: Option<&str>, id: &str, commits: &[Commit]) -> TidyReach {
    let Some(head) = head else {
        return TidyReach::NotHere;
    };
    let mut next = head;
    let mut found = false;
    for commit in commits {
        if commit.id != next {
            continue;
        }
        let parent = match commit.parent_ids.as_slice() {
            [] if found => return TidyReach::Free { has_older: true },
            [] => return if commit.id == id { TidyReach::Free { has_older: false } } else { TidyReach::NotHere },
            [parent] => parent,
            // Found: only the commit before it is a merge.
            _ if found => return TidyReach::Free { has_older: false },
            _ if commit.id == id || crate::reachability::reachable_commit_ids(head, commits).contains(id) => {
                return TidyReach::Merge;
            }
            _ => return TidyReach::NotHere,
        };
        if found {
            return TidyReach::Free { has_older: true };
        }
        found = commit.id == id;
        next = parent;
    }
    // The one before it is not loaded; git looks at it when asked.
    if found { TidyReach::Free { has_older: true } } else { TidyReach::NotHere }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TidyAsk {
    Reword,
    Combine,
    Remove,
    /// All the commits down to that one, in a list.
    List,
}

/// One commit in the dialog, and what becomes of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TidyRow {
    pub id: String,
    pub choice: TidyChoice,
    edited: Option<Edited>,
}

/// A message the user wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Edited {
    text: String,
    /// The commits that were combined there when it was written. Those that join later add theirs.
    covers: Vec<String>,
}

/// An open dialog that changes commits.
#[derive(Debug)]
pub(crate) struct TidyDialog {
    pub ask: TidyAsk,
    /// The commit it was opened on.
    pub id: String,
    pub found: TidyRange,
    /// It was asked before, and the branch had moved by the time of the answer.
    pub moved: bool,
    /// Newest first.
    pub rows: Vec<TidyRow>,
    /// The commit whose message is in the editor.
    pub editing: Option<String>,
    pub message: text_editor::Content,
    /// The row the arrow keys act on, in the list.
    pub selected: String,
    /// The row held by the pointer.
    pub dragging: Option<String>,
}

impl TidyDialog {
    pub(crate) fn new(ask: TidyAsk, id: String, found: TidyRange, moved: bool) -> Result<Self, DomainError> {
        let missing = || DomainError::Unknown("This commit is no longer on the branch.".to_string());
        let at = found.commits.iter().position(|commit| commit.id == id).ok_or_else(missing)?;
        let row = |commit: &TidyCommit| TidyRow { id: commit.id.clone(), choice: TidyChoice::Keep, edited: None };
        let mut rows: Vec<TidyRow> = found.commits.iter().map(row).collect();
        let edited = match ask {
            TidyAsk::Reword => Some(id.clone()),
            TidyAsk::Combine => {
                rows[at].choice = TidyChoice::Combine;
                Some(found.commits.get(at + 1).ok_or_else(missing)?.id.clone())
            }
            TidyAsk::Remove => {
                rows[at].choice = TidyChoice::Remove;
                None
            }
            TidyAsk::List => None,
        };
        let selected = found.head.clone();
        let mut dialog =
            Self { ask, id, found, moved, rows, editing: None, message: text_editor::Content::new(), selected, dragging: None };
        if let Some(edited) = edited {
            dialog.open_editor(&edited);
        }
        Ok(dialog)
    }

    /// What was chosen and typed in `before`, for the commits that are still there. New ones stay
    /// on top.
    fn take_over(&mut self, mut before: Self) {
        if self.ask != TidyAsk::List {
            self.message = before.message;
            return;
        }
        before.put_down();
        let (kept, new): (Vec<_>, Vec<_>) = std::mem::take(&mut self.rows).into_iter().partition(|row| before.at(&row.id).is_some());
        let still_there = |row: &TidyRow| kept.iter().any(|other| other.id == row.id);
        self.rows = new.into_iter().chain(before.rows.into_iter().filter(still_there)).collect();
        if let Some(open) = before.editing {
            self.open_editor(&open);
        }
    }

    fn at(&self, id: &str) -> Option<usize> {
        self.rows.iter().position(|row| row.id == id)
    }

    pub(crate) fn own_message(&self, id: &str) -> &str {
        self.found.commits.iter().find(|commit| commit.id == id).map_or("", |commit| commit.message.trim())
    }

    /// The commits that end up in the kept one at `at`, itself first, then as they were made.
    fn group(&self, at: usize) -> Vec<String> {
        let newer = self.rows[..at].iter().rev().take_while(|row| row.choice != TidyChoice::Keep);
        let combined = newer.filter(|row| row.choice == TidyChoice::Combine);
        std::iter::once(&self.rows[at]).chain(combined).map(|row| row.id.clone()).collect()
    }

    /// The message the kept commit at `at` gets, as put down: not what is still in the editor.
    pub(crate) fn message_at(&self, at: usize) -> String {
        let group = self.group(at);
        let (start, covers) = match &self.rows[at].edited {
            Some(edited) => (Some(edited.text.as_str()), edited.covers.as_slice()),
            None => (None, [].as_slice()),
        };
        let joined = group.iter().filter(|id| !covers.contains(id)).map(|id| self.own_message(id));
        start.into_iter().chain(joined).collect::<Vec<_>>().join("\n\n")
    }

    /// How many others are combined into the commit at `at`.
    pub(crate) fn combined_into(&self, at: usize) -> usize {
        self.group(at).len() - 1
    }

    /// There is an older commit left for the one at `at` to go into.
    pub(crate) fn can_combine(&self, at: usize) -> bool {
        self.rows[at + 1..].iter().any(|row| row.choice != TidyChoice::Remove)
    }

    fn open_editor(&mut self, id: &str) {
        if let Some(at) = self.at(id).filter(|at| self.rows[*at].choice == TidyChoice::Keep) {
            self.message = text_editor::Content::with_text(&self.message_at(at));
            self.editing = Some(id.to_string());
        }
    }

    /// Take what is in the editor over into its row.
    fn put_down(&mut self) {
        let Some(at) = self.editing.as_deref().and_then(|id| self.at(id)) else {
            return;
        };
        let text = self.message.text().trim().to_string();
        if text != self.message_at(at) {
            let covers = self.group(at);
            self.rows[at].edited = Some(Edited { text, covers });
        }
    }

    /// Open the message of `id` for editing, or put it down when it is open.
    fn toggle_editor(&mut self, id: &str) {
        self.put_down();
        self.selected = id.to_string();
        if self.editing.take().as_deref() != Some(id) {
            self.open_editor(id);
        }
    }

    pub(crate) fn choose(&mut self, id: &str, choice: TidyChoice) {
        self.put_down();
        self.selected = id.to_string();
        if let Some(at) = self.at(id) {
            self.rows[at].choice = choice;
        }
        // Its message may have grown or shrunk by this, or be no longer wanted.
        if let Some(open) = self.editing.take() {
            self.open_editor(&open);
        }
    }

    /// The held row goes where the pointer is, over the row of `id`.
    fn drag_over(&mut self, id: &str) {
        let Some(held) = self.dragging.clone().filter(|held| held != id) else {
            return;
        };
        // Rows of one height, or the one under the pointer could change back and forth.
        self.put_down();
        self.editing = None;
        if let (Some(from), Some(to)) = (self.at(&held), self.at(id)) {
            let row = self.rows.remove(from);
            self.rows.insert(to, row);
        }
    }

    /// The row the arrow keys act on `step` places further, taking the selected one along or not.
    fn step(&mut self, step: i32, carry: bool) -> Option<usize> {
        let from = self.at(&self.selected)?;
        let to = from.checked_add_signed(isize::try_from(step).ok()?).filter(|to| *to < self.rows.len())?;
        if carry {
            self.put_down();
            self.rows.swap(from, to);
            if let Some(open) = self.editing.take() {
                self.open_editor(&open);
            }
        } else {
            self.selected = self.rows[to].id.clone();
        }
        Some(to)
    }

    /// What becomes of each commit, newest first, with what is still in the editor.
    fn steps(&self) -> Vec<TidyStep> {
        let step = |(at, row): (usize, &TidyRow)| {
            let message = (row.choice == TidyChoice::Keep).then(|| {
                if self.editing.as_deref() == Some(row.id.as_str()) {
                    self.message.text().trim().to_string()
                } else {
                    self.message_at(at)
                }
            });
            TidyStep { id: row.id.clone(), choice: row.choice, message: message.filter(|text| text != self.own_message(&row.id)) }
        };
        self.rows.iter().enumerate().map(step).collect()
    }

    pub(crate) fn plan(&self) -> TidyPlan {
        let mut steps = self.steps();
        steps.reverse();
        TidyPlan { head: self.found.head.clone(), base: self.found.base.clone(), steps }
    }

    /// The commits that become other ones: the oldest that is changed, and all newer.
    pub(crate) fn touched(&self) -> &[TidyCommit] {
        let steps = self.steps();
        let changed = |(step, was): (&TidyStep, &TidyCommit)| {
            step.id != was.id || step.choice != TidyChoice::Keep || step.message.is_some()
        };
        let count = steps.iter().zip(&self.found.commits).rposition(changed).map_or(0, |at| at + 1);
        &self.found.commits[..count]
    }

    pub(crate) fn commit(&self) -> Option<&TidyCommit> {
        self.found.commits.iter().find(|commit| commit.id == self.id)
    }

    /// Why it cannot be done as it stands. Nothing to change is not told: the button waits.
    pub(crate) fn fault(&self) -> Option<&'static str> {
        self.plan().fault()
    }

    pub(crate) fn ready(&self) -> bool {
        !self.found.uncommitted && !self.touched().is_empty() && self.fault().is_none()
    }

    fn action(&self) -> Action {
        let title = match self.ask {
            TidyAsk::Reword => "Change message",
            TidyAsk::Combine => "Combine commits",
            TidyAsk::Remove => "Remove commit",
            TidyAsk::List => "Tidy up commits",
        };
        let onto = self.found.base.as_deref().map_or("--root", short_hash);
        Action::new(title, format!("{}, {}", short_hash(&self.id), commits(self.touched().len())), format!("git rebase -i {onto}"))
    }
}

/// "1 commit", "6 commits".
pub(crate) fn commits(count: usize) -> String {
    if count == 1 { "1 commit".to_string() } else { format!("{count} commits") }
}

/// The last rewriting on a tab, to be taken back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tidied {
    /// The branch it was on; `None` when HEAD was detached.
    pub branch: Option<String>,
    pub before: String,
    /// Where it ended. `None` while it is stopped for a conflict.
    pub after: Option<String>,
    pub count: usize,
}

/// How the rewriting ended when git did start it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TidyEnd {
    Done { head: String },
    Moved,
    /// The rebase waits for the user, and this is what git said.
    Stopped(DomainError),
}

fn rewrite(repo: &dyn GitRepository, plan: &TidyPlan) -> Result<TidyEnd, DomainError> {
    match repo.tidy_commits(plan) {
        Ok(TidyOutcome::Moved) => Ok(TidyEnd::Moved),
        // Without an answer Undo is not offered.
        Ok(TidyOutcome::Rewritten) => Ok(TidyEnd::Done { head: settled_head(repo).unwrap_or_default() }),
        Err(error) if repo.status_without_tracking().is_ok_and(|status| status.operation.is_some()) => Ok(TidyEnd::Stopped(error)),
        Err(error) => Err(error),
    }
}

/// HEAD's commit, once no rebase is in progress.
fn settled_head(repo: &dyn GitRepository) -> Option<String> {
    repo.status_without_tracking().ok().filter(|status| status.operation.is_none())?.head_commit_id
}

#[derive(Debug, Clone)]
pub(crate) enum TidyMessage {
    /// Read what the dialog shows, then open it.
    Ask { ask: TidyAsk, id: String },
    Read { key: SessionKey, ask: TidyAsk, id: String, moved: bool, result: Result<TidyRange, DomainError> },
    Edited(text_editor::Action),
    /// Open or put down the message of a row of the list.
    EditMessage(String),
    Choose(String, TidyChoice),
    /// A row was pressed: it is selected, and held until the button is let go.
    Press(String),
    DragOver(String),
    /// Alt+Up and Alt+Down.
    Carry(i32),
    Confirm,
    Cancel,
    /// Close the dialog and open the one that stashes.
    Stash,
    Finished(SessionKey, Tidied, Result<TidyEnd, DomainError>),
    /// A stopped rewriting went on: where HEAD is, once no rebase is left.
    Landed(SessionKey, Option<String>),
    /// Put the branch back where it was before the last rewriting.
    Undo,
    Undone(SessionKey, Result<(), DomainError>),
    Dismiss,
}

impl TidyMessage {
    /// The tab whose git action this ends, and what came of it.
    pub(crate) fn outcome(&self) -> Option<(&SessionKey, ActivityOutcome)> {
        let failed = |error: &DomainError| ActivityOutcome::Failed(error_message(error));
        match self {
            Self::Finished(key, _, result) => Some((
                key,
                match result {
                    Ok(TidyEnd::Done { .. }) => ActivityOutcome::Succeeded,
                    Ok(TidyEnd::Moved) => ActivityOutcome::Failed(MOVED.to_string()),
                    Ok(TidyEnd::Stopped(error)) | Err(error) => failed(error),
                },
            )),
            Self::Undone(key, result) => Some((key, result.as_ref().err().map_or(ActivityOutcome::Succeeded, failed))),
            _ => None,
        }
    }
}

impl GitApp {
    pub(crate) fn on_tidy(&mut self, message: TidyMessage) -> Task<Message> {
        match message {
            TidyMessage::Ask { ask, id } => self.ask_tidy(ask, id),
            TidyMessage::Read { key, ask, id, moved, result } => {
                let front = self.active_session().map(|session| session.key()) == Some(key);
                // Asked again, its own dialog is still open.
                if !front || (self.modal_open() && self.tidy.is_none()) {
                    return Task::none();
                }
                let typed = self.tidy.take().filter(|_| moved);
                match result.and_then(|found| TidyDialog::new(ask, id, found, moved)) {
                    Ok(mut dialog) => {
                        if let Some(typed) = typed {
                            dialog.take_over(typed);
                        }
                        let writes = dialog.editing.is_some();
                        self.tidy = Some(dialog);
                        self.error = None;
                        give_the_keyboard(writes)
                    }
                    Err(error) => {
                        self.error = Some(error_message(&error));
                        Task::none()
                    }
                }
            }
            TidyMessage::Edited(action) => {
                if let Some(dialog) = &mut self.tidy {
                    dialog.message.perform(action);
                }
                Task::none()
            }
            TidyMessage::EditMessage(id) => {
                let Some(dialog) = &mut self.tidy else {
                    return Task::none();
                };
                dialog.toggle_editor(&id);
                give_the_keyboard(dialog.editing.is_some())
            }
            TidyMessage::Choose(id, choice) => self.in_tidy(|dialog| dialog.choose(&id, choice)),
            TidyMessage::Press(id) => self.in_tidy(|dialog| {
                dialog.selected.clone_from(&id);
                dialog.dragging = Some(id);
            }),
            TidyMessage::DragOver(id) => self.in_tidy(|dialog| dialog.drag_over(&id)),
            TidyMessage::Carry(step) if self.tidy_list_open() => self.step_tidy(step, true),
            // As the arrows do without Alt.
            TidyMessage::Carry(step) => self.update(Message::PaletteMove(step)),
            TidyMessage::Confirm => self.run_tidy(),
            TidyMessage::Cancel => {
                self.tidy = None;
                Task::none()
            }
            TidyMessage::Stash => {
                self.tidy = None;
                self.update(Message::AskStash(Vec::new()))
            }
            TidyMessage::Finished(key, tidied, result) => self.tidy_finished(&key, tidied, result),
            TidyMessage::Landed(_, None) => Task::none(),
            TidyMessage::Landed(key, Some(head)) => {
                if let Some(session) = self.session_mut_for(&key) {
                    session.tidied = session.tidied.take().filter(|was| was.before != head).map(|was| Tidied { after: Some(head), ..was });
                }
                Task::none()
            }
            TidyMessage::Undo => {
                let Some(Tidied { before, after: Some(after), .. }) = self.tidied().cloned() else {
                    return Task::none();
                };
                let action = Action::new(
                    "Undo rewrite",
                    format!("back to {}", short_hash(&before)),
                    format!("git reset --keep {}", short_hash(&before)),
                );
                self.start_tidy(action, move |repo| repo.undo_tidy(&before, &after), TidyMessage::Undone)
            }
            TidyMessage::Undone(key, result) => {
                let told = result.err().map(|error| error_message(&error));
                let Some(session) = self.session_mut_for(&key) else {
                    return self.land_parked(&key, told).unwrap_or_else(Task::none);
                };
                session.state.loading = false;
                if told.is_none() {
                    session.tidied = None;
                }
                let reload = self.begin_refresh_for(&key, true);
                self.error = told;
                reload
            }
            TidyMessage::Dismiss => {
                self.session_mut().tidied = None;
                Task::none()
            }
        }
    }

    fn in_tidy(&mut self, change: impl FnOnce(&mut TidyDialog)) -> Task<Message> {
        // Not under git's hands.
        let busy = self.active_session().is_some_and(|session| session.state.loading);
        if let Some(dialog) = self.tidy.as_mut().filter(|_| !busy) {
            change(dialog);
        }
        Task::none()
    }

    pub(crate) fn tidy_list_open(&self) -> bool {
        self.tidy.as_ref().is_some_and(|dialog| dialog.ask == TidyAsk::List)
    }

    /// Up and Down in the list, and with Alt.
    pub(crate) fn step_tidy(&mut self, step: i32, carry: bool) -> Task<Message> {
        let mut reached = None;
        let _ = self.in_tidy(|dialog| reached = dialog.step(step, carry));
        let last = self.tidy.as_ref().map_or(0, |dialog| dialog.rows.len().saturating_sub(1)).max(1);
        reached.map_or_else(Task::none, |at| crate::view::show_tidy_row(at as f32 / last as f32))
    }

    fn ask_tidy(&mut self, ask: TidyAsk, id: String) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        if session.state.loading {
            self.error = Some(WAIT_FOR_GIT.to_string());
            return Task::none();
        }
        if let Some(operation) = self.current_operation() {
            self.error = Some(crate::actions::finish_operation_reason(operation).to_string());
            return Task::none();
        }
        self.read_tidy(ask, id, false)
    }

    fn read_tidy(&self, ask: TidyAsk, id: String, moved: bool) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        let (repo, key, asked) = (session.adapter.clone(), session.key(), id.clone());
        let from = match ask {
            // The commit before it changes too.
            TidyAsk::Combine => session.commit(&id).and_then(|commit| commit.parent_ids.first().cloned()).unwrap_or_else(|| id.clone()),
            TidyAsk::Reword | TidyAsk::Remove | TidyAsk::List => id,
        };
        let job = in_background(
            move || repo.commits_to_tidy(&from),
            || Err(DomainError::Unknown("reading the commits was interrupted".to_string())),
        );
        Task::perform(job, move |result| {
            Message::Tidy(TidyMessage::Read { key: key.clone(), ask, id: asked.clone(), moved, result })
        })
    }

    /// The dialog stays open until git is done, so what was typed is there to try again.
    fn run_tidy(&mut self) -> Task<Message> {
        let Some(dialog) = self.tidy.as_ref().filter(|dialog| dialog.ready()) else {
            return Task::none();
        };
        let (plan, action) = (dialog.plan(), dialog.action());
        let tidied = Tidied {
            branch: self.active_session().and_then(current_branch),
            before: plan.head.clone(),
            after: None,
            count: dialog.touched().len(),
        };
        self.start_tidy(action, move |repo| rewrite(repo, &plan), move |key, result| TidyMessage::Finished(key, tidied.clone(), result))
    }

    fn tidy_finished(&mut self, key: &SessionKey, tidied: Tidied, result: Result<TidyEnd, DomainError>) -> Task<Message> {
        let front = self.active_session().map(|session| session.key()).as_ref() == Some(key);
        let told = match &result {
            Ok(TidyEnd::Done { .. }) => None,
            Ok(TidyEnd::Moved) => Some(MOVED.to_string()),
            Ok(TidyEnd::Stopped(error)) => Some(crate::app::history_failure(error)),
            Err(error) => Some(error_message(error)),
        };
        let kept = match &result {
            Ok(TidyEnd::Done { head }) => Some(Tidied { after: Some(head.clone()), ..tidied }),
            Ok(TidyEnd::Stopped(_)) => Some(tidied),
            Ok(TidyEnd::Moved) | Err(_) => None,
        };
        let Some(session) = self.session_mut_for(key) else {
            if let Some((_, session)) = self.parked_session_mut_for(key) {
                session.tidied = kept;
            }
            return self.land_parked(key, told).unwrap_or_else(Task::none);
        };
        session.state.loading = false;
        let ended = kept.is_some();
        if ended {
            session.tidied = kept;
        }
        let again = match (&self.tidy, &result) {
            (Some(open), Ok(TidyEnd::Moved)) if front => self.read_tidy(open.ask, open.id.clone(), true),
            _ => Task::none(),
        };
        if front && ended {
            self.tidy = None;
        }
        let reload = self.begin_refresh_for(key, true);
        // The dialog says itself that the branch moved.
        self.error = told.filter(|_| !matches!(result, Ok(TidyEnd::Moved)) || self.tidy.is_none());
        Task::batch([reload, again])
    }

    /// Before anything else runs on the tab: a stopped rewriting that is not brought to its end
    /// here is no longer followed.
    pub(crate) fn follow_stopped_tidy(&mut self, goes_on: bool) {
        if let Some(session) = self.active_session_mut() {
            if !goes_on && session.tidied.as_ref().is_some_and(|was| was.after.is_none()) {
                session.tidied = None;
            }
        }
    }

    /// A continued or skipped rebase came to its end: where that is, when it was a rewriting.
    pub(crate) fn land_stopped_tidy(&self, key: &SessionKey) -> Task<Message> {
        let stopped = |session: &&WorktreeSession| session.tidied.as_ref().is_some_and(|was| was.after.is_none());
        let Some(session) = self.session_for(key).filter(stopped) else {
            return Task::none();
        };
        let (repo, key) = (session.adapter.clone(), key.clone());
        let job = in_background(move || settled_head(repo.as_ref()), || None);
        Task::perform(job, move |head| Message::Tidy(TidyMessage::Landed(key.clone(), head)))
    }

    /// The last rewriting here, while the branch is still where it ended.
    pub(crate) fn tidied(&self) -> Option<&Tidied> {
        let session = self.active_session()?;
        let was = session.tidied.as_ref()?;
        let here = was.after.as_deref().is_some_and(|after| session.seen_head() == Some(after));
        (here && current_branch(session) == was.branch).then_some(was)
    }

    fn start_tidy<T: Send + 'static>(
        &mut self,
        action: Action,
        job: impl FnOnce(&dyn GitRepository) -> Result<T, DomainError> + Send + 'static,
        ended: impl Fn(SessionKey, Result<T, DomainError>) -> TidyMessage + Send + 'static,
    ) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        if session.state.loading {
            self.error = Some(WAIT_FOR_GIT.to_string());
            return Task::none();
        }
        let (repo, key) = (session.adapter.clone(), session.key());
        self.session_mut().state.loading = true;
        self.error = None;
        self.begin_activity(&key.path, action);
        let job = in_background(
            move || job(repo.as_ref()),
            || Err(DomainError::Unknown("the git action was interrupted".to_string())),
        );
        Task::perform(job, move |result| Message::Tidy(ended(key.clone(), result)))
    }
}

/// The editor has no id to ask for: with the keyboard nowhere, the last field of the window is the
/// dialog's.
/// Without one, no field behind the dialog keeps it either.
fn give_the_keyboard(to_the_editor: bool) -> Task<Message> {
    let nowhere = iced::widget::text_input::focus(iced::widget::text_input::Id::new(NO_FIELD));
    if to_the_editor { nowhere.chain(iced::widget::focus_previous()) } else { nowhere }
}

fn current_branch(session: &WorktreeSession) -> Option<String> {
    session.state.branches.iter().find(|branch| branch.is_head && !branch.is_remote).map(|branch| branch.name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::{Branch, RepoOperation, RepoStatus};
    use std::sync::Arc;
    use test_support::FakeGitRepository;

    fn commit(id: &str, parents: &[&str]) -> Commit {
        Commit {
            id: id.into(),
            parent_ids: parents.iter().map(|parent| (*parent).to_string()).collect(),
            author: String::new(),
            message: String::new(),
            timestamp: 0,
        }
    }

    #[test]
    fn a_commit_can_be_changed_down_to_the_newest_merge() {
        // d - c - m - b - a, with x merged by m and y on another branch.
        let all = [
            commit("y", &["d"]),
            commit("d", &["c"]),
            commit("c", &["m"]),
            commit("m", &["b", "x"]),
            commit("x", &["a"]),
            commit("b", &["a"]),
            commit("a", &[]),
        ];
        let of = |head: &str, id: &str| reach(Some(head), id, &all);
        assert_eq!(of("d", "d"), TidyReach::Free { has_older: true });
        assert_eq!(of("d", "c"), TidyReach::Free { has_older: false }, "a merge is before it");
        for id in ["m", "b", "a", "x"] {
            assert_eq!(of("d", id), TidyReach::Merge, "{id}");
        }
        assert_eq!(of("d", "y"), TidyReach::NotHere);
        assert_eq!((of("b", "b"), of("b", "a")), (TidyReach::Free { has_older: true }, TidyReach::Free { has_older: false }));
        assert_eq!(of("b", "x"), TidyReach::NotHere);
        assert_eq!(reach(None, "a", &all), TidyReach::NotHere);
        assert_eq!(reach(Some("d"), "d", &all[..2]), TidyReach::Free { has_older: true }, "not loaded yet");
    }

    fn found() -> TidyRange {
        let commit = |id: &str, message: &str, on_a_remote: bool| TidyCommit { id: id.into(), message: message.into(), on_a_remote };
        TidyRange {
            head: "c3".into(),
            base: Some("c0".into()),
            commits: vec![commit("c3", "Three", false), commit("c2", "Two\n\nbody", false), commit("c1", "One", true)],
            ..TidyRange::default()
        }
    }

    fn dialog(ask: TidyAsk, id: &str) -> TidyDialog {
        TidyDialog::new(ask, id.into(), found(), false).expect("opens")
    }

    fn type_all(dialog: &mut TidyDialog, text: &str) {
        dialog.message = text_editor::Content::with_text(text);
    }

    /// Oldest first.
    fn plan_of(dialog: &TidyDialog) -> Vec<(String, TidyChoice, Option<String>)> {
        dialog.plan().steps.into_iter().map(|step| (step.id, step.choice, step.message)).collect()
    }

    #[test]
    fn another_message_waits_until_it_is_another_and_not_blank() {
        let mut dialog = dialog(TidyAsk::Reword, "c2");
        assert_eq!(dialog.message.text().trim(), "Two\n\nbody");
        assert!(!dialog.ready(), "nothing is changed yet");
        type_all(&mut dialog, "  \n");
        assert!(!dialog.ready() && dialog.fault().is_some());
        type_all(&mut dialog, "Second\n");
        assert!(dialog.ready());
        let kept = |id: &str| (id.to_string(), TidyChoice::Keep, None);
        assert_eq!(plan_of(&dialog), [kept("c1"), ("c2".into(), TidyChoice::Keep, Some("Second".into())), kept("c3")]);
        assert_eq!(dialog.touched().len(), 2, "the newer one is made again too");
        dialog.found.uncommitted = true;
        assert!(!dialog.ready());
    }

    #[test]
    fn combining_starts_with_both_messages_the_older_first() {
        let dialog = dialog(TidyAsk::Combine, "c2");
        assert!(dialog.ready());
        let both = "One\n\nTwo\n\nbody".to_string();
        assert_eq!(
            plan_of(&dialog),
            [("c1".into(), TidyChoice::Keep, Some(both)), ("c2".into(), TidyChoice::Combine, None), ("c3".into(), TidyChoice::Keep, None)]
        );
        assert_eq!(dialog.touched().len(), 3);
        assert!(TidyDialog::new(TidyAsk::Combine, "c1".into(), found(), false).is_err(), "nothing is before it");
    }

    #[test]
    fn removing_the_only_commit_is_refused() {
        assert!(dialog(TidyAsk::Remove, "c1").ready());
        let mut only = found();
        only.commits.truncate(1);
        only.base = None;
        let dialog = TidyDialog::new(TidyAsk::Remove, "c3".into(), only, false).expect("opens");
        assert!(!dialog.ready() && dialog.fault().is_some());
    }

    fn blank_status() -> RepoStatus {
        RepoStatus {
            staged_files: vec![],
            unstaged_files: vec![],
            untracked_files: vec![],
            tracking: None,
            head_commit_id: None,
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        }
    }

    fn order(dialog: &TidyDialog) -> Vec<&str> {
        dialog.rows.iter().map(|row| row.id.as_str()).collect()
    }

    #[test]
    fn the_list_starts_with_nothing_changed_and_counts_from_the_oldest_change() {
        let mut dialog = dialog(TidyAsk::List, "c1");
        assert_eq!((order(&dialog), dialog.selected.as_str(), dialog.ready()), (vec!["c3", "c2", "c1"], "c3", false));
        dialog.choose("c2", TidyChoice::Remove);
        assert_eq!((dialog.ready(), dialog.touched().len()), (true, 2));
        dialog.choose("c2", TidyChoice::Keep);
        assert!(!dialog.ready(), "all as it was");
        dialog.selected = "c3".into();
        assert_eq!(dialog.step(1, true), Some(1));
        assert_eq!((order(&dialog), dialog.touched().len()), (vec!["c2", "c3", "c1"], 2));
        assert_eq!((dialog.step(1, false), dialog.selected.as_str()), (Some(2), "c1"));
        assert_eq!(dialog.step(1, true), None, "it is the last");
    }

    #[test]
    fn a_dragged_row_lands_where_the_pointer_is() {
        let mut dialog = dialog(TidyAsk::List, "c1");
        dialog.drag_over("c1");
        assert_eq!(order(&dialog), ["c3", "c2", "c1"], "nothing is held");
        dialog.dragging = Some("c3".into());
        dialog.drag_over("c2");
        dialog.drag_over("c1");
        assert_eq!(order(&dialog), ["c2", "c1", "c3"]);
        dialog.drag_over("c3");
        dialog.drag_over("c2");
        assert_eq!(order(&dialog), ["c3", "c2", "c1"]);
    }

    #[test]
    fn a_combined_message_follows_the_rows() {
        let mut dialog = dialog(TidyAsk::List, "c1");
        let message = |dialog: &TidyDialog, id: &str| {
            dialog.steps().into_iter().find(|step| step.id == id).and_then(|step| step.message)
        };
        dialog.choose("c2", TidyChoice::Combine);
        assert_eq!(message(&dialog, "c1").as_deref(), Some("One\n\nTwo\n\nbody"));
        assert_eq!(dialog.combined_into(2), 1);
        dialog.toggle_editor("c2");
        assert_eq!(dialog.editing, None, "its message goes into the other");
        dialog.toggle_editor("c1");
        type_all(&mut dialog, "Mine\n");
        assert_eq!(message(&dialog, "c1").as_deref(), Some("Mine"), "before it is put down");
        dialog.choose("c3", TidyChoice::Combine);
        assert_eq!(dialog.message.text().trim(), "Mine\n\nThree", "one that joins adds its own");
        dialog.choose("c3", TidyChoice::Remove);
        assert_eq!(dialog.message.text().trim(), "Mine", "and takes it along when it goes");
        dialog.choose("c3", TidyChoice::Combine);
        type_all(&mut dialog, "Mine and three");
        dialog.choose("c3", TidyChoice::Remove);
        assert_eq!(dialog.message.text().trim(), "Mine and three", "what was typed stays");
        dialog.choose("c1", TidyChoice::Remove);
        assert_eq!((dialog.editing.as_deref(), dialog.ready()), (None, false));
        assert!(dialog.fault().is_some(), "the second has nothing to go into");
        assert!(!dialog.can_combine(1) && dialog.can_combine(0));
    }

    #[test]
    fn a_list_read_again_keeps_what_was_chosen() {
        let mut dialog = dialog(TidyAsk::List, "c1");
        dialog.choose("c2", TidyChoice::Remove);
        dialog.selected = "c3".into();
        dialog.step(1, true);
        dialog.toggle_editor("c1");
        type_all(&mut dialog, "Mine");
        let mut later = found();
        later.head = "c4".into();
        later.commits.insert(0, TidyCommit { id: "c4".into(), message: "Four".into(), on_a_remote: false });
        let mut again = TidyDialog::new(TidyAsk::List, "c1".into(), later, true).expect("opens");
        again.take_over(dialog);
        assert_eq!(order(&again), ["c4", "c2", "c3", "c1"]);
        assert_eq!(again.rows[1].choice, TidyChoice::Remove);
        assert_eq!((again.editing.as_deref(), again.message.text().trim()), (Some("c1"), "Mine"));
        assert_eq!(again.steps()[3].message.as_deref(), Some("Mine"));
    }

    #[test]
    fn the_arrow_keys_move_in_the_list_and_with_alt_take_the_row_along() {
        let mut app = app();
        read(&mut app, TidyAsk::List, "c1", false, Ok(found()));
        let _ = app.update(Message::PaletteMove(1));
        assert_eq!(app.tidy.as_ref().expect("open").selected, "c2");
        send(&mut app, TidyMessage::Carry(-1));
        assert_eq!(order(app.tidy.as_ref().expect("open")), ["c2", "c3", "c1"]);
        send(&mut app, TidyMessage::Press("c1".into()));
        send(&mut app, TidyMessage::DragOver("c3".into()));
        let _ = app.update(Message::PointerReleased);
        send(&mut app, TidyMessage::DragOver("c2".into()));
        assert_eq!(order(app.tidy.as_ref().expect("open")), ["c2", "c1", "c3"], "let go");
        send(&mut app, TidyMessage::Confirm);
        assert_eq!(app.activity.running().expect("runs").record.title, "Tidy up commits");
        send(&mut app, TidyMessage::Choose("c2".into(), TidyChoice::Remove));
        assert_eq!(app.tidy.as_ref().expect("open").rows[0].choice, TidyChoice::Keep, "git is at work");
    }

    fn status(head: &str, operation: Option<RepoOperation>) -> RepoStatus {
        RepoStatus { head_commit_id: Some(head.into()), operation, ..blank_status() }
    }

    fn app() -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let session = app.session_mut();
        session.state.branches =
            vec![Branch { name: "main".into(), is_remote: false, is_head: true, tip: "c3".into(), ahead: 0, behind: 0 }];
        session.state.commits = vec![commit("c3", &["c2"]), commit("c2", &["c1"]), commit("c1", &["c0"])];
        session.state.current_status = Some(status("c3", None));
        app
    }

    fn send(app: &mut GitApp, message: TidyMessage) {
        let _ = app.update(Message::Tidy(message));
    }

    fn read(app: &mut GitApp, ask: TidyAsk, id: &str, moved: bool, result: Result<TidyRange, DomainError>) {
        let key = app.active_key();
        send(app, TidyMessage::Read { key, ask, id: id.into(), moved, result });
    }

    fn finish(app: &mut GitApp, result: Result<TidyEnd, DomainError>) {
        let key = app.active_key();
        let was = Tidied { branch: Some("main".into()), before: "c3".into(), after: None, count: 2 };
        send(app, TidyMessage::Finished(key, was, result));
        // The reload it starts.
        app.session_mut().state.loading = false;
    }

    fn removing() -> GitApp {
        let mut app = app();
        read(&mut app, TidyAsk::Remove, "c2", false, Ok(found()));
        send(&mut app, TidyMessage::Confirm);
        app
    }

    #[test]
    fn it_runs_only_after_the_question_and_can_be_undone() {
        let mut app = app();
        send(&mut app, TidyMessage::Ask { ask: TidyAsk::Remove, id: "c2".into() });
        assert!(app.tidy.is_none(), "not before git has answered");
        read(&mut app, TidyAsk::Remove, "c2", false, Ok(found()));
        assert!(app.tidy.is_some() && app.modal_open() && app.activity.running().is_none());
        send(&mut app, TidyMessage::Confirm);
        let record = &app.activity.running().expect("runs").record;
        assert_eq!((record.title.as_str(), record.command.as_str()), ("Remove commit", "git rebase -i c0"));
        finish(&mut app, Ok(TidyEnd::Done { head: "n3".into() }));
        assert!(app.tidy.is_none());
        assert_eq!(app.tidied(), None, "the window still shows the old commit");
        app.session_mut().state.current_status = Some(status("n3", None));
        assert_eq!(app.tidied().map(|was| was.count), Some(2));
        send(&mut app, TidyMessage::Undo);
        assert_eq!(app.activity.running().expect("runs").record.command, "git reset --keep c3");
        let key = app.active_key();
        send(&mut app, TidyMessage::Undone(key.clone(), Err(DomainError::Unknown("in the way".into()))));
        assert_eq!(app.error.as_deref(), Some("in the way"));
        assert!(app.tidied().is_some(), "to try again");
        send(&mut app, TidyMessage::Undone(key, Ok(())));
        assert_eq!(app.tidied(), None);
    }

    #[test]
    fn undo_is_not_offered_once_the_branch_is_elsewhere() {
        let mut app = removing();
        finish(&mut app, Ok(TidyEnd::Done { head: "n3".into() }));
        app.session_mut().state.current_status = Some(status("n3", None));
        app.session_mut().state.branches[0].name = "other".into();
        assert_eq!(app.tidied(), None, "another branch at the same commit");
        app.session_mut().state.branches[0].name = "main".into();
        app.session_mut().state.current_status = Some(status("n4", None));
        assert_eq!(app.tidied(), None);
        app.session_mut().state.current_status = Some(status("n3", None));
        send(&mut app, TidyMessage::Dismiss);
        assert_eq!(app.tidied(), None);
    }

    #[test]
    fn what_was_typed_is_kept_when_git_refuses_or_the_branch_moved() {
        let mut app = app();
        read(&mut app, TidyAsk::Reword, "c2", false, Ok(found()));
        type_all(app.tidy.as_mut().expect("open"), "Typed");
        send(&mut app, TidyMessage::Confirm);
        finish(&mut app, Err(DomainError::Unknown("no".into())));
        assert_eq!(app.tidy.as_ref().expect("open").message.text().trim(), "Typed");
        send(&mut app, TidyMessage::Confirm);
        finish(&mut app, Ok(TidyEnd::Moved));
        assert_eq!(app.error, None, "the dialog says it");
        let newer = TidyRange { head: "c4".into(), ..found() };
        read(&mut app, TidyAsk::Reword, "c2", true, Ok(newer));
        let open = app.tidy.as_ref().expect("open");
        assert_eq!((open.message.text().trim(), open.moved, open.plan().head.as_str()), ("Typed", true, "c4"));
        read(&mut app, TidyAsk::Reword, "c9", true, Ok(found()));
        assert!(app.tidy.is_none() && app.error.is_some(), "the commit is gone");
    }

    #[test]
    fn one_that_stopped_can_be_undone_when_it_is_brought_to_its_end() {
        let stopped = || {
            let mut app = removing();
            finish(&mut app, Ok(TidyEnd::Stopped(DomainError::Unknown("CONFLICT (content): a.txt".into()))));
            assert!(app.tidy.is_none() && app.error.is_some() && app.tidied().is_none());
            app.session_mut().state.current_status = Some(status("n2", Some(RepoOperation::Rebase)));
            app
        };
        let mut app = stopped();
        let _ = app.update(Message::ContinueOperation);
        let key = app.active_key();
        send(&mut app, TidyMessage::Landed(key.clone(), None));
        assert!(app.session_mut().tidied.is_some(), "it stopped again");
        send(&mut app, TidyMessage::Landed(key.clone(), Some("n3".into())));
        app.session_mut().state.current_status = Some(status("n3", None));
        assert!(app.tidied().is_some());

        let mut app = stopped();
        app.history_prompt = Some(crate::app::HistoryPrompt::Abort(RepoOperation::Rebase));
        let _ = app.update(Message::ConfirmAbort);
        assert_eq!(app.session_mut().tidied, None);
    }

    #[test]
    fn a_running_rebase_or_a_busy_tab_opens_nothing() {
        let mut app = app();
        app.session_mut().state.current_status = Some(status("c3", Some(RepoOperation::Rebase)));
        send(&mut app, TidyMessage::Ask { ask: TidyAsk::Remove, id: "c2".into() });
        assert!(app.error.take().is_some());
        app.session_mut().state.current_status = Some(status("c3", None));
        app.session_mut().state.loading = true;
        send(&mut app, TidyMessage::Ask { ask: TidyAsk::Remove, id: "c2".into() });
        assert_eq!(app.error.as_deref(), Some(WAIT_FOR_GIT));
    }

    #[test]
    fn stash_takes_the_dialogs_place_and_escape_closes_it() {
        let mut app = app();
        read(&mut app, TidyAsk::Remove, "c2", false, Ok(TidyRange { uncommitted: true, ..found() }));
        send(&mut app, TidyMessage::Confirm);
        assert!(app.activity.running().is_none());
        send(&mut app, TidyMessage::Stash);
        assert!(app.tidy.is_none());
        read(&mut app, TidyAsk::Remove, "c2", false, Ok(found()));
        let _ = app.update(Message::Escape);
        assert!(app.tidy.is_none());
    }
}
