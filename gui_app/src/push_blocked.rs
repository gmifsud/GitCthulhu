//! A push GitHub refused because it changes a workflow file and the sign-in lacks `workflow`
//! access: what the window keeps about it, the fix it names and the retry it offers.
//!
//! GitCthulhu holds no sign-in of its own, so nothing here reads, keeps or replaces a token:
//! the user signs in again with the program git uses, then asks for the push once more.

use std::sync::Arc;

use core_domain::{CredentialKind, DomainError, WorkflowFix, WorkflowRefusal, GH_REFRESH, TOKEN_SETTINGS};
use iced::Task;

use crate::app::{GitApp, HistoryPrompt, Message};
use crate::jobs::{error_message, in_background};
use crate::session::SessionKey;

/// The push that was refused, so that the same one can be asked for again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PushAgain {
    /// `git push`, to the branch's upstream.
    Push,
    /// `git push --set-upstream <remote> HEAD`.
    Publish(String),
    /// `git push <remote> HEAD:<upstream's branch>`.
    ToUpstream { remote: String, upstream: String },
}

/// What is kept about a refused push while its error is on the status bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PushBlocked {
    pub(crate) refusal: WorkflowRefusal,
    /// The tab it was pushed from.
    pub(crate) key: SessionKey,
    /// The branch and its last commit when it was refused: a retry is held if either changed.
    pub(crate) branch: String,
    pub(crate) head: Option<String>,
    /// `None` for a push that asks its own question first (a force push): no Retry is offered.
    pub(crate) again: Option<PushAgain>,
    /// The status bar's words for it: the fix is offered only while they are still shown.
    pub(crate) error: String,
    /// git's own words are unfolded in the dialog.
    pub(crate) details: bool,
    /// Something the dialog has to say about its own buttons: the browser did not open, git is busy.
    pub(crate) note: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) enum BlockedMessage {
    /// Open the dialog again from the status bar.
    Show,
    CopyFix,
    OpenTokenSettings,
    PageOpened(Result<(), String>),
    ToggleDetails,
    Retry,
}

pub(crate) const MOVED: &str =
    "The branch or its last commit has changed since GitHub blocked the push, so nothing was pushed. Check it, then press Push.";
pub(crate) const OTHER_TAB: &str = "That push was made from another tab, so nothing was pushed. Go to that tab and press Push.";
const BUSY: &str = "Git is busy in this tab. Try again when it has finished.";
const PAGE_INTERRUPTED: &str = "Opening the page was interrupted.";

impl PushBlocked {
    /// What to do about it, in words.
    pub(crate) fn fix_text(&self) -> &'static str {
        match self.refusal.fix() {
            WorkflowFix::GhRefresh => {
                "Git signs in to GitHub here through the GitHub CLI. Run this in a terminal: it opens your browser and adds the permission to your sign-in. Then push again."
            }
            WorkflowFix::ManagerSignInAgain if cfg!(windows) => {
                "Git signs in to GitHub here through Git Credential Manager. In Windows Credential Manager, under Windows Credentials, remove the entry git:https://github.com. The next push asks you to sign in again, and that sign-in has the permission."
            }
            WorkflowFix::ManagerSignInAgain => {
                "Git signs in to GitHub here through Git Credential Manager. Remove GitHub's entry from your system's credential store. The next push asks you to sign in again, and that sign-in has the permission."
            }
            WorkflowFix::TokenSettings => {
                "Git signed in with a personal access token. Give that token workflow access on GitHub (the workflow scope, or Workflows: Read and write for a fine-grained token), then push again."
            }
            WorkflowFix::ExplainOnly if self.refusal.credential == CredentialKind::GitHubApp => {
                "The push was signed in as a GitHub App. Whoever manages that app has to give it the Workflows permission."
            }
            WorkflowFix::ExplainOnly => {
                "GitCthulhu could not tell which program signs git in to GitHub here, so it suggests no fix. Sign in again with an account or token that has workflow access, then push again."
            }
        }
    }

    /// The command the dialog shows and copies, when the fix is one.
    pub(crate) fn command(&self) -> Option<&'static str> {
        (self.refusal.fix() == WorkflowFix::GhRefresh).then_some(GH_REFRESH)
    }

    /// git's own words, with any sign-in in an address left out.
    pub(crate) fn raw(&self) -> String {
        crate::opening::redact(&self.refusal.raw)
    }
}

