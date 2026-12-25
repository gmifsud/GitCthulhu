//! git_cthulhu binary entry point.
//! Constructs adapters and injects them into the pure `gui_app` library.
//! This is the ONLY place in the application that imports `git_adapter` directly.

mod crash_report;
mod editor;
mod hosts;
mod kilo;
mod secrets;
mod startup;

/// The commit this was built on, from `build.rs`; none when it was built outside a git checkout.
const BUILD_COMMIT: Option<&str> = option_env!("GITCTHULHU_COMMIT");

use std::sync::{Arc, Mutex};

use config_adapter::{ConfyConfigStore, JsonlActivityStore};
use core_domain::ConfigStore;
use git_adapter::GitoxideAdapter;
use keyring_adapter::NativeKeyring;
use secrets::SecretsApart;
use startup::{launch_path, remember, remember_locked, save_window_settings};

/// Held around every load-modify-save of the settings file once the window runs: the opener, the
/// rememberer and the window's own save each load the file, change it and save it, and two of them
/// can run at once (a workspace pick that lands on a warm repository).
type SettingsLock = Arc<Mutex<()>>;

/// The settings file, with the Kilo key kept in the system's credential store instead.
type SettingsStore = SecretsApart<ConfyConfigStore, NativeKeyring>;

const APP_NAME: &str = "git_cthulhu";

fn repository_exists(path: &str) -> bool {
    GitoxideAdapter::discover(path).is_ok()
}

fn initialiser() -> gui_app::RepositoryInitialiser {
    Arc::new(GitoxideAdapter::init)
}

fn cloner() -> gui_app::RepositoryCloner {
    Arc::new(GitoxideAdapter::clone_with_progress)
}

/// Opens a linked worktree into a tab. Deliberately takes no store: a tab must never
/// overwrite last_repo_path, which stays the repository the user chose with Open….
fn worktree_opener() -> gui_app::WorktreeOpener {
    Arc::new(|path| Ok(Arc::new(GitoxideAdapter::discover(path)?)))
}

fn opener(store: Arc<SettingsStore>, lock: SettingsLock) -> gui_app::RepositoryOpener {
    Arc::new(move |path| {
        // Validate first: a folder that is not a repository must not become the one
        // reopened at launch, nor join the recent list.
        let adapter = GitoxideAdapter::discover(path)?;
        remember_locked(store.as_ref(), &lock, path);
        Ok(Arc::new(adapter))
    })
}

/// Stores a repository the window came back to without opening it again, as the opener
/// does on every full open: it is the one reopened at launch.
fn rememberer(store: Arc<SettingsStore>, lock: SettingsLock) -> gui_app::RepositoryRememberer {
    Arc::new(move |path| remember_locked(store.as_ref(), &lock, path))
}

/// Write only what the window may change, so a remembered path saved by [`remember`] stays put.
fn save_appearance(store: Arc<SettingsStore>, lock: SettingsLock) -> gui_app::SettingsSaver {
    Arc::new(move |incoming| save_window_settings(store.as_ref(), &lock, incoming))
}

fn main() -> iced::Result {
    gui_app::built_on(BUILD_COMMIT);
    crash_report::install(APP_NAME);
    let store = Arc::new(SecretsApart::new(ConfyConfigStore::new(APP_NAME), NativeKeyring::new(APP_NAME)));
    let settings_lock: SettingsLock = Arc::new(Mutex::new(()));
    let open = opener(Arc::clone(&store), Arc::clone(&settings_lock));
    let open_worktree = worktree_opener();
    let initialise = initialiser();
    let clone_repository = cloner();
    let save_settings = save_appearance(Arc::clone(&store), Arc::clone(&settings_lock));
    let remember_repository = rememberer(Arc::clone(&store), Arc::clone(&settings_lock));
    let list_models = kilo::lister();
    let suggest_commit = kilo::suggester();
    let activity = activity_keeper();
    let diff_window: gui_app::DiffWindowKeeper = Arc::new(git_adapter::diff_window_launcher());
    let outgoing_window: gui_app::OutgoingWindowKeeper = Arc::new(git_adapter::outgoing_window_launcher());
    let outgoing_opener: gui_app::OutgoingOpenerKeeper = Arc::new(git_adapter::outgoing_opener());
    let editor: gui_app::EditorKeeper = Arc::new(editor::ProcessEditor);
    let hosts: gui_app::HostsKeeper = Arc::new(hosts::ProcessHosts);
    let glancer: gui_app::GlanceKeeper = Arc::new(git_adapter::repository_glancer());
    let git_programs: gui_app::GitProgramKeeper = Arc::new(git_adapter::ChosenGit);
    let argument = std::env::args().nth(1);
    if let Some(path) = argument.as_deref() {
        remember(store.as_ref(), path);
    }
    let settings = store.load_settings().unwrap_or_default();
    // Before any repository is opened: opening one may run git.
    git_adapter::use_git_at_start(&settings.git_program);
    match launch_path(argument.as_deref(), &settings, repository_exists) {
        Some(path) => gui_app::run(
            Box::new(GitoxideAdapter::new(&path)),
            path,
            open,
            open_worktree,
            initialise,
            clone_repository,
            settings,
            save_settings,
            remember_repository,
            list_models,
            suggest_commit,
            activity,
            diff_window,
            outgoing_window,
            outgoing_opener,
            editor,
            glancer,
            git_programs,
            hosts,
        ),
        None => gui_app::run_welcome(
            open,
            open_worktree,
            initialise,
            clone_repository,
            settings,
            save_settings,
            remember_repository,
            list_models,
            suggest_commit,
            activity,
            diff_window,
            outgoing_window,
            outgoing_opener,
            editor,
            glancer,
            git_programs,
            hosts,
        ),
    }
}

/// Each repository's activity log, beside the settings file. If the config folder cannot be
/// found the log goes to the temp folder: it is a convenience, never a reason not to start.
fn activity_keeper() -> gui_app::ActivityKeeper {
    match JsonlActivityStore::new(APP_NAME) {
        Ok(store) => Arc::new(store),
        Err(_) => Arc::new(JsonlActivityStore::in_folder(
            std::env::temp_dir().join("gitcthulhu-activity"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fails when a build keeps the commit of an earlier one.
    #[test]
    fn the_build_names_the_commit_checked_out() {
        let head = std::process::Command::new("git").args(["rev-parse", "--short", "HEAD"]).output().expect("git runs");
        assert!(head.status.success(), "{}", String::from_utf8_lossy(&head.stderr));
        assert_eq!(BUILD_COMMIT, Some(String::from_utf8_lossy(&head.stdout).trim()));
    }
}
