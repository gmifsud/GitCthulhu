//! Deleting a branch that may hold the only copy of its commits, and putting it back.
//! Design: `docs/superpowers/specs/2026-12-23-unmerged-branches-and-reflog-design.md`.

use crate::activity::Action;
use crate::app::{GitApp, Message, WAIT_FOR_GIT};
use crate::jobs::{error_message, in_background};
use crate::ref_admin::{RefAction, RefMessage, RefQuestion};
use crate::selection::{short_hash, Selection};
use crate::session::SessionKey;
use core_domain::{ActivityOutcome, BranchDeletion, BranchRemoval, DomainError};
use iced::Task;

const MOVED: &str = "The branch moved while the question was open, so nothing was deleted.";

#[derive(Debug, Clone)]
pub(crate) enum BranchRemovalMessage {
    Finished(SessionKey, BranchDeletion, Result<BranchRemoval, DomainError>),
    /// Put the branch deleted last back where it was.
    Restore,
    Restored(SessionKey, Result<(), DomainError>),
    /// Close the notice that offers it.
    Dismiss,
}

impl BranchRemovalMessage {
    /// The tab whose git action this ends, and what came of it.
    pub(crate) fn outcome(&self) -> Option<(&SessionKey, ActivityOutcome)> {
        let told = |result: Option<&DomainError>| match result {
            None => ActivityOutcome::Succeeded,
            Some(error) => ActivityOutcome::Failed(error_message(error)),
        };
        match self {
            Self::Finished(key, _, Ok(BranchRemoval::Moved)) => Some((key, ActivityOutcome::Failed(MOVED.to_string()))),
            Self::Finished(key, _, result) => Some((key, told(result.as_ref().err()))),
            Self::Restored(key, result) => Some((key, told(result.as_ref().err()))),
            Self::Restore | Self::Dismiss => None,
        }
    }
}

impl GitApp {
    pub(crate) fn on_branch_removal(&mut self, message: BranchRemovalMessage) -> Task<Message> {
        match message {
            BranchRemovalMessage::Finished(key, found, result) => {
                let name = found.name.clone();
                match &result {
                    Ok(BranchRemoval::Removed) => {
                        if let Some(session) = self.session_mut_for(&key) {
                            if session.branch_filter.as_deref() == Some(name.as_str()) {
                                session.branch_filter = None;
                            }
                            session.deleted_branch = Some(found);
                        }
                    }
                    Ok(BranchRemoval::Moved) => {
                        let Some(session) = self.session_mut_for(&key) else {
                            return self.land_parked(&key, Some(MOVED.to_string())).unwrap_or_else(Task::none);
                        };
                        session.state.loading = false;
                        return self.read_for(RefQuestion::DeleteBranch { name, moved: true });
                    }
                    Err(_) => {}
                }
                self.on_ref_message(RefMessage::Finished(key, result.map(|_| None)))
            }
            BranchRemovalMessage::Restore => {
                let Some(was) = self.deleted_branch().cloned() else {
                    return Task::none();
                };
                let restore = RefAction::RestoreBranch { name: was.name, tip: was.tip, upstream: was.upstream };
                let action = restore.activity();
                self.run_for_branch(
                    action,
                    move |repo| restore.run(repo).map(|_| ()),
                    BranchRemovalMessage::Restored,
                )
            }
            BranchRemovalMessage::Restored(key, result) => {
                if let Some(session) = self.session_mut_for(&key).filter(|_| result.is_ok()) {
                    session.deleted_branch = None;
                }
                self.on_ref_message(RefMessage::Finished(key, result.map(|()| None)))
            }
            BranchRemovalMessage::Dismiss => {
                self.session_mut().deleted_branch = None;
                Task::none()
            }
        }
    }

    pub(crate) fn run_branch_removal(&mut self, found: BranchDeletion) -> Task<Message> {
        let (name, tip) = (found.name.clone(), found.tip.clone());
        let action = Action::new(
            "Delete branch",
            format!("{name}, was at {}", short_hash(&tip)),
            format!("git branch -D {name}"),
        );
        self.run_for_branch(
            action,
            move |repo| repo.remove_branch(&name, &tip),
            move |key, result| BranchRemovalMessage::Finished(key, found.clone(), result),
        )
    }

