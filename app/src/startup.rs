//! Choose which repository the process opens, and remember that choice.
//! The window never sees the config store.

use std::sync::{Mutex, PoisonError};

use core_domain::{AppSettings, ConfigStore};

/// Argument wins. Otherwise the remembered path, when `is_repository` accepts it.
pub fn launch_path(
    argument: Option<&str>,
    settings: &AppSettings,
    is_repository: impl Fn(&str) -> bool,
) -> Option<String> {
    if let Some(path) = argument {
        return Some(path.to_string());
    }
    let path = settings.last_repo_path.as_deref()?;
    if path.trim().is_empty() || !is_repository(path) {
        None
    } else {
        Some(path.to_string())
    }
}

/// Store `path` as the last repository and add it to the end of the recent list when it is
/// not there yet. A listed repository keeps its place.
/// A failed load or save leaves the file unchanged apart from what the store itself
/// already wrote, and never blocks opening. Nothing is written when neither changed.
pub fn remember(store: &impl ConfigStore, path: &str) {
    let Ok(mut settings) = store.load_settings() else {
        return;
    };
    let recent_changed = settings.remember_recent(path);
    if settings.last_repo_path.as_deref() == Some(path) && !recent_changed {
        return;
    }
    settings.last_repo_path = Some(path.to_string());
    let _ = store.save_settings(&settings);
}

/// [`remember`], holding `lock` from the load to the save: the settings file has more than one
/// writer, and each loads it, changes it and saves it. Without the one lock a workspace pick that
/// lands on a warm repository saves the window's settings and the remembered path at once, and
/// either change can be lost on disk.
pub fn remember_locked(store: &impl ConfigStore, lock: &Mutex<()>, path: &str) {
    let _held = lock.lock().unwrap_or_else(PoisonError::into_inner);
    remember(store, path);
}

/// The window's save: what it may change, folded into the settings on disk, holding `lock` from
/// the load to the save (see [`remember_locked`]).
pub fn save_window_settings(store: &impl ConfigStore, lock: &Mutex<()>, incoming: AppSettings) {
    let _held = lock.lock().unwrap_or_else(PoisonError::into_inner);
    let Ok(mut stored) = store.load_settings() else {
        return;
    };
    merge_window_settings(&mut stored, incoming);
    let _ = store.save_settings(&stored);
}

