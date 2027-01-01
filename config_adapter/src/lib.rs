//! config_adapter
//! Implements the ConfigStore port for persisting user-defined settings using confy.

use core_domain::{AppSettings, ConfigStore, DateChoices, DiffChoices, DomainError, GitBehaviour, HeaderMark, HistoryColumnWidths, RepositoryChoices, WindowLayout, SidebarSettings, WindowPlacement, WorkspaceTabs, WorktreeTabRetention};

mod activity;
pub use activity::JsonlActivityStore;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize)]
struct AppSettingsDto {
    pub theme: String,
    pub repository_shortcuts: Vec<String>,
    /// Absent in settings written before this field existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_repo_path: Option<String>,
    /// Absent in settings written before Appearance existed.
    #[serde(default = "default_ui_font")]
    pub ui_font: String,
    #[serde(default)]
    pub text_font: String,
    #[serde(default)]
    pub code_font: String,
    #[serde(default)]
    pub graph_font: String,
    #[serde(default)]
    pub terminal_font: String,
    #[serde(default = "default_ui_size")]
    pub ui_size: u8,
    /// Absent, like the three under it, while the font follows the UI size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_size: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_size: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph_size: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_size: Option<u8>,
    /// Absent until the user saves a Kilo token.
    #[serde(default)]
    pub agent_token: String,
    #[serde(default = "default_agent_model")]
    pub agent_model: String,
    /// Absent in settings written before worktree tabs existed.
    #[serde(default)]
    pub worktree_tab_retention: WorktreeTabRetention,
    /// Absent in settings written before the recent list existed.
    #[serde(default)]
    pub recent_repositories: Vec<String>,
    /// Absent in settings written before the header mark could be chosen.
    #[serde(default)]
    pub header_mark: HeaderMark,
    /// Absent in settings written before the Repositories column existed.
    #[serde(default = "default_repositories_pinned")]
    pub repositories_pinned: bool,
    /// Absent in settings written before open tabs were remembered.
    #[serde(default)]
    pub workspace_tabs: Vec<WorkspaceTabs>,
    /// Absent in settings written before Unversioned Files could be hidden.
    #[serde(default = "default_show_untracked")]
    pub show_untracked: bool,
    /// Absent in settings written before the boxes of the changes list could be hidden.
    #[serde(default = "default_show_untracked")]
    pub change_checkboxes: bool,
    /// Absent in settings written before the history had a Cards view.
    #[serde(default)]
    pub history_cards: bool,
    /// Absent in settings written before the history showed incoming commits.
    #[serde(default = "default_show_untracked")]
    pub history_incoming: bool,
    /// Absent in settings written before the dock.
    #[serde(default)]
    pub sync_dock: core_domain::DockPlace,
    /// Absent in settings written before the folds were kept.
    #[serde(default)]
    pub change_folds: core_domain::ChangeFolds,
    /// Absent until the user drags a history column's edge.
    /// Absent until the window is closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_placement: Option<WindowPlacement>,
    /// Absent in settings written before pane sizes were kept.
    #[serde(default)]
    pub window_layout: WindowLayout,
    /// Absent in settings written before the Inspector could be folded.
    #[serde(default = "default_inspector_open")]
    pub inspector_open: bool,
    /// Absent in settings written before a commit's details could be folded: they are open.
    #[serde(default)]
    pub details_folded: bool,
    #[serde(default)]
    pub history_columns: HistoryColumnWidths,
    /// Absent in settings written before Settings → Git existed: every choice is then what
    /// the app did before.
    #[serde(default)]
    pub git: GitBehaviour,
    /// Absent in settings written before the time zone and the clock could be chosen.
    #[serde(default)]
    pub dates: DateChoices,
    #[serde(default)]
    pub look: core_domain::LookChoices,
    /// Absent, like the next, in settings written before diffs could be drawn another way.
    #[serde(default)]
    pub diffs: DiffChoices,
    #[serde(default = "default_summary_guide")]
    pub summary_guide: u16,
    /// Absent in settings written before the Diff window's text size could be chosen.
    #[serde(default = "default_diff_window_font_size")]
    pub diff_window_font_size: u8,
    /// Absent in settings written before an editor could be chosen.
    #[serde(default)]
    pub editor_command: String,
    /// Absent, like the next, in settings written before these could be chosen.
    #[serde(default)]
    pub terminal_command: String,
    #[serde(default)]
    pub clone_folder: String,
    #[serde(default)]
    pub git_program: String,
    /// Absent in settings written before the sidebar kept its own order.
    #[serde(default)]
    pub sidebar: SidebarSettings,
    /// Absent in settings written before a repository could have its own.
    #[serde(default)]
    pub repository_choices: Vec<RepositoryChoices>,
    /// Absent in settings written before there were custom actions.
    #[serde(default)]
    pub custom_actions: Vec<CustomActionDto>,
    /// The `[keys]` table: an action's name to its keys. Absent while every action has its
    /// default keys. Text on both sides, so that a name or keys this build does not understand
    /// are read and written back as they are.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub keys: BTreeMap<String, String>,
}

/// One custom action as it is written in the settings file.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CustomActionDto {
    pub name: String,
    pub command: String,
    /// The command as it stood when the user last agreed to run it. Absent until then, and in
    /// an action typed into the file by hand, which is then asked about before its first run.
    #[serde(default)]
    pub accepted: String,
}

fn default_diff_window_font_size() -> u8 {
    AppSettings::DEFAULT_DIFF_WINDOW_FONT_SIZE
}

fn default_summary_guide() -> u16 {
    AppSettings::DEFAULT_SUMMARY_GUIDE
}

fn default_repositories_pinned() -> bool {
    true
}

fn default_show_untracked() -> bool {
    true
}

fn default_inspector_open() -> bool {
    true
}

fn default_ui_font() -> String {
    AppSettings::DEFAULT_UI_FONT.to_string()
}

fn default_ui_size() -> u8 {
    AppSettings::DEFAULT_UI_SIZE
}

fn default_agent_model() -> String {
    AppSettings::DEFAULT_AGENT_MODEL.to_string()
}

