//! Tags: the dialogs that make and delete them, and the git commands behind those.
//! Design: `docs/superpowers/specs/2026-12-22-tags-and-remotes-design.md`.

use crate::activity::{Action, CREATE_AND_PUSH_TAG, DELETE_TAG_EVERYWHERE, PUSH_TAG};
use crate::app::{GitApp, Message, WAIT_FOR_GIT};
use crate::jobs::{error_message, in_background};
use crate::selection::short_hash;
use crate::session::SessionKey;
use core_domain::{DomainError, GitRepository};
use iced::Task;

/// The name field of the New tag dialog, which has the keyboard when it opens.
pub(crate) const TAG_NAME_ID: &str = "tag-name";

/// A question about a tag, over the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RefPrompt {
    /// `push` sends it to the remote that [`GitApp::publish_box_remote`] names.
    NewTag { commit_id: String, name: String, message: String, push: bool },
    /// `everywhere` deletes it on that remote too.
    DeleteTag { name: String, everywhere: bool },
}

#[derive(Debug, Clone)]
pub(crate) enum RefMessage {
    AskNewTag { commit_id: String },
    AskDeleteTag { name: String },
    PushTag { remote: String, name: String },
    NameChanged(String),
    TextChanged(String),
    /// The dialog's one tick box.
    BoxToggled(bool),
    Confirm,
    Cancel,
    /// `Ok` carries what the user should know although it worked.
    Finished(SessionKey, Result<Option<String>, DomainError>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RefAction {
    CreateTag { name: String, commit_id: String, message: String, push_to: Option<String> },
    DeleteTag { name: String, remote: Option<String> },
    PushTag { remote: String, name: String },
}

impl RefAction {
    /// `Ok` carries what the user should know although it worked.
    fn run(&self, repo: &dyn GitRepository) -> Result<Option<String>, DomainError> {
        match self {
            Self::CreateTag { name, commit_id, message, push_to } => {
                repo.create_tag(name, commit_id, message)?;
                if let Some(remote) = push_to {
                    repo.push_tag(remote, name).map_err(|error| {
                        let reason = error_message(&error);
                        DomainError::Unknown(format!("{name} was made here, but not pushed to {remote}.\n{reason}"))
                    })?;
                }
                Ok(None)
            }
            // The remote first: when that fails the tag is still in the list, to try again.
            Self::DeleteTag { name, remote } => {
                let missing = match remote {
                    Some(remote) if !repo.delete_remote_tag(remote, name)? => Some(remote),
                    _ => None,
                };
                repo.delete_tag(name)?;
                Ok(missing.map(|remote| format!("{name} was deleted here. {remote} did not have it.")))
            }
            Self::PushTag { remote, name } => repo.push_tag(remote, name).map(|()| None),
        }
    }

    pub(crate) fn activity(&self) -> Action {
        match self {
            Self::CreateTag { name, commit_id, message, push_to } => {
                let at = short_hash(commit_id);
                let create = if message.trim().is_empty() {
                    format!("git tag {name} {at}")
                } else {
                    format!("git tag -a {name} {at}")
                };
                match push_to {
                    None => Action::new("Create tag", format!("{name} at {at}"), create),
                    Some(remote) => Action::new(
                        CREATE_AND_PUSH_TAG,
                        format!("{name} at {at} → {remote}"),
                        format!("{create} && git push {remote} refs/tags/{name}"),
                    ),
                }
            }
            Self::DeleteTag { name, remote: None } => Action::new("Delete tag", name.clone(), format!("git tag -d {name}")),
            Self::DeleteTag { name, remote: Some(remote) } => Action::new(
                DELETE_TAG_EVERYWHERE,
                format!("{name}, {remote}"),
                format!("git push {remote} :refs/tags/{name} && git tag -d {name}"),
            ),
            Self::PushTag { remote, name } => {
                Action::new(PUSH_TAG, format!("{name} → {remote}"), format!("git push {remote} refs/tags/{name}"))
            }
        }
    }
}

impl GitApp {
    pub(crate) fn on_ref_message(&mut self, message: RefMessage) -> Task<Message> {
        match message {
            RefMessage::AskNewTag { commit_id } => {
                let asked = self.ask_ref(RefPrompt::NewTag {
                    commit_id,
                    name: String::new(),
                    message: String::new(),
                    push: false,
                });
                Task::batch([asked, iced::widget::text_input::focus(TAG_NAME_ID)])
            }
            RefMessage::AskDeleteTag { name } => self.ask_ref(RefPrompt::DeleteTag { name, everywhere: false }),
            RefMessage::PushTag { remote, name } => self.run_ref(RefAction::PushTag { remote, name }),
            RefMessage::NameChanged(typed) => {
                if let Some(RefPrompt::NewTag { name, .. }) = &mut self.ref_prompt {
                    *name = typed;
                }
                Task::none()
            }
            RefMessage::TextChanged(typed) => {
                if let Some(RefPrompt::NewTag { message, .. }) = &mut self.ref_prompt {
                    *message = typed;
                }
                Task::none()
            }
            RefMessage::BoxToggled(on) => {
                match &mut self.ref_prompt {
                    Some(RefPrompt::NewTag { push: ticked, .. } | RefPrompt::DeleteTag { everywhere: ticked, .. }) => *ticked = on,
                    None => {}
                }
                Task::none()
            }
            RefMessage::Confirm => self.confirm_ref(),
            RefMessage::Cancel => {
                self.ref_prompt = None;
                Task::none()
            }
            RefMessage::Finished(key, result) => {
                let told = match result {
                    Ok(note) => note,
                    Err(error) => Some(error_message(&error)),
                };
                let Some(session) = self.session_mut_for(&key) else {
                    return self.land_parked(&key, told).unwrap_or_else(Task::none);
                };
                session.state.loading = false;
                // Read again after a failure too: half of it may have been done.
                let reload = self.begin_refresh_for(&key, true);
                self.error = told;
                reload
            }
        }
    }

    fn ask_ref(&mut self, prompt: RefPrompt) -> Task<Message> {
        if self.active_session().is_none_or(|session| session.state.loading) {
            self.error = Some(WAIT_FOR_GIT.to_string());
            return Task::none();
        }
        self.close_prompts();
        self.ref_prompt = Some(prompt);
        Task::none()
    }

    fn confirm_ref(&mut self) -> Task<Message> {
        let Some(prompt) = self.ref_prompt.clone() else {
            return Task::none();
        };
        let remote = self.publish_box_remote().map(str::to_string);
        match prompt {
            RefPrompt::NewTag { commit_id, name, message, push } => {
                let name = name.trim().to_string();
                if name.is_empty() || self.new_tag_fault().is_some() {
                    return Task::none();
                }
                self.run_ref(RefAction::CreateTag { name, commit_id, message, push_to: remote.filter(|_| push) })
            }
            RefPrompt::DeleteTag { name, everywhere } => {
                if !self.has_tag(&name) {
                    self.ref_prompt = None;
                    self.error = Some("That tag is no longer there.".to_string());
                    return Task::none();
                }
                self.run_ref(RefAction::DeleteTag { name, remote: remote.filter(|_| everywhere) })
            }
        }
    }

    fn run_ref(&mut self, action: RefAction) -> Task<Message> {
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
        self.begin_activity(&key.path, action.activity());
        let job = in_background(
            move || action.run(repo.as_ref()),
            || Err(DomainError::Unknown("the git action was interrupted".to_string())),
        );
        Task::perform(job, move |result| Message::Refs(RefMessage::Finished(key.clone(), result)))
    }

    fn has_tag(&self, name: &str) -> bool {
        self.active_session().is_some_and(|session| session.state.tags.iter().any(|tag| tag.name == name))
    }

    /// Why the New tag dialog will not make this tag.
    pub(crate) fn new_tag_fault(&self) -> Option<String> {
        let Some(RefPrompt::NewTag { name, .. }) = &self.ref_prompt else {
            return None;
        };
        let name = name.trim();
        self.has_tag(name).then(|| format!("There is already a tag named {name}."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_menu::ContextActionKind;
    use core_domain::{ActivityOutcome, Tag};
    use std::sync::Arc;
    use test_support::FakeGitRepository;

    const HEAD: &str = "1111111111111111111111111111111111111111";

    fn create(push_to: Option<&str>) -> RefAction {
        RefAction::CreateTag {
            name: "v1".into(),
            commit_id: HEAD.into(),
            message: "First".into(),
            push_to: push_to.map(str::to_string),
        }
    }

    fn delete(remote: Option<&str>) -> RefAction {
        RefAction::DeleteTag { name: "v1".into(), remote: remote.map(str::to_string) }
    }

    fn calls(repo: &FakeGitRepository) -> Vec<String> {
        repo.ref_calls.lock().expect("calls").clone()
    }

    fn failing(method: &'static str) -> FakeGitRepository {
        FakeGitRepository { ref_failures: vec![method], ..FakeGitRepository::ok() }
    }

    #[test]
    fn a_tag_is_made_and_then_pushed_when_asked() {
        let repo = FakeGitRepository::ok();
        assert_eq!(create(None).run(&repo), Ok(None));
        assert_eq!(create(Some("origin")).run(&repo), Ok(None));
        let made = format!("create_tag v1 {HEAD} First");
        assert_eq!(calls(&repo), [made.clone(), made, "push_tag origin v1".to_string()]);
    }

    #[test]
    fn a_failed_push_says_that_the_tag_is_here_all_the_same() {
        let error = create(Some("origin")).run(&failing("push_tag")).expect_err("not pushed");
        assert_eq!(error_message(&error), "v1 was made here, but not pushed to origin.\npush_tag refused");
    }

    #[test]
    fn a_tag_goes_on_the_remote_first_so_that_a_failure_leaves_it_to_try_again() {
        let repo = FakeGitRepository::ok();
        assert_eq!(delete(Some("origin")).run(&repo), Ok(None));
        assert_eq!(calls(&repo), ["delete_remote_tag origin v1", "delete_tag v1"]);

        let offline = failing("delete_remote_tag");
        delete(Some("origin")).run(&offline).expect_err("nothing deleted");
        assert_eq!(calls(&offline), ["delete_remote_tag origin v1"]);
    }

    #[test]
    fn a_remote_without_the_tag_is_told_and_is_no_failure() {
        let repo = FakeGitRepository { remote_has_tag: false, ..FakeGitRepository::ok() };
        assert_eq!(delete(Some("origin")).run(&repo), Ok(Some("v1 was deleted here. origin did not have it.".to_string())));
        assert_eq!(calls(&repo), ["delete_remote_tag origin v1", "delete_tag v1"]);
    }

    fn app() -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let state = &mut app.session_mut().state;
        state.remotes = vec!["origin".to_string()];
        state.tags = vec![Tag { name: "v0".into(), commit_id: HEAD.into() }];
        app
    }

    fn send(app: &mut GitApp, message: RefMessage) {
        let _ = app.update(Message::Refs(message));
    }

    fn running(app: &GitApp) -> (String, String) {
        let record = &app.activity.running().expect("something runs").record;
        (record.title.clone(), record.command.clone())
    }

    #[test]
    fn a_new_tag_needs_a_name_that_is_free() {
        let mut app = app();
        let _ = app.update(Message::ContextMenuAction(ContextActionKind::NewTag { commit_id: HEAD.into() }));
        assert!(app.modal_open());
        send(&mut app, RefMessage::Confirm);
        assert!(app.activity.running().is_none(), "no name yet");

        send(&mut app, RefMessage::NameChanged("v0".into()));
        assert_eq!(app.new_tag_fault().as_deref(), Some("There is already a tag named v0."));
        send(&mut app, RefMessage::Confirm);
        assert!(app.activity.running().is_none(), "taken");

        send(&mut app, RefMessage::NameChanged(" v1 ".into()));
        assert_eq!(app.new_tag_fault(), None);
        send(&mut app, RefMessage::Confirm);
        assert_eq!(running(&app), ("Create tag".into(), "git tag v1 1111111".into()));
        assert!(app.ref_prompt.is_none());
        assert_eq!(app.cancellable(), None, "nothing is asked of a server");
    }

    #[test]
    fn a_new_tag_is_pushed_only_when_the_box_is_ticked() {
        let mut app = app();
        send(&mut app, RefMessage::AskNewTag { commit_id: HEAD.into() });
        send(&mut app, RefMessage::NameChanged("v1".into()));
        send(&mut app, RefMessage::TextChanged("First".into()));
        send(&mut app, RefMessage::BoxToggled(true));
        send(&mut app, RefMessage::Confirm);
        assert_eq!(
            running(&app),
            ("Create and push tag".into(), "git tag -a v1 1111111 && git push origin refs/tags/v1".into())
        );
        assert_eq!(app.cancellable(), Some("Create and push tag"));
    }

    #[test]
    fn deleting_a_tag_asks_and_leaves_the_remote_alone_unless_ticked() {
        let mut here = app();
        let _ = here.update(Message::ContextMenuAction(ContextActionKind::DeleteTag { name: "v0".into() }));
        assert_eq!(here.ref_prompt, Some(RefPrompt::DeleteTag { name: "v0".into(), everywhere: false }));
        send(&mut here, RefMessage::Confirm);
        assert_eq!(running(&here), ("Delete tag".into(), "git tag -d v0".into()));

        let mut both = app();
        send(&mut both, RefMessage::AskDeleteTag { name: "v0".into() });
        send(&mut both, RefMessage::BoxToggled(true));
        send(&mut both, RefMessage::Confirm);
        assert_eq!(
            running(&both),
            ("Delete tag here and on the remote".into(), "git push origin :refs/tags/v0 && git tag -d v0".into())
        );
        assert!(both.cancellable().is_some());

        let mut gone = app();
        send(&mut gone, RefMessage::AskDeleteTag { name: "v0".into() });
        gone.session_mut().state.tags.clear();
        send(&mut gone, RefMessage::Confirm);
        assert!(gone.activity.running().is_none() && gone.ref_prompt.is_none());
        assert_eq!(gone.error.as_deref(), Some("That tag is no longer there."));
    }

    #[test]
    fn a_tag_is_pushed_from_its_menu_and_can_be_cancelled() {
        let mut app = app();
        let push = ContextActionKind::PushTag { remote: "origin".into(), name: "v0".into() };
        let _ = app.update(Message::ContextMenuAction(push));
        assert_eq!(running(&app), ("Push tag".into(), "git push origin refs/tags/v0".into()));
        assert_eq!(app.cancellable(), Some("Push tag"));
    }

    #[test]
    fn the_lists_are_read_again_whatever_came_of_it() {
        for (result, shown, outcome) in [
            (Ok(None), None, ActivityOutcome::Succeeded),
            (Ok(Some("a note".to_string())), Some("a note"), ActivityOutcome::Succeeded),
            (
                Err(DomainError::Unknown("half done".into())),
                Some("half done"),
                ActivityOutcome::Failed("half done".into()),
            ),
        ] {
            let mut app = app();
            send(&mut app, RefMessage::PushTag { remote: "origin".into(), name: "v0".into() });
            let before = app.session_mut().load_generation;
            let key = app.active_key();
            send(&mut app, RefMessage::Finished(key, result));
            assert_eq!(app.error.as_deref(), shown);
            assert_ne!(app.session_mut().load_generation, before, "read again");
            assert_eq!(app.activity.recent_result().expect("logged").record.outcome, outcome);
        }
    }

    #[test]
    fn escape_closes_the_dialog_and_does_nothing() {
        let mut app = app();
        send(&mut app, RefMessage::AskDeleteTag { name: "v0".into() });
        assert!(app.ref_prompt.is_some());
        send(&mut app, RefMessage::Cancel);
        assert!(app.ref_prompt.is_none() && app.activity.running().is_none());
    }
}
