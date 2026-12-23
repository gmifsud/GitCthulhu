//! Settings → This repository: what the repository in front does its own way.
//!
//! Name, email, signing and line endings are git's own configuration, read when Settings opens and
//! written as they are chosen. Pull and prune are the app's, in `AppSettings`.

use crate::app::{GitApp, Message};
use crate::jobs::{error_message, in_background, SharedRepository};
use core_domain::{DomainError, GitBehaviour, RepositoryConfig, RepositoryKey};
use iced::Task;

const INTERRUPTED: &str = "git's configuration was interrupted";

/// The repository Settings shows, and its part of git's configuration.
pub(crate) struct RepositorySettings {
    pub root: String,
    /// `None` until it has been read.
    pub config: Option<RepositoryConfig>,
    pub error: Option<String>,
    /// What is typed and not written yet.
    drafts: Vec<(RepositoryKey, String)>,
    repo: SharedRepository,
}

impl RepositorySettings {
    /// What a text box shows: what is being typed in it, else the repository's own value.
    pub(crate) fn text(&self, key: RepositoryKey) -> &str {
        let typed = self.drafts.iter().find(|(typed, _)| *typed == key).map(|(_, text)| text.as_str());
        typed.or_else(|| self.config.as_ref()?[key].own.as_deref()).unwrap_or_default()
    }

    /// Write `changes`, showing them at once, then read again what holds.
    fn write(&mut self, changes: Vec<(RepositoryKey, Option<String>)>) -> Task<Message> {
        let Some(config) = &mut self.config else {
            return Task::none();
        };
        let changes: Vec<_> = changes.into_iter().filter(|(key, value)| config[*key].own != *value).collect();
        if changes.is_empty() {
            return Task::none();
        }
        for (key, value) in &changes {
            config[*key].own.clone_from(value);
        }
        let line_ends = changes.iter().any(|(key, _)| *key == RepositoryKey::LineEndings);
        let (repo, root) = (self.repo.clone(), self.root.clone());
        let written = in_background(
            move || {
                let result = changes.iter().try_for_each(|(key, value)| repo.set_repository_config(*key, value.as_deref()));
                // Read whatever happened: the page must not show what git refused.
                (result.err(), repo.repository_config())
            },
            || (None, Err(DomainError::Unknown(INTERRUPTED.to_string()))),
        );
        Task::perform(written, move |(refused, config)| Message::RepositoryConfigRead {
            root: root.clone(),
            refused: refused.as_ref().map(error_message),
            config,
            line_ends,
        })
    }

    fn write_drafts(&mut self) -> Task<Message> {
        if self.config.is_none() {
            return Task::none();
        }
        let typed = std::mem::take(&mut self.drafts);
        // An empty box is as everywhere.
        self.write(typed.into_iter().map(|(key, text)| (key, Some(text.trim().to_string()).filter(|text| !text.is_empty()))).collect())
    }
}

impl GitApp {
    /// How git runs in the repository in front.
    pub(crate) fn git_here(&self) -> GitBehaviour {
        self.repository_root().map_or(self.settings.git, |root| self.settings.git_in(&root))
    }

    /// Keep the page on the repository in front while Settings is open, and write what was typed
    /// when it goes to another or closes.
    pub(crate) fn follow_repository_in_settings(&mut self) -> Task<Message> {
        let root = self.repository_root().filter(|_| self.settings_panel.open);
        if self.repository_settings.as_ref().map(|shown| &shown.root) == root.as_ref() {
            return Task::none();
        }
        let typed = self.write_repository_drafts();
        self.repository_settings = None;
        let (Some(root), Some(session)) = (root, self.active_session()) else {
            return typed;
        };
        let repo = session.adapter.clone();
        self.repository_settings =
            Some(RepositorySettings { root: root.clone(), config: None, error: None, drafts: Vec::new(), repo: repo.clone() });
        let read = in_background(
            move || repo.repository_config(),
            || Err(DomainError::Unknown(INTERRUPTED.to_string())),
        );
        let read = Task::perform(read, move |config| Message::RepositoryConfigRead {
            root: root.clone(),
            refused: None,
            config,
            line_ends: false,
        });
        Task::batch([typed, read])
    }

    pub(crate) fn write_repository_drafts(&mut self) -> Task<Message> {
        self.repository_settings.as_mut().map_or_else(Task::none, RepositorySettings::write_drafts)
    }

    pub(crate) fn type_repository_setting(&mut self, key: RepositoryKey, text: String) {
        if let Some(shown) = &mut self.repository_settings {
            shown.drafts.retain(|(typed, _)| *typed != key);
            shown.drafts.push((key, text));
        }
    }

    pub(crate) fn choose_repository_setting(&mut self, key: RepositoryKey, value: Option<String>) -> Task<Message> {
        self.repository_settings.as_mut().map_or_else(Task::none, |shown| shown.write(vec![(key, value)]))
    }