    /// The branch deleted last on this tab, while it can still be put back: not once there is
    /// one of its name again.
    pub(crate) fn deleted_branch(&self) -> Option<&BranchDeletion> {
        let session = self.active_session()?;
        session.deleted_branch.as_ref().filter(|was| session.local_branch(&was.name).is_none())
    }

    /// The branch that Delete is about: the selected one, unless it is the current one.
    pub(crate) fn branch_to_delete(&self) -> Option<String> {
        let session = self.active_session()?;
        match session.shown_selection() {
            Selection::Branch { name, current: false } if session.local_branch(&name).is_some() => Some(name),
            _ => None,
        }
    }

    fn run_for_branch<T: Send + 'static>(
        &mut self,
        action: Action,
        job: impl FnOnce(&dyn core_domain::GitRepository) -> Result<T, DomainError> + Send + 'static,
        ended: impl Fn(SessionKey, Result<T, DomainError>) -> BranchRemovalMessage + Send + 'static,
    ) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        if session.state.loading {
            self.error = Some(WAIT_FOR_GIT.to_string());
            return Task::none();
        }
        let repo = session.adapter.clone();
        let key = session.key();
        self.close_prompts();
        self.session_mut().state.loading = true;
        self.error = None;
        self.begin_activity(&key.path, action);
        let job = in_background(
            move || job(repo.as_ref()),
            || Err(DomainError::Unknown("the git action was interrupted".to_string())),
        );
        Task::perform(job, move |result| Message::BranchRemoval(ended(key.clone(), result)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ref_admin::RefPrompt;
    use core_domain::Branch;
    use std::sync::Arc;
    use test_support::FakeGitRepository;

    const TIP: &str = "1111111111111111111111111111111111111111";

    fn found(count: usize) -> BranchDeletion {
        BranchDeletion {
            name: "topic".into(),
            tip: TIP.into(),
            upstream: Some("origin/topic".into()),
            only_here_count: count,
            ..BranchDeletion::default()
        }
    }

    fn branch(name: &str, is_head: bool) -> Branch {
        Branch { name: name.into(), is_remote: false, is_head, tip: String::new(), ahead: 0, behind: 0 }
    }

    fn app() -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.branches = vec![branch("main", true), branch("topic", false)];
        app
    }

    fn ask(app: &mut GitApp, found: BranchDeletion, moved: bool) {
        let repo = FakeGitRepository { branch_deletion: found, ..FakeGitRepository::ok() };
        let question = RefQuestion::DeleteBranch { name: "topic".into(), moved };
        let key = app.active_key();
        let _ = app.update(Message::Refs(RefMessage::Read(key, question.read(&repo))));
    }

    fn send(app: &mut GitApp, message: BranchRemovalMessage) {
        let _ = app.update(Message::BranchRemoval(message));
    }

    fn finish(app: &mut GitApp, result: Result<BranchRemoval, DomainError>) {
        let key = app.active_key();
        send(app, BranchRemovalMessage::Finished(key, found(2), result));
    }

    fn deleted() -> GitApp {
        let mut app = app();
        ask(&mut app, found(2), false);
        let _ = app.update(Message::Refs(RefMessage::Confirm));
        finish(&mut app, Ok(BranchRemoval::Removed));
        app.session_mut().state.loading = false;
        app.session_mut().state.branches.pop();
        app
    }

    #[test]
    fn a_branch_is_deleted_only_after_the_question_and_its_commit_is_logged() {
        let mut app = app();
        ask(&mut app, found(2), false);
        assert_eq!(app.ref_prompt, Some(RefPrompt::DeleteBranch { found: found(2), moved: false }));
        assert!(app.activity.running().is_none());
        let _ = app.update(Message::Refs(RefMessage::Confirm));
        let record = &app.activity.running().expect("runs").record;
        assert_eq!((record.title.as_str(), record.command.as_str()), ("Delete branch", "git branch -D topic"));
        assert!(record.detail.contains("1111111"), "{}", record.detail);
        assert!(app.ref_prompt.is_none() && app.session_mut().state.loading);
    }

    #[test]
    fn the_current_branch_is_not_asked_about_and_another_is_looked_up_first() {
        for (name, current) in [("main", true), ("topic", false), ("gone", false)] {
            let mut app = app();
            app.session_mut().selection = Some(Selection::Branch { name: name.into(), current });
            assert_eq!(app.branch_to_delete(), Some("topic".to_string()).filter(|topic| topic == name), "{name}");
            let _ = app.update(Message::AskDeleteBranch);
            assert!(app.ref_prompt.is_none(), "not before git has answered");
        }
    }

    #[test]
    fn a_branch_in_a_worktree_is_told_with_its_folder() {
        let mut app = app();
        ask(&mut app, BranchDeletion { worktree: Some("D:/wt/topic".into()), ..found(1) }, false);
        assert!(app.ref_prompt.is_none());
        assert_eq!(app.error.as_deref(), Some("topic is checked out in D:/wt/topic, so it is not deleted."));
    }

    #[test]
    fn a_branch_that_moved_is_asked_about_again() {
        let mut app = app();
        ask(&mut app, found(2), false);
        let _ = app.update(Message::Refs(RefMessage::Confirm));
        finish(&mut app, Ok(BranchRemoval::Moved));
        assert!(!app.session_mut().state.loading, "the new question can open");
        assert!(app.deleted_branch().is_none());
        assert_eq!(
            app.activity.recent_result().expect("logged").record.outcome,
            ActivityOutcome::Failed(MOVED.to_string())
        );
        ask(&mut app, found(3), true);
        assert_eq!(app.ref_prompt, Some(RefPrompt::DeleteBranch { found: found(3), moved: true }));
    }

    #[test]
    fn a_deleted_branch_is_offered_back_until_it_is_there_or_dismissed() {
        let mut app = deleted();
        assert_eq!(app.deleted_branch().map(|was| was.name.as_str()), Some("topic"));
        app.session_mut().state.branches.push(branch("topic", false));
        assert!(app.deleted_branch().is_none(), "somebody made it again");
        app.session_mut().state.branches.pop();
        send(&mut app, BranchRemovalMessage::Dismiss);
        assert!(app.deleted_branch().is_none());
    }

    #[test]
    fn restore_makes_it_again_with_its_upstream() {
        let mut app = deleted();
        send(&mut app, BranchRemovalMessage::Restore);
        let record = &app.activity.running().expect("runs").record;
        assert_eq!(record.title, "Restore branch");
        assert_eq!(record.command, "git branch topic 1111111 && git branch --set-upstream-to=origin/topic topic");
        let key = app.active_key();
        let refused = Err(DomainError::Unknown("refused".into()));
        send(&mut app, BranchRemovalMessage::Restored(key.clone(), refused));
        assert!(app.deleted_branch().is_some(), "to try again");
        assert_eq!(app.error.as_deref(), Some("refused"));
        send(&mut app, BranchRemovalMessage::Restored(key, Ok(())));
        assert!(app.deleted_branch().is_none());

        let repo = FakeGitRepository::ok();
        let restore = |upstream: Option<&str>| RefAction::RestoreBranch {
            name: "topic".into(),
            tip: TIP.into(),
            upstream: upstream.map(str::to_string),
        };
        assert_eq!(restore(Some("origin/topic")).run(&repo), Ok(None));
        assert_eq!(restore(None).run(&repo), Ok(None));
        assert_eq!(repo.branches_created.lock().expect("made").len(), 2);
        assert_eq!(*repo.set_upstreams.lock().expect("set"), [("topic".to_string(), "origin/topic".to_string())]);
    }

    #[test]
    fn the_history_stops_filtering_on_the_branch_that_went() {
        for (filter, after) in [("topic", None), ("main", Some("main"))] {
            let mut app = app();
            app.session_mut().branch_filter = Some(filter.into());
            finish(&mut app, Ok(BranchRemoval::Removed));
            assert_eq!(app.session_mut().branch_filter.as_deref(), after);
        }
    }

    #[test]
    fn a_delete_that_failed_offers_nothing_back() {
        let mut app = app();
        ask(&mut app, found(2), false);
        let _ = app.update(Message::Refs(RefMessage::Confirm));
        finish(&mut app, Err(DomainError::Unknown("in use".into())));
        assert!(app.session_mut().deleted_branch.is_none());
        assert_eq!(app.error.as_deref(), Some("in use"));
    }
}