impl Default for AppSettingsDto {
    fn default() -> Self {
        Self {
            theme: "DeepFocus".to_string(),
            repository_shortcuts: vec![],
            last_repo_path: None,
            ui_font: default_ui_font(),
            text_font: String::new(),
            code_font: String::new(),
            graph_font: String::new(),
            terminal_font: String::new(),
            ui_size: default_ui_size(),
            text_size: None,
            code_size: None,
            graph_size: None,
            terminal_size: None,
            agent_token: String::new(),
            agent_model: default_agent_model(),
            worktree_tab_retention: WorktreeTabRetention::default(),
            recent_repositories: Vec::new(),
            header_mark: HeaderMark::default(),
            repositories_pinned: default_repositories_pinned(),
            workspace_tabs: Vec::new(),
            show_untracked: default_show_untracked(),
            change_checkboxes: true,
            history_cards: false,
            history_incoming: true,
            sync_dock: core_domain::DockPlace::Bar,
            change_folds: core_domain::ChangeFolds::default(),
            window_placement: None,
            window_layout: WindowLayout::default(),
            inspector_open: default_inspector_open(),
            details_folded: false,
            history_columns: HistoryColumnWidths::default(),
            git: GitBehaviour::default(),
            dates: DateChoices::default(),
            look: Default::default(),
            diffs: DiffChoices::default(),
            summary_guide: default_summary_guide(),
            diff_window_font_size: default_diff_window_font_size(),
            editor_command: String::new(),
            terminal_command: String::new(),
            clone_folder: String::new(),
            git_program: String::new(),
            sidebar: SidebarSettings::default(),
            repository_choices: Vec::new(),
            custom_actions: Vec::new(),
            keys: BTreeMap::new(),
        }
    }
}

impl From<AppSettingsDto> for AppSettings {
    fn from(dto: AppSettingsDto) -> Self {
        Self {
            theme: dto.theme,
            repository_shortcuts: dto.repository_shortcuts,
            last_repo_path: dto.last_repo_path,
            ui_font: dto.ui_font,
            text_font: dto.text_font,
            code_font: dto.code_font,
            graph_font: dto.graph_font,
            terminal_font: dto.terminal_font,
            ui_size: dto.ui_size,
            text_size: dto.text_size,
            code_size: dto.code_size,
            graph_size: dto.graph_size,
            terminal_size: dto.terminal_size,
            agent_token: dto.agent_token,
            agent_model: dto.agent_model,
            worktree_tab_retention: dto.worktree_tab_retention,
            recent_repositories: dto.recent_repositories,
            header_mark: dto.header_mark,
            repositories_pinned: dto.repositories_pinned,
            workspace_tabs: dto.workspace_tabs,
            show_untracked: dto.show_untracked,
            change_checkboxes: dto.change_checkboxes,
            history_cards: dto.history_cards,
            history_incoming: dto.history_incoming,
            sync_dock: dto.sync_dock,
            change_folds: dto.change_folds,
            window_placement: dto.window_placement,
            window_layout: dto.window_layout,
            inspector_open: dto.inspector_open,
            details_folded: dto.details_folded,
            history_columns: dto.history_columns,
            git: dto.git,
            dates: dto.dates,
            look: dto.look,
            diffs: dto.diffs,
            summary_guide: dto.summary_guide,
            diff_window_font_size: dto.diff_window_font_size,
            editor_command: dto.editor_command,
            terminal_command: dto.terminal_command,
            clone_folder: dto.clone_folder,
            git_program: dto.git_program,
            sidebar: dto.sidebar,
            repository_choices: dto.repository_choices,
            custom_actions: dto
                .custom_actions
                .into_iter()
                .map(|action| core_domain::CustomAction { name: action.name, command: action.command, accepted: action.accepted })
                .collect(),
            keys: dto.keys,
        }
    }
}

impl From<&AppSettings> for AppSettingsDto {
    fn from(domain: &AppSettings) -> Self {
        Self {
            theme: domain.theme.clone(),
            repository_shortcuts: domain.repository_shortcuts.clone(),
            last_repo_path: domain.last_repo_path.clone(),
            ui_font: domain.ui_font.clone(),
            text_font: domain.text_font.clone(),
            code_font: domain.code_font.clone(),
            graph_font: domain.graph_font.clone(),
            terminal_font: domain.terminal_font.clone(),
            ui_size: domain.ui_size,
            text_size: domain.text_size,
            code_size: domain.code_size,
            graph_size: domain.graph_size,
            terminal_size: domain.terminal_size,
            agent_token: domain.agent_token.clone(),
            agent_model: domain.agent_model.clone(),
            worktree_tab_retention: domain.worktree_tab_retention,
            recent_repositories: domain.recent_repositories.clone(),
            header_mark: domain.header_mark,
            repositories_pinned: domain.repositories_pinned,
            workspace_tabs: domain.workspace_tabs.clone(),
            show_untracked: domain.show_untracked,
            change_checkboxes: domain.change_checkboxes,
            history_cards: domain.history_cards,
            history_incoming: domain.history_incoming,
            sync_dock: domain.sync_dock,
            change_folds: domain.change_folds,
            window_placement: domain.window_placement,
            window_layout: domain.window_layout.clone(),
            inspector_open: domain.inspector_open,
            details_folded: domain.details_folded,
            history_columns: domain.history_columns,
            git: domain.git,
            dates: domain.dates,
            look: domain.look.clone(),
            diffs: domain.diffs,
            summary_guide: domain.summary_guide,
            diff_window_font_size: domain.diff_window_font_size,
            editor_command: domain.editor_command.clone(),
            terminal_command: domain.terminal_command.clone(),
            clone_folder: domain.clone_folder.clone(),
            git_program: domain.git_program.clone(),
            sidebar: domain.sidebar.clone(),
            repository_choices: domain.repository_choices.clone(),
            custom_actions: domain
                .custom_actions
                .iter()
                .map(|action| CustomActionDto {
                    name: action.name.clone(),
                    command: action.command.clone(),
                    accepted: action.accepted.clone(),
                })
                .collect(),
            keys: domain.keys.clone(),
        }
    }
}

/// Where the settings file is: the app's folder in the system config directory, or (for tests)
/// a file given outright.
enum Location {
    App(String),
    #[cfg(test)]
    File(std::path::PathBuf),
}