impl GitApp {
    /// A push of any kind ended in the tab `key`. A refusal over a workflow file is kept, and
    /// asked about when that tab is in front and nothing else is asking.
    pub(crate) fn push_ended(&mut self, key: &SessionKey, result: &Result<(), DomainError>) {
        let again = self.session_mut_for(key).and_then(|session| session.pushing.take());
        let Err(error @ DomainError::WorkflowRefused(refusal)) = result else {
            return;
        };
        let Some(session) = self.session_for(key) else {
            return;
        };
        let blocked = PushBlocked {
            refusal: refusal.clone(),
            key: key.clone(),
            branch: crate::view::current_branch(&session.state.branches),
            head: session.state.current_status.as_ref().and_then(|status| status.head_commit_id.clone()),
            again,
            error: error_message(error),
            details: false,
            note: None,
        };
        let in_front = self.active_session().is_some_and(|session| session.key() == *key) && !self.modal_open();
        self.push_blocked = Some(blocked);
        if in_front {
            self.history_prompt = Some(HistoryPrompt::PushBlocked);
        }
    }

    /// The status bar still shows the refusal, so its fix can be opened from there.
    pub(crate) fn push_fix_offered(&self) -> bool {
        self.push_blocked.as_ref().is_some_and(|blocked| self.error.as_deref() == Some(blocked.error.as_str()))
    }

    pub(crate) fn on_push_blocked(&mut self, message: BlockedMessage) -> Task<Message> {
        match message {
            BlockedMessage::Show => {
                if self.push_fix_offered() && !self.modal_open() {
                    self.history_prompt = Some(HistoryPrompt::PushBlocked);
                }
                Task::none()
            }
            BlockedMessage::ToggleDetails => {
                if let Some(blocked) = &mut self.push_blocked {
                    blocked.details = !blocked.details;
                }
                Task::none()
            }
            BlockedMessage::CopyFix => match self.push_blocked.as_ref().and_then(PushBlocked::command) {
                Some(command) => iced::clipboard::write(command.to_string()),
                None => Task::none(),
            },
            BlockedMessage::OpenTokenSettings => {
                let hosts = Arc::clone(&self.hosts);
                let job = in_background(
                    move || hosts.open_page(TOKEN_SETTINGS).map_err(|error| error_message(&error)),
                    || Err(PAGE_INTERRUPTED.to_string()),
                );
                Task::perform(job, |result| Message::PushBlocked(BlockedMessage::PageOpened(result)))
            }
            BlockedMessage::PageOpened(result) => {
                if let Some(blocked) = &mut self.push_blocked {
                    blocked.note = result.err();
                }
                Task::none()
            }
            BlockedMessage::Retry => self.retry_blocked_push(),
        }
    }

    /// Ask for the refused push again: the same one, from the same tab, and only while the
    /// branch and its last commit are what they were. Never called but by the user's click.
    fn retry_blocked_push(&mut self) -> Task<Message> {
        if !matches!(self.history_prompt, Some(HistoryPrompt::PushBlocked)) {
            return Task::none();
        }
        let Some(blocked) = self.push_blocked.clone() else {
            return Task::none();
        };
        let Some(again) = blocked.again else {
            return Task::none();
        };
        let Some(session) = self.active_session().filter(|session| session.key() == blocked.key) else {
            return self.hold_retry(OTHER_TAB);
        };
        if session.state.loading {
            if let Some(blocked) = &mut self.push_blocked {
                blocked.note = Some(BUSY.to_string());
            }
            return Task::none();
        }
        let branch = crate::view::current_branch(&session.state.branches);
        let head = session.state.current_status.as_ref().and_then(|status| status.head_commit_id.clone());
        if branch != blocked.branch || head != blocked.head {
            return self.hold_retry(MOVED);
        }
        self.push_blocked = None;
        self.history_prompt = None;
        match again {
            PushAgain::Push => self.update(Message::Push),
            PushAgain::Publish(remote) => self.update(Message::Publish(remote)),
            PushAgain::ToUpstream { remote, upstream } => {
                self.history_prompt = Some(HistoryPrompt::PushElsewhere { branch, remote, upstream });
                self.update(Message::ConfirmPushUpstream)
            }
        }
    }