    pub(crate) fn repository_config_read(
        &mut self,
        root: &str,
        refused: Option<String>,
        config: Result<RepositoryConfig, DomainError>,
        line_ends: bool,
    ) -> Task<Message> {
        match self.repository_settings.as_mut().filter(|shown| shown.root == root) {
            Some(shown) => {
                shown.error = refused.or_else(|| config.as_ref().err().map(error_message));
                if let Ok(config) = config {
                    shown.config = Some(config);
                }
            }
            // The page has gone on: a refusal is said where every other one is.
            None => self.error = refused.or(self.error.take()),
        }
        // Which files count as changed depends on it.
        if line_ends && self.repository_root().as_deref() == Some(root) {
            return self.begin_refresh(false);
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::{PullMode, RepositoryChoices};
    use std::sync::Arc;
    use test_support::FakeGitRepository;

    /// Send `message`, then wait for git's configuration to be read again. Only for that: the rest
    /// of a task may be for a window, which is not here to answer.
    fn run(app: &mut GitApp, message: Message) {
        use iced::futures::StreamExt;
        let mut stream = iced_runtime::task::into_stream(app.update(message)).expect("a task");
        let read = iced::futures::executor::block_on(async {
            while let Some(action) = stream.next().await {
                if let iced_runtime::Action::Output(message @ Message::RepositoryConfigRead { .. }) = action {
                    return Some(message);
                }
            }
            None
        });
        let _ = app.update(read.expect("the configuration is read"));
    }

    fn open() -> (GitApp, Arc<FakeGitRepository>) {
        let repo = Arc::new(FakeGitRepository::ok());
        repo.config.lock().expect("unpoisoned")[RepositoryKey::Name].elsewhere = Some("Everywhere".into());
        let mut app = GitApp::with_repo(repo.clone());
        app.session_mut().state.loading = false;
        run(&mut app, Message::OpenSettings);
        (app, repo)
    }

    fn own(repo: &FakeGitRepository, key: RepositoryKey) -> Option<String> {
        repo.config.lock().expect("unpoisoned")[key].own.clone()
    }

    fn shown(app: &GitApp) -> &RepositorySettings {
        app.repository_settings.as_ref().expect("a repository on the page")
    }

    #[test]
    fn a_name_is_written_when_it_is_done_not_while_it_is_typed() {
        let (mut app, repo) = open();
        let config = shown(&app).config.as_ref().expect("read when Settings opened");
        assert_eq!(config[RepositoryKey::Name].elsewhere.as_deref(), Some("Everywhere"));

        let _ = app.update(Message::RepositorySettingTyped(RepositoryKey::Name, "He".into()));
        let _ = app.update(Message::RepositorySettingTyped(RepositoryKey::Name, "Here ".into()));
        assert_eq!((shown(&app).text(RepositoryKey::Name), own(&repo, RepositoryKey::Name)), ("Here ", None));
        run(&mut app, Message::RepositorySettingsDone);
        assert_eq!((shown(&app).text(RepositoryKey::Name), own(&repo, RepositoryKey::Name)), ("Here", Some("Here".into())));

        let _ = app.update(Message::RepositorySettingTyped(RepositoryKey::Name, " ".into()));
        run(&mut app, Message::CloseSettings);
        assert_eq!(own(&repo, RepositoryKey::Name), None, "empty is as everywhere, and closing writes it");
        assert!(app.repository_settings.is_none());
    }

    #[test]
    fn a_choice_is_written_at_once_and_what_git_refuses_is_not_shown() {
        let (mut app, repo) = open();
        let sign = |value: Option<&str>| Message::RepositorySettingChosen(RepositoryKey::SignCommits, value.map(str::to_string));
        run(&mut app, sign(Some("true")));
        assert_eq!(own(&repo, RepositoryKey::SignCommits).as_deref(), Some("true"));
        *repo.config_refusal.lock().expect("unpoisoned") = Some("could not lock config file".into());
        run(&mut app, sign(None));
        assert_eq!(shown(&app).config.as_ref().expect("read")[RepositoryKey::SignCommits].own.as_deref(), Some("true"));
        assert_eq!(shown(&app).error.as_deref(), Some("could not lock config file"));
    }

    #[test]
    fn new_line_endings_read_the_changed_files_again() {
        let (mut app, _repo) = open();
        run(&mut app, Message::RepositorySettingChosen(RepositoryKey::SignCommits, Some("true".into())));
        assert!(!app.session().state.loading);
        run(&mut app, Message::RepositorySettingChosen(RepositoryKey::LineEndings, Some("input".into())));
        assert!(app.session().state.loading);
    }

    #[test]
    fn pull_and_fetch_go_the_repositorys_own_way() {
        let (mut app, _repo) = open();
        let root = app.repository_root().expect("open");
        let own = RepositoryChoices { repository: root.clone(), pull_mode: Some(PullMode::Rebase), fetch_prune: Some(true) };
        let _ = app.update(Message::RepositoryChoicesChosen(own));
        let _ = app.update(Message::Pull);
        assert_eq!(app.activity.running().expect("logged").record.command, crate::activity::pull_command(PullMode::Rebase));

        let (mut app, _repo) = open();
        let own = RepositoryChoices { repository: root, pull_mode: None, fetch_prune: Some(true) };
        let _ = app.update(Message::RepositoryChoicesChosen(own));
        let _ = app.update(Message::Fetch);
        assert_eq!(app.activity.running().expect("logged").record.command, "git fetch --prune");
    }
}
