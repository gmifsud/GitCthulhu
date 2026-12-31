//! gui_app — iced interface.
//! Adapters are wired by the `app` crate. This crate does not name them.

mod code_colours;
mod actions;
mod activity;
mod app;
mod appearance;
mod changes;
mod commit_graph;
mod commit_marks;
mod commit_span;
mod clone_source;
mod code_themes;
mod commit_panel;
mod compare;
mod context_menu;
mod custom_actions;
mod blame;
mod branch_removal;
mod tidy;
mod file_history;
mod history_index;
mod git_choice;
mod git_error;
mod bisect;
mod gitflow;
mod lfs;
mod icons;
mod init_dialog;
mod dates;
#[cfg(feature = "design-export")]
pub mod design_export;
mod diff_folds;
mod dock_drag;
mod dock_tools;
mod diff_select;
mod diff_window;
mod diff_view;
mod jobs;
mod keyboard_settings;
mod layout;
mod log_filter;
mod new_worktree;
mod opening;
mod outgoing_window;
mod palette;
mod perf;
mod pointer;
mod reachability;
mod repository_settings;
mod ref_tree;
mod publishing;
mod push_blocked;
mod ref_admin;
mod ref_pills;
mod selection;
mod session;
mod settings_panel;
mod sidebar;
mod suggestion;
mod terminal;
mod system_theme;
mod theme;
mod themes;
mod text_measure;
mod text_select;
mod tracking;
mod view;
mod wip;
mod window_place;
mod worktree_ink;
mod worktree_removal;

pub use opening::redact as redact_credentials;
pub use opening::{built_on, version};
pub use suggestion::{SuggestionFile, SuggestionRequest};
pub use terminal::{CommitSuggestion, ModelList, ProviderExchange};

use std::sync::Arc;

use app::{GitApp, Message};
use core_domain::{AppSettings, DomainError, GitRepository};
use iced::Task;

/// Opens a repository path into the port the window already speaks.
/// Implemented by the composition root so this crate never names an adapter.
pub type RepositoryOpener =
    Arc<dyn Fn(&str) -> Result<Arc<dyn GitRepository + Send + Sync>, DomainError> + Send + Sync>;

/// Opens a linked worktree into a tab. Unlike [`RepositoryOpener`] it must not remember the path:
/// `last_repo_path` stays the repository the user chose with Open….
pub type WorktreeOpener =
    Arc<dyn Fn(&str) -> Result<Arc<dyn GitRepository + Send + Sync>, DomainError> + Send + Sync>;

/// `git init` in a folder. The window opens the path afterwards through [`RepositoryOpener`].
pub type RepositoryInitialiser = Arc<dyn Fn(&str) -> Result<(), DomainError> + Send + Sync>;

/// `git clone` of a URL into a new directory under the parent. Returns that directory.
/// Clones a repository, handing each of git's progress lines to the callback, and stops when
/// the flag is set. Returns the new folder. Built by the composition root.
pub type RepositoryCloner = Arc<
    dyn Fn(&core_domain::CloneRequest, &mut dyn FnMut(&str), &std::sync::atomic::AtomicBool) -> Result<String, DomainError>
        + Send
        + Sync,
>;

/// Persists Appearance and the Kilo token and model. The window never sees the config store.
/// The composition root merges those fields into the settings already on disk.
pub type SettingsSaver = Arc<dyn Fn(AppSettings) + Send + Sync>;

/// Stores a repository as the one reopened at launch, as [`RepositoryOpener`] does on every
/// full open. The window calls it when it comes back to a repository without opening it again.
/// The window never sees the config store.
pub type RepositoryRememberer = Arc<dyn Fn(&str) + Send + Sync>;

/// Keeps each repository's activity log between runs. Built by the composition root.
pub type ActivityKeeper = Arc<dyn core_domain::ActivityStore + Send + Sync>;

/// Finds and starts the Diff window (Cthulhu Resolve). Built by the composition root.
pub type DiffWindowKeeper = Arc<dyn core_domain::DiffWindowLauncher>;

/// Finds and starts the Outgoing window (Cthulhu Resolve). Built by the composition root.
pub type OutgoingWindowKeeper = Arc<dyn core_domain::OutgoingWindowLauncher>;

/// Opens the Outgoing window's reads for the worktree at a path. Built by the composition root,
/// so this crate never names an adapter.
pub type OutgoingOpenerKeeper = Arc<dyn core_domain::OutgoingOpener>;

/// Starts the user's editor, for Jump to Source. Built by the composition root.
pub type EditorKeeper = Arc<dyn core_domain::EditorLauncher>;

/// Makes a repository on a host and opens a host's page. Built by the composition root.
pub type HostsKeeper = Arc<dyn core_domain::RepositoryHosts>;

/// Reads the branch and worktrees of repositories that are not open. Built by the composition root.
pub type GlanceKeeper = Arc<dyn core_domain::RepositoryGlancer>;

/// The git that is run, and the others here. Built by the composition root.
pub type GitProgramKeeper = Arc<dyn core_domain::GitPrograms>;

/// Model ids from the gateway, with the reply that produced them.
/// The argument is the saved token, which may be empty.
pub type ModelLister = Arc<dyn Fn(String) -> ModelList + Send + Sync>;