    fn hold_retry(&mut self, why: &str) -> Task<Message> {
        self.push_blocked = None;
        self.history_prompt = None;
        self.error = Some(why.to_string());
        self.error_expanded = false;
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::{Branch, CredentialSource, RepoStatus};
    use test_support::FakeGitRepository;

    const RAW: &str = " ! [remote rejected] HEAD -> fix (refusing to allow an OAuth App to create or update workflow `.github/workflows/ci.yml` without `workflow` scope)\nerror: failed to push some refs to 'https://github.com/acme/shop.git'";

    fn refusal(credential: CredentialKind, source: CredentialSource) -> WorkflowRefusal {
        WorkflowRefusal { credential, source, ..core_domain::workflow_refusal(RAW).expect("a refusal") }
    }

    fn refused() -> DomainError {
        DomainError::WorkflowRefused(refusal(CredentialKind::OAuthApp, CredentialSource::GitHubCli))
    }

    fn status(head: &str) -> RepoStatus {
        RepoStatus {
            staged_files: vec![],
            unstaged_files: vec![],
            untracked_files: vec![],
            tracking: None,
            head_commit_id: Some(head.to_string()),
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        }
    }

    fn on_branch(app: &mut GitApp, name: &str, head: &str) {
        let state = &mut app.session_mut().state;
        state.branches = vec![Branch { name: name.into(), is_remote: false, is_head: true, tip: head.into(), ahead: 1, behind: 0 }];
        state.current_status = Some(status(head));
    }

    fn app() -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        on_branch(&mut app, "fix", "abc");
        app
    }

    /// A plain push, refused.
    fn blocked() -> GitApp {
        let mut app = app();
        let _ = app.update(Message::Push);
        let _ = app.update(Message::PushFinished(app.active_key(), Err(refused())));
        app
    }

    fn running(app: &GitApp) -> Option<&str> {
        app.activity.running().map(|entry| entry.record.command.as_str())
    }

    fn retry(app: &mut GitApp) {
        let _ = app.update(Message::PushBlocked(BlockedMessage::Retry));
    }

    #[test]
    fn a_refused_push_is_explained_and_nothing_is_pushed_again_by_itself() {
        let app = blocked();
        assert_eq!(app.history_prompt, Some(HistoryPrompt::PushBlocked));
        assert!(!app.session().state.loading && running(&app).is_none(), "no retry of its own");
        let error = app.error.as_deref().expect("the status bar says so");
        assert!(error.starts_with("GitHub blocked this push because it changes `.github/workflows/ci.yml`"), "{error}");
        assert!(error.ends_with(RAW), "git's words stay under details: {error}");
        let kept = app.push_blocked.as_ref().expect("kept");
        assert_eq!((kept.branch.as_str(), kept.head.as_deref(), &kept.again), ("fix", Some("abc"), &Some(PushAgain::Push)));
        assert_eq!(crate::git_error::present(error).kind, crate::git_error::ErrorKind::Rejected);
    }

    #[test]
    fn retry_asks_for_the_same_push_again() {
        let mut plain = blocked();
        retry(&mut plain);
        assert_eq!(running(&plain), Some("git push"));
        assert!(plain.history_prompt.is_none() && plain.push_blocked.is_none() && plain.error.is_none());

        let mut published = app();
        let _ = published.update(Message::Publish("upstream".into()));
        let _ = published.update(Message::PushFinished(published.active_key(), Err(refused())));
        retry(&mut published);
        assert_eq!(running(&published), Some("git push --set-upstream upstream HEAD"));

        let mut followed = app();
        let _ = followed.update(Message::Push);
        let elsewhere = DomainError::UpstreamHasAnotherName { branch: "fix".into(), remote: "origin".into(), upstream: "origin/main".into() };
        let _ = followed.update(Message::PushFinished(followed.active_key(), Err(elsewhere)));
        let _ = followed.update(Message::ConfirmPushUpstream);
        let _ = followed.update(Message::PushFinished(followed.active_key(), Err(refused())));
        assert_eq!(followed.history_prompt, Some(HistoryPrompt::PushBlocked));
        retry(&mut followed);
        assert_eq!(running(&followed), Some("git push origin HEAD:main"));
    }

    #[test]
    fn retry_is_held_when_the_branch_or_its_last_commit_changed() {
        let mut committed = blocked();
        on_branch(&mut committed, "fix", "def");
        retry(&mut committed);
        assert_eq!((running(&committed), committed.error.as_deref()), (None, Some(MOVED)));
        assert!(committed.history_prompt.is_none() && committed.push_blocked.is_none());

        let mut switched = blocked();
        on_branch(&mut switched, "other", "abc");
        retry(&mut switched);
        assert_eq!((running(&switched), switched.error.as_deref()), (None, Some(MOVED)));
    }

    #[test]
    fn retry_waits_while_git_is_busy_and_needs_its_dialog() {
        let mut busy = blocked();
        busy.session_mut().state.loading = true;
        retry(&mut busy);
        assert!(running(&busy).is_none());
        assert_eq!(busy.push_blocked.as_ref().and_then(|blocked| blocked.note.as_deref()), Some(BUSY));
        assert_eq!(busy.history_prompt, Some(HistoryPrompt::PushBlocked), "still open");

        let mut closed = blocked();
        let _ = closed.update(Message::CancelHistory);
        retry(&mut closed);
        assert!(running(&closed).is_none(), "a retry comes from the dialog's button only");
    }