/// Fold what the window may change into the settings on disk. Everything else on disk stays,
/// so the remembered path written by [`remember`] is never overwritten by a stale window copy.
///
/// The window's recent list wins, so a repository forgotten in the Repositories column stays
/// forgotten. The window adds every repository it opens to its own copy, so that copy is never
/// behind the disk for longer than one open; the next save writes it whole again.
pub fn merge_window_settings(stored: &mut AppSettings, incoming: AppSettings) {
    stored.ui_font = incoming.ui_font;
    stored.text_font = incoming.text_font;
    stored.code_font = incoming.code_font;
    stored.graph_font = incoming.graph_font;
    stored.terminal_font = incoming.terminal_font;
    stored.ui_size = incoming.ui_size;
    stored.text_size = incoming.text_size;
    stored.code_size = incoming.code_size;
    stored.graph_size = incoming.graph_size;
    stored.terminal_size = incoming.terminal_size;
    stored.agent_token = incoming.agent_token;
    stored.agent_model = incoming.agent_model;
    stored.worktree_tab_retention = incoming.worktree_tab_retention;
    stored.header_mark = incoming.header_mark;
    stored.repositories_pinned = incoming.repositories_pinned;
    stored.recent_repositories = incoming.recent_repositories;
    stored.workspace_tabs = incoming.workspace_tabs;
    stored.show_untracked = incoming.show_untracked;
    stored.change_checkboxes = incoming.change_checkboxes;
    stored.history_cards = incoming.history_cards;
    stored.history_incoming = incoming.history_incoming;
    stored.sync_dock = incoming.sync_dock;
    stored.change_folds = incoming.change_folds;
    stored.history_columns = incoming.history_columns;
    stored.inspector_open = incoming.inspector_open;
    stored.window_layout = incoming.window_layout;
    stored.window_placement = incoming.window_placement;
    stored.git = incoming.git;
    stored.diff_window_font_size = incoming.diff_window_font_size;
    stored.editor_command = incoming.editor_command;
    stored.dates = incoming.dates;
    stored.look = incoming.look;
    stored.diffs = incoming.diffs;
    stored.summary_guide = incoming.summary_guide;
    stored.terminal_command = incoming.terminal_command;
    stored.clone_folder = incoming.clone_folder;
    stored.git_program = incoming.git_program;
    stored.repository_choices = incoming.repository_choices;
    stored.sidebar = incoming.sidebar;
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::DomainError;
    use std::sync::Mutex;

    struct MemoryStore {
        loaded: Mutex<Result<AppSettings, DomainError>>,
        saved: Mutex<Option<AppSettings>>,
        saves: Mutex<u32>,
        /// How long a load takes after it has read: a slow disk, so two writers overlap.
        slow: std::time::Duration,
    }

    impl MemoryStore {
        fn holding(settings: AppSettings) -> Self {
            Self {
                loaded: Mutex::new(Ok(settings)),
                saved: Mutex::new(None),
                saves: Mutex::new(0),
                slow: std::time::Duration::ZERO,
            }
        }

        fn broken() -> Self {
            Self {
                loaded: Mutex::new(Err(DomainError::Unknown("unreadable".into()))),
                ..Self::holding(AppSettings::default())
            }
        }

        /// A store whose every load takes `slow` once it has read the file.
        fn slow(settings: AppSettings, slow: std::time::Duration) -> Self {
            Self { slow, ..Self::holding(settings) }
        }

        /// What a load would read now.
        fn on_disk(&self) -> AppSettings {
            self.loaded.lock().expect("settings lock").clone().expect("readable")
        }
    }

    impl ConfigStore for MemoryStore {
        fn load_settings(&self) -> Result<AppSettings, DomainError> {
            let read = self.loaded.lock().expect("settings lock").clone();
            std::thread::sleep(self.slow);
            read
        }

        /// The next load reads what was saved, as from a file.
        fn save_settings(&self, settings: &AppSettings) -> Result<(), DomainError> {
            *self.saves.lock().expect("save count") += 1;
            *self.saved.lock().expect("saved settings") = Some(settings.clone());
            *self.loaded.lock().expect("settings lock") = Ok(settings.clone());
            Ok(())
        }

        fn watch_settings<F>(&self, _callback: F) -> Result<(), DomainError>
        where
            F: Fn(AppSettings) + Send + 'static,
        {
            Ok(())
        }
    }

    fn settings_with(path: Option<&str>) -> AppSettings {
        AppSettings {
            theme: "DeepFocus".to_string(),
            repository_shortcuts: vec!["one".to_string()],
            keys: Default::default(),
            last_repo_path: path.map(str::to_string),
            ui_font: AppSettings::DEFAULT_UI_FONT.to_string(),
            text_font: String::new(),
            code_font: String::new(),
            graph_font: String::new(),
            terminal_font: String::new(),
            ui_size: AppSettings::DEFAULT_UI_SIZE,
            text_size: None,
            code_size: None,
            graph_size: None,
            terminal_size: None,
            agent_token: String::new(),
            agent_model: AppSettings::DEFAULT_AGENT_MODEL.to_string(),
            worktree_tab_retention: Default::default(),
            recent_repositories: path.map(str::to_string).into_iter().collect(),
            header_mark: Default::default(),
            repositories_pinned: true,
            workspace_tabs: Vec::new(),
            show_untracked: true,
            change_checkboxes: true,
            history_cards: false,
            history_incoming: true,
            sync_dock: core_domain::DockPlace::Bar,
            custom_actions: Vec::new(),
            change_folds: core_domain::ChangeFolds::default(),
            window_placement: None,
            window_layout: Default::default(),
            inspector_open: true,
            details_folded: false,
            history_columns: Default::default(),
            git: Default::default(),
            diff_window_font_size: AppSettings::DEFAULT_DIFF_WINDOW_FONT_SIZE,
            editor_command: String::new(),
            dates: Default::default(),
            look: Default::default(),
            diffs: Default::default(),
            summary_guide: AppSettings::default().summary_guide,
            terminal_command: String::new(),
            clone_folder: String::new(),
            git_program: String::new(),
            repository_choices: Vec::new(),
            sidebar: Default::default(),
        }
    }

    #[test]
    fn a_window_save_keeps_the_remembered_path_and_takes_the_window_choices() {
        let mut stored = settings_with(Some(r"D:\last"));
        stored.recent_repositories = vec![r"D:\last".to_string(), r"D:\gone".to_string()];
        let mut incoming = settings_with(Some(r"D:\stale"));
        incoming.ui_size = AppSettings::MAX_UI_SIZE;
        incoming.header_mark = core_domain::HeaderMark::Prompt;
        incoming.repositories_pinned = false;
        incoming.recent_repositories = vec![r"D:\last".to_string()];
        incoming.theme = "Ignored".to_string();
        incoming.show_untracked = false;
        incoming.change_checkboxes = false;
        incoming.history_cards = true;
        incoming.history_incoming = false;
        incoming.sync_dock = core_domain::DockPlace::Hidden;
        incoming.change_folds.staged = true;
        incoming.history_columns.date = Some(90);
        incoming.inspector_open = false;
        incoming.window_layout.explorer_px = Some(333);
        incoming.window_layout.diff_window = true;
        incoming.window_placement =
            Some(core_domain::WindowPlacement { x: 1, y: 2, width: 800, height: 600, maximised: true });
        incoming.git.pull_mode = core_domain::PullMode::Rebase;
        incoming.git.auto_fetch_minutes = 5;
        incoming.git.push_rewritten_without_asking = true;
        incoming.diff_window_font_size = 20;
        incoming.ui_font = "Arial".to_string();
        incoming.text_font = "Zed Mono".to_string();
        incoming.code_font = "Fira Code".to_string();
        incoming.graph_font = "Verdana".to_string();
        incoming.terminal_font = "Cascadia Code".to_string();
        incoming.editor_command = "zed {file}:{line}".to_string();
        (incoming.text_size, incoming.code_size) = (Some(9), Some(11));
        (incoming.graph_size, incoming.terminal_size) = (Some(13), Some(15));

        merge_window_settings(&mut stored, incoming);

        assert_eq!(stored.last_repo_path.as_deref(), Some(r"D:\last"));
        assert_eq!(stored.theme, "DeepFocus");
        assert_eq!(stored.ui_size, AppSettings::MAX_UI_SIZE);
        let fonts = (stored.ui_font.as_str(), stored.text_font.as_str(), stored.terminal_font.as_str());
        assert_eq!(fonts, ("Arial", "Zed Mono", "Cascadia Code"), "each font survives a restart");
        assert_eq!((stored.code_font.as_str(), stored.graph_font.as_str()), ("Fira Code", "Verdana"), "these too");
        let sizes = [stored.text_size, stored.code_size, stored.graph_size, stored.terminal_size];
        assert_eq!(sizes, [Some(9), Some(11), Some(13), Some(15)], "and each size");
        assert_eq!(stored.header_mark, core_domain::HeaderMark::Prompt);
        assert!(!stored.repositories_pinned);
        assert_eq!(stored.history_columns.date, Some(90));
        assert!(!stored.inspector_open);
        assert_eq!(stored.window_layout.explorer_px, Some(333));
        assert!(stored.window_layout.diff_window, "the Diff window choice is kept");
        assert!(stored.window_placement.is_some_and(|placement| placement.maximised));
        assert!(!stored.show_untracked, "hiding Unversioned Files is kept");
        assert!(!stored.change_checkboxes, "hiding the boxes is kept");
        assert!(stored.history_cards, "and the Cards view");
        assert!(!stored.history_incoming, "and incoming commits left out of the history");
        assert_eq!(stored.sync_dock, core_domain::DockPlace::Hidden, "and where the sync buttons are");
        assert!(stored.change_folds.staged, "and the folded sections of the changes list");
        assert_eq!(stored.git.pull_mode, core_domain::PullMode::Rebase, "Settings → Git is kept");
        assert_eq!(stored.git.auto_fetch_minutes, 5);
        assert!(stored.git.push_rewritten_without_asking);
        assert_eq!(stored.diff_window_font_size, 20, "the diff window's text size is kept");
        assert_eq!(stored.editor_command, "zed {file}:{line}", "the editor is kept");
        assert_eq!(stored.recent_repositories, vec![r"D:\last".to_string()]);
    }

    #[test]
    fn dates_diffs_folders_and_a_repositorys_own_way_reach_the_disk() {
        let mut stored = settings_with(None);
        let mut incoming = settings_with(None);
        incoming.dates.clock = core_domain::ClockChoice::AmPm;
        incoming.look.theme = core_domain::ThemeChoice::Slate;
        incoming.diffs.tab_width = 2;
        incoming.summary_guide = 0;
        incoming.terminal_command = "cmd".to_string();
        incoming.git_program = "git".to_string();
        incoming.clone_folder = r"D:\clones".to_string();
        incoming.set_repository_choices(core_domain::RepositoryChoices {
            repository: r"D:\last".to_string(),
            pull_mode: Some(core_domain::PullMode::Rebase),
            fetch_prune: None,
        });

        merge_window_settings(&mut stored, incoming.clone());

        assert_eq!(stored, incoming);
    }

    #[test]
    fn the_windows_sidebar_reaches_the_disk() {
        let mut stored = settings_with(Some(r"D:\last"));
        let mut incoming = settings_with(Some(r"D:\last"));
        incoming.sidebar.worktree_sort = core_domain::ListSort::Name;
        incoming.sidebar.pin(r"D:\last", r"D:\wt\x");
        incoming.sidebar.hide(r"D:\last", r"D:\wt\y");
        let set = incoming
            .sidebar
            .create_set("Work", core_domain::SetColour::Teal, core_domain::SetIcon::Star)
            .expect("name");
        assert!(incoming.sidebar.add_to_set(set, core_domain::WorkingSetItem::new(r"D:\last", r"D:\wt\x")));
        assert!(incoming.sidebar.pick_set(Some(set)));
        incoming.sidebar.group_by_kind_off = true;
        incoming.sidebar.choose_kind(r"D:\last", Some(core_domain::RepoKind::Tools));
        incoming.sidebar.toggle_kind_fold(core_domain::RepoKind::Vaults);
        incoming.sidebar.choose_org(r"D:\last", Some(Some("QWK".to_string())));
        incoming.sidebar.toggle_org_fold(core_domain::RepoKind::Backend, Some("QWK"));

        merge_window_settings(&mut stored, incoming.clone());

        assert_eq!(stored.sidebar, incoming.sidebar);
        assert!(stored.sidebar.group_by_kind_off, "the grouping switch is kept");
        assert_eq!(stored.sidebar.chosen_kind(r"D:\last"), Some(core_domain::RepoKind::Tools), "a chosen kind is kept");
        assert_eq!(stored.sidebar.folded_kinds, vec![core_domain::RepoKind::Vaults], "a folded kind is kept");
        assert_eq!(stored.sidebar.known_orgs(), vec!["QWK".to_string()], "a chosen organisation is kept");
        assert_eq!(stored.sidebar.folded_orgs.len(), 1, "a folded split group is kept");
    }

    /// A workspace pick that lands on a warm repository saves the window's settings and remembers
    /// the repository at the same moment, on two threads. Each loads, changes and saves the file:
    /// with the one lock neither change is lost.
    #[test]
    fn a_window_save_and_a_remembered_path_at_once_both_reach_the_disk() {
        use std::sync::{Arc, Barrier};
        let store = Arc::new(MemoryStore::slow(settings_with(Some(r"D:\old")), std::time::Duration::from_millis(60)));
        let lock = Arc::new(Mutex::new(()));
        let start = Arc::new(Barrier::new(2));
        let mut incoming = settings_with(Some(r"D:\old"));
        incoming.ui_size = AppSettings::MAX_UI_SIZE;
        incoming.sidebar.toggle_kind_fold(core_domain::RepoKind::Vaults);

        let remembering = {
            let (store, lock, start) = (Arc::clone(&store), Arc::clone(&lock), Arc::clone(&start));
            std::thread::spawn(move || {
                start.wait();
                remember_locked(store.as_ref(), &lock, r"D:\new");
            })
        };
        let saving = {
            let (store, lock, start) = (Arc::clone(&store), Arc::clone(&lock), Arc::clone(&start));
            std::thread::spawn(move || {
                start.wait();
                save_window_settings(store.as_ref(), &lock, incoming);
            })
        };
        remembering.join().expect("remembered");
        saving.join().expect("saved");

        let disk = store.on_disk();
        assert_eq!(disk.last_repo_path.as_deref(), Some(r"D:\new"), "the remembered repository is kept");
        assert_eq!(disk.ui_size, AppSettings::MAX_UI_SIZE, "the window's settings are kept");
        assert_eq!(disk.sidebar.folded_kinds, vec![core_domain::RepoKind::Vaults], "and its sidebar");
    }

    #[test]
    fn an_argument_wins_over_the_remembered_path() {
        let settings = settings_with(Some(r"D:\saved"));
        let path = launch_path(Some(r"D:\argv"), &settings, |_| panic!("should not probe"));
        assert_eq!(path.as_deref(), Some(r"D:\argv"));
    }

    #[test]
    fn no_argument_opens_the_remembered_repository() {
        let settings = settings_with(Some(r"D:\saved"));
        let path = launch_path(None, &settings, |path| path == r"D:\saved");
        assert_eq!(path.as_deref(), Some(r"D:\saved"));
    }

    #[test]
    fn a_remembered_path_that_is_not_a_repository_opens_the_welcome_screen() {
        let settings = settings_with(Some(r"D:\gone"));
        assert_eq!(launch_path(None, &settings, |_| false), None);
    }

    #[test]
    fn a_blank_remembered_path_opens_the_welcome_screen() {
        let settings = settings_with(Some("   "));
        assert_eq!(
            launch_path(None, &settings, |_| panic!("should not probe")),
            None
        );
        assert_eq!(
            launch_path(None, &AppSettings::default(), |_| panic!(
                "should not probe"
            )),
            None
        );
    }

    #[test]
    fn remember_keeps_the_other_settings() {
        let store = MemoryStore::holding(settings_with(None));
        remember(&store, r"D:\repo");
        let saved = store
            .saved
            .lock()
            .expect("saved settings")
            .clone()
            .expect("one save");
        assert_eq!(saved.theme, "DeepFocus");
        assert_eq!(saved.repository_shortcuts, vec!["one".to_string()]);
        assert_eq!(saved.last_repo_path.as_deref(), Some(r"D:\repo"));
    }

    #[test]
    fn remember_skips_a_path_that_is_already_stored() {
        let store = MemoryStore::holding(settings_with(Some(r"D:\repo")));
        remember(&store, r"D:\repo");
        assert_eq!(*store.saves.lock().expect("save count"), 0);
    }

    #[test]
    fn remember_adds_a_new_path_at_the_end_of_the_recent_list() {
        let store = MemoryStore::holding(settings_with(Some(r"D:\old")));
        remember(&store, r"D:\repo");
        let saved = store
            .saved
            .lock()
            .expect("saved settings")
            .clone()
            .expect("one save");
        assert_eq!(
            saved.recent_repositories,
            vec![r"D:\old".to_string(), r"D:\repo".to_string()]
        );
    }

    #[test]
    fn remember_keeps_a_listed_path_where_it_is() {
        let mut settings = settings_with(Some(r"D:\b"));
        settings.recent_repositories = vec![r"D:\a".to_string(), r"D:\b".to_string()];
        let store = MemoryStore::holding(settings);
        remember(&store, r"D:\a");
        let saved = store
            .saved
            .lock()
            .expect("saved settings")
            .clone()
            .expect("the last path changed, so one save");
        assert_eq!(saved.last_repo_path.as_deref(), Some(r"D:\a"));
        assert_eq!(
            saved.recent_repositories,
            vec![r"D:\a".to_string(), r"D:\b".to_string()]
        );
    }

    #[test]
    fn remember_does_nothing_when_settings_cannot_be_read() {
        let store = MemoryStore::broken();
        remember(&store, r"D:\repo");
        assert_eq!(*store.saves.lock().expect("save count"), 0);
    }
}