pub struct ConfyConfigStore {
    location: Location,
}

impl ConfyConfigStore {
    pub fn new(app_name: &str) -> Self {
        Self {
            location: Location::App(app_name.to_string()),
        }
    }

    /// A store kept in `file`, outside the system config directory.
    #[cfg(test)]
    fn at(file: std::path::PathBuf) -> Self {
        Self {
            location: Location::File(file),
        }
    }

    /// The settings file. For an app this is confy's own path, so `load_path` and `store_path`
    /// behave exactly as `confy::load` and `confy::store` do.
    fn path(&self) -> Result<std::path::PathBuf, DomainError> {
        match &self.location {
            Location::App(name) => confy::get_configuration_file_path(name, None)
                .map_err(|e| DomainError::Unknown(format!("Failed to get config path: {}", e))),
            #[cfg(test)]
            Location::File(file) => Ok(file.clone()),
        }
    }
}

impl ConfigStore for ConfyConfigStore {
    fn load_settings(&self) -> Result<AppSettings, DomainError> {
        let dto: AppSettingsDto = confy::load_path(self.path()?)
            .map_err(|e| DomainError::Unknown(format!("Failed to load config: {}", e)))?;

        Ok(dto.into())
    }

    fn save_settings(&self, settings: &AppSettings) -> Result<(), DomainError> {
        confy::store_path(self.path()?, AppSettingsDto::from(settings))
            .map_err(|e| DomainError::Unknown(format!("Failed to save config: {}", e)))
    }

    fn watch_settings<F>(&self, callback: F) -> Result<(), DomainError>
    where
        F: Fn(AppSettings) + Send + 'static,
    {
        use notify::{EventKind, RecursiveMode, Watcher};
        use std::sync::mpsc::channel;

        let path = self.path()?;

        std::thread::spawn(move || {
            let (tx, rx) = channel();
            let mut watcher = notify::recommended_watcher(tx).unwrap();

            watcher.watch(&path, RecursiveMode::NonRecursive).unwrap();

            for event in rx.into_iter().flatten() {
                if matches!(event.kind, EventKind::Modify(_)) {
                    if let Ok(dto) = confy::load_path::<AppSettingsDto>(&path) {
                        callback(dto.into());
                    }
                }
            }
        });

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::{
        KindChoice, ListSort, PinnedWorktree, PullMode, RepoKind, SetColour, SetIcon, SidebarFolds, SidebarSettings, WorkingSet, WorkingSetItem,
        WorktreeArrangement,
    };

    /// A store in a temporary folder, removed when the test ends, passed or failed. Never the
    /// real settings folder: a test must leave nothing in `%APPDATA%`.
    fn with_store(label: &str, body: impl FnOnce(&ConfyConfigStore)) {
        let folder = tempfile::Builder::new()
            .prefix(&format!("git_cthulhu_{label}_"))
            .tempdir()
            .expect("temp folder");
        let store = ConfyConfigStore::at(folder.path().join("config").join("default-config.toml"));
        body(&store);
    }

    #[test]
    fn a_store_at_a_path_keeps_its_settings_in_that_file() {
        let folder = tempfile::tempdir().expect("temp folder");
        let file = folder.path().join("nested").join("settings.toml");
        let store = ConfyConfigStore::at(file.clone());
        let mut settings = store.load_settings().expect("defaults");
        settings.theme = "Other".to_string();
        store.save_settings(&settings).expect("save");
        assert!(file.is_file(), "written where it was told");
        assert_eq!(ConfyConfigStore::at(file).load_settings().expect("reload").theme, "Other");
    }

    #[test]
    fn last_repo_path_round_trips_and_keeps_the_other_settings() {
        with_store("round_trip", |store| {
            let mut settings = store.load_settings().expect("default settings");
            assert_eq!(settings.last_repo_path, None);
            settings.theme = "Other".to_string();
            settings.repository_shortcuts = vec!["one".to_string()];
            settings.last_repo_path = Some(r"D:\repo".to_string());

            store.save_settings(&settings).expect("save");

            assert_eq!(store.load_settings().expect("reload"), settings);
        });
    }

    #[test]
    fn a_settings_file_without_last_repo_path_still_loads() {
        with_store("old_file", |store| {
            let path = store.path().expect("config path");
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("config dir");
            }
            std::fs::write(
                &path,
                "theme = \"DeepFocus\"\nrepository_shortcuts = [\"one\"]\n",
            )
            .expect("write old settings");

            let settings = store.load_settings().expect("load old settings");

            assert_eq!(settings.theme, "DeepFocus");
            assert_eq!(settings.repository_shortcuts, vec!["one".to_string()]);
            assert_eq!(settings.last_repo_path, None);
            assert_eq!(settings.ui_font, AppSettings::DEFAULT_UI_FONT);
            assert_eq!(settings.ui_size, AppSettings::DEFAULT_UI_SIZE);
            let sizes = [settings.text_size, settings.code_size, settings.graph_size, settings.terminal_size];
            assert_eq!(sizes, [None; 4], "every font follows the UI size as before");
            assert_eq!(settings.agent_token, "");
            assert_eq!(settings.agent_model, AppSettings::DEFAULT_AGENT_MODEL);
            assert_eq!(settings.worktree_tab_retention, WorktreeTabRetention::Full);
            assert!(settings.show_untracked, "an old file shows Unversioned Files as before");
            assert!(settings.inspector_open, "and the Inspector");
            assert_eq!(settings.window_layout, WindowLayout::default());
            assert_eq!(settings.git, GitBehaviour::default(), "an old file runs git as before");
        });
    }