    #[test]
    fn signing_in_again_or_closing_pushes_nothing() {
        let mut app = blocked();
        let _ = app.update(Message::PushBlocked(BlockedMessage::CopyFix));
        let _ = app.update(Message::PushBlocked(BlockedMessage::ToggleDetails));
        assert!(app.push_blocked.as_ref().is_some_and(|blocked| blocked.details));
        let _ = app.update(Message::PushBlocked(BlockedMessage::PageOpened(Err("no browser".into()))));
        assert_eq!(app.push_blocked.as_ref().and_then(|blocked| blocked.note.as_deref()), Some("no browser"));
        let _ = app.update(Message::CancelHistory);
        assert!(running(&app).is_none() && !app.session().state.loading);

        // The status bar opens it again while its error is the one shown.
        assert!(app.push_fix_offered());
        let _ = app.update(Message::PushBlocked(BlockedMessage::Show));
        assert_eq!(app.history_prompt, Some(HistoryPrompt::PushBlocked));
        let _ = app.update(Message::CancelHistory);
        let _ = app.update(Message::ClearError);
        assert!(app.push_blocked.is_none() && !app.push_fix_offered());
        let _ = app.update(Message::PushBlocked(BlockedMessage::Show));
        assert!(app.history_prompt.is_none());
    }

    #[test]
    fn a_refused_force_push_is_explained_without_a_retry() {
        let mut app = app();
        let _ = app.update(Message::ForcePushFinished(app.active_key(), Err(refused())));
        assert_eq!(app.history_prompt, Some(HistoryPrompt::PushBlocked));
        assert_eq!(app.push_blocked.as_ref().map(|blocked| blocked.again.clone()), Some(None));
        retry(&mut app);
        assert!(running(&app).is_none());
    }

    #[test]
    fn another_failed_push_is_shown_as_before() {
        let mut app = app();
        let _ = app.update(Message::Push);
        let words = " ! [rejected]        fix -> fix (non-fast-forward)".to_string();
        let _ = app.update(Message::PushFinished(app.active_key(), Err(DomainError::Unknown(words.clone()))));
        assert_eq!(app.error, Some(words));
        assert!(app.history_prompt.is_none() && app.push_blocked.is_none());
        assert!(app.session().pushing.is_none(), "the push is forgotten once it has ended");
    }

    #[test]
    fn each_sign_in_is_told_its_own_fix() {
        let told = |credential, source| {
            let mut app = app();
            let _ = app.update(Message::Push);
            let _ = app.update(Message::PushFinished(app.active_key(), Err(DomainError::WorkflowRefused(refusal(credential, source)))));
            let blocked = app.push_blocked.expect("kept");
            (blocked.fix_text(), blocked.command())
        };
        use CredentialKind::{GitHubApp, OAuthApp, PersonalAccessToken};
        use CredentialSource::{CredentialManager, GitHubCli, Unknown};
        let (gh, command) = told(OAuthApp, GitHubCli);
        assert!(gh.contains("GitHub CLI"));
        assert_eq!(command, Some("gh auth refresh -h github.com -s workflow"));
        let (manager, command) = told(OAuthApp, CredentialManager);
        assert!(manager.contains("Git Credential Manager") && command.is_none());
        let (token, command) = told(PersonalAccessToken, GitHubCli);
        assert!(token.contains("personal access token") && command.is_none());
        let (app_text, command) = told(GitHubApp, CredentialManager);
        assert!(app_text.contains("GitHub App") && command.is_none());
        let (unknown, command) = told(OAuthApp, Unknown);
        assert!(unknown.contains("suggests no fix") && command.is_none());
    }

    #[test]
    fn an_address_with_a_sign_in_is_never_shown() {
        let mut refusal = refusal(CredentialKind::OAuthApp, CredentialSource::GitHubCli);
        refusal.raw = format!("{RAW}\nTo https://ada:hunter2@github.com/acme/shop.git");
        let mut app = app();
        let _ = app.update(Message::Push);
        let _ = app.update(Message::PushFinished(app.active_key(), Err(DomainError::WorkflowRefused(refusal))));
        let shown = format!("{}{}", app.error.clone().unwrap_or_default(), app.push_blocked.as_ref().map(PushBlocked::raw).unwrap_or_default());
        assert!(!shown.contains("hunter2"), "{shown}");
    }
}