/// A commit message for what Commit would commit, with the provider reply.
/// Arguments are the token, the model id, and the request (files, capped diff, recent subjects).
pub type CommitSuggester = Arc<dyn Fn(String, String, SuggestionRequest) -> CommitSuggestion + Send + Sync>;

/// Run with a live repository adapter. The repository loads as soon as the window opens.
#[allow(clippy::too_many_arguments)]
pub fn run(
    repo: Box<dyn GitRepository + Send + Sync>,
    repository_path: String,
    open: RepositoryOpener,
    open_worktree: WorktreeOpener,
    initialise: RepositoryInitialiser,
    clone_repository: RepositoryCloner,
    settings: AppSettings,
    save_settings: SettingsSaver,
    remember_repository: RepositoryRememberer,
    list_models: ModelLister,
    suggest_commit: CommitSuggester,
    activity: ActivityKeeper,
    diff_window: DiffWindowKeeper,
    outgoing_window: OutgoingWindowKeeper,
    outgoing_opener: OutgoingOpenerKeeper,
    editor: EditorKeeper,
    glancer: GlanceKeeper,
    git_programs: GitProgramKeeper,
    hosts: HostsKeeper,
) -> iced::Result {
    perf::mark("startup", format_args!("run {repository_path}"));
    iced::application(GitApp::window_title, perf::update, perf::view)
        .theme(GitApp::iced_theme)
        .window(repository_window())
        // The app saves where the window is, then exits: `Message::WindowCloseRequested`.
        .exit_on_close_request(false)
        .subscription(GitApp::subscription)
        .font(icons::FONT_BYTES)
        .run_with(move || {
            let mut app = GitApp::with_repo_opener(
                Arc::from(repo),
                Some(repository_path),
                Arc::clone(&open),
                Arc::clone(&open_worktree),
                Arc::clone(&initialise),
                Arc::clone(&clone_repository),
                settings.clone(),
                Arc::clone(&save_settings),
            );
            app.list_models = Arc::clone(&list_models);
            app.remember_repository = Arc::clone(&remember_repository);
            app.suggest_commit = Arc::clone(&suggest_commit);
            app.activity_store = Arc::clone(&activity);
            app.editor = Arc::clone(&editor);
            app.hosts = Arc::clone(&hosts);
            app.glancer = Arc::clone(&glancer);
            app.git_programs = Arc::clone(&git_programs);
            app.set_diff_window_launcher(Arc::clone(&diff_window));
            app.set_outgoing_window(Arc::clone(&outgoing_window), Arc::clone(&outgoing_opener));
            let diff_window = app.start_saved_diff_window();
            (app, Task::batch([Task::done(Message::LaunchLoad), diff_window, Task::done(Message::GlanceSidebar)]))
        })
}

/// Run on the welcome screen. Open Repository uses `open` after the folder dialog.
#[allow(clippy::too_many_arguments)]
pub fn run_welcome(
    open: RepositoryOpener,
    open_worktree: WorktreeOpener,
    initialise: RepositoryInitialiser,
    clone_repository: RepositoryCloner,
    settings: AppSettings,
    save_settings: SettingsSaver,
    remember_repository: RepositoryRememberer,
    list_models: ModelLister,
    suggest_commit: CommitSuggester,
    activity: ActivityKeeper,
    diff_window: DiffWindowKeeper,
    outgoing_window: OutgoingWindowKeeper,
    outgoing_opener: OutgoingOpenerKeeper,
    editor: EditorKeeper,
    glancer: GlanceKeeper,
    git_programs: GitProgramKeeper,
    hosts: HostsKeeper,
) -> iced::Result {
    perf::mark("startup", "welcome");
    iced::application(GitApp::window_title, perf::update, perf::view)
        .theme(GitApp::iced_theme)
        .window(repository_window())
        // The app saves where the window is, then exits: `Message::WindowCloseRequested`.
        .exit_on_close_request(false)
        .subscription(GitApp::subscription)
        .font(icons::FONT_BYTES)
        .run_with(move || {
            let mut app = GitApp::welcome_with(
                open,
                open_worktree,
                initialise,
                clone_repository,
                settings,
                save_settings,
            );
            app.list_models = list_models;
            app.remember_repository = remember_repository;
            app.suggest_commit = suggest_commit;
            app.activity_store = activity;
            app.editor = editor;
            app.hosts = hosts;
            app.glancer = glancer;
            app.git_programs = git_programs;
            // A saved window waits for the first repository: see `start_saved_diff_window`.
            app.set_diff_window_launcher(diff_window);
            app.set_outgoing_window(outgoing_window, outgoing_opener);
            (app, Task::done(Message::GlanceSidebar))
        })
}

fn repository_window() -> iced::window::Settings {
    iced::window::Settings {
        size: iced::Size::new(1280.0, 800.0),
        icon: window_icon(),
        ..Default::default()
    }
}

fn window_icon() -> Option<iced::window::Icon> {
    let rgba = include_bytes!("../assets/icon-64.rgba");
    iced::window::icon::from_rgba(rgba.to_vec(), 64, 64).ok()
}
