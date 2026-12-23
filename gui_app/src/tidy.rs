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
    /// What becomes of each commit, newest first.
    pub rows: Vec<TidyStep>,
    /// The row whose message is in the editor.
    pub editing: Option<usize>,
    pub message: text_editor::Content,
}

impl TidyDialog {
    pub(crate) fn new(ask: TidyAsk, id: String, found: TidyRange, moved: bool) -> Result<Self, DomainError> {
        let missing = || DomainError::Unknown("This commit is no longer on the branch.".to_string());
        let at = found.commits.iter().position(|commit| commit.id == id).ok_or_else(missing)?;
        let mut rows: Vec<TidyStep> = found
            .commits
            .iter()
            .map(|commit| TidyStep { id: commit.id.clone(), choice: TidyChoice::Keep, message: None })
            .collect();
        let own = &found.commits[at].message;
        let (editing, message) = match ask {
            TidyAsk::Reword => (Some(at), own.clone()),
            TidyAsk::Combine => {
                let older = found.commits.get(at + 1).ok_or_else(missing)?;
                rows[at].choice = TidyChoice::Combine;
                (Some(at + 1), format!("{}\n\n{own}", older.message))
            }
            TidyAsk::Remove => {
                rows[at].choice = TidyChoice::Remove;
                (None, String::new())
            }
        };
        Ok(Self { ask, id, moved, rows, editing, message: text_editor::Content::with_text(&message), found })
    }

    /// The rows, with the message being edited in its place when it is another one.
    fn steps(&self) -> Vec<TidyStep> {
        let mut steps = self.rows.clone();
        if let Some(at) = self.editing {
            let typed = self.message.text().trim().to_string();
            steps[at].message = (typed != self.found.commits[at].message.trim()).then_some(typed);
        }
        steps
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
                let typed = self.tidy.take().filter(|_| moved).map(|open| open.message);
                match result.and_then(|found| TidyDialog::new(ask, id, found, moved)) {
                    Ok(mut dialog) => {
                        if let Some(typed) = typed {
                            dialog.message = typed;
                        }
                        self.tidy = Some(dialog);
                        self.error = None;
                        // The editor has no id to ask for: with the keyboard nowhere, the last
                        // field of the window is the dialog's.
                        iced::widget::text_input::focus(iced::widget::text_input::Id::new(NO_FIELD))
                            .chain(iced::widget::focus_previous())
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
            TidyAsk::Reword | TidyAsk::Remove => id,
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