    #[test]
    fn an_old_settings_file_gets_the_default() {
        with_store("diff_font", |store| {
            let path = store.path().expect("config path");
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("config dir");
            }
            std::fs::write(&path, "theme = \"DeepFocus\"\nrepository_shortcuts = []\n").expect("write old settings");
            let mut settings = store.load_settings().expect("load old settings");
            assert_eq!(settings.diff_window_font_size, AppSettings::DEFAULT_DIFF_WINDOW_FONT_SIZE);
            assert_eq!(AppSettings::DEFAULT_DIFF_WINDOW_FONT_SIZE, 12);

            settings.diff_window_font_size = 17;
            store.save_settings(&settings).expect("save");
            assert_eq!(store.load_settings().expect("reload"), settings);
        });
    }

    #[test]
    fn the_editor_command_survives_save_and_load() {
        with_store("editor", |store| {
            let path = store.path().expect("config path");
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("config dir");
            }
            std::fs::write(&path, "theme = \"DeepFocus\"\nrepository_shortcuts = []\n").expect("write old settings");
            let mut settings = store.load_settings().expect("load old settings");
            assert_eq!(settings.editor_command, "", "an old file uses the default program");
            assert_eq!((settings.terminal_command.as_str(), settings.clone_folder.as_str()), ("", ""));

            settings.editor_command = r#""C:\Program Files\X\x.exe" --line {line} "{file}""#.to_string();
            settings.terminal_command = r#""C:\Program Files\Git\bin\bash.exe" --login -i"#.to_string();
            settings.clone_folder = r"D:\Repos".to_string();
            settings.git_program = r"D:\Git\cmd\git.exe".to_string();
            store.save_settings(&settings).expect("save");
            assert_eq!(store.load_settings().expect("reload"), settings);
        });
    }

    #[test]
    fn custom_actions_survive_save_and_load_with_the_command_that_was_agreed_to() {
        with_store("custom-actions", |store| {
            let path = store.path().expect("config path");
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("config dir");
            }
            std::fs::write(&path, "theme = \"DeepFocus\"\nrepository_shortcuts = []\n").expect("write old settings");
            let mut settings = store.load_settings().expect("load old settings");
            assert_eq!(settings.custom_actions, [], "an old file has none");

            settings.custom_actions = vec![
                core_domain::CustomAction {
                    name: "Build".into(),
                    command: r#"cargo build --manifest-path "{repo}\Cargo.toml""#.into(),
                    accepted: r#"cargo build --manifest-path "{repo}\Cargo.toml""#.into(),
                },
                core_domain::CustomAction { name: "Log 'it'".into(), command: "git log {branch}".into(), accepted: String::new() },
            ];
            store.save_settings(&settings).expect("save");
            assert_eq!(store.load_settings().expect("reload"), settings);

            // An action typed into the file by hand has no accepted command, so it is asked about.
            let mut written = std::fs::read_to_string(&path).expect("read");
            written.push_str("\n[[custom_actions]]\nname = \"By hand\"\ncommand = \"echo hi\"\n");
            std::fs::write(&path, written).expect("write by hand");
            let by_hand = store.load_settings().expect("reload").custom_actions.pop().expect("the third");
            assert_eq!((by_hand.name.as_str(), by_hand.accepted.as_str()), ("By hand", ""));
            assert!(by_hand.needs_confirmation());
        });
    }

    #[test]
    fn a_repository_keeps_its_own_way_and_nothing_is_left_of_one_that_goes_back() {
        with_store("repository-choices", |store| {
            let mut settings = store.load_settings().expect("default");
            let own = RepositoryChoices { repository: r"D:\Repos\a".into(), pull_mode: Some(PullMode::Rebase), fetch_prune: None };
            settings.git.fetch_prune = true;
            settings.set_repository_choices(own.clone());
            store.save_settings(&settings).expect("save");
            let mut settings = store.load_settings().expect("reload");
            let git = settings.git_in("D:/Repos/a/");
            assert_eq!((git.pull_mode, git.fetch_prune), (PullMode::Rebase, true), "its own, and the rest as everywhere");
            assert_eq!(settings.git_in(r"D:\Repos\b"), settings.git);

            settings.set_repository_choices(RepositoryChoices { fetch_prune: Some(false), ..own.clone() });
            assert!(!settings.git_in(r"D:\Repos\a").fetch_prune);
            assert_eq!(settings.repository_choices.len(), 1);
            settings.set_repository_choices(RepositoryChoices { repository: own.repository, ..Default::default() });
            assert_eq!(settings.repository_choices, []);
        });
    }

    #[test]
    fn the_sidebar_survives_save_and_load() {
        with_store("sidebar", |store| {
            let mut settings = store.load_settings().expect("default");
            settings.sidebar = SidebarSettings {
                repository_sort: ListSort::Name,
                worktree_sort: ListSort::Manual,
                pinned: vec![
                    PinnedWorktree { repository: r"D:\Repos\a".into(), path: r"D:\Repos\wt\x".into() },
                    PinnedWorktree { repository: r"D:\Repos\b".into(), path: r"D:\Repos\wt\y".into() },
                ],
                arrangements: vec![WorktreeArrangement {
                    repository: r"D:\Repos\a".into(),
                    order: vec![r"D:\Repos\wt\x".into(), r"D:\Repos\a".into()],
                    hidden: vec![r"D:\Repos\wt\old".into()],
                }],
                names: vec![core_domain::RepositoryName { repository: r"D:\Repos\amp\rea".into(), name: "amp-rea".into() }],
                folds: SidebarFolds { pinned_folded: true, hidden_open: true, ..SidebarFolds::default() },
                ..SidebarSettings::default()
            };
            store.save_settings(&settings).expect("save");
            assert_eq!(store.load_settings().expect("reload").sidebar, settings.sidebar);
        });
    }

    #[test]
    fn kinds_folds_and_the_switch_survive_save_and_load() {
        with_store("kinds", |store| {
            let mut settings = store.load_settings().expect("default");
            assert!(!settings.sidebar.group_by_kind_off, "grouping starts on");
            settings.sidebar.group_by_kind_off = true;
            settings.sidebar.folded_kinds = vec![RepoKind::Vaults, RepoKind::Other];
            settings.sidebar.kinds =
                vec![KindChoice::new(r"D:\Repos\a", RepoKind::Tools), KindChoice::new(r"D:\Repos\b", RepoKind::Mobile)];
            // Written beside the other tables: none may swallow another.
            settings.sidebar.pin(r"D:\Repos\a", r"D:\Repos\wt\x");
            settings.history_columns.refs = Some(200);
            store.save_settings(&settings).expect("save");
            assert_eq!(store.load_settings().expect("reload"), settings);
        });
    }

    #[test]
    fn organisations_survive_save_and_load() {
        with_store("orgs", |store| {
            let mut settings = store.load_settings().expect("default");
            settings.sidebar.choose_org(r"D:\Repos\a", Some(Some("QWK".to_string())));
            settings.sidebar.choose_org(r"D:\Repos\b", Some(None));
            settings.sidebar.toggle_org_fold(RepoKind::Backend, Some("QWK"));
            settings.sidebar.toggle_org_fold(RepoKind::Frontend, None);
            // Written beside the other tables: none may swallow another.
            settings.sidebar.choose_kind(r"D:\Repos\a", Some(RepoKind::Backend));
            settings.sidebar.pin(r"D:\Repos\a", r"D:\Repos\wt\x");
            settings.history_columns.refs = Some(200);
            store.save_settings(&settings).expect("save");
            let again = store.load_settings().expect("reload");
            assert_eq!(again, settings);
            assert_eq!(again.sidebar.chosen_org(r"D:\Repos\b").map(|choice| choice.org.clone()), Some(None));
        });
    }

    #[test]
    fn an_old_file_loads_as_all_organisations_automatic() {
        with_store("orgs_old", |store| {
            let path = store.path().expect("config path");
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("config dir");
            }
            std::fs::write(&path, "theme = \"DeepFocus\"\nrepository_shortcuts = []\n\n[sidebar]\npicked = 2\n")
                .expect("write settings from before organisations");
            let settings = store.load_settings().expect("load");
            assert!(settings.sidebar.orgs.is_empty());
            assert!(settings.sidebar.folded_orgs.is_empty());
            assert_eq!(settings.sidebar.picked, Some(2), "the rest is kept");
        });
    }

    #[test]
    fn an_unknown_kind_in_a_split_fold_is_dropped_and_the_rest_kept() {
        with_store("orgs_unknown", |store| {
            let path = store.path().expect("config path");
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("config dir");
            }
            std::fs::write(
                &path,
                "theme = \"DeepFocus\"\nui_size = 7\nrepository_shortcuts = []\n\n[sidebar]\n\n\
                 [[sidebar.orgs]]\nrepository = \"D:\\\\Repos\\\\a\"\norg = \"ISL\"\n\n\
                 [[sidebar.folded_orgs]]\nkind = \"backend\"\norg = \"ISL\"\n\n\
                 [[sidebar.folded_orgs]]\nkind = \"spaceships\"\norg = \"X\"\n\n\
                 [[sidebar.folded_orgs]]\nkind = \"frontend\"\n",
            )
            .expect("write settings from a newer version");
            let settings = store.load_settings().expect("load");
            assert_eq!(settings.ui_size, 7, "the rest of the file is kept");
            assert_eq!(settings.sidebar.chosen_org(r"D:\Repos\a").and_then(|choice| choice.org.as_deref()), Some("ISL"));
            assert_eq!(
                settings.sidebar.folded_orgs,
                vec![
                    core_domain::OrgFold::new(RepoKind::Backend, Some("ISL".to_string())),
                    core_domain::OrgFold::new(RepoKind::Frontend, None)
                ],
                "an unknown kind folds nothing"
            );
        });
    }

    #[test]
    fn an_old_file_loads_as_grouping_on_with_nothing_chosen() {
        with_store("kinds_old", |store| {
            let path = store.path().expect("config path");
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("config dir");
            }
            std::fs::write(&path, "theme = \"DeepFocus\"\nrepository_shortcuts = []\n\n[sidebar]\npicked = 2\n")
                .expect("write settings from before kinds");
            let settings = store.load_settings().expect("load");
            assert!(!settings.sidebar.group_by_kind_off);
            assert!(settings.sidebar.folded_kinds.is_empty());
            assert!(settings.sidebar.kinds.is_empty());
            assert_eq!(settings.sidebar.picked, Some(2), "the rest is kept");
        });
    }

    #[test]
    fn an_unknown_kind_loads_and_the_rest_of_the_file_is_kept() {
        with_store("kinds_unknown", |store| {
            let path = store.path().expect("config path");
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("config dir");
            }
            std::fs::write(
                &path,
                "theme = \"DeepFocus\"\nui_size = 7\nrepository_shortcuts = []\n\n\
                 [sidebar]\nfolded_kinds = [\"vaults\", \"spaceships\"]\n\n\
                 [[sidebar.kinds]]\nrepository = \"D:\\\\Repos\\\\a\"\nkind = \"tools\"\n\n\
                 [[sidebar.kinds]]\nrepository = \"D:\\\\Repos\\\\b\"\nkind = \"spaceships\"\n",
            )
            .expect("write settings from a newer version");
            let settings = store.load_settings().expect("load");
            assert_eq!(settings.ui_size, 7, "the rest of the file is kept");
            assert_eq!(settings.sidebar.kinds.len(), 2, "the unknown kind loads: {:?}", settings.sidebar.kinds);
            assert_eq!(settings.sidebar.chosen_kind(r"D:\Repos\a"), Some(RepoKind::Tools));
            assert_eq!(settings.sidebar.folded_kinds, vec![RepoKind::Vaults], "an unknown folded kind folds nothing");

            // Saved again, what this version does not know is left out, and the rest stays.
            store.save_settings(&settings).expect("save");
            let again = store.load_settings().expect("reload");
            assert_eq!(again.sidebar.kinds, vec![KindChoice::new(r"D:\Repos\a", RepoKind::Tools)]);
            assert_eq!(again.sidebar.folded_kinds, vec![RepoKind::Vaults], "never written back as other");
            assert_eq!(again.ui_size, 7);
        });
    }

    fn set_item(repository: &str, worktree: Option<&str>, name: Option<&str>) -> WorkingSetItem {
        WorkingSetItem {
            repository: repository.into(),
            worktree: worktree.map(Into::into),
            name: name.map(Into::into),
        }
    }

    #[test]
    fn workspaces_survive_save_and_load_without_unset_keys() {
        with_store("sets_unset", |store| {
            let mut settings = store.load_settings().expect("default");
            settings.sidebar.picked = None;
            settings.sidebar.sets = vec![WorkingSet {
                id: 1,
                name: "Work".into(),
                colour: SetColour::Teal,
                icon: SetIcon::Star,
                last: None,
                grouped: false,
                folded: Vec::new(),
                folded_repositories: Vec::new(),
                items: vec![set_item(r"D:\Repos\a", None, None)],
            }];
            store.save_settings(&settings).expect("save");

            let text = std::fs::read_to_string(store.path().expect("path")).expect("file");
            assert!(!text.contains("picked"), "an unset pick is not written: {text}");
            assert!(!text.contains("last"), "an unset last row is not written: {text}");
            assert_eq!(store.load_settings().expect("reload"), settings);
        });
    }

    #[test]
    fn the_whole_file_loads_back_with_workspaces() {
        with_store("sets_whole", |store| {
            let mut settings = store.load_settings().expect("default");
            settings.ui_size = 6;
            (settings.text_size, settings.code_size) = (Some(9), Some(11));
            (settings.graph_size, settings.terminal_size) = (Some(13), Some(15));
            settings.sidebar.pin(r"D:\Repos\a", r"D:\Repos\wt\x");
            settings.sidebar.picked = Some(2);
            settings.sidebar.sets = vec![
                WorkingSet {
                    id: 1,
                    name: "Work".into(),
                    colour: SetColour::Coral,
                    icon: SetIcon::Terminal,
                    last: None,
                    grouped: false,
                    folded: Vec::new(),
                    folded_repositories: Vec::new(),
                    items: vec![set_item(r"D:\Repos\a", None, None)],
                },
                WorkingSet {
                    id: 2,
                    name: "Side".into(),
                    colour: SetColour::Green,
                    icon: SetIcon::Globe,
                    last: Some(r"D:\Repos\wt\x".into()),
                    // Between plain values and tables of their own: nothing may swallow them.
                    grouped: true,
                    folded: vec![
                        core_domain::OrgFold::new(RepoKind::Backend, Some("ISL".to_string())),
                        core_domain::OrgFold::new(RepoKind::Frontend, None),
                    ],
                    folded_repositories: vec![r"D:\Repos\a".into()],
                    items: vec![
                        set_item(r"D:\Repos\a", Some(r"D:\Repos\wt\x"), Some("Experiment")),
                        set_item(r"D:\Repos\b", None, None),
                    ],
                },
            ];
            // Written after the plain values and beside the other tables: none may swallow another.
            settings.history_columns.refs = Some(200);
            settings.workspace_tabs =
                vec![WorkspaceTabs { repository: "r".into(), tabs: vec!["r".into()], active: "r".into() }];
            store.save_settings(&settings).expect("save");

            let text = std::fs::read_to_string(store.path().expect("path")).expect("file");
            assert!(text.contains("picked = 2"), "{text}");
            assert_eq!(store.load_settings().expect("reload"), settings);
        });
    }

    #[test]
    fn an_unknown_colour_or_icon_loads() {
        with_store("sets_unknown", |store| {
            let path = store.path().expect("config path");
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("config dir");
            }
            std::fs::write(
                &path,
                "theme = \"DeepFocus\"\nui_size = 7\nrepository_shortcuts = []\n\n\
                 [[sidebar.sets]]\nid = 3\nname = \"New\"\ncolour = \"ultraviolet\"\nicon = \"unicorn\"\nitems = []\n",
            )
            .expect("write settings from a newer version");
            let settings = store.load_settings().expect("load");
            let set = settings.sidebar.set(3).expect("the set loads");
            assert_eq!((set.colour, set.icon), (SetColour::Violet, SetIcon::Bolt));
            assert_eq!(settings.ui_size, 7, "the rest of the file is kept");
        });
    }

    #[test]
    fn a_settings_file_from_before_the_sidebar_loads() {
        with_store("no_sidebar", |store| {
            let path = store.path().expect("config path");
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("config dir");
            }
            std::fs::write(&path, "theme = \"DeepFocus\"\nrepository_shortcuts = []\n").expect("write old settings");
            let settings = store.load_settings().expect("load old settings");
            assert_eq!(settings.sidebar, SidebarSettings::default());
            assert!(settings.sidebar.sets.is_empty(), "no workspaces");
            assert_eq!(settings.sidebar.picked, None, "nothing picked");
        });
    }

    #[test]
    fn git_choices_round_trip_beside_the_other_tables() {
        with_store("git", |store| {
            let mut settings = store.load_settings().expect("default");
            assert_eq!(settings.git.pull_mode, core_domain::PullMode::FastForwardOnly);
            assert!(!settings.git.push_rewritten_without_asking, "the force push confirm is on by default");
            settings.git = GitBehaviour {
                pull_mode: core_domain::PullMode::Rebase,
                merge_no_ff: true,
                fetch_prune: true,
                auto_fetch_minutes: 10,
                push_rewritten_without_asking: true,
                branch_from_remote_follows: false,
                stash_on_switch: true,
            };
            // Written as a table beside the others: none may swallow another.
            settings.history_columns.refs = Some(200);
            settings.workspace_tabs =
                vec![WorkspaceTabs { repository: "r".into(), tabs: vec!["r".into()], active: "r".into() }];
            store.save_settings(&settings).expect("save");
            assert_eq!(store.load_settings().expect("reload"), settings);
        });
    }

    #[test]
    fn a_git_table_missing_some_choices_keeps_the_defaults_for_them() {
        with_store("git_partial", |store| {
            let path = store.path().expect("config path");
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("config dir");
            }
            std::fs::write(&path, "theme = \"DeepFocus\"\nrepository_shortcuts = []\n\n[git]\npull_mode = \"merge\"\n")
                .expect("write partial settings");
            let settings = store.load_settings().expect("load");
            assert_eq!(
                settings.git,
                GitBehaviour {
                    pull_mode: core_domain::PullMode::Merge,
                    branch_from_remote_follows: true,
                    ..GitBehaviour::default()
                }
            );
        });
    }

    #[test]
    fn date_choices_round_trip_and_an_old_file_keeps_the_clock_it_had() {
        use core_domain::{ClockChoice, GraphDates, ZoneChoice};
        with_store("dates", |store| {
            let mut settings = store.load_settings().expect("default");
            let first = DateChoices { zone: ZoneChoice::Computer, clock: ClockChoice::Hours24, graph: GraphDates::DateAndTime };
            assert_eq!(settings.dates, first);
            settings.dates = DateChoices { zone: ZoneChoice::Utc, clock: ClockChoice::AmPm, graph: GraphDates::HowLongAgo };
            store.save_settings(&settings).expect("save");
            assert_eq!(store.load_settings().expect("reload"), settings);

            let old = "theme = \"DeepFocus\"\nrepository_shortcuts = []\n";
            std::fs::write(store.path().expect("path"), old).expect("an old file");
            assert_eq!(store.load_settings().expect("load").dates, first);
            std::fs::write(store.path().expect("path"), format!("{old}\n[dates]\nclock = \"am_pm\"\n")).expect("half a table");
            assert_eq!(store.load_settings().expect("load").dates, DateChoices { clock: ClockChoice::AmPm, ..first });
        });
    }

    #[test]
    fn the_theme_and_accent_round_trip_and_an_old_file_is_dark_and_orange() {
        use core_domain::{AccentChoice, LookChoices, ThemeChoice};
        with_store("look", |store| {
            let mut settings = store.load_settings().expect("default");
            assert_eq!(settings.look, LookChoices::default());
            settings.look =
                LookChoices {
                    theme: ThemeChoice::WarmLight,
                    accent: AccentChoice::Own,
                    own_accent: "2A74D8".to_string(),
                    code_theme_dark: core_domain::CodeTheme::Dracula,
                    code_theme_light: core_domain::CodeTheme::OneLight,
                    static_scroll_bars: false,
                    wrap_code: true,
                    added_line: "2EA043".to_string(),
                    removed_line: String::new(),
                    added_line_strength: 30,
                    removed_line_strength: 70,
                    incoming: "1E90FF".to_string(),
                    outgoing: String::new(),
                    incoming_strength: 20,
                    outgoing_strength: 0,
                    word_line: core_domain::WordLine { width: 1, style: core_domain::WordLineStyle::Dashed, strength: 60 },
                };
            store.save_settings(&settings).expect("save");
            assert_eq!(store.load_settings().expect("reload"), settings);

            let old = "theme = \"DeepFocus\"\nrepository_shortcuts = []\n";
            std::fs::write(store.path().expect("path"), old).expect("an old file");
            assert_eq!(store.load_settings().expect("load").look, LookChoices::default());
        });
    }

    #[test]
    fn diff_choices_and_the_summary_guide_round_trip_and_an_old_file_has_the_usual_ones() {
        use core_domain::LineEnds;
        with_store("diffs", |store| {
            let mut settings = store.load_settings().expect("default");
            assert_eq!((settings.diffs, settings.summary_guide), (DiffChoices { tab_width: 4, line_ends: LineEnds::Show }, 72));
            settings.diffs = DiffChoices { tab_width: 8, line_ends: LineEnds::Ignore };
            settings.summary_guide = 0;
            store.save_settings(&settings).expect("save");
            assert_eq!(store.load_settings().expect("reload"), settings);

            let old = "theme = \"DeepFocus\"\nrepository_shortcuts = []\n";
            std::fs::write(store.path().expect("path"), format!("{old}\n[diffs]\ntab_width = 0\n")).expect("by hand");
            let settings = store.load_settings().expect("load");
            assert_eq!((settings.diffs.tab(), settings.summary_guide), (1, 72), "no tab stops would never end");
        });
    }

    #[test]
    fn hiding_unversioned_files_and_the_inspector_round_trips() {
        with_store("untracked", |store| {
            let mut settings = store.load_settings().expect("default");
            assert!(settings.show_untracked);
            settings.show_untracked = false;
            assert!(settings.change_checkboxes, "an old file keeps the boxes");
            settings.change_checkboxes = false;
            assert!(!settings.history_cards, "an old file opens on the table");
            settings.history_cards = true;
            assert!(settings.history_incoming, "an old file shows incoming commits");
            settings.history_incoming = false;
            assert_eq!(settings.sync_dock, core_domain::DockPlace::Bar, "an old file keeps the buttons in the header");
            settings.sync_dock = core_domain::DockPlace::Floating;
            settings.change_folds.untracked = true;
            settings.inspector_open = false;
            assert!(!settings.details_folded, "an old file opens with the details open");
            settings.details_folded = true;
            store.save_settings(&settings).expect("save");
            assert_eq!(store.load_settings().expect("reload"), settings);
        });
    }

    #[test]
    fn fonts_of_the_users_own_round_trip_and_an_old_file_has_none() {
        with_store("fonts", |store| {
            let mut settings = store.load_settings().expect("default");
            assert_eq!((settings.text_font.as_str(), settings.terminal_font.as_str()), ("", ""));
            assert_eq!((settings.code_font.as_str(), settings.graph_font.as_str()), ("", ""));
            settings.code_font = "Fira Code".into();
            settings.graph_font = "Arial".into();
            settings.ui_font = "Not installed here".into();
            settings.text_font = "Zed Mono".into();
            settings.terminal_font = "Cascadia Code".into();
            settings.ui_size = 6;
            store.save_settings(&settings).expect("save");
            assert_eq!(store.load_settings().expect("reload"), settings);
        });
    }

    #[test]
    fn the_settings_panels_place_round_trips_and_is_absent_until_dragged() {
        with_store("settings-panel", |store| {
            let mut settings = store.load_settings().expect("default");
            assert_eq!(settings.window_layout.settings_panel, None);
            store.save_settings(&settings).expect("save");
            assert_eq!(store.load_settings().expect("reload").window_layout.settings_panel, None);

            settings.window_layout.settings_panel = Some(core_domain::PanelPlace { x: 554, y: 79 });
            store.save_settings(&settings).expect("save");
            assert_eq!(store.load_settings().expect("reload"), settings);
        });
    }

    #[test]
    fn pane_sizes_round_trip_beside_the_other_tables() {
        with_store("panes", |store| {
            let mut settings = store.load_settings().expect("default");
            assert_eq!(settings.window_layout, WindowLayout::default());
            settings.window_layout = WindowLayout {
                preset: "stacked".into(),
                explorer_open: false,
                explorer_px: Some(310),
                sidebar_px: Some(320),
                terminal_px: Some(400),
                splits: vec![
                    core_domain::PaneSplits { preset: "log".into(), graph: Some(700), ..Default::default() },
                    core_domain::PaneSplits { preset: "stacked".into(), files: Some(200), middle: Some(555), graph: None },
                ],
                diff_window: true,
                settings_panel: None,
                dock: Some(core_domain::DockSpot { across: 2_500, down: 9_000 }),
            };
            settings.history_columns.refs = Some(200);
            settings.window_placement =
                Some(WindowPlacement { x: -1_900, y: 40, width: 1_600, height: 900, maximised: true });
            settings.workspace_tabs =
                vec![WorkspaceTabs { repository: "r".into(), tabs: vec!["r".into()], active: "r".into() }];
            store.save_settings(&settings).expect("save");
            assert_eq!(store.load_settings().expect("reload"), settings);
        });
    }

    #[test]
    fn diff_window_round_trips() {
        with_store("diff_window", |store| {
            let mut settings = store.load_settings().expect("default");
            assert!(!settings.window_layout.diff_window);
            settings.window_layout.diff_window = true;
            store.save_settings(&settings).expect("save");
            assert_eq!(store.load_settings().expect("reload"), settings);
            assert!(store.load_settings().expect("reload").window_layout.diff_window);

            // A file from before the window: its layout table has no such key.
            let path = store.path().expect("config path");
            std::fs::write(
                &path,
                "theme = \"DeepFocus\"\nrepository_shortcuts = []\n\n[window_layout]\npreset = \"columns\"\nexplorer_open = true\nsplits = []\n",
            )
            .expect("write old settings");
            let old = store.load_settings().expect("load old settings");
            assert_eq!(old.window_layout.preset, "columns");
            assert!(!old.window_layout.diff_window);
        });
    }

    #[test]
    fn dragged_history_column_widths_round_trip_and_default_to_fitted() {
        with_store("columns", |store| {
            let mut settings = store.load_settings().expect("default");
            assert_eq!(settings.history_columns, HistoryColumnWidths::default());
            settings.history_columns = HistoryColumnWidths { refs: Some(240), commit: Some(90), ..Default::default() };
            // Open tabs are written as tables too: neither may swallow the other.
            settings.workspace_tabs =
                vec![WorkspaceTabs { repository: "r".into(), tabs: vec!["r".into()], active: "r".into() }];
            store.save_settings(&settings).expect("save");
            assert_eq!(store.load_settings().expect("reload"), settings);
        });
    }

    #[test]
    fn worktree_tab_retention_defaults_to_full_and_round_trips() {
        with_store("retention", |store| {
            let mut settings = store.load_settings().expect("default");
            assert_eq!(settings.worktree_tab_retention, WorktreeTabRetention::Full);
            for mode in [
                WorktreeTabRetention::Full,
                WorktreeTabRetention::PathOnly,
                WorktreeTabRetention::Partial,
            ] {
                settings.worktree_tab_retention = mode;
                store.save_settings(&settings).expect("save");
                assert_eq!(store.load_settings().expect("reload"), settings);
            }
        });
    }

    #[test]
    fn the_keys_table_round_trips_and_keeps_unknown_names() {
        with_store("keys", |store| {
            let path = store.path().expect("config path");
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("config dir");
            }
            // By hand, or by a newer build: a name this build may not know, text that is no
            // chord, and an action left with no keys.
            std::fs::write(
                &path,
                "theme = \"DeepFocus\"\nrepository_shortcuts = []\n\n[keys]\nstage_marked = \"Ctrl+Shift+S\"\n\
                 launch_rocket = \"Alt+F7\"\nrefresh = \"twice on the nose\"\nfetch = \"\"\n",
            )
            .expect("write settings with keys");
            let mut settings = store.load_settings().expect("load");
            let expected: BTreeMap<String, String> = [
                ("stage_marked", "Ctrl+Shift+S"),
                ("launch_rocket", "Alt+F7"),
                ("refresh", "twice on the nose"),
                ("fetch", ""),
            ]
            .into_iter()
            .map(|(name, keys)| (name.to_string(), keys.to_string()))
            .collect();
            assert_eq!(settings.keys, expected, "every entry loads as it was written");

            // Written beside the other tables: none may swallow another.
            settings.history_columns.refs = Some(200);
            settings.workspace_tabs =
                vec![WorkspaceTabs { repository: "r".into(), tabs: vec!["r".into()], active: "r".into() }];
            store.save_settings(&settings).expect("save");
            let again = store.load_settings().expect("reload");
            assert_eq!(again, settings);
            assert_eq!(again.keys, expected, "and is saved untouched, known or not");
        });
    }

    #[test]
    fn an_old_settings_file_has_no_keys_and_none_are_written_until_one_is_changed() {
        with_store("keys_old", |store| {
            let path = store.path().expect("config path");
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("config dir");
            }
            std::fs::write(&path, "theme = \"DeepFocus\"\nrepository_shortcuts = []\n").expect("write old settings");
            let mut settings = store.load_settings().expect("load old settings");
            assert!(settings.keys.is_empty(), "every action keeps its default keys");

            store.save_settings(&settings).expect("save");
            let text = std::fs::read_to_string(&path).expect("file");
            assert!(!text.contains("[keys]"), "the table holds only what differs: {text}");

            settings.keys.insert("fetch".to_string(), "Alt+F7".to_string());
            store.save_settings(&settings).expect("save");
            let text = std::fs::read_to_string(&path).expect("file");
            assert!(text.contains("[keys]") && text.contains("fetch = \"Alt+F7\""), "{text}");
            assert_eq!(store.load_settings().expect("reload"), settings);
        });
    }

    #[test]
    fn the_agent_token_and_model_round_trip() {
        with_store("agent", |store| {
            let mut settings = store.load_settings().expect("default");
            settings.agent_token = "kilo-token".to_string();
            settings.agent_model = "kilo-auto/free".to_string();
            settings.last_repo_path = Some(r"D:\repo".to_string());
            store.save_settings(&settings).expect("save");
            assert_eq!(store.load_settings().expect("reload"), settings);
        });
    }
}
