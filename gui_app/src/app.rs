use std::sync::Arc;

use core_domain::{
    AppSettings, DomainError, FileDisposition, Patch, RepositoryGlance, ResetMode, Stash, ViewEvent, Worktree,
    WorktreeTabRetention,
};
use iced::widget::{pane_grid, text_editor};
use iced::Task;

use crate::changes::{filtered_marked_paths, matching_change_paths, ChangeChip, MarkedFile};
use crate::context_menu::{gitignore_pattern, ContextTarget, PageLink};
use crate::new_worktree::{CreatePrompt, Read, Upkeep};
use crate::worktree_removal::{RemovalCheck, RemovalOutcome, RemovalRequest, RemovePrompt};
use crate::jobs::{
    add_worktree_in_background, append_gitignore_in_background, branch_in_background,
    checkout_in_background, choose_repository_folder, stash_and_checkout_in_background,
    discard_hunk_in_background, discard_paths_in_background,
    edit_in_background, error_message, fetch_in_background, force_push_in_background, history_in_background,
    init_in_background, list_models_in_background, load_patch_in_background,
    load_part_in_background, open_repository_in_background, open_worktree_in_background, LoadPart,
    probe_worktree_in_background, pull_in_background, ReadKind,
    publish_in_background, push_in_background, push_to_upstream_in_background, remove_worktree_in_background, save_settings_in_background,
    apply_stash_commit_in_background, compare_in_background, lost_stashes_in_background, shell_stream, stage_hunk_in_background, stash_in_background,
    stop_shell, suggest_commit_in_background, undo_commit_in_background, commit_message_in_background, worktrees_in_background,
    check_worktree_in_background, missing_worktrees_in_background, upkeep_in_background, worktree_choices_in_background,
    branch_page_in_background, glance_in_background, remember_in_background,
    BranchAction,
    HistoryAction, SharedRepository, ShellEvent, StashAction, WorktreeEdit,
};
use crate::compare::{CompareSide, CompareState};
use crate::terminal::{ConsoleChange, LineKind};
use crate::layout::{self, HunkMode, LayoutPreset, RatioSlot, WorkspacePane};
use crate::selection::Selection;
use crate::session::{apply_retention, basename, same_path, SessionKey, WorktreeSession, DIFF_LINES_PER_PAGE};
use crate::theme::DesignTokens;
use crate::wip::{InspectTarget, WipRow, WorktreeProbe};
use crate::{
    RepositoryCloner, RepositoryInitialiser, RepositoryOpener, SettingsSaver, WorktreeOpener,
};

/// Rail visibility and hunk mode to restore when leaving [`HunkMode::Focus`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FocusRestore {
    pub files_rail_open: bool,
    pub inspector_open: bool,
    pub hunk_mode: HunkMode,
}

/// Repository handed from a background open into [`Message::RepositoryOpened`].
///
/// Wraps the trait object so [`Message`] can stay `Debug`.
#[derive(Clone)]
pub(crate) struct OpenedRepository(pub SharedRepository);

impl std::fmt::Debug for OpenedRepository {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OpenedRepository")
    }
}

/// Text-input id of the top-bar history search (focused by Ctrl+K).
pub(crate) const HISTORY_SEARCH_ID: &str = "history-search";
/// Scrollable id of the Diff pane, for jumping between differences.
pub(crate) const DIFF_SCROLL_ID: &str = "diff-scroll";
/// The rows a graph never scrolled yet is taken to show.
const UNSCROLLED_ROWS: f32 = 10.0;
/// Scrollable id of the history list, for putting it back where a tab left it.
pub(crate) const HISTORY_SCROLL_ID: &str = "history-scroll";
pub(crate) const COMPARE_DIFF_SCROLL_ID: &str = "compare-diff-scroll";
/// Repositories kept parked (tabs, drafts, selections) after another one is opened.
const MAX_PARKED_REPOSITORIES: usize = 8;
/// Text-input id of the stash dialog's message.
pub(crate) const STASH_MESSAGE_ID: &str = "stash-message";
/// Text-input id of the name field of the workspace dialogs.
pub(crate) const SET_NAME_ID: &str = "set-name";
/// Text-input id of the branches popup filter.
pub(crate) const BRANCH_POPUP_ID: &str = "branch-popup-filter";
/// Text-input id of the quick-open palette field.
pub(crate) const PALETTE_INPUT_ID: &str = "quick-open";
/// The palette's list of rows.
pub(crate) const PALETTE_LIST_ID: &str = "palette-list";
/// The tab strip's scrollable, for keeping the front tab in view.
pub(crate) const TAB_STRIP_SCROLL_ID: &str = "tab-strip";
/// Text-input id of the terminal's command line.
pub(crate) const SHELL_INPUT_ID: &str = "shell-input";
/// Text-input id of the Repositories filter.
pub(crate) const REPOSITORY_FILTER_ID: &str = "repository-filter";
/// Terminal height to start with, and its limits while dragging.
pub(crate) const TERMINAL_HEIGHT: f32 = 240.0;
const TERMINAL_MIN_HEIGHT: f32 = 110.0;
const TERMINAL_MAX_HEIGHT: f32 = 900.0;
/// What the terminal leaves of the window's height: the header, tabs and status bar, and enough
/// workspace to use.
const ROOM_ABOVE_TERMINAL: f32 = 360.0;

/// The open Ctrl+P palette: its query and the highlighted row among the ranked results.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct PaletteState {
    pub query: String,
    pub selected: usize,
    /// Quick-open, or picking a side or file for the Compare window.
    pub purpose: crate::palette::PalettePurpose,
    /// How far the list is scrolled, which decides the rows that are built.
    pub scroll: f32,
    /// The row being filed under a workspace, while the purpose is `FileInSet`.
    pub filing: Option<core_domain::WorkingSetItem>,
    /// What the Add window offers, worked out once when it opened (`AddToSet` only).
    pub places: Vec<crate::sidebar::Place>,
    /// The repository folder whose kind is being chosen, while the purpose is `Kind`.
    pub kind_of: Option<String>,
}

/// The list the arrow keys walk: the one the user last picked a row in. A fresh window starts
/// on the graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyList {
    Graph,
    Changes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListKeyName {
    Up,
    Down,
    Left,
    Right,
}

pub(crate) struct GitApp {
    /// Top-bar search: narrows the history table. Window-wide, not per tab.
    pub(crate) history_query: String,
    /// Quick-open palette, when showing.
    pub(crate) palette: Option<PaletteState>,
    /// One per open worktree tab. Empty on the welcome screen.
    pub(crate) sessions: Vec<WorktreeSession>,
    /// Index into `sessions` of the tab bound to the window.
    pub(crate) active: usize,
    /// Every worktree of the open repository, from `git worktree list`.
    pub(crate) worktree_catalogue: Vec<Worktree>,
    /// Worktrees git has a record of whose folder is missing.
    pub(crate) missing_worktrees: Vec<core_domain::MissingWorktree>,
    /// What the tab strip, the `+` list and the Explorer's Worktrees group draw, rebuilt after
    /// every message (`rebuild_sidebar`). Views read it and scan nothing.
    pub(crate) sidebar: crate::sidebar::SidebarModel,
    /// What `sidebar` was last built from (`sidebar::fingerprint`), so a message that changed
    /// none of it does not build it again.
    sidebar_inputs: Option<u64>,
    /// The folder of the tab in front when the tab strip was last scrolled to it; not saved.
    pub(crate) strip_front: Option<String>,
    pub(crate) catalogue_error: Option<String>,
    /// Worktrees without a tab, read through a transient adapter for their Working changes row.
    pub(crate) worktree_probes: Vec<WorktreeProbe>,
    /// Numbers each probe so a read that lands after a newer one is dropped.
    probe_generation: u64,
    /// A probe pass was asked for while the window was held; it starts once the window is free,
    /// so probes never compete with the load the user is waiting on.
    probes_pending: bool,
    /// A worktree shown in the Inspector without activating it. `None` shows the active tab.
    pub(crate) inspect: Option<InspectTarget>,
    /// The last WIP or worktree row click, to recognise a double-click (open in a tab).
    last_worktree_click: Option<(String, std::time::Instant)>,
    /// The `+` picker under the tab strip is showing the worktrees that are not open yet.
    pub(crate) tab_picker_open: bool,
    /// A create or remove prompt waiting for the user to confirm.
    pub(crate) worktree_prompt: Option<WorktreePrompt>,
    /// A `git worktree add` / `remove` is in flight; further confirms are ignored.
    pub(crate) worktree_busy: bool,
    /// The path being opened into a tab; further opens are ignored until it lands.
    pub(crate) worktree_opening: Option<String>,
    /// He asked for that tab himself: it lands marked `opened_by_hand`.
    worktree_opening_by_hand: bool,
    /// A tab of another repository to bring forward once that repository opens: (repository,
    /// worktree, by hand). By hand for his own press on a pin, a row or a row's tab; not for the
    /// app's own choice (a workspace pick's row, a failed warm check reopening). Set by
    /// `open_worktree_in` and `settle_warm_check`, consumed once when the repository's tabs are
    /// put back (`begin_tab_restore`) or taken back (`take_back`), cleared when the open fails.
    pub(crate) front_after_open: Option<(String, String, bool)>,
    /// A folder chosen from a workspace's Add window, while its repository opens: (workspace, folder).
    /// Set by `FolderForSetChosen`, consumed once when that repository has opened (it joins All and
    /// the workspace), cleared when the open fails.
    pub(crate) add_after_open: Option<(u32, String)>,
    /// The folder this repository was opened from. Its open tabs are remembered under it,
    /// whichever tab is first now.
    workspace_path: Option<String>,
    /// Putting back the tabs this repository had open at the last launch.
    tab_restore: TabRestore,
    /// Launch left the tab on screen unread, because another tab is on its way to the front
    /// (`launch_load`). Over once the tabs are put back, or cannot be: whichever tab is in front
    /// then loads (`load_shown_tabs`).
    front_tab_awaited: bool,
    /// The diff that has the caret, if one does: its keys (arrows, Ctrl+C, Ctrl+A) go to it.
    pub(crate) diff_focus: Option<crate::diff_select::Surface>,
    /// The find bar over a diff, while it is open.
    pub(crate) diff_find: Option<DiffFind>,
    /// A drag is held at a diff's top (false) or bottom (true) edge: keep scrolling that way.
    pub(crate) diff_autoscroll: Option<(crate::diff_select::Surface, bool)>,
    /// Height of the Diff pane, from its last scroll. Zero until it has scrolled.
    pub(crate) diff_viewport: f32,
    /// When the work that holds the window began: see [`Self::holding_label`].
    pub(crate) held_since: Option<std::time::Instant>,
    /// Right-click menu over a commit or local branch.
    pub(crate) context_menu: Option<crate::context_menu::ContextMenuState>,
    /// Commit id waiting for detach confirmation when the worktree is dirty.
    pub(crate) confirm_detach: Option<String>,
    /// Icon-button hover: key, title, when the pointer entered. Tip shows after two seconds.
    pub(crate) tip_hover: Option<(String, String, std::time::Instant)>,
    /// Tip key whose hover has lasted long enough to show the title.
    pub(crate) tip_ready_key: Option<String>,
    /// The last branch-tree click, to recognise a double-click (checkout).
    last_ref_click: Option<(String, std::time::Instant)>,
    /// Branch-tree filter text ("Branch or tag"). Window-wide.
    pub(crate) ref_filter: String,
    /// Authoritative, global settings. Fanned into each session's `AppState`.
    pub(crate) settings: AppSettings,
    /// True while a welcome-screen open/init/clone is in flight (no session yet).
    pub(crate) opening: bool,
    /// The open in progress, for the loading state. Set with `opening`.
    pub(crate) open_progress: Option<crate::opening::OpenProgress>,
    /// The last open that failed, with Retry and diagnostics. The workspace on screen is untouched.
    pub(crate) open_failure: Option<crate::opening::OpenFailure>,
    pub(crate) panes: pane_grid::State<WorkspacePane>,
    pub(crate) layout: LayoutPreset,
    ratios: [layout::LayoutRatios; LayoutPreset::COUNT],
    /// Rebuilt whenever [`Self::install_layout`] constructs a new pane grid.
    split_slots: Vec<(pane_grid::Split, RatioSlot)>,
    pub(crate) files_rail_open: bool,
    pub(crate) inspector_open: bool,
    pub(crate) hunk_mode: HunkMode,
    focus_restore: Option<FocusRestore>,
    pub(crate) branch_list_open: bool,
    /// The title row's arrow has its list of workspaces open, placed at this pointer position.
    pub(crate) set_list: Option<(f32, f32)>,
    pub(crate) branch_popup_filter: String,
    pub(crate) files_as_tree: bool,
    /// The keyboard shortcuts sheet is showing.
    pub(crate) shortcuts_open: bool,
    /// The lost-stash dialog, from the search starting to its result.
    pub(crate) lost_stashes: Option<LostStashesView>,
    /// The tab the lost-stash dialog was opened on: its search result and its Apply go there.
    lost_stashes_session: Option<SessionKey>,
    /// Stash commits applied from the open dialog, so their rows say so.
    pub(crate) lost_stashes_applied: Vec<String>,
    /// An Apply is running: the next one waits for it.
    pub(crate) lost_stash_applying: bool,
    /// Diff drawn side by side (true) or as one unified column.
    pub(crate) diff_split: bool,
    /// The diff shows every unchanged line, not only those near a change.
    pub(crate) diff_show_all: bool,
    /// How far each diff on show is zoomed, in steps from the code size of the settings. Kept
    /// while the app is open and never saved: the setting is one size for all of them.
    pub(crate) diff_zooms: std::collections::HashMap<(bool, String), i8>,
    /// Keyboard modifiers held now.
    modifiers: iced::keyboard::Modifiers,
    /// Window width from the last resize event; 0 until the first one.
    window_width: f32,
    /// Window height from the last resize event; 0 until the first one.
    window_height: f32,
    /// A close was asked for and its placement is being read or saved. Asking again exits at
    /// once, so nothing that fails on the way can keep the window open.
    closing: bool,
    /// Explorer width the user chose, kept when the window is resized.
    files_px: f32,
    /// The width chosen for the pinned column of repositories and worktrees, in px. It is drawn
    /// at [`Self::shown_sidebar_width`].
    sidebar_px: f32,
    /// That column's edge while it is held, and when it was last pressed, for a double click.
    pub(crate) sidebar_drag: Option<SidebarEdge>,
    last_sidebar_press: Option<std::time::Instant>,
    pub(crate) agent_models: Vec<String>,
    pub(crate) agent_models_error: Option<String>,
    /// Kilo is writing a commit message.
    pub(crate) agent_busy: bool,
    /// The model list is being read for Settings.
    pub(crate) agent_models_loading: bool,
    /// A Settings text box was typed in since the last save: it is written when Settings or the
    /// app closes, not on every key.
    pub(crate) settings_unsaved: bool,
    /// Scrollback and history. `terminal_log` mirrors its text for selection and copy.
    pub(crate) console: crate::terminal::Console,
    pub(crate) terminal_log: text_editor::Content,
    pub(crate) terminal_open: bool,
    /// Height the user dragged the terminal to.
    pub(crate) terminal_height: f32,
    /// Dragging the terminal's top edge: pointer y and height when the drag began.
    terminal_drag: Option<(f32, f32)>,
    /// Dragging a history column's edge: which column, and the pointer x and every column's
    /// width when it began.
    column_drag: Option<(HistoryColumn, f32, crate::history_index::Columns)>,
    /// The last press on a history column's edge, to tell a double-click (fit it again).
    last_column_press: Option<(HistoryColumn, std::time::Instant)>,
    /// The last changed file clicked, so a double-click does not select it and clear it again.
    last_file_click: Option<(MarkedFile, std::time::Instant)>,
    /// A row held by the pointer, in any of the lists that reorder by a drag. Transient: a
    /// repository switch ends it.
    pub(crate) list_drag: Option<crate::sidebar::ListDrag>,
    /// Whether the Worktrees section made room when its header was pressed, kept while the
    /// pointer is still on that header: see [`Self::worktrees_make_room`].
    worktrees_room_held: Option<bool>,
    /// Draft line for the interactive terminal.
    pub(crate) shell_input: String,
    /// A shell command is running in the active worktree.
    pub(crate) shell_busy: bool,
    /// Folder the next command starts in, after a `cd`. `None` is the active tab's folder.
    pub(crate) shell_cwd: Option<String>,
    /// Process of the running command, for Stop and Ctrl+C.
    shell_pid: Option<u32>,
    /// Numbers each command so output from one that was stopped cannot land in the next.
    shell_run: u64,
    /// The Repositories column folded to a rail is showing its list over the window.
    pub(crate) repositories_flyout: bool,
    pub(crate) repository_filter: String,
    /// The Compare window, when open.
    pub(crate) compare: Option<CompareState>,
    compare_generation: u64,
    /// The interactive shell: a pseudoconsole running pwsh, alive while the window is, folded
    /// panel or not. `None` until the terminal is first shown, or after the shell exited.
    pub(crate) pty: Option<terminal_widget::Terminal>,
    /// Why there is no shell: it could not start, or it exited.
    pub(crate) pty_error: Option<String>,
    /// The program `pty` runs, which is not the one in Settings if that was chosen since.
    pty_program: String,
    pty_next_id: u64,
    /// What every repository opened in this window has done, and what is running now.
    pub(crate) activity: crate::activity::ActivityLog,
    /// Keeps each repository's log between runs. A no-op until the composition root sets one.
    pub(crate) activity_store: crate::jobs::SharedActivityStore,
    /// Repository keys whose saved log has been asked for, so it is read once.
    activity_requested: Vec<String>,
    /// Which tab the bottom panel shows.
    pub(crate) bottom_tab: BottomTab,
    /// History list scroll offset and height in px, from its last scroll event, so only the
    /// rows in view are built.
    pub(crate) history_scroll: f32,
    pub(crate) history_viewport: f32,
    /// How far the history list is scrolled sideways. The columns are the same in every tab,
    /// so this is too.
    pub(crate) history_x: f32,
    /// Which list the arrow keys walk. Picking a commit sets `Graph`, picking a file `Changes`.
    pub(crate) key_list: KeyList,
    /// Repositories left for another one this run, each with its tabs exactly as they were.
    /// Opening one again takes it back instead of starting from scratch.
    parked: Vec<ParkedWorkspace>,
    /// The repository just come back to warm, and its tab in front, whose first quiet refresh's
    /// status read tells whether the kept connections still work. Ended by that read, by closing
    /// that tab, and by any switch.
    warm_check: Option<(String, crate::session::SessionId)>,
    /// Scroll the history and diff back to where the active tab left them, after this update.
    pub(crate) scroll_restore: bool,
    /// The Activity tab lists failures only.
    pub(crate) activity_failures_only: bool,
    /// Last error line of the running terminal command, for its activity entry.
    shell_last_error: Option<String>,
    /// The running terminal command was stopped by the user.
    shell_stopped: bool,
    pub(crate) list_models: crate::ModelLister,
    pub(crate) suggest_commit: crate::CommitSuggester,
    /// Stores a repository as the one reopened at launch. The opener does it for a full open;
    /// a warm return runs no opener, so it calls this. A no-op until the composition root sets one.
    pub(crate) remember_repository: crate::RepositoryRememberer,
    /// Finds and starts the Diff window. Not found until the composition root sets one.
    pub(crate) diff_window_launcher: crate::DiffWindowKeeper,
    /// `diff_window_launcher.found()`, asked once when the launcher is set and again only after
    /// a failed launch (on its thread): the real answer is a look at the disk, which `view`
    /// must never do (ADR 0007).
    pub(crate) diff_window_found: bool,
    pub(crate) diff_window: crate::diff_window::DiffWindowState,
    /// The Outgoing window, with what starts and feeds it. Nothing to start until the
    /// composition root sets it.
    pub(crate) outgoing: crate::outgoing_window::OutgoingWindow,
    /// Starts the user's editor for Jump to Source. None until the composition root sets one.
    pub(crate) editor: crate::EditorKeeper,
    /// Makes a repository on a host, for the Publish dialog. None until the composition root sets one.
    pub(crate) hosts: crate::HostsKeeper,
    /// Reads the branch and worktrees of repositories that are not open, from their files.
    pub(crate) glancer: crate::GlanceKeeper,
    pub(crate) git_programs: crate::GitProgramKeeper,
    /// `None` until Settings has looked.
    pub(crate) gits: Option<crate::git_choice::GitsHere>,
    /// What was last read of each listed repository, by `repository_key`. `None` is "asked,
    /// nothing readable". A later answer for the same repository replaces the earlier one.
    pub(crate) glances: Vec<(String, Option<RepositoryGlance>)>,
    /// A sidebar read is running on its thread. A second is not started beside it: a listed
    /// repository on an unreachable share could hold its thread for long.
    pub(crate) glance_in_flight: bool,
    /// A read was asked for while one ran; one more starts when that one answers.
    pub(crate) glance_again: bool,
    /// Where a finished launch leaves the window's ends: see [`Message::DiffWindowStarted`].
    pub(crate) diff_window_handoff: crate::diff_window::Handoff,
    /// Numbers the Diff window's text reads: bumped each time it follows the selection, so a
    /// read for an older selection is dropped when it lands.
    pub(crate) diff_texts_generation: u64,
    pub(crate) error: Option<String>,
    /// A parked repository's failure ("In {repository}: …") that came while the worktree dialog was
    /// open. That dialog shows the error line as its own, so it waits there and goes to the error
    /// line once the dialog closes.
    pub(crate) parked_error: Option<String>,
    /// Status-bar error shows full text when true; first line only when false.
    pub(crate) error_expanded: bool,
    pub(crate) tokens: DesignTokens,
    pub(crate) settings_panel: crate::settings_panel::SettingsPanel,
    pub(crate) dock: crate::dock_drag::DockDrag,
    /// The repository Settings shows, while it is open.
    pub(crate) repository_settings: Option<crate::repository_settings::RepositorySettings>,
    /// Paths to discard after the confirm dialog (one file, or every match under a folder).
    pub(crate) confirm_discard: Option<Vec<MarkedFile>>,
    pub(crate) confirm_drop: Option<Stash>,
    /// The repository whose Forget is being asked about: it has an order, hidden marks or pins
    /// that would go with it. Not carried across a repository switch.
    pub(crate) confirm_forget: Option<String>,
    pub(crate) branch_prompt: Option<BranchPrompt>,
    pub(crate) ref_prompt: Option<crate::ref_admin::RefPrompt>,
    /// The Custom actions dialog, and the action that is running. Not a tab's: an action goes
    /// on running when another tab is chosen.
    pub(crate) custom_actions: crate::custom_actions::CustomActions,
    /// The dialog that changes commits, while it is open.
    pub(crate) tidy: Option<crate::tidy::TidyDialog>,
    pub(crate) history_prompt: Option<HistoryPrompt>,
    /// What the merge being asked about would do: the name it was worked out for, and the
    /// answer. Read off-thread while the Merge dialog is open; nothing in the repository moves.
    pub(crate) merge_preview: Option<(String, MergePreviewState)>,
    pub(crate) stash_prompt: Option<StashPrompt>,
    /// The workspace dialog being asked, if any. Carried across a repository switch.
    pub(crate) set_prompt: Option<SetPrompt>,
    /// Why the name in `set_prompt` was refused by the last submit. Cleared by the next keystroke.
    pub(crate) set_prompt_fault: Option<core_domain::SetNameFault>,
    /// The Clone window, while it is open.
    pub(crate) clone_dialog: Option<CloneDialog>,
    /// The folder the last clone went into: the next one starts there.
    last_clone_parent: Option<String>,
    open_repository: RepositoryOpener,
    /// Opens a linked worktree into a tab without remembering it.
    open_worktree: WorktreeOpener,
    initialise: RepositoryInitialiser,
    clone_repository: RepositoryCloner,
    pub(crate) save_settings: SettingsSaver,
}

/// A history column. Each one's right edge can be dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HistoryColumn {
    Refs,
    Graph,
    Description,
    Date,
    Author,
    Commit,
}

impl HistoryColumn {
    /// Every column, left to right.
    pub(crate) const ALL: [HistoryColumn; 6] = [
        HistoryColumn::Refs,
        HistoryColumn::Graph,
        HistoryColumn::Description,
        HistoryColumn::Date,
        HistoryColumn::Author,
        HistoryColumn::Commit,
    ];

    pub(crate) fn title(self, zone: core_domain::ZoneChoice) -> &'static str {
        match self {
            HistoryColumn::Refs => "Refs",
            HistoryColumn::Graph => "Graph",
            HistoryColumn::Description => "Description",
            // The computer's own zone needs no name.
            HistoryColumn::Date => match zone {
                core_domain::ZoneChoice::Computer => "Date",
                core_domain::ZoneChoice::Utc => "Date (UTC)",
            },
            HistoryColumn::Author => "Author",
            HistoryColumn::Commit => "Commit",
        }
    }

    /// Its width among the columns as drawn.
    pub(crate) fn width_in(self, drawn: &crate::history_index::Columns) -> f32 {
        match self {
            HistoryColumn::Refs => drawn.refs,
            HistoryColumn::Graph => drawn.graph,
            HistoryColumn::Description => drawn.description,
            HistoryColumn::Date => drawn.when,
            HistoryColumn::Author => drawn.author,
            HistoryColumn::Commit => drawn.hash,
        }
    }

    /// Right of Description, which shares the space with it until it is sized.
    fn follows_description(self) -> bool {
        matches!(self, HistoryColumn::Date | HistoryColumn::Author | HistoryColumn::Commit)
    }

    /// The narrowest a drag may make it.
    fn min_width(self) -> f32 {
        match self {
            HistoryColumn::Graph => crate::view::MIN_GRAPH_COL_WIDTH,
            HistoryColumn::Description => 80.0,
            _ => 40.0,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// Reload the active session (toolbar, shortcut, welcome-screen open).
    RefreshRepository,
    /// The first load after launch: the tab that will be in front, and no other.
    LaunchLoad,
    /// Reload the session at this path. Background finishes use this, never the pathless form.
    RefreshSession(SessionKey),
    CheckoutBranch(String),
    CommitMessageChanged(String),
    /// An edit in the commit body (a multi-line editor under the summary).
    CommitBodyEdited(text_editor::Action),
    /// Enter in the summary: carry on typing in the body.
    FocusCommitBody,
    EditWorktree(WorktreeEdit),
    /// A load's graph part (history, branches, tags), or a whole load (opening a repository).
    /// Ends `loading`, which lifts the loading cover.
    RepositoryLoaded(SessionKey, Vec<ViewEvent>),
    /// A part read behind the graph (status and line counts, or stashes, unpushed and remotes),
    /// for the load with this generation. Leaves `loading` alone.
    RepositoryDetailsLoaded(SessionKey, u64, LoadPart, Vec<ViewEvent>),
    CheckoutFinished(SessionKey, Result<(), DomainError>),
    Fetch,
    FetchFinished(SessionKey, Result<(), DomainError>),
    /// The auto-fetch interval (Settings → Git) came round: fetch the tab in front if it is idle.
    AutoFetchTick,
    /// An automatic fetch ended; `Ok(true)` when git reported a change.
    AutoFetchFinished(SessionKey, Result<bool, DomainError>),
    Push,
    /// Push a branch that has no upstream to this remote and track it. Ends in `PushFinished`.
    Publish(String),
    PushFinished(SessionKey, Result<(), DomainError>),
    /// Open the force push confirm for the active tab's diverged branch.
    AskForcePush,
    /// The user said yes to the force push confirm.
    ConfirmForcePush,
    /// The guard the force push used, or why git refused it.
    ForcePushFinished(SessionKey, Result<core_domain::ForceGuard, DomainError>),
    Pull,
    PullFinished(SessionKey, Result<(), DomainError>),
    WorktreeEditFinished(SessionKey, WorktreeEdit, Result<(), DomainError>),
    /// Show the native folder dialog.
    ChooseRepositoryFolder,
    PaneResized(pane_grid::ResizeEvent),
    /// Ctrl, Shift… as now held, for Ctrl- and Shift-click in the working tree.
    ModifiersChanged(iced::keyboard::Modifiers),
    BranchPopupFilterChanged(String),
    /// A branch row in the branches popup: its menu opens at the pointer.
    BranchPopupPick { name: String, remote: bool },
    /// Right-click on a working-tree file: the menu acts on the selection.
    ChangeContextMenu { path: String, place: FileDisposition },
    /// The window is this size now.
    WindowResized(iced::Size),
    /// The window opened: put it back where it was.
    WindowOpened(iced::window::Id),
    /// The window's close button, Alt+F4 and the like.
    WindowCloseRequested(iced::window::Id),
    /// Where the closing window is, once read. Saved, then the app exits.
    WindowPlacementRead(Option<core_domain::WindowPlacement>),
    SetLayout(LayoutPreset),
    ToggleFilesRail,
    /// Fold the Inspector to a rail at the window's edge, or open it again.
    ToggleInspector,
    /// Collapse or expand one Explorer accordion section for the active session.
    ToggleExplorerSection(crate::session::ExplorerSection),
    /// Branch-tree filter text changed.
    RefFilterChanged(String),
    /// Open or close a branch-tree folder by key.
    ToggleRefFolder(String),
    /// A branch in the tree was clicked: filter the log to it; a second click soon after
    /// checks out a local branch.
    RefClicked { name: String, remote: bool },
    /// Drop the log's branch filter.
    ClearBranchFilter,
    /// The filter bar's Branch ▾: All, HEAD, or one branch.
    BranchChoicePicked(crate::log_filter::LogChoice),
    /// The filter bar's User ▾: All, or one author.
    AuthorChoicePicked(crate::log_filter::LogChoice),
    ToggleBranchList,
    ShowWorkingTree,
    /// A click on a changed file's row: select it, or clear the selection when it is the only
    /// file selected.
    FileRowClicked { path: String, place: FileDisposition },
    /// The box on a folder row: mark every file under it, or unmark them when all are marked.
    ToggleFolderMark { prefix: String, place: FileDisposition },
    /// Escape while a text field has focus: dismisses, but never clears the chosen files.
    EscapeWhileTyping,
    FocusFile {
        path: String,
        place: FileDisposition,
    },
    ToggleFileMark {
        path: String,
        place: FileDisposition,
    },
    SelectAllFiles,
    ClearFileSelection,
    ChangeFilterChanged(String),
    ToggleChangeChip(ChangeChip),
    SetFileTree(bool),
    /// Fold or unfold a folder row in the changes tree.
    ToggleChangeDir {
        prefix: String,
        place: FileDisposition,
    },
    /// Fold or unfold a Staged / Unstaged / Untracked section.
    ToggleChangeSection(FileDisposition),
    /// Narrow the Diff pane to one path of the current commit/tag patch set.
    FocusDiffPath(String),
    /// Clear [`GitApp::focused_diff_path`] and show every file again.
    ClearDiffFocus,
    /// Dismiss the status-bar error.
    ClearError,
    /// Expand or collapse the status-bar error detail.
    ToggleErrorDetail,
    /// Cycle Columns → InspectorOverDiff → Stacked.
    CycleLayout,
    SetHunkMode(HunkMode),
    /// Beside ↔ Wide (Focus is explicit via [`Message::SetHunkMode`]).
    CycleHunkMode,
    /// Run one catalogue action, or say why it cannot run now.
    RunAction(crate::actions::ActionId),
    /// Open or close the keyboard shortcuts sheet.
    ToggleShortcuts,
    /// Escape: dismiss prompts, errors, overlays, then clear diff focus.
    Escape,
    StageMarked,
    UnstageMarked,
    /// `None` means the dialog was cancelled.
    RepositoryFolderChosen(Option<String>),
    /// Replace the current adapter with the repository at this path.
    OpenRepository(String),
    /// Result of [`Message::OpenRepository`] after the opener finishes off-thread.
    RepositoryOpened(String, Result<crate::opening::OpenedWorkspace, crate::opening::OpenFailure>),
    /// Open the path of the last failed open again.
    RetryOpen,
    /// Hide the failed-open banner.
    DismissOpenFailure,
    /// Put the failed open's diagnostics on the clipboard.
    CopyOpenDiagnostics,
    /// Select the row the ribbon describes.
    Select(Selection),
    OpenSettings,
    /// Settings was taken by its title bar.
    SettingsDragStarted,
    /// Settings is held and the pointer moved. Sent only during the drag.
    SettingsDragMoved(iced::Point),
    /// A mouse button went down anywhere. Sent only while Settings is open, to tell whether the
    /// panel or the app is in use.
    PointerPressed,
    /// A drop-down in Settings opened, or closed with nothing chosen.
    SettingsMenuOpened(crate::settings_panel::SettingId),
    SettingsMenuClosed(crate::settings_panel::SettingId),
    /// Something was chosen from a drop-down in Settings.
    SettingsChosen(Box<Message>),
    RefreshAgentModels,
    AgentTokenChanged(String),
    AgentModelChosen(String),
    AgentModelsLoaded(crate::ModelList),
    SuggestCommit,
    /// The session path is captured when the suggestion is spawned.
    CommitSuggested(SessionKey, crate::CommitSuggestion),
    /// Open the lost-stash dialog and start the search on the active tab.
    FindLostStashes,
    /// The search finished for this tab.
    LostStashesFound(SessionKey, Result<Vec<core_domain::LostStash>, DomainError>),
    /// Apply the stash commit with this id; the stash stays findable.
    ApplyLostStash(String),
    /// An apply finished for this tab: the commit it applied, and how it went.
    LostStashApplied(SessionKey, String, Result<(), DomainError>),
    CloseLostStashes,
    ToggleTerminal,
    #[expect(dead_code, reason = "the line-based console the PTY terminal replaced; nothing sends this. Removing it, and what only it reaches, is its own change")]
    TerminalEdited(text_editor::Action),
    ClearTerminal,
    /// User typed in the terminal command field.
    #[cfg_attr(not(test), expect(dead_code, reason = "the line-based console the PTY terminal replaced; nothing sends this. Removing it, and what only it reaches, is its own change"))]
    ShellInputChanged(String),
    /// User pressed Enter to run the terminal command.
    #[cfg_attr(not(test), expect(dead_code, reason = "the line-based console the PTY terminal replaced; nothing sends this. Removing it, and what only it reaches, is its own change"))]
    ShellSubmit,
    /// Output, start or end of the command numbered `run`.
    Shell(u64, ShellEvent),
    /// Stop button, or Ctrl+C while the command line has focus.
    ShellInterrupt,
    /// Output, resize, selection… from the interactive shell.
    Pty(terminal_widget::Event),
    /// Start a fresh shell after the last one exited or failed to start.
    RestartShell,
    /// Ctrl+C anywhere; stops the command only when the command line has focus.
    CtrlCPressed,
    /// Ctrl+C was pressed; `focused` says whether the command line had focus.
    ShellCtrlC { focused: bool },
    /// Up / Down. `focused` says whether the command line had focus.
    ShellHistory { step: i32, focus: KeyFocus },
    /// Click in the terminal: put the caret on the command line.
    #[expect(dead_code, reason = "the line-based console the PTY terminal replaced; nothing sends this. Removing it, and what only it reaches, is its own change")]
    FocusShell,
    /// The terminal's top edge was grabbed.
    TerminalDragStart,
    /// The mouse button went up anywhere.
    PointerReleased,
    /// The window lost focus while a list row was held: the release will never be heard, so the
    /// drag ends here without dropping or clicking anything.
    ListDragCancelled,
    /// The sidebar's edge was pressed: to drag it, or the second press of a double click, which
    /// gives it its standard width.
    SidebarEdgePressed,
    /// The pointer moved while the sidebar's edge is held.
    SidebarEdgeMoved {
        x: f32,
    },
    /// Pin or unpin the Repositories column.
    ToggleRepositoriesPinned,
    /// Show or hide the Repositories list over the window while the column is unpinned.
    ToggleRepositoriesFlyout,
    RepositoryFilterChanged(String),
    /// Take a repository off the Repositories list. The folder is left alone.
    ForgetRepository(String),
    /// Forget the repository the question is about, with what was arranged for it.
    ConfirmForgetRepository,
    /// Leave the repository listed, and everything arranged for it as it was.
    CancelForgetRepository,
    /// The pointer went down on a row of a list that reorders: a drag, or a click if it never
    /// leaves the row.
    ListPressed { list: crate::sidebar::ListId, item: String, click: crate::sidebar::ListClick },
    /// While a drag is on, the pointer entered this row.
    ListDragOver(String),
    /// While a drag is on, the pointer left the list: letting go now drops nothing.
    ListDragLeft,
    /// A menu's "Move up", "Move down" or "Move to top".
    ListMoved { list: crate::sidebar::ListId, item: String, to: core_domain::ListMove },
    /// Choose the Repositories list's order: his own, or A–Z. Saved.
    RepositorySortChosen(core_domain::ListSort),
    /// Fold or unfold one kind's group of the Repositories list. Saved.
    KindFoldToggled(core_domain::RepoKind),
    /// Fold or unfold one group of a kind split by organisation (`None`: the one with none). Saved.
    OrgFoldToggled { kind: core_domain::RepoKind, org: Option<String> },
    /// Fold one group of a grouped workspace, or open it again.
    SetGroupFoldToggled { set: u32, kind: core_domain::RepoKind, org: Option<String> },
    /// Fold the rows of one repository in a workspace, or open them again.
    SetRepositoryFoldToggled { set: u32, repository: String },
    /// Group the Repositories list by kind, or stop. Saved.
    GroupByKindToggled,
    /// Open the Kind list for this repository folder.
    AskKind(String),
    /// His choice of kind for a repository; `None` is Automatic. Saved.
    KindChosen { repository: String, kind: Option<core_domain::RepoKind> },
    /// Open the Organisation list for this repository folder (a Backend or a Frontend).
    AskOrganisation(String),
    /// His choice of organisation for a repository: `None` is Automatic, `Some(None)` a deliberate
    /// "None". Saved.
    OrganisationChosen { repository: String, choice: Option<Option<String>> },
    /// Fold or unfold a part of the sidebar. Saved.
    SidebarFoldToggled(crate::sidebar::SidebarFold),
    /// The pointer left the Worktrees header after a press on it. Sent once per press.
    WorktreesHeaderLeft,
    /// Switch the open repository's worktrees between the user's order and A–Z.
    WorktreeSortToggled,
    /// The star of a sidebar row: pin the worktree of `repository`, or unpin it.
    WorktreePinToggled { repository: String, path: String },
    /// The eye of a sidebar row of the open repository: hide the worktree, or show it again.
    WorktreeHiddenToggled { path: String },
    /// A click on a sidebar worktree row. Another repository's worktree opens that repository
    /// first and puts the worktree's tab in front.
    SidebarWorktreeClicked { repository: String, path: String },
    /// A chip of the title row: this workspace (a working set), or All with `None`. Ignored while
    /// a repository opens. Saved; opens the row last in front there, if no row is in front.
    WorkingSetPicked(Option<u32>),
    /// A click on a row of the picked workspace: `folder` is the row's own folder.
    SetRowClicked { folder: String },
    /// The `×` of a row of a workspace: takes the row out of that workspace and nothing else.
    RemoveFromSet { set: u32, folder: String },
    /// Ask for a new workspace's name and look. `filing` is the row that goes in first, and then the
    /// workspace is not picked.
    AskNewSet { filing: Option<core_domain::WorkingSetItem> },
    /// Edit a workspace's name, colour and icon.
    AskEditSet(u32),
    /// Delete a workspace: at once when it is empty, else after the question.
    AskDeleteSet(u32),
    /// Ask for his own name for a row of a workspace.
    AskRenameSetRow { set: u32, folder: String },
    /// Open the Add window on every listed repository and worktree, for this workspace.
    AskAddToSet(u32),
    /// Open the window that lists the workspaces to file this row under.
    AskFileInSet(core_domain::WorkingSetItem),
    /// Put this row at the end of this workspace. Opens nothing, and the workspace is not picked.
    AddToSet { set: u32, item: core_domain::WorkingSetItem },
    /// The Add window's last entry: ask for a folder to open and add to this workspace.
    ChooseFolderForSet(u32),
    /// The folder dialog of `ChooseFolderForSet` answered.
    FolderForSetChosen(u32, Option<String>),
    /// A keystroke in the workspace dialog's name field.
    SetPromptName(String),
    SetPromptColour(core_domain::SetColour),
    SetPromptIcon(core_domain::SetIcon),
    /// Create, Save, Rename or Delete, whichever the dialog offers.
    SetPromptSubmitted,
    SetPromptCancelled,
    /// A workspace's chip a step to the left or right.
    SetMoved { id: u32, to: core_domain::ListMove },
    /// The title row's arrow: open its list of workspaces at the pointer, or close it.
    SetListToggled,
    /// Settings: how the header draws the app name.
    HeaderMarkChosen(core_domain::HeaderMark),
    /// Open the Compare window: a file (else the selected or first changed file), and
    /// optionally the revision to compare the working tree against.
    OpenCompare { path: Option<String>, against: Option<String> },
    ComparePathChanged(String),
    /// Run the compare for the path typed.
    ComparePathSubmitted,
    /// A changed file picked from the list.
    ComparePathPicked(String),
    /// A side picked from a list: `left` true for the left side.
    CompareSidePicked { left: bool, side: CompareSide },
    /// Open the palette to pick a Compare side or file (Ctrl+P over Compare picks the file).
    /// Pressed again for the same pick, it closes.
    OpenComparePicker(crate::palette::PalettePurpose),
    /// What `git mergetool` would run in the tab Compare was opened from.
    MergeToolFound { session_path: String, result: Result<Option<String>, DomainError> },
    /// What merging `name` would do, for the Merge dialog.
    MergePreviewLoaded { name: String, result: Result<core_domain::MergePreview, DomainError> },
    /// Open the first file still in conflict in the merge tool.
    ResolveNextConflict,
    /// Resolve this conflicted file in the merge tool Compare found.
    OpenMergeTool(String),
    CompareDraftChanged { left: bool, text: String },
    /// Enter in a side's revision field.
    CompareDraftSubmitted { left: bool },
    CompareSwap,
    CompareLoaded { generation: u64, result: Result<Patch, DomainError> },
    CloseCompare,
    /// A repository's saved activity log was read.
    ActivityLoaded(String, Vec<core_domain::ActivityRecord>),
    /// A finished action was written to disk. No UI effect.
    ActivitySaved,
    /// Open the bottom panel on the Activity tab.
    ShowActivity,
    SetBottomTab(BottomTab),
    ToggleActivityFailuresOnly,
    /// Forget the active repository's log, here and on disk.
    ClearActivity,
    /// Redraw the status bar while an action runs or its result is showing.
    ActivityTick,
    /// The history list scrolled: its offset and visible height in px.
    HistoryScrolled { x: f32, offset: f32, height: f32, content: f32 },
    /// The Diff pane scrolled: where to, and how tall it is.
    DiffViewport { offset: f32, height: f32 },
    /// A press on the diff's text: place the caret, or take the word or the line.
    DiffPress {
        surface: crate::diff_select::Surface,
        pane: crate::diff_select::Pane,
        pos: crate::diff_select::Pos,
        grain: crate::diff_select::Grain,
        /// Characters that fit across a column, as measured by the press.
        visible: usize,
    },
    /// The pointer moved with the button held: the selection follows. `y` is the pointer's
    /// height in the list, to tell when it is at the top or bottom edge.
    DiffDrag { surface: crate::diff_select::Surface, pos: crate::diff_select::Pos, y: f32 },
    /// A drag is held at an edge: scroll one line further and take it into the selection.
    DiffAutoscroll,
    /// Scroll a diff's text sideways by this many characters.
    DiffScrollX { surface: crate::diff_select::Surface, by: i32 },
    /// The bar under a diff was dragged: its text starts at character `first`, and `visible`
    /// characters fit across a column.
    DiffScrollXTo { surface: crate::diff_select::Surface, first: usize, visible: usize },
    /// Ctrl and the wheel, or Ctrl with + or -, over a diff: its text a size larger or smaller.
    DiffZoom { surface: crate::diff_select::Surface, by: i8 },
    /// What the find bar searches for changed.
    DiffFindChanged(String),
    /// The next match (true) or the previous one.
    DiffFindStep(bool),
    DiffFindClose,
    /// The Compare window's diff scrolled: where to, and how tall it is.
    CompareDiffScrolled { offset: f32, height: f32 },
    /// A key while the diff has the caret.
    DiffKey(crate::diff_select::DiffKey),
    /// A press elsewhere: that diff gives up the caret and keeps its selection.
    DiffBlur(crate::diff_select::Surface),
    /// The history's own scrollbar was dragged or its track pressed. `end` is the thumb at
    /// the bottom of its track: go to the true end, whatever the estimate of `content` says.
    HistoryScrollTo { offset: f32, end: bool, height: f32, content: f32 },
    /// The Diff pane scrolled to this offset in px.
    DiffScrolled(f32),
    /// The next chunk of a tab's history arrived (streamed in the background).
    HistoryPageLoaded(SessionKey, Result<Vec<core_domain::Commit>, DomainError>),
    CloseSettings,
    /// A section was picked from Settings' list: the page goes to it.
    SettingsSectionChosen(crate::settings_panel::SettingsSection),
    /// Typing in Settings' search box.
    SettingsSearchChanged(String),
    /// Settings' page scrolled to `offset` of the `reach` it can.
    SettingsScrolled { offset: f32, reach: f32 },
    /// Where the headings on that page are, for the list to mark the one in front.
    SettingsMeasured { tops: Vec<(crate::settings_panel::SettingsSection, f32)>, offset: f32, reach: f32 },
    /// Show (true) or hide Unversioned Files in the changes list: Settings → Changes, or the
    /// Hide / Show links in the list itself.
    ShowUntrackedChanged(bool),
    ChangeCheckboxesChanged(bool),
    /// The history as cards (true) or as the table.
    HistoryCardsChanged(bool),
    /// The dock was taken by its grip; then where its card is, and where the pointer goes.
    DockDragStarted,
    DockMeasured(iced::Rectangle),
    DockDragMoved(iced::Point),
    /// Fetch, Pull, Push and Stash go to the header, the floating dock, or out of sight.
    SyncDockPlaced(core_domain::DockPlace),
    /// Disk write finished. No UI effect; keeps the task from being discarded silently.
    SettingsSaved,
    /// A warm return's repository was stored as the one reopened at launch. No UI effect.
    RepositoryRemembered,
    /// Settings: an installed font, or the default (an empty name), for one part of the window.
    FontChosen { role: crate::appearance::FontRole, name: String },
    /// Look an installed font up for one part of the window.
    OpenFontPicker(crate::appearance::FontRole),
    /// Typing in the box beside a size's slider.
    SettingsSizeTyped(crate::settings_panel::SettingId, String),
    /// Enter in that box.
    SettingsSizeSubmitted,
    /// A font's own size, or `None` to follow the UI size.
    FontSizeChosen { role: crate::appearance::FontRole, size: Option<u8> },
    /// The user picked a worktree tab retention mode in Settings.
    WorktreeRetentionChosen(WorktreeTabRetention),
    /// A choice under Settings → Git changed; the whole group as it now stands.
    GitBehaviourChanged(core_domain::GitBehaviour),
    /// The zone, the clock or the graph's dates chosen under Settings → Appearance.
    DatesChosen(core_domain::DateChoices),
    /// What the repository in front does its own way in the app's settings.
    RepositoryChoicesChosen(core_domain::RepositoryChoices),
    /// A box of Settings → This repository was typed in; written with `RepositorySettingsDone`,
    /// on the next press, or when Settings closes.
    RepositorySettingTyped(core_domain::RepositoryKey, String),
    RepositorySettingsDone,
    /// `None` is as everywhere.
    RepositorySettingChosen(core_domain::RepositoryKey, Option<String>),
    RepositoryConfigRead {
        root: String,
        /// Why git did not write what was chosen.
        refused: Option<String>,
        config: Result<core_domain::RepositoryConfig, DomainError>,
        /// Line endings were chosen, so which files count as changed is read again.
        line_ends: bool,
    },
    /// The tab width or what diffs do about line ends.
    DiffsChosen(core_domain::DiffChoices),
    /// The length a commit's summary should stay within; 0 is off.
    SummaryGuideChosen(u16),
    LookChosen(core_domain::LookChoices),
    /// What the system says for apps: light, or dark.
    SystemThemeSeen {
        light: bool,
    },
    /// Typing in the Editor command box.
    EditorCommandChanged(String),
    /// A ready-made editor command picked from the list: it fills the box.
    EditorCommandChosen(String),
    /// The terminal's program was typed; saved when Settings closes.
    TerminalCommandChanged(String),
    TerminalCommandChosen(String),
    /// The folder every clone starts in was typed; saved when Settings closes. Empty: remembered.
    CloneFolderChanged(String),
    CloneFolderBrowse,
    GitsRead(crate::git_choice::GitsHere),
    GitProgramBrowse,
    /// Empty is the first on PATH; `None` is a dialog that was closed.
    GitProgramPicked(Option<String>),
    /// What was picked, and what it said it is.
    GitProgramChosen(String, Result<core_domain::GitProgram, DomainError>),
    CloneFolderChosen(Option<String>),
    PatchLoaded {
        session: SessionKey,
        generation: u64,
        result: Result<Vec<Patch>, DomainError>,
    },
    /// Draw another page of diff lines in the diff pane.
    ShowMoreDiff,
    /// Side by side ↔ unified.
    ToggleDiffSplit,
    /// Show every unchanged line of the diff, or fold them all away again.
    ToggleDiffUnchanged,
    /// The fold that starts at line `first` of the new version was pressed.
    OpenDiffFold { surface: crate::diff_select::Surface, path: String, first: u32 },
    DiffFileRead(crate::diff_folds::FileRead),
    DiffColoursRead(crate::code_colours::ColoursRead),
    /// The code of the diff the Diff window was sent as `seq` is coloured; `None` for a kind of
    /// file that is left to the window.
    WindowColoursRead { seq: u64, colours: Option<core_domain::CodeColours> },
    /// The mark of the difference that starts at row `line` was pressed.
    ShowDiffLine { surface: crate::diff_select::Surface, line: usize },
    /// Start the Diff window, or close it. The Diff pane steps aside while it is on.
    ToggleDiffWindow,
    /// The window started and said `hello` (its ends wait in `diff_window_handoff`), or why not.
    DiffWindowStarted(Result<(), DomainError>),
    /// What the window said; `None` when its output ended.
    DiffWindowEvent(Option<Result<core_domain::FromWindow, DomainError>>),
    /// The two texts of the diff the Diff window is to show. `generation` is the read's
    /// `diff_texts_generation`: an older read is dropped.
    DiffTextsLoaded {
        session: SessionKey,
        generation: u64,
        result: Result<crate::diff_window::DiffRead, DomainError>,
    },
    /// Jump to Source started the user's editor, or why not, ready to show.
    EditorOpened(Result<(), String>),
    /// The Outgoing window: opening it, what it says, and what was read for it.
    Outgoing(crate::outgoing_window::OutgoingMessage),
    /// Jump to the next (true) or previous difference.
    StepDiffChange(bool),
    AskDiscard,
    CancelDiscard,
    ConfirmDiscard,
    DiscardFinished(SessionKey, Result<(), DomainError>),
    /// Finished appending patterns to `.gitignore`.
    IgnoreFinished(SessionKey, Result<(), DomainError>),
    /// Stage a hunk, or only `lines` of it.
    StageHunk {
        path: String,
        index: usize,
        lines: Option<core_domain::LineChoice>,
    },
    /// Discard a hunk, or only `lines` of it; for a staged file, take them out of the index.
    DiscardHunk {
        path: String,
        index: usize,
        lines: Option<core_domain::LineChoice>,
    },
    HunkFinished(SessionKey, Result<(), DomainError>),
    ChooseInitFolder,
    InitFolderChosen(Option<String>),
    InitRepository(String),
    InitFinished(String, Result<(), DomainError>),
    /// Open the Clone window.
    OpenClone,
    CloneInputChanged(String),
    CloneParentChanged(String),
    CloneNameChanged(String),
    CloneBranchChanged(String),
    CloneBrowse,
    CloneParentChosen(Option<String>),
    StartClone,
    /// Stop a running clone, or close the window when nothing runs.
    CancelClone,
    CloneEvent(crate::jobs::CloneEvent),
    StashPush,
    /// Open the stash dialog for these paths (empty: every tracked change).
    AskStash(Vec<String>),
    StashMessageChanged(String),
    StashUntrackedToggled(bool),
    ConfirmStash,
    CancelStash,
    MergeTargetPicked(String),
    MergeNoFfToggled(bool),
    /// Ask before stopping the merge, rebase… in progress.
    AbortOperation,
    ConfirmAbort,
    /// Leave out the commit a rebase, cherry-pick or revert is stopped at; asks when that loses work.
    SkipOperation,
    ConfirmSkip,
    /// Push a branch that follows one of another name: under its own, or to the one it follows.
    ConfirmPushOwnName,
    ConfirmPushUpstream,
    /// Stop the fetch, pull or push in the tab in front.
    CancelRemote,
    /// Commit the merge, or continue the rebase…, once conflicts are resolved.
    ContinueOperation,
    /// Keep one side of a conflicted file and stage it.
    ResolveConflict { path: String, side: core_domain::ConflictSide },
    /// `git add` a conflicted file the user fixed by hand.
    MarkResolved(String),
    StashApply(Stash),
    StashPop(Stash),
    AskDropStash,
    CancelDropStash,
    ConfirmDropStash,
    StashFinished(SessionKey, Result<(), DomainError>),
    AskCreateBranch,
    /// Open the New Branch dialog at any ref or commit (context menus).
    AskCreateBranchFrom(String),
    /// The New Branch dialog's "Checkout branch" box.
    BranchCheckoutToggled(bool),
    /// The Create dialog's "Publish to <remote>" box.
    BranchPublishToggled(bool),
    AskRenameBranch,
    AskDeleteBranch,
    BranchNameChanged(String),
    ConfirmBranch,
    CancelBranch,
    /// The switch prompt: check out and carry the working changes along.
    SwitchBringingChanges,
    /// The switch prompt: stash the changes, check out, then pop them on the new branch.
    SwitchStashingChanges,
    BranchFinished(SessionKey, Result<(), DomainError>),
    /// Everything about tags.
    Refs(crate::ref_admin::RefMessage),
    /// Custom actions on the dock: the dialog, and what a running action reports.
    Custom(crate::custom_actions::CustomMessage),
    /// The history of one file, in place of the graph.
    FileHistory(crate::file_history::FileHistoryMessage),
    Blame(crate::blame::BlameMessage),
    BranchRemoval(crate::branch_removal::BranchRemovalMessage),
    /// Changing commits that are already made.
    Tidy(crate::tidy::TidyMessage),
    AskCherryPick,
    AskRevert,
    AskReset,
    AskMerge,
    AskRebase,
    CancelHistory,
    ConfirmCherryPick,
    ConfirmRevert,
    ConfirmReset(ResetMode),
    ConfirmMerge,
    ConfirmRebase,
    HistoryFinished(SessionKey, Result<(), DomainError>),
    /// The Amend box beside Commit was ticked or unticked.
    ToggleAmend,
    /// The full message of the HEAD commit (the id) that ticking Amend asked for.
    AmendMessageLoaded(SessionKey, String, Result<String, DomainError>),
    /// Amend a HEAD that is already on a remote, after the user said yes.
    ConfirmAmend,
    /// Undo the HEAD commit this tab shows, keeping its changes staged.
    AskUndoCommit,
    /// Undo a HEAD that is already on a remote, after the user said yes.
    ConfirmUndoCommit,
    /// The undone commit's full message, or why nothing was undone.
    UndoCommitFinished(SessionKey, Result<String, DomainError>),
    /// Focus the tab at this index.
    SelectWorktreeTab(usize),
    /// A WIP row or Explorer worktree row was pressed: inspect it, or on a double-click
    /// open it in a tab.
    WorktreeClicked(String),
    /// Show this worktree in the Inspector without activating it (Quick open, single click).
    InspectWorktree(String),
    /// Leave inspection: the Inspector shows the active tab again.
    ClearInspect,
    /// A worktree without a tab was read: its path, the read's generation, its status.
    WorktreeProbed(String, u64, Result<core_domain::RepoStatus, DomainError>),
    /// Every [`crate::wip::PROBE_MAX_AGE`]: read again the probes that have grown old.
    ProbeTick,
    /// Close the tab at this index. The worktree on disk is left alone.
    CloseWorktreeTab(usize),
    /// Show or hide the `+` picker of worktrees that are not open yet.
    ToggleTabPicker,
    /// Focus the tab for this path, opening it first when it is not open.
    OpenWorktree(String),
    /// A worktree adapter built off-thread by the `WorktreeOpener`.
    WorktreeOpened(String, Result<OpenedRepository, DomainError>),
    /// The path is the session that asked, so a result for a closed tab is dropped.
    WorktreesLoaded(SessionKey, Result<Vec<Worktree>, DomainError>),
    /// Read the branch and worktrees of every listed repository that is not open.
    GlanceSidebar,
    /// What that read found, by `repository_key`; `None` where nothing was readable.
    SidebarGlanced(Vec<(String, Option<RepositoryGlance>)>),
    AskCreateWorktree,
    WorktreeChoicesRead {
        ask: u64,
        result: Result<core_domain::WorktreeChoices, DomainError>,
    },
    /// Open the palette to choose the dialog's repository, branch or start.
    PickForWorktree(crate::palette::PalettePurpose),
    WorktreeRepositoryPicked(String),
    WorktreeBranchPicked(core_domain::WorktreeBranch),
    WorktreeStartPicked(String),
    /// `None` when a later check was asked for meanwhile.
    WorktreeChecked {
        ask: u64,
        result: Option<Result<Vec<core_domain::WorktreeFault>, DomainError>>,
    },
    WorktreeAddToSetToggled(bool),
    WorktreeOpenTabToggled(bool),
    /// The folder typed into the dialog, or taken from its suggestion.
    WorktreePathChanged(String),
    WorktreePathSuggested(String),
    /// Close the dialog and bring forward the worktree that has the branch.
    OpenHoldingWorktree(String),
    AskRemoveWorktree {
        path: String,
    },
    WorktreeForceToggled(bool),
    ChooseWorktreeFolder,
    WorktreeFolderChosen(Option<String>),
    WorktreeUpkeep {
        repository: String,
        path: String,
        upkeep: Upkeep,
    },
    WorktreeUpkept {
        session: SessionKey,
        path: String,
        upkeep: Upkeep,
        result: Result<(), DomainError>,
    },
    MissingWorktreesLoaded(SessionKey, Vec<core_domain::MissingWorktree>),
    ConfirmCreateWorktree,
    /// The branch the remove dialog keeps loose commits on.
    WorktreeKeepBranchChanged(String),
    /// What removing `path` would delete was read, for the open remove dialog.
    WorktreeLossesRead {
        path: String,
        result: Result<core_domain::WorktreeLosses, DomainError>,
    },
    ConfirmRemoveWorktree,
    CancelWorktree,
    /// Toggle Focus-current on the active session's graph.
    ToggleFocusCurrentBranch,
    /// Open the right-click menu at the current pointer (`cursor`).
    OpenContextMenu {
        target: crate::context_menu::ContextTarget,
    },
    CloseContextMenu,
    /// The web page of the branch that `target`'s menu is for was looked up.
    BranchPageRead {
        target: crate::context_menu::ContextTarget,
        page: Option<crate::context_menu::BranchPage>,
    },
    /// Pointer moved while the terminal edge is dragged. Other moves send nothing: the
    /// position is read from `pointer` when a right-click needs it.
    TerminalDragMoved {
        y: f32,
    },
    /// A press on a history column's right edge, with the columns as drawn: starts a drag, or on
    /// the second press in a row makes the column's width automatic again.
    HistoryColumnPressed {
        column: HistoryColumn,
        drawn: crate::history_index::Columns,
    },
    /// Pointer moved while a history column's edge is dragged.
    HistoryColumnDragMoved {
        x: f32,
    },
    /// Run a context-menu action (closes the menu first).
    ContextMenuAction(crate::context_menu::ContextActionKind),
    /// Detach HEAD to this commit; confirms when the worktree is dirty.
    AskDetachHead {
        commit_id: String,
    },
    ConfirmDetachHead,
    CancelDetach,
    /// Pointer entered an icon button; start the two-second tip timer.
    IconTipEnter {
        key: String,
        title: String,
    },
    IconTipLeave {
        key: String,
    },
    /// Poll while a tip hover is pending.
    IconTipTick,
    /// `git worktree add` finished. The first path is the session that ran it.
    WorktreeCreated {
        session: SessionKey,
        repository: String,
        path: String,
        /// The workspace it joins.
        set: Option<u32>,
        open_tab: bool,
        /// `Ok(Some(_))` is a warning: the worktree is there.
        result: Result<Option<String>, DomainError>,
    },
    /// `git worktree remove` finished. The first path is the session that ran it.
    WorktreeRemoved {
        session: SessionKey,
        path: String,
        result: Result<RemovalOutcome, DomainError>,
    },
    /// Top-bar search text changed.
    HistoryQueryChanged(String),
    /// Ctrl+K: put the caret in the top-bar search.
    FocusHistorySearch,
    /// Ctrl+P: open the palette (closes it when already open). The text prefills the query.
    TogglePalette(String),
    PaletteQueryChanged(String),
    /// Arrow keys: move the highlighted palette row by this many rows.
    PaletteMove(i32),
    PaletteScrolled(f32),
    /// An arrow key nothing else claimed: walk the graph or the changes list.
    ListKey { key: ListKeyName, shift: bool },
    /// Enter in the palette field: activate the highlighted row.
    PaletteSubmit,
    /// Click on a palette row: its position among the ranked results.
    PaletteActivate(usize),
}

/// The sidebar's edge while it is held: where the pointer took it, how wide the column was then,
/// and whether the pointer has gone far enough for this to be a drag.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SidebarEdge {
    pub(crate) from_x: f32,
    from_width: f32,
    moved: bool,
}

/// A repository left for another one, with its tabs exactly as they were. Each tab keeps
/// its draft, marks, selection, filters, history depth and scroll positions.
/// Where the window is in putting last launch's tabs back. Tabs are saved only once this is
/// [`TabRestore::Done`], so a half-restored window never overwrites what was remembered.
#[derive(Debug, Clone, PartialEq, Eq)]
enum TabRestore {
    /// Waiting for the worktree list: only worktrees git still knows are reopened.
    Waiting,
    /// Opening these one at a time, in tab order; then `active` goes in front, marked opened by
    /// hand when `by_hand` (a pin or row he pressed for this repository).
    Opening { queue: Vec<String>, active: String, by_hand: bool },
    Done,
}

/// Work shorter than this never shows the loading card.
const HOLD_CARD_AFTER: std::time::Duration = std::time::Duration::from_millis(300);

/// The Activity title of a fetch the auto-fetch interval started.
pub(crate) const AUTO_FETCH_TITLE: &str = "Auto-fetch";
/// Nobody watches an automatic fetch, so a server that never answers must not hold the tab.
const AUTO_FETCH_LIMIT: std::time::Duration = std::time::Duration::from_secs(120);

/// The Merge dialog's preview of what the merge would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MergePreviewState {
    Looking,
    Ready(core_domain::MergePreview),
    Failed(String),
}

/// Beside the disabled Merge button when the preview found nothing to bring in.
pub(crate) const NOTHING_TO_MERGE: &str = "Nothing to merge: already up to date";

/// Whether the Merge button runs, and why not when the preview says there is nothing to do.
/// No branch picked disables it without a reason: the picker says what to do.
pub(crate) fn merge_button_state(name: &str, preview: Option<&MergePreviewState>) -> (bool, Option<&'static str>) {
    match preview {
        Some(MergePreviewState::Ready(preview)) if !name.is_empty() && preview.commits == 0 => {
            (false, Some(NOTHING_TO_MERGE))
        }
        _ => (!name.is_empty(), None),
    }
}

/// The Diff pane's height before its first scroll has reported the real one.
const DIFF_VIEWPORT_GUESS: f32 = 400.0;

/// The find bar over a diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiffFind {
    pub surface: crate::diff_select::Surface,
    pub query: String,
    /// The match on screen, counted from one, and how many there are.
    pub at: Option<usize>,
    pub count: usize,
}

/// How close to a diff's top or bottom edge a drag starts it scrolling.
const AUTOSCROLL_EDGE: f32 = 6.0;
/// How often "3 hours ago" is written again.
const AGO_EVERY_SECS: u64 = 30;
/// How often a drag held at an edge scrolls one more line.
const AUTOSCROLL_EVERY_MS: u64 = 50;

/// The find bar's text field.
pub(crate) const DIFF_FIND_ID: &str = "diff-find";

/// The Clone window's address field.
pub(crate) const CLONE_URL_ID: &str = "clone-url";

/// The Clone window: what was pasted, where it goes, and the clone while it runs.
#[derive(Debug, Clone)]
pub(crate) struct CloneDialog {
    pub input: String,
    pub source: Option<crate::clone_source::CloneSource>,
    pub parent: String,
    pub name: String,
    /// Typed by the user: a new address no longer replaces it.
    pub name_edited: bool,
    pub branch: String,
    pub branch_edited: bool,
    /// The folder it would create is already there.
    pub exists: bool,
    pub running: Option<CloneRun>,
    pub error: Option<String>,
    pub cancel: Arc<std::sync::atomic::AtomicBool>,
}

/// A clone in progress: git's current stage and how far it is.
#[derive(Debug, Clone)]
pub(crate) struct CloneRun {
    pub stage: String,
    pub percent: Option<u8>,
    pub started: std::time::Instant,
}

impl CloneRun {
    fn new(name: &str) -> Self {
        Self { stage: format!("Starting to clone {name}"), percent: None, started: std::time::Instant::now() }
    }
}

impl CloneDialog {
    pub(crate) fn new(parent: String) -> Self {
        Self {
            input: String::new(),
            source: None,
            parent,
            name: String::new(),
            name_edited: false,
            branch: String::new(),
            branch_edited: false,
            exists: false,
            running: None,
            error: None,
            cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    /// A new address: read it, and fill in the name and branch it implies unless typed.
    pub(crate) fn set_input(&mut self, input: String) {
        self.source = crate::clone_source::parse(&input);
        self.input = input;
        self.error = None;
        if let Some(source) = &self.source {
            if !self.name_edited {
                self.name = source.name.clone();
            }
            if !self.branch_edited {
                self.branch = source.branch.clone().unwrap_or_default();
            }
        }
        self.refresh();
    }

    /// Whether the folder it would create already exists. Asked when an input changes, never
    /// while drawing.
    pub(crate) fn refresh(&mut self) {
        self.exists = self.destination().is_some_and(|path| std::path::Path::new(&path).exists());
    }

    /// The folder the clone would create.
    pub(crate) fn destination(&self) -> Option<String> {
        let (parent, name) = (self.parent.trim(), self.name.trim());
        (!parent.is_empty() && !name.is_empty()).then(|| std::path::Path::new(parent).join(name).to_string_lossy().into_owned())
    }

    pub(crate) fn cancelling(&self) -> bool {
        self.cancel.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn can_start(&self) -> bool {
        self.request().is_some()
    }

    /// What to clone, when everything needed is there.
    pub(crate) fn request(&self) -> Option<core_domain::CloneRequest> {
        let source = self.source.as_ref()?;
        let parent = self.parent.trim();
        let name = self.name.trim();
        if self.running.is_some() || self.exists || name.is_empty() || !std::path::Path::new(parent).is_dir() {
            return None;
        }
        let branch = self.branch.trim();
        Some(core_domain::CloneRequest {
            url: source.url.clone(),
            parent: parent.to_string(),
            name: name.to_string(),
            branch: (!branch.is_empty()).then(|| branch.to_string()),
        })
    }
}

struct ParkedWorkspace {
    /// [`core_domain::repository_key`] of its first tab's folder.
    key: String,
    sessions: Vec<WorktreeSession>,
    active: usize,
    worktree_catalogue: Vec<Worktree>,
    missing_worktrees: Vec<core_domain::MissingWorktree>,
    ref_filter: String,
    history_query: String,
}

/// The bottom panel's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BottomTab {
    Terminal,
    Activity,
}

/// Keeps nothing. Used until the composition root hands over a real store, and in tests.
struct NoActivityStore;

impl core_domain::ActivityStore for NoActivityStore {
    fn load_activity(&self, _repository: &str, _limit: usize) -> Result<Vec<core_domain::ActivityRecord>, DomainError> {
        Ok(Vec::new())
    }
    fn append_activity(&self, _repository: &str, _record: &core_domain::ActivityRecord) -> Result<(), DomainError> {
        Ok(())
    }
    fn clear_activity(&self, _repository: &str) -> Result<(), DomainError> {
        Ok(())
    }
}

/// What ticking Amend fills at once: the HEAD commit's message as the history lists it (with
/// the git adapter, its summary line), or nothing when that commit is not loaded.
fn listed_amend_draft(session: &WorktreeSession, head: &str) -> (String, String) {
    session
        .state
        .commits
        .iter()
        .find(|commit| commit.id == head)
        .map(|commit| crate::session::split_summary_and_body(&commit.message))
        .unwrap_or_default()
}

/// What the error line says of a history rewrite that failed. The canned stop is the summary;
/// git's own text stays for the details.
pub(crate) fn history_failure(error: &DomainError) -> String {
    let message = error_message(error);
    match stopped_on_conflicts(&message) {
        Some(canned) => format!("{canned}\n\n{message}"),
        None => message,
    }
}

/// The lane and outcome of a finish message, so its activity entry can be closed.
/// Every message that ends a git action is listed here.
fn finished_outcome(message: &Message) -> Option<(crate::activity::Lane, core_domain::ActivityOutcome)> {
    use crate::activity::Lane;
    if let Message::UndoCommitFinished(path, result) = message {
        let outcome = match result {
            Ok(_) => core_domain::ActivityOutcome::Succeeded,
            Err(error) => core_domain::ActivityOutcome::Failed(error_message(error)),
        };
        return Some((Lane::Worktree(path.path.clone()), outcome));
    }
    if let Message::LostStashApplied(path, _, result) = message {
        let outcome = match result {
            Ok(()) => core_domain::ActivityOutcome::Succeeded,
            Err(error) => core_domain::ActivityOutcome::Failed(error_message(error)),
        };
        return Some((Lane::Worktree(path.path.clone()), outcome));
    }
    if let Message::Refs(crate::ref_admin::RefMessage::Finished(path, result)) = message {
        let outcome = match result {
            Ok(_) => core_domain::ActivityOutcome::Succeeded,
            Err(error) => core_domain::ActivityOutcome::Failed(error_message(error)),
        };
        return Some((Lane::Worktree(path.path.clone()), outcome));
    }
    if let Message::BranchRemoval(ended) = message {
        return ended.outcome().map(|(key, outcome)| (Lane::Worktree(key.path.clone()), outcome));
    }
    if let Message::Tidy(ended) = message {
        return ended.outcome().map(|(key, outcome)| (Lane::Worktree(key.path.clone()), outcome));
    }
    if let Message::ForcePushFinished(path, result) = message {
        let outcome = match result {
            Ok(_) => core_domain::ActivityOutcome::Succeeded,
            Err(error) => core_domain::ActivityOutcome::Failed(error_message(error)),
        };
        return Some((Lane::Worktree(path.path.clone()), outcome));
    }
    if let Message::WorktreeCreated { result, .. } = message {
        let outcome = match result {
            Ok(_) => core_domain::ActivityOutcome::Succeeded,
            Err(error) => core_domain::ActivityOutcome::Failed(error_message(error)),
        };
        return Some((Lane::Worktrees, outcome));
    }
    if let Message::WorktreeRemoved { result, .. } = message {
        let outcome = match result {
            Ok(RemovalOutcome::Removed) => core_domain::ActivityOutcome::Succeeded,
            Ok(RemovalOutcome::FolderLeft) => core_domain::ActivityOutcome::Failed(FOLDER_LEFT.to_string()),
            Ok(RemovalOutcome::Changed(_)) => core_domain::ActivityOutcome::Failed(WORKTREE_CHANGED.to_string()),
            Err(error) => core_domain::ActivityOutcome::Failed(error_message(error)),
        };
        return Some((Lane::Worktrees, outcome));
    }
    let (lane, result) = match message {
        Message::CheckoutFinished(path, result)
        | Message::FetchFinished(path, result)
        | Message::PushFinished(path, result)
        | Message::PullFinished(path, result)
        | Message::DiscardFinished(path, result)
        | Message::IgnoreFinished(path, result)
        | Message::HunkFinished(path, result)
        | Message::StashFinished(path, result)
        | Message::BranchFinished(path, result)
        | Message::HistoryFinished(path, result)
        | Message::WorktreeEditFinished(path, _, result) => (Lane::Worktree(path.path.clone()), result),
        Message::WorktreeUpkept { result, .. } => (Lane::Worktrees, result),
        _ => return None,
    };
    let outcome = match result {
        Ok(()) => core_domain::ActivityOutcome::Succeeded,
        Err(error) => core_domain::ActivityOutcome::Failed(error_message(error)),
    };
    Some((lane, outcome))
}

/// The terminal, carried across the rebuild that opening another repository does.
struct KeptTerminal {
    pty: Option<terminal_widget::Terminal>,
    pty_error: Option<String>,
    pty_program: String,
    pty_next_id: u64,
    console: crate::terminal::Console,
    log: text_editor::Content,
    open: bool,
    height: f32,
    input: String,
    busy: bool,
    pid: Option<u32>,
    run: u64,
}

/// A worktree create or remove waiting for the user to confirm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WorktreePrompt {
    Create(Box<CreatePrompt>),
    Remove(RemovePrompt),
}

/// The removal stopped half way: git forgot the worktree and could not delete the folder.
const FOLDER_LEFT: &str = "The folder could not be deleted: a program has a file in it open.";
/// The worktree holds something the remove dialog had not listed.
const WORKTREE_CHANGED: &str = "The worktree changed while this was open, so nothing was removed. Read the list again.";

/// What the lost-stash dialog shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LostStashesView {
    /// `git fsck` is still running.
    Searching,
    /// Newest first; empty when nothing was lost.
    Found(Vec<core_domain::LostStash>),
    Failed(String),
}

/// A cherry-pick, reset, merge, rebase, or rewrite of a pushed HEAD waiting for confirmation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HistoryPrompt {
    CherryPick { id: String },
    /// Revert a commit: a new commit undoes it.
    Revert { id: String },
    Reset { id: String },
    /// `name` is empty until the user picks a branch; `no_ff` records a merge commit always.
    Merge { name: String, no_ff: bool },
    Rebase { name: String },
    /// Undo a HEAD commit that is already on a remote. `id` is the HEAD the view saw.
    UndoPushed { id: String },
    /// Amend a HEAD commit that is already on a remote. `id` is the HEAD the view saw.
    AmendPushed { id: String },
    /// Force push the current branch over `upstream`, which has `behind` commits the branch
    /// does not; the branch has `ahead` of its own.
    ForcePush { upstream: String, ahead: usize, behind: usize },
    /// Stop the merge, rebase… and lose the conflicts already resolved.
    Abort(core_domain::RepoOperation),
    /// Leave out the commit it is stopped at, and lose what was done for it.
    Skip(core_domain::RepoOperation),
    /// `branch` follows `upstream`, a branch of `remote` with another name.
    PushElsewhere { branch: String, remote: String, upstream: String },
}

/// A stash waiting for its message. `paths` empty stashes every tracked change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StashPrompt {
    pub message: String,
    pub include_untracked: bool,
    pub paths: Vec<String>,
}

/// A workspace (working set) dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SetPrompt {
    /// `id: None` makes one. `filing` is the row that goes in first ("Add to workspace… → New workspace…").
    Edit {
        id: Option<u32>,
        name: String,
        colour: core_domain::SetColour,
        icon: core_domain::SetIcon,
        filing: Option<core_domain::WorkingSetItem>,
    },
    /// His own name for a row, in this workspace only.
    RenameRow { set: u32, folder: String, name: String },
    /// The question before a workspace that has rows is deleted.
    Delete { id: u32 },
}

impl SetPrompt {
    /// Whether the dialog has a name field (the delete question has none).
    pub(crate) fn has_field(&self) -> bool {
        !matches!(self, SetPrompt::Delete { .. })
    }
}

/// A create, rename, delete, or switch waiting for the user to confirm the name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BranchPrompt {
    /// `checkout` switches to the new branch once it exists (JetBrains' default). `publish`
    /// then pushes it with its upstream set; it is only ever on while `checkout` is.
    Create {
        start: String,
        name: String,
        checkout: bool,
        publish: bool,
    },
    Rename { from: String, to: String },
    /// A checkout waiting on what to do with staged or unstaged changes.
    Switch { name: String },
}

enum BranchAsk {
    Create,
    Rename,
}

#[derive(Clone, Copy)]
enum HistoryAsk {
    CherryPick,
    Revert,
    Reset,
    Merge,
    Rebase,
}

/// Whether the theme is "As Windows".
fn follows_system(settings: &AppSettings) -> bool {
    settings.look.theme == core_domain::ThemeChoice::System
}

impl GitApp {
    #[allow(clippy::too_many_arguments)]
    fn new(
        adapter: Option<SharedRepository>,
        repository_path: Option<String>,
        open_repository: RepositoryOpener,
        open_worktree: WorktreeOpener,
        initialise: RepositoryInitialiser,
        clone_repository: RepositoryCloner,
        mut settings: AppSettings,
        save_settings: SettingsSaver,
    ) -> Self {
        // A settings file edited by hand loads; its stray entries do nothing, and the next
        // ordinary save writes the sidebar tidy. The repository being opened counts as listed
        // whether or not the saved list has it, and is not added to that list by this.
        let mut known = settings.recent_repositories.clone();
        if let Some(open) = repository_path.as_deref().filter(|path| !path.trim().is_empty()) {
            known.push(open.to_string());
        }
        settings.sidebar.tidy(&known);
        let workspace_path = repository_path.clone().filter(|path| adapter.is_some() && !path.trim().is_empty());
        let tab_restore = if workspace_path.is_some() { TabRestore::Waiting } else { TabRestore::Done };
        let sessions = match (adapter, repository_path) {
            (Some(adapter), path) => vec![WorktreeSession::new(
                path.unwrap_or_default(),
                adapter,
                settings.clone(),
            )],
            _ => Vec::new(),
        };
        let tokens = DesignTokens::for_look(&settings.look, follows_system(&settings) && crate::system_theme::light());
        // The panes as they were left.
        let saved = &settings.window_layout;
        let layout = LayoutPreset::from_key(&saved.preset);
        let ratios = layout::restored_ratios(saved);
        let files_px = saved.explorer_px.map_or(layout::FILES_PX, f32::from);
        let sidebar_px = saved
            .sidebar_px
            .map_or(layout::SIDEBAR_PX, f32::from)
            .clamp(layout::MIN_SIDEBAR_PX, layout::MAX_SIDEBAR_PX);
        let terminal_height =
            saved.terminal_px.map_or(TERMINAL_HEIGHT, f32::from).clamp(TERMINAL_MIN_HEIGHT, TERMINAL_MAX_HEIGHT);
        let files_rail_open = saved.explorer_open;
        let inspector_open = settings.inspector_open;
        let settings_panel = crate::settings_panel::SettingsPanel { place: saved.settings_panel, ..Default::default() };
        let dock = crate::dock_drag::DockDrag::at(saved.dock);
        // The Diff window is off until something starts it: see `start_saved_diff_window`.
        let panes = layout::new_panes(layout, &ratios[layout.index()], files_rail_open, inspector_open, true);
        let split_slots = layout::split_slots(&panes);
        let mut app = Self {
            sessions,
            active: 0,
            worktree_catalogue: Vec::new(),
            missing_worktrees: Vec::new(),
            sidebar: crate::sidebar::SidebarModel::default(),
            sidebar_inputs: None,
            strip_front: None,
            catalogue_error: None,
            worktree_probes: Vec::new(),
            probe_generation: 0,
            probes_pending: false,
            inspect: None,
            last_worktree_click: None,
            tab_picker_open: false,
            worktree_prompt: None,
            worktree_busy: false,
            worktree_opening: None,
            worktree_opening_by_hand: false,
            front_after_open: None,
            add_after_open: None,
            workspace_path,
            tab_restore,
            front_tab_awaited: false,
            held_since: None,
            diff_focus: None,
            diff_find: None,
            diff_autoscroll: None,
            diff_viewport: 0.0,
            context_menu: None,
            confirm_detach: None,
            tip_hover: None,
            tip_ready_key: None,
            last_ref_click: None,
            ref_filter: String::new(),
            settings,
            opening: false,
            open_progress: None,
            open_failure: None,
            panes,
            layout,
            ratios,
            split_slots,
            files_rail_open,
            inspector_open,
            hunk_mode: HunkMode::Beside,
            focus_restore: None,
            branch_list_open: false,
            set_list: None,
            branch_popup_filter: String::new(),
            files_as_tree: true,
            shortcuts_open: false,
            lost_stashes: None,
            lost_stashes_session: None,
            lost_stashes_applied: Vec::new(),
            lost_stash_applying: false,
            diff_split: true,
            diff_show_all: false,
            diff_zooms: std::collections::HashMap::new(),
            modifiers: iced::keyboard::Modifiers::default(),
            window_width: 0.0,
            window_height: 0.0,
            closing: false,
            files_px,
            sidebar_px,
            sidebar_drag: None,
            last_sidebar_press: None,
            agent_models: Vec::new(),
            agent_models_error: None,
            agent_busy: false,
            agent_models_loading: false,
            settings_unsaved: false,
            console: crate::terminal::Console::new(),
            terminal_log: text_editor::Content::new(),
            // Collapsed by default: it costs History rows. Ctrl+` / the status bar opens it.
            terminal_open: false,
            terminal_height,
            terminal_drag: None,
            column_drag: None,
            last_column_press: None,
            last_file_click: None,
            list_drag: None,
            worktrees_room_held: None,
            shell_input: String::new(),
            shell_busy: false,
            shell_cwd: None,
            shell_pid: None,
            shell_run: 0,
            repositories_flyout: false,
            repository_filter: String::new(),
            compare: None,
            compare_generation: 0,
            pty: None,
            pty_error: None,
            pty_program: String::new(),
            pty_next_id: 1,
            activity: crate::activity::ActivityLog::default(),
            activity_store: Arc::new(NoActivityStore),
            activity_requested: Vec::new(),
            bottom_tab: BottomTab::Terminal,
            history_scroll: 0.0,
            history_viewport: 0.0,
            history_x: 0.0,
            key_list: KeyList::Graph,
            parked: Vec::new(),
            warm_check: None,
            scroll_restore: false,
            activity_failures_only: false,
            shell_last_error: None,
            shell_stopped: false,
            list_models: unavailable_model_lister(),
            suggest_commit: unavailable_suggester(),
            remember_repository: Arc::new(|_| {}),
            diff_window_launcher: Arc::new(crate::diff_window::NoDiffWindow),
            diff_window_found: false,
            diff_window: crate::diff_window::DiffWindowState::Off,
            outgoing: Default::default(),
            editor: Arc::new(crate::diff_window::NoEditor),
            hosts: Arc::new(crate::publishing::NoHosts),
            glancer: Arc::new(crate::sidebar::NoGlancer),
            git_programs: Arc::new(crate::git_choice::NoGits),
            gits: None,
            glances: Vec::new(),
            glance_in_flight: false,
            glance_again: false,
            diff_window_handoff: Default::default(),
            diff_texts_generation: 0,
            error: None,
            parked_error: None,
            error_expanded: false,
            tokens,
            settings_panel,
            dock,
            repository_settings: None,
            confirm_discard: None,
            confirm_drop: None,
            confirm_forget: None,
            branch_prompt: None,
            ref_prompt: None,
            custom_actions: crate::custom_actions::CustomActions::default(),
            tidy: None,
            history_prompt: None,
            merge_preview: None,
            stash_prompt: None,
            set_prompt: None,
            set_prompt_fault: None,
            clone_dialog: None,
            last_clone_parent: None,
            history_query: String::new(),
            palette: None,
            open_repository,
            open_worktree,
            initialise,
            clone_repository,
            save_settings,
        };
        app.rebuild_sidebar();
        app
    }

    /// The tab bound to the window. Panics on the welcome screen; call sites that can run
    /// there use [`Self::active_session`] instead.
    pub(crate) fn session(&self) -> &WorktreeSession {
        &self.sessions[self.active]
    }

    pub(crate) fn session_mut(&mut self) -> &mut WorktreeSession {
        &mut self.sessions[self.active]
    }

    pub(crate) fn active_session(&self) -> Option<&WorktreeSession> {
        self.sessions.get(self.active)
    }

    pub(crate) fn active_session_mut(&mut self) -> Option<&mut WorktreeSession> {
        self.sessions.get_mut(self.active)
    }

    /// The session that started a background job. Matched by identity, so a result for a
    /// closed tab, or for an earlier opening of the same folder, resolves to `None` and is dropped.
    pub(crate) fn session_for(&self, key: &SessionKey) -> Option<&WorktreeSession> {
        self.sessions.iter().find(|session| session.id == key.id)
    }

    pub(crate) fn session_mut_for(&mut self, key: &SessionKey) -> Option<&mut WorktreeSession> {
        self.sessions.iter_mut().find(|session| session.id == key.id)
    }

    /// The session that started a background job, when its repository is parked: the
    /// repository's key and the tab. A result that finds its tab here is kept in it, never
    /// shown over the repository on screen.
    pub(crate) fn parked_session_mut_for(&mut self, key: &SessionKey) -> Option<(&str, &mut WorktreeSession)> {
        self.parked.iter_mut().find_map(|entry| {
            let session = entry.sessions.iter_mut().find(|session| session.id == key.id)?;
            Some((entry.key.as_str(), session))
        })
    }

    /// The folder name of the parked repository that holds `key`'s tab, for the error line.
    fn parked_repository_name(&self, key: &SessionKey) -> String {
        let Some(entry) = self.parked.iter().find(|entry| entry.sessions.iter().any(|session| session.id == key.id)) else {
            return String::new();
        };
        let own = entry.sessions.iter().find(|session| core_domain::repository_key(&session.path) == entry.key);
        core_domain::folder_name(own.map_or(entry.key.as_str(), |session| session.path.as_str())).to_string()
    }

    /// A git action ended on a tab whose repository is parked. The tab stops waiting, drops what
    /// the action would have started next (a checkout, a publish), and reads again, quietly,
    /// when it is shown. Nothing is read now; a failure names the repository on the error line,
    /// the one thing it may change on screen. `None` when no parked tab started the action.
    pub(crate) fn land_parked(&mut self, key: &SessionKey, failure: Option<String>) -> Option<Task<Message>> {
        let (_, session) = self.parked_session_mut_for(key)?;
        session.state.loading = false;
        session.quiet_load = false;
        session.pending_checkout = None;
        session.pending_publish = None;
        session.chained_publish = false;
        session.load_on_show = true;
        session.quiet_on_show = true;
        if let Some(message) = failure {
            let message = format!("In {}: {message}", self.parked_repository_name(key));
            // The worktree dialog shows the error line as its own error: not another repository's.
            if self.worktree_prompt.is_some() {
                self.parked_error = Some(message);
            } else {
                self.error = Some(message);
            }
        }
        Some(Task::none())
    }

    /// The saved width of a history column the user dragged; `None` while it is automatic.
    fn dragged_width(&mut self, column: HistoryColumn) -> &mut Option<u16> {
        match column {
            HistoryColumn::Refs => &mut self.settings.history_columns.refs,
            HistoryColumn::Graph => &mut self.settings.history_columns.graph,
            HistoryColumn::Description => &mut self.settings.history_columns.description,
            HistoryColumn::Date => &mut self.settings.history_columns.date,
            HistoryColumn::Author => &mut self.settings.history_columns.author,
            HistoryColumn::Commit => &mut self.settings.history_columns.commit,
        }
    }

    /// Switch to another tab, applying the retention policy to the session left behind.
    fn activate(&mut self, index: usize) {
        if index == self.active || index >= self.sessions.len() {
            return;
        }
        let mode = self.settings.worktree_tab_retention;
        apply_retention(&mut self.sessions[self.active], mode);
        self.sessions[self.active].release_history();
        self.active = index;
        self.inspect = None;
        self.reset_transient_ui();
        self.history_scroll = self.sessions[index].history_offset;
        self.sessions[index].diff_restore_pending = true;
        self.scroll_restore = true;
    }

    /// Modal prompts and pop-overs are global; clear them so a tab change never carries one across.
    fn reset_transient_ui(&mut self) {
        self.close_prompts();
        self.tab_picker_open = false;
        self.branch_list_open = false;
        self.set_list = None;
        self.context_menu = None;
        self.confirm_detach = None;
    }

    #[cfg(test)]
    pub(crate) fn active_key(&self) -> SessionKey {
        self.active_session().map(WorktreeSession::key).expect("an open session")
    }

    #[cfg(test)]
    fn removal(&self) -> &RemovePrompt {
        match &self.worktree_prompt {
            Some(WorktreePrompt::Remove(prompt)) => prompt,
            other => panic!("not the remove dialog: {other:?}"),
        }
    }

    /// The open session for `path`, or a key that matches no session (a closed tab).
    #[cfg(test)]
    fn key_of(&self, path: &str) -> SessionKey {
        self.sessions
            .iter()
            .find(|session| session.path == path)
            .map(WorktreeSession::key)
            .unwrap_or(SessionKey {
                id: crate::session::SessionId::NONE,
                path: path.to_string(),
            })
    }

    #[cfg(test)]
    fn active_path(&self) -> String {
        self.active_session()
            .map(|session| session.path.clone())
            .unwrap_or_default()
    }

    /// The merge, rebase, cherry-pick or revert the active tab is in the middle of.
    pub(crate) fn current_operation(&self) -> Option<core_domain::RepoOperation> {
        self.active_session()?.state.current_status.as_ref()?.operation
    }

    /// In every preset but Stacked the Explorer is a column, so its split is a width.
    fn files_split_is_a_width(&self) -> bool {
        self.layout.explorer_is_a_width()
    }

    /// The window's size from the last resize event; zero until the first one.
    pub(crate) fn window_size(&self) -> iced::Size {
        iced::Size::new(self.window_width, self.window_height)
    }

    /// The width the pinned column of repositories and worktrees is drawn at: the one chosen,
    /// unless the window is too narrow for it. The choice is kept, so a wider window gives it back.
    pub(crate) fn shown_sidebar_width(&self) -> f32 {
        self.sidebar_px.min(layout::most_sidebar_px(self.window_width))
    }

    /// Whether the pointer is carrying a list row or the sidebar's edge: what it passes over then
    /// neither lights nor shows its tip.
    pub(crate) fn pointer_is_carrying(&self) -> bool {
        self.list_drag.is_some() || self.sidebar_drag.is_some()
    }

    /// Width of the pane grid: the window less the column beside it and that column's edge.
    /// 0 until the first resize event.
    pub(crate) fn grid_width(&self) -> f32 {
        if self.window_width <= 0.0 {
            return 0.0;
        }
        let beside = if self.settings.repositories_pinned {
            self.shown_sidebar_width() + layout::SIDEBAR_EDGE
        } else {
            crate::view::RAIL_WIDTH
        };
        (self.window_width - beside).max(0.0)
    }

    /// The Explorer's width as drawn, in px.
    #[cfg(test)]
    pub(crate) fn explorer_width(&self) -> f32 {
        self.ratios[self.layout.index()].files * self.grid_width()
    }

    /// Hold the Explorer at the width the user chose while the window changes size.
    fn keep_files_width(&mut self) {
        let grid = self.grid_width();
        if !self.files_split_is_a_width() || grid <= 0.0 {
            return;
        }
        let ratio = layout::files_ratio_for(self.files_px, grid);
        self.ratios[self.layout.index()].files = ratio;
        let split = self
            .split_slots
            .iter()
            .find(|(_, slot)| *slot == RatioSlot::Files)
            .map(|(split, _)| *split);
        if let Some(split) = split {
            self.panes.resize(split, ratio);
        }
    }

    fn install_layout(&mut self) {
        let grid = self.grid_width();
        if self.files_split_is_a_width() && grid > 0.0 {
            self.ratios[self.layout.index()].files = layout::files_ratio_for(self.files_px, grid);
        }
        let base = self.ratios[self.layout.index()];
        // Wide widens the Diff pane's share. Without the pane (the window is on) the hunk
        // segment is hidden and Wide cannot be left, so it must not squeeze the Inspector; it
        // applies again when the pane comes back.
        let ratios = if self.diff_window.is_off() { base.for_hunk_mode(self.hunk_mode) } else { base };
        self.panes = layout::new_panes(
            self.layout,
            &ratios,
            self.files_rail_open,
            self.inspector_open,
            self.diff_window.is_off(),
        );
        self.split_slots = layout::split_slots(&self.panes);
    }

    /// The height the terminal is drawn at: the one chosen, unless the window is too short for
    /// it. The choice is kept, so a taller window gives it back.
    pub(crate) fn shown_terminal_height(&self) -> f32 {
        // Unknown until the first resize event.
        if self.window_height <= 0.0 {
            return self.terminal_height;
        }
        self.terminal_height.min((self.window_height - ROOM_ABOVE_TERMINAL).max(TERMINAL_MIN_HEIGHT))
    }

    /// How the panes are arranged and sized now, as the settings hold it.
    fn window_layout(&self) -> core_domain::WindowLayout {
        let px = |now: f32, standard: f32| (now.round() != standard.round()).then(|| now.round() as u16);
        core_domain::WindowLayout {
            preset: self.layout.key().to_string(),
            // Focus hides the Explorer for now, not for good.
            explorer_open: self.focus_restore.map_or(self.files_rail_open, |restore| restore.files_rail_open),
            explorer_px: px(self.files_px, layout::FILES_PX),
            sidebar_px: px(self.sidebar_px, layout::SIDEBAR_PX),
            terminal_px: px(self.terminal_height, TERMINAL_HEIGHT),
            splits: layout::saved_splits(&self.ratios),
            diff_window: self.diff_window_saved_as(),
            settings_panel: self.settings_panel.place,
            dock: self.dock.place,
        }
    }

    /// Whether the Diff window is saved as on. With no repository open a window saved as on is
    /// waiting to start with the first one (`start_saved_diff_window`): that is not off, so the
    /// saved choice stands. Only a toggle-off, a failed launch, or the window closing or
    /// stopping (all with a repository open) save it as off.
    fn diff_window_saved_as(&self) -> bool {
        if self.sessions.is_empty() && self.diff_window.is_off() {
            return self.settings.window_layout.diff_window;
        }
        !self.diff_window.is_off()
    }

    /// Save the panes' arrangement and sizes when they changed.
    fn remember_layout(&mut self) -> Task<Message> {
        let now = self.window_layout();
        let mut saved = self.settings.window_layout.clone();
        // A file that names no preset means the standard one: that is not a change.
        saved.preset = LayoutPreset::from_key(&saved.preset).key().to_string();
        if now == saved {
            return Task::none();
        }
        self.settings.window_layout = now;
        self.persist_settings(self.settings.clone())
    }

    fn apply_hunk_mode(&mut self, mode: HunkMode) {
        if mode == HunkMode::Focus {
            if self.hunk_mode != HunkMode::Focus {
                self.focus_restore = Some(FocusRestore {
                    files_rail_open: self.files_rail_open,
                    inspector_open: self.inspector_open,
                    hunk_mode: self.hunk_mode,
                });
                self.files_rail_open = false;
                self.inspector_open = false;
            }
            self.hunk_mode = HunkMode::Focus;
        } else {
            if self.hunk_mode == HunkMode::Focus {
                if let Some(restore) = self.focus_restore.take() {
                    self.files_rail_open = restore.files_rail_open;
                    self.inspector_open = restore.inspector_open;
                }
            }
            self.hunk_mode = mode;
        }
        self.install_layout();
    }

    fn restore_focus_mode(&mut self) -> bool {
        if self.hunk_mode != HunkMode::Focus {
            return false;
        }
        if let Some(restore) = self.focus_restore.take() {
            self.files_rail_open = restore.files_rail_open;
            self.inspector_open = restore.inspector_open;
            self.hunk_mode = restore.hunk_mode;
        } else {
            self.files_rail_open = true;
            self.inspector_open = true;
            self.hunk_mode = HunkMode::Beside;
        }
        self.install_layout();
        true
    }

    /// Hand over the launcher, and ask it once whether the window is built.
    pub(crate) fn set_diff_window_launcher(&mut self, launcher: crate::DiffWindowKeeper) {
        self.diff_window_found = launcher.found();
        self.diff_window_launcher = launcher;
    }

    /// How the top bar draws the Diff window toggle.
    pub(crate) fn diff_window_toggle(&self) -> crate::diff_window::Toggle {
        crate::diff_window::toggle(self.diff_window_found, &self.diff_window)
    }

    /// Start the Diff window if it was on when the app last closed: at launch with a repository,
    /// else when the first one opens. Never on the welcome screen, which has no top bar to
    /// turn it off.
    pub(crate) fn start_saved_diff_window(&mut self) -> Task<Message> {
        if self.settings.window_layout.diff_window
            && self.diff_window.is_off()
            && self.diff_window_found
            && !self.sessions.is_empty()
        {
            return self.start_diff_window();
        }
        Task::none()
    }

    fn toggle_diff_window(&mut self) -> Task<Message> {
        use crate::diff_window::DiffWindowState;
        match self.diff_window {
            DiffWindowState::Off if !self.diff_window_found => {
                self.error = Some(crate::diff_window::NOT_BUILT.to_string());
                Task::none()
            }
            DiffWindowState::Off => self.start_diff_window(),
            // Pressed again before the window said hello: the button is disabled, so a stray
            // press waits for the launch like the button does.
            DiffWindowState::Starting => Task::none(),
            DiffWindowState::On { .. } => self.diff_window_off(None),
        }
    }

    /// Hide the Diff pane (leaving Focus, which is the Diff pane's), save the choice, and
    /// launch the window off the UI thread.
    fn start_diff_window(&mut self) -> Task<Message> {
        self.diff_window = crate::diff_window::DiffWindowState::Starting;
        self.restore_focus_mode();
        self.install_layout();
        let launch = crate::diff_window::launch_in_background(
            Arc::clone(&self.diff_window_launcher),
            Arc::clone(&self.diff_window_handoff),
        );
        Task::batch([self.remember_layout(), Task::perform(launch, Message::DiffWindowStarted)])
    }

    fn diff_window_started(&mut self, result: Result<(), DomainError>) -> Task<Message> {
        use crate::diff_window::{receiver_stream, release, spawn_writer, DiffWindowState, IT_CLOSED};
        let (launched, found) = {
            let mut landing = self.diff_window_handoff.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (landing.launched.take(), landing.found.take())
        };
        if let Some(found) = found {
            self.diff_window_found = found;
        }
        if !matches!(self.diff_window, DiffWindowState::Starting) {
            // Nobody is waiting for this window any more.
            if let Some(launched) = launched {
                release(launched);
            }
            return Task::none();
        }
        match (result, launched) {
            (Ok(()), Some((sender, receiver))) => {
                let outbox = spawn_writer(sender);
                let stream = receiver_stream(receiver, Arc::clone(&outbox));
                self.diff_window = DiffWindowState::on(outbox);
                self.tell_diff_window_settings();
                // It starts empty: show it what is selected now.
                Task::batch([Task::run(stream, Message::DiffWindowEvent), self.follow_selection()])
            }
            (Ok(()), None) => self.diff_window_off(Some(crate::diff_window::stopped(IT_CLOSED))),
            (Err(error), launched) => {
                if let Some(launched) = launched {
                    release(launched);
                }
                self.diff_window_off(Some(error_message(&error)))
            }
        }
    }

    /// What the window said: a hunk request, a file picked from its list or to open in the editor,
    /// its Wrap flipped, or its going away.
    fn diff_window_event(&mut self, event: Option<Result<core_domain::FromWindow, DomainError>>) -> Task<Message> {
        use crate::diff_window::{stopped, DiffWindowState, IT_CLOSED};
        use core_domain::FromWindow;
        if !matches!(self.diff_window, DiffWindowState::On { .. }) {
            return Task::none();
        }
        match event {
            Some(Ok(FromWindow::Request { seq, hunk, action, lines })) => self.window_request(seq, hunk, action, lines),
            // A path from a list the tab no longer has (it moved on) would focus nothing.
            Some(Ok(FromWindow::PickFile { path, .. }))
                if self.active_session().is_some_and(|session| session.patches.iter().any(|patch| patch.path == path)) =>
            {
                self.update(Message::FocusDiffPath(path))
            }
            Some(Ok(FromWindow::PickFile { .. })) => Task::none(),
            Some(Ok(FromWindow::OpenFile { seq, path, line })) => self.open_in_editor(seq, &path, line),
            // Only a window of before each file had its own zoom says this: zooming changes no setting.
            Some(Ok(FromWindow::SetFontSize { .. })) => Task::none(),
            Some(Ok(FromWindow::SetWrap { wrap })) => self.window_chose_wrap(wrap, true),
            Some(Ok(FromWindow::Closed)) => self.diff_window_off(None),
            // `hello` was read by the launch; another is nothing to act on.
            Some(Ok(FromWindow::Hello { .. })) => Task::none(),
            Some(Err(error)) => self.diff_window_off(Some(stopped(&error_message(&error)))),
            None => self.diff_window_off(Some(stopped(IT_CLOSED))),
        }
    }

    /// A hunk button pressed in the window. It runs only on the diff on show: a request made on
    /// an older one, from another tab, or on hunks the tab no longer has line for line, is
    /// refused, as is one while git is busy, and the window is told why. Otherwise it is the Diff
    /// pane's own hunk edit.
    fn window_request(
        &mut self,
        seq: u64,
        index: usize,
        action: core_domain::HunkAction,
        lines: Option<core_domain::LineChoice>,
    ) -> Task<Message> {
        use crate::diff_window::{window_hunks, Basis, NOT_LINES, STALE};
        use core_domain::{HunkAction, ToWindow};
        let Some((current, last, basis)) = self.diff_window.current() else {
            return Task::none();
        };
        let shown = match (last, basis) {
            (Some(ToWindow::Show { path, hunks, .. }), Some(basis)) if seq == current && basis.path == *path => {
                Some((basis.clone(), hunks.clone()))
            }
            _ => None,
        };
        // The tab in front is the one the diff came from, and still has the very hunks shown
        // (header and lines), offering the same: the index names the same hunk.
        let still_there = shown.as_ref().is_some_and(|(basis, hunks)| {
            self.active_session().is_some_and(|session| {
                let place = match session.selection.as_ref() {
                    Some(Selection::File { place, .. }) => Some(*place),
                    _ => None,
                };
                Basis::of(session, &basis.path) == *basis
                    && session
                        .patches
                        .iter()
                        .find(|patch| patch.path == basis.path)
                        .is_some_and(|patch| window_hunks(patch, place) == *hunks)
            })
        });
        let Some((Basis { path, .. }, hunks)) = shown.filter(|_| still_there) else {
            self.diff_window.say(STALE);
            return Task::none();
        };
        // A load's changes, or the patch, still on their way may be about to replace what is
        // shown: wait for them, as for any git action.
        if self
            .active_session()
            .is_some_and(|session| session.state.loading || session.changes_pending || session.patch_pending)
        {
            self.diff_window.say(crate::tracking::BUSY_REASON);
            return Task::none();
        }
        if !hunks.get(index).is_some_and(|hunk| hunk.actions.contains(&action)) {
            return Task::none();
        }
        let some_lines = lines.is_some();
        let edit = self.edit_hunk(path, index, lines, action == HunkAction::Stage);
        // It ran: the hunks shown may be applied already, so a second request on this show is
        // stale, even after the reload's graph ends `loading` with the patches not yet read.
        if self.active_session().is_some_and(|session| session.state.loading) {
            self.diff_window.spend();
        } else if some_lines {
            // The window finds the changed lines for itself: it may show one git does not count.
            self.diff_window.say(NOT_LINES);
        }
        edit
    }

    /// Jump to Source in the window: open the working copy of the file on show in the user's
    /// editor. A request made on an older diff is refused as a hunk's is. The file is the shown
    /// diff's, in the tab it came from, whichever tab is in front now. Looking at the disk and
    /// starting the editor happen on a thread; [`Message::EditorOpened`] says how it went.
    fn open_in_editor(&mut self, seq: u64, path: &str, line: u32) -> Task<Message> {
        use core_domain::ToWindow;
        let root = match self.diff_window.current() {
            Some((current, Some(ToWindow::Show { path: shown, .. }), Some(basis))) if seq == current && shown == path => {
                self.sessions.iter().find(|session| session.id == basis.session).map(|session| session.path.clone())
            }
            _ => None,
        };
        let Some(root) = root else {
            self.diff_window.say(crate::diff_window::STALE);
            return Task::none();
        };
        let opening = crate::jobs::open_file_in_background(
            Arc::clone(&self.editor),
            self.settings.editor_command.clone(),
            root,
            path.to_string(),
            line,
        );
        Task::perform(opening, Message::EditorOpened)
    }

    /// Say why the editor did not start, here and in the window that asked.
    fn editor_opened(&mut self, result: Result<(), String>) -> Task<Message> {
        if let Err(reason) = result {
            self.diff_window.say(&reason);
            self.error = Some(reason);
        }
        Task::none()
    }

    /// Show the Diff window the active tab's selection: read its two texts in the background,
    /// or say there is nothing to show. Nothing while the window is not on.
    fn follow_selection(&mut self) -> Task<Message> {
        use crate::diff_window::{DiffWindowState, PLACEHOLDER};
        if !matches!(self.diff_window, DiffWindowState::On { .. }) {
            return Task::none();
        }
        // Whatever was being read is for an older selection now.
        self.diff_texts_generation = self.diff_texts_generation.wrapping_add(1);
        let generation = self.diff_texts_generation;
        let front = self.active_session().map(|session| session.id);
        self.diff_window.follow(front);
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        if session.patch_pending {
            // The patch load ends in `PatchLoaded`, which follows again.
            return Task::none();
        }
        let Some(source) = crate::diff_window::diff_source(session) else {
            let placeholder = core_domain::ToWindow::Placeholder { seq: 0, text: PLACEHOLDER.to_string() };
            self.diff_window.show(placeholder, None, None);
            return Task::none();
        };
        let key = session.key();
        let read = crate::jobs::read_diff_in_background(session.adapter.clone(), source, session.path.clone());
        Task::perform(read, move |result| {
            Message::DiffTextsLoaded { session: key.clone(), generation, result }
        })
    }

    /// The texts `follow_selection` asked for: send them, unless the selection moved on since.
    fn diff_texts_loaded(
        &mut self,
        key: &SessionKey,
        generation: u64,
        result: Result<crate::diff_window::DiffRead, DomainError>,
    ) -> Task<Message> {
        if generation != self.diff_texts_generation {
            return Task::none();
        }
        // A patch load under way changes what the texts belong to; it follows again when it lands.
        let Some(session) = self.active_session().filter(|session| session.id == key.id && !session.patch_pending) else {
            return Task::none();
        };
        let (message, status) = match result {
            Ok(read) => {
                crate::diff_window::show_for(session, read, 0, crate::session::basename(&session.path))
            }
            Err(error) => (core_domain::ToWindow::Placeholder { seq: 0, text: error_message(&error) }, None),
        };
        // What a request on this show may act on: these hunks, line for line, in this tab.
        let basis = match &message {
            core_domain::ToWindow::Show { path, .. } => Some(crate::diff_window::Basis::of(session, path)),
            _ => None,
        };
        let Some(seq) = self.diff_window.show(message, status, basis) else {
            return Task::none();
        };
        // The window draws the diff at once, coloured as it can; the colours of the panes here
        // follow once they are worked out.
        let Some((_, Some(core_domain::ToWindow::Show { path, left_text, right_text, .. }), _)) = self.diff_window.current() else {
            return Task::none();
        };
        let (path, left, right) = (path.clone(), left_text.clone(), right_text.clone());
        Task::perform(
            crate::jobs::in_background(move || crate::code_colours::window_colours(&path, &left, &right), || None),
            move |colours| Message::WindowColoursRead { seq, colours },
        )
    }

    /// Close the window if it is open, give the Diff pane back and save that. `error` is put
    /// on the status line as it is.
    fn diff_window_off(&mut self, error: Option<String>) -> Task<Message> {
        use crate::diff_window::DiffWindowState;
        if let DiffWindowState::On { outbox, .. } =
            std::mem::replace(&mut self.diff_window, DiffWindowState::Off)
        {
            // The writer sends it, then drops the sender on its own thread and exits.
            outbox.push(core_domain::ToWindow::Close);
        }
        if error.is_some() {
            self.error = error;
        }
        self.install_layout();
        let saved = self.remember_layout();
        Task::batch([saved, self.read_shown_file(crate::diff_select::Surface::Pane)])
    }

    /// What a diff's zoom is kept under: the one file it shows, or the diff as a whole when it
    /// shows several. The pane and Compare each keep their own.
    fn diff_zoom_key(&self, surface: crate::diff_select::Surface) -> (bool, String) {
        use crate::diff_select::Surface;
        let one = |patches: &[core_domain::Patch]| match patches {
            [only] => only.path.clone(),
            _ => String::new(),
        };
        match surface {
            Surface::Pane => {
                let path = self.active_session().map_or_else(String::new, |session| {
                    session.focused_diff_path.clone().unwrap_or_else(|| one(&session.patches))
                });
                (false, path)
            }
            Surface::Compare => (true, self.compare.as_ref().map_or_else(String::new, |compare| one(compare.patches()))),
        }
    }

    /// The size a diff's code is drawn at: the code size of the settings, zoomed as this diff is.
    pub(crate) fn diff_code_size(&self, surface: crate::diff_select::Surface) -> f32 {
        let steps = self.diff_zooms.get(&self.diff_zoom_key(surface)).copied().unwrap_or(0);
        crate::appearance::zoomed(crate::appearance::FontRole::Code.size(&self.settings), steps)
    }

    /// A diff's lines, as it draws them.
    pub(crate) fn diff_layout(&self, surface: crate::diff_select::Surface) -> crate::diff_view::Layout {
        use crate::diff_select::Surface;
        let nothing = crate::diff_folds::DiffFolds::default();
        let shape = crate::diff_view::Shape {
            focus: None,
            budget: 0,
            split: self.diff_split,
            row: crate::diff_view::row_height(self.diff_code_size(surface)),
            folds: &nothing,
            all: self.diff_show_all,
            tab: self.settings.diffs.tab(),
        };
        match surface {
            Surface::Pane => match self.active_session() {
                Some(session) => {
                    let focus = session.focused_diff_path.as_deref();
                    let shape = crate::diff_view::Shape { focus, budget: session.diff_lines_limit, folds: &session.diff_folds, ..shape };
                    crate::diff_view::layout(&session.patches, &shape)
                }
                None => crate::diff_view::layout(&[], &shape),
            },
            Surface::Compare => match &self.compare {
                Some(compare) => {
                    let shape = crate::diff_view::Shape { budget: crate::compare::LINE_BUDGET, folds: &compare.folds, ..shape };
                    crate::diff_view::layout(compare.patches(), &shape)
                }
                None => crate::diff_view::layout(&[], &shape),
            },
        }
    }

    /// A diff's selection, where it is scrolled to, and how tall it is.
    pub(crate) fn diff_view_state(
        &mut self,
        surface: crate::diff_select::Surface,
    ) -> Option<(&mut Option<crate::diff_select::DiffSelection>, &mut f32, f32)> {
        use crate::diff_select::Surface;
        let viewport_or_guess = |height: f32| if height > 0.0 { height } else { DIFF_VIEWPORT_GUESS };
        match surface {
            Surface::Pane => {
                let viewport = viewport_or_guess(self.diff_viewport);
                let session = self.active_session_mut()?;
                Some((&mut session.diff_selection, &mut session.diff_offset, viewport))
            }
            Surface::Compare => {
                let compare = self.compare.as_mut()?;
                let viewport = viewport_or_guess(compare.viewport);
                Some((&mut compare.selection, &mut compare.offset, viewport))
            }
        }
    }

    /// Go to the next or previous match of the find bar's text, select it and bring it into
    /// view. `restart` searches again from the start of the selection, as typing does, so the
    /// match under the caret is kept while the text still matches there.
    fn diff_find_step(&mut self, forward: bool, restart: bool) -> Task<Message> {
        use crate::diff_select::{DiffSelection, Pane};
        let Some(find) = self.diff_find.clone() else {
            return Task::none();
        };
        let layout = self.diff_layout(find.surface);
        let split = self.diff_split;
        let Some((selection, _, _)) = self.diff_view_state(find.surface) else {
            return Task::none();
        };
        // The column the caret is in; with no caret, the new side (or the single column).
        let pane = selection.map_or(if split { Pane::Right } else { Pane::Unified }, |held| held.pane);
        let matches = crate::diff_select::find(&layout, pane, &find.query);
        let from = selection.map(|held| held.range().0);
        let next = if restart {
            // Typing keeps the match at the selection while the text still matches there.
            from.and_then(|from| matches.iter().position(|(start, _)| *start >= from))
                .or_else(|| crate::diff_select::next_match(&matches, None, true))
        } else {
            crate::diff_select::next_match(&matches, from, forward)
        };
        if let Some(index) = next {
            let (start, end) = matches[index];
            *selection = Some(DiffSelection { pane, anchor: start, caret: end });
        }
        if let Some(bar) = &mut self.diff_find {
            bar.count = matches.len();
            bar.at = next.map(|index| index + 1);
        }
        match next {
            Some(index) => self.follow_caret(find.surface, matches[index].1),
            None => Task::none(),
        }
    }

    /// Scroll a diff just far enough to show `line`.
    fn scroll_diff_to(&mut self, surface: crate::diff_select::Surface, line: usize) -> Task<Message> {
        let layout = self.diff_layout(surface);
        let Some((_, offset, viewport)) = self.diff_view_state(surface) else {
            return Task::none();
        };
        let tops = crate::diff_select::tops(&layout);
        let (Some(top), Some(bottom)) = (tops.get(line), tops.get(line + 1)) else {
            return Task::none();
        };
        let target = if *top < *offset {
            *top
        } else if *bottom > *offset + viewport {
            *bottom - viewport
        } else {
            return Task::none();
        };
        self.scroll_diff(surface, target)
    }

    /// Scroll a diff to `offset`. Said here as well as to the list, which does not report a scroll
    /// it was told to make: the rows drawn are those around the offset known here.
    pub(crate) fn scroll_diff(&mut self, surface: crate::diff_select::Surface, offset: f32) -> Task<Message> {
        use crate::diff_select::Surface;
        let offset = offset.max(0.0);
        if let Some((_, known, _)) = self.diff_view_state(surface) {
            *known = offset;
        }
        let id = match surface {
            Surface::Pane => DIFF_SCROLL_ID,
            Surface::Compare => COMPARE_DIFF_SCROLL_ID,
        };
        iced::widget::scrollable::scroll_to(
            iced::widget::scrollable::Id::new(id),
            iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: offset },
        )
    }

    /// How far a diff's text is scrolled sideways.
    pub(crate) fn diff_columns(&self, surface: crate::diff_select::Surface) -> crate::diff_select::Columns {
        match surface {
            crate::diff_select::Surface::Pane => self.active_session().map(|session| session.diff_columns).unwrap_or_default(),
            crate::diff_select::Surface::Compare => self.compare.as_ref().map(|compare| compare.columns).unwrap_or_default(),
        }
    }

    fn diff_columns_mut(&mut self, surface: crate::diff_select::Surface) -> Option<&mut crate::diff_select::Columns> {
        match surface {
            crate::diff_select::Surface::Pane => self.active_session_mut().map(|session| &mut session.diff_columns),
            crate::diff_select::Surface::Compare => self.compare.as_mut().map(|compare| &mut compare.columns),
        }
    }

    /// Bring a diff's caret into view: down or up to its line, and sideways to its column.
    fn follow_caret(&mut self, surface: crate::diff_select::Surface, caret: crate::diff_select::Pos) -> Task<Message> {
        if let Some(columns) = self.diff_columns_mut(surface) {
            *columns = columns.following(caret.col);
        }
        self.scroll_diff_to(surface, caret.line)
    }

    /// Lines a Page key moves a diff's caret by: a screenful, less one line of overlap.
    pub(crate) fn diff_page(&self, surface: crate::diff_select::Surface) -> usize {
        let height = match surface {
            crate::diff_select::Surface::Pane => self.diff_viewport,
            crate::diff_select::Surface::Compare => self.compare.as_ref().map_or(0.0, |compare| compare.viewport),
        };
        let height = if height > 0.0 { height } else { DIFF_VIEWPORT_GUESS };
        ((height / crate::diff_view::row_height(self.diff_code_size(surface))) as usize).saturating_sub(1).max(1)
    }

    /// A key in the diff with the caret: copy, select all, or move the caret and keep it in view.
    fn diff_key(&mut self, key: crate::diff_select::DiffKey) -> Task<Message> {
        use crate::diff_select::DiffKey;
        let Some(surface) = self.diff_focus else {
            return Task::none();
        };
        let layout = self.diff_layout(surface);
        let Some((selection, _, _)) = self.diff_view_state(surface) else {
            return Task::none();
        };
        let Some(held) = *selection else {
            return Task::none();
        };
        match key {
            DiffKey::Find => {
                let query = self.diff_find.as_ref().filter(|find| find.surface == surface).map(|find| find.query.clone());
                self.diff_find = Some(DiffFind { surface, query: query.unwrap_or_default(), at: None, count: 0 });
                // The keys belong to the field now: arrows and Ctrl+C there must not move or copy in the diff.
                // Closing the bar gives them back.
                self.diff_focus = None;
                Task::batch([
                    iced::widget::text_input::focus(iced::widget::text_input::Id::new(DIFF_FIND_ID)),
                    iced::widget::text_input::select_all(iced::widget::text_input::Id::new(DIFF_FIND_ID)),
                ])
            }
            DiffKey::FindNext(forward) => self.diff_find_step(forward, false),
            DiffKey::Copy if held.is_caret() => Task::none(),
            DiffKey::Copy => iced::clipboard::write(crate::diff_select::selected_text(&layout, &held)),
            DiffKey::SelectAll => {
                if let Some(all) = crate::diff_select::select_all(&layout, held.pane) {
                    *selection = Some(all);
                }
                Task::none()
            }
            DiffKey::Move(motion, extend) => {
                let moved = crate::diff_select::moved(&layout, held, motion, extend);
                *selection = Some(moved);
                self.follow_caret(surface, moved.caret)
            }
        }
    }

    /// Scroll the Diff pane to the next or previous difference, using the same layout the
    /// pane is drawn with.
    fn step_diff_change(&mut self, forward: bool) -> Task<Message> {
        let layout = self.diff_layout(crate::diff_select::Surface::Pane);
        let Some(session) = self.active_session_mut().filter(|session| session.blame.is_none()) else {
            return Task::none();
        };
        let changes = layout.changes();
        let Some(next) = crate::diff_view::step(session.diff_change, changes.len(), forward) else {
            return Task::none();
        };
        session.diff_change = Some(next);
        self.scroll_diff(crate::diff_select::Surface::Pane, layout.offset_of(changes[next]))
    }

    pub(crate) fn start_patch(&mut self) -> Task<Message> {
        // A Diff window text read still on its way is for the selection being left.
        self.diff_texts_generation = self.diff_texts_generation.wrapping_add(1);
        let Some(session) = self.active_session_mut() else {
            return Task::none();
        };
        session.diff_change = None;
        let query = session.patch_query();
        if query.is_some() && query == session.patch_shown {
            // The same diff again, after a change was staged or git was read: it stays where it was.
            session.diff_restore_pending = true;
            session.diff_colours.read_again();
        } else {
            session.diff_lines_limit = DIFF_LINES_PER_PAGE;
            session.diff_folds = Default::default();
            session.diff_colours = Default::default();
            session.patch_shown = query;
        }
        let blame = session.follow_patch_in_blame();
        let Some(query) = session.patch_query() else {
            session.patches.clear();
            session.patch_error = None;
            session.patch_pending = false;
            // No diff: the Diff window says so.
            return self.follow_selection();
        };
        let repo = session.adapter.clone();
        let line_ends = session.state.settings.diffs.line_ends;
        session.patch_generation = session.patch_generation.wrapping_add(1);
        let generation = session.patch_generation;
        let key = session.key();
        session.patches.clear();
        session.patch_error = None;
        session.patch_pending = true;
        let patch = Task::perform(load_patch_in_background(repo, query, line_ends), move |result| {
            Message::PatchLoaded {
                session: key.clone(),
                generation,
                result,
            }
        });
        Task::batch([blame, patch])
    }

    /// Fan the authoritative settings into every open session's `AppState`.
    fn apply_settings_to_sessions(&mut self) {
        let settings = self.settings.clone();
        for session in &mut self.sessions {
            session
                .state
                .apply_event(ViewEvent::SettingsUpdated(settings.clone()));
        }
    }

    /// Draw every diff as `diffs` says. The one on show is read again now, those of the other tabs
    /// when they are shown.
    fn choose_diffs(&mut self, diffs: core_domain::DiffChoices) -> Task<Message> {
        if self.settings.diffs == diffs {
            return Task::none();
        }
        self.settings.diffs = diffs;
        self.apply_settings_to_sessions();
        let front = self.active_session().map(WorktreeSession::key);
        let mut tasks = Vec::new();
        for session in &mut self.sessions {
            // What is kept of a diff counts in columns of the old width.
            session.patch_shown = None;
            session.diff_colours = Default::default();
            session.diff_selection = None;
            if Some(session.key()) != front {
                session.patches.clear();
                session.load_on_show = true;
                session.quiet_on_show = true;
            }
            if session.blame.is_some() {
                tasks.push(crate::blame::read(session));
            }
        }
        tasks.push(self.start_patch());
        if self.compare.is_some() {
            tasks.push(self.run_compare());
        }
        tasks.push(self.persist_settings(self.settings.clone()));
        Task::batch(tasks)
    }

    fn store_agent(&mut self, token: String, model: String, persist: bool) -> Task<Message> {
        self.settings.agent_token = token;
        self.settings.agent_model = model;
        self.apply_settings_to_sessions();
        if persist {
            self.persist_settings(self.settings.clone())
        } else {
            Task::none()
        }
    }

    /// Where Settings is drawn, in the window's pixels.
    pub(crate) fn settings_rect(&self) -> iced::Rectangle {
        crate::settings_panel::panel_rect(self.settings_panel.place, self.window_size())
    }

    /// What the header's Settings button does: it opens Settings, and puts it away again.
    pub(crate) fn settings_button(&self) -> Message {
        if self.settings_panel.open { Message::CloseSettings } else { Message::OpenSettings }
    }

    /// Scroll Settings' page to a section, which the list then marks.
    fn show_settings_section(&mut self, section: crate::settings_panel::SettingsSection) -> Task<Message> {
        self.settings_panel.section = section;
        self.settings_panel.chosen = Some(section);
        iced::advanced::widget::operate(crate::settings_panel::MeasureHeadings::default()).then(move |tops| {
            match tops.iter().find(|(heading, _)| *heading == section) {
                Some((_, top)) => scroll_settings_to(*top),
                None => Task::none(),
            }
        })
    }

    /// What Settings' Model drop-down lists: every model while it is open, else the one in use.
    /// iced writes each option out again on every layout, and Settings can stay open all day.
    pub(crate) fn model_options(&self) -> &[String] {
        let open = self.settings_panel.menu == Some(crate::settings_panel::SettingId::KiloModel);
        if open && !self.agent_models.is_empty() {
            &self.agent_models
        } else {
            std::slice::from_ref(&self.settings.agent_model)
        }
    }

    fn grab_settings(&mut self, at: iced::Point) {
        self.settings_panel.drag = Some(at - self.settings_rect().position());
    }

    /// A press at `at`, with Settings open. The side it was not on may never hear of it, so the
    /// keyboard is taken from that side here: two fields must not both be typed in.
    fn press_at(&mut self, at: iced::Point) -> Task<Message> {
        let typed = self.write_repository_drafts();
        let chosen = std::mem::take(&mut self.settings_panel.choice_press);
        // An open list is the panel's wherever it hangs.
        let list = chosen || self.settings_panel.menu.is_some();
        let on_panel = list || (self.settings_rect().contains(at) && !self.drawn_over_settings());
        self.settings_panel.has_keys = on_panel;
        let unfocused = if on_panel {
            // The diff's caret is the app's own, not a widget's.
            self.diff_focus = None;
            iced::advanced::widget::operate(crate::settings_panel::Unfocus::app())
        } else {
            // A size half typed was not chosen; one that is allowed is in use already.
            self.settings_panel.size_draft = None;
            iced::advanced::widget::operate(crate::settings_panel::Unfocus::panel())
        };
        Task::batch([typed, unfocused])
    }

    /// A dialog, menu, popup, the palette or the loading card is up: each is drawn over Settings.
    fn drawn_over_settings(&self) -> bool {
        self.modal_open()
            || self.palette.is_some()
            || self.repositories_flyout
            || self.branch_list_open
            || self.set_list.is_some()
            || self.loading_card().is_some()
    }

    /// Whether closing has something to save: the window is somewhere new, or a Settings text box
    /// was typed in. A system that cannot say where the window is gives `None`.
    fn must_save_on_close(&self, placement: Option<core_domain::WindowPlacement>) -> bool {
        self.settings_unsaved || (placement.is_some() && placement != self.settings.window_placement)
    }

    pub(crate) fn persist_settings(&self, settings: AppSettings) -> Task<Message> {
        let save = Arc::clone(&self.save_settings);
        Task::perform(save_settings_in_background(save, settings), |_| {
            Message::SettingsSaved
        })
    }

    fn refresh_models(&mut self) -> Task<Message> {
        if self.agent_models_loading {
            return Task::none();
        }
        self.agent_models_loading = true;
        self.agent_models_error = None;
        let token = self.settings.agent_token.clone();
        let list = std::sync::Arc::clone(&self.list_models);
        Task::perform(
            list_models_in_background(list, token),
            Message::AgentModelsLoaded,
        )
    }

    fn suggest_commit_message(&mut self) -> Task<Message> {
        let busy = self
            .active_session()
            .is_none_or(|session| session.state.loading);
        if self.agent_busy || busy {
            return Task::none();
        }
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        // What Commit would commit: marks and the selected file do not steer it.
        let scope = crate::suggestion::suggestion_scope(
            session.state.current_status.as_ref(),
            &session.state.line_counts,
            session.amending.as_deref(),
        );
        if scope.is_empty() {
            self.error = Some("There are no changes to describe.".to_string());
            return Task::none();
        }
        let model = self.settings.agent_model.trim().to_string();
        if model.is_empty() {
            self.error = Some("Choose a model under Settings.".to_string());
            return Task::none();
        }
        let recent = crate::suggestion::recent_subjects(&session.state.commits);
        let branch = session
            .state
            .branches
            .iter()
            .find(|branch| branch.is_head && !branch.is_remote)
            .map(|branch| branch.name.clone());
        let (repo, key) = (session.adapter.clone(), session.key());
        self.agent_busy = true;
        self.error = None;
        let token = self.settings.agent_token.clone();
        let suggest = std::sync::Arc::clone(&self.suggest_commit);
        Task::perform(
            suggest_commit_in_background(repo, scope, recent, branch, token, model, suggest),
            move |result| Message::CommitSuggested(key.clone(), result),
        )
    }

    /// Tell the Diff window and the Outgoing window their sizes, font, colours and choices, if
    /// they are on.
    fn tell_diff_window_settings(&self) {
        self.tell_window_settings(true, true);
    }

    /// The same, for the Diff window (`diff`), the Outgoing window (`outgoing`) or both: a
    /// window that made a choice itself shows it already, and is not told it back.
    pub(crate) fn tell_window_settings(&self, diff: bool, outgoing: bool) {
        use crate::appearance::FontRole;
        let installed = crate::appearance::installed();
        let chosen = installed.find(&self.settings.code_font).or_else(|| installed.find(&self.settings.text_font));
        let settings = core_domain::WindowSettings {
            // One code size everywhere: a window draws it times the zoom of the file on show.
            font_size: whole_size(FontRole::Code.size(&self.settings)),
            ui_size: whole_size(FontRole::Ui.size(&self.settings)),
            font_family: chosen.map_or("", |font| font.name).to_string(),
            colours: self.tokens.window_colours(),
            static_scroll_bars: self.settings.look.static_scroll_bars,
            wrap: self.settings.look.wrap_code,
        };
        if diff {
            self.diff_window.send_settings(settings.clone());
        }
        if outgoing {
            self.outgoing.send_settings(settings);
        }
    }

    /// How the merge window is to draw, for when `git mergetool` starts it: it has no line to
    /// GitCthulhu, so it is told once.
    pub(crate) fn merge_tool_look(&self) -> core_domain::MergeToolLook {
        use crate::appearance::FontRole;
        let installed = crate::appearance::installed();
        let chosen = installed.find(&self.settings.code_font).or_else(|| installed.find(&self.settings.text_font));
        core_domain::MergeToolLook {
            ui_size: whole_size(FontRole::Ui.size(&self.settings)),
            code_size: whole_size(FontRole::Code.size(&self.settings)),
            code_font: chosen.map_or("", |font| font.name).to_string(),
            wrap: self.settings.look.wrap_code,
        }
    }

    /// Wrap was flipped in the Diff window (`in_diff_window`) or the Outgoing window, which
    /// wraps already as it says: the one choice is kept, and the other window told.
    pub(crate) fn window_chose_wrap(&mut self, wrap: bool, in_diff_window: bool) -> Task<Message> {
        if self.settings.look.wrap_code == wrap {
            return Task::none();
        }
        self.settings.look.wrap_code = wrap;
        self.apply_settings_to_sessions();
        self.tell_window_settings(!in_diff_window, in_diff_window);
        self.persist_settings(self.settings.clone())
    }

    /// A font or the text size changed: show it everywhere and save it.
    fn appearance_changed(&mut self) -> Task<Message> {
        self.apply_settings_to_sessions();
        let font = self.terminal_font();
        if let Some(shell) = self.pty.as_mut() {
            let _ = shell.handle(terminal_widget::Command::ChangeFont(font));
        }
        self.persist_settings(self.settings.clone())
    }

    /// What iced draws itself, such as a caret or a plain scrollbar.
    pub(crate) fn iced_theme(&self) -> iced::Theme {
        if self.tokens.is_light() {
            iced::Theme::Light
        } else {
            iced::Theme::Dark
        }
    }

    /// Draw the window, the shell in it and the Diff window in the theme and accent chosen.
    fn show_look(&mut self, system_light: bool) {
        self.tokens = DesignTokens::for_look(&self.settings.look, system_light);
        if let Some(shell) = self.pty.as_mut() {
            let _ = shell.handle(terminal_widget::Command::ChangeTheme(Box::new(self.tokens.terminal_palette())));
        }
        self.tell_diff_window_settings();
        self.rebuild_sidebar();
    }

    /// How the terminal is drawn: in its own font and size.
    fn terminal_font(&self) -> terminal_widget::settings::FontSettings {
        use crate::appearance::{font, installed, FontRole};
        use iced::font::{Style, Weight};
        let regular = font(&self.settings, FontRole::Terminal);
        let styled = |weight, style| installed().styled(regular, weight, style);
        terminal_widget::settings::FontSettings {
            size: FontRole::Terminal.size(&self.settings),
            font_type: regular,
            bold: styled(Weight::Bold, Style::Normal),
            italic: styled(regular.weight, Style::Italic),
            bold_italic: styled(Weight::Bold, Style::Italic),
            ..Default::default()
        }
    }

    /// Change one of the text sizes, as its slider does.
    fn set_size(&mut self, id: crate::settings_panel::SettingId, size: u8) -> Task<Message> {
        match (id, id.font_role()) {
            (_, Some(role)) => self.update(Message::FontSizeChosen { role, size: Some(size) }),
            _ => Task::none(),
        }
    }

    /// Enter in a size's box: take the nearest one allowed. An emptied box changes nothing.
    fn finish_typed_size(&mut self) -> Task<Message> {
        let Some((id, text)) = self.settings_panel.size_draft.take() else {
            return Task::none();
        };
        match text.parse::<u16>() {
            Ok(size) => {
                let range = size_range(id);
                self.set_size(id, size.clamp(u16::from(*range.start()), u16::from(*range.end())) as u8)
            }
            Err(_) => Task::none(),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_repo(repo: SharedRepository) -> Self {
        Self::with_repo_opener(
            repo,
            None,
            unavailable_opener(),
            unavailable_opener(),
            unavailable_initialiser(),
            unavailable_cloner(),
            AppSettings::default(),
            ignore_settings(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn with_repo_opener(
        repo: SharedRepository,
        repository_path: Option<String>,
        open_repository: RepositoryOpener,
        open_worktree: WorktreeOpener,
        initialise: RepositoryInitialiser,
        clone_repository: RepositoryCloner,
        settings: AppSettings,
        save_settings: SettingsSaver,
    ) -> Self {
        Self::new(
            Some(repo),
            repository_path,
            open_repository,
            open_worktree,
            initialise,
            clone_repository,
            settings,
            save_settings,
        )
    }

    #[cfg(test)]
    pub(crate) fn welcome() -> Self {
        Self::welcome_with(
            unavailable_opener(),
            unavailable_opener(),
            unavailable_initialiser(),
            unavailable_cloner(),
            AppSettings::default(),
            ignore_settings(),
        )
    }

    pub(crate) fn welcome_with(
        open_repository: RepositoryOpener,
        open_worktree: WorktreeOpener,
        initialise: RepositoryInitialiser,
        clone_repository: RepositoryCloner,
        settings: AppSettings,
        save_settings: SettingsSaver,
    ) -> Self {
        Self::new(
            None,
            None,
            open_repository,
            open_worktree,
            initialise,
            clone_repository,
            settings,
            save_settings,
        )
    }

    pub(crate) fn update(&mut self, message: Message) -> Task<Message> {
        // Every git action ends in one of a few finish messages. Close its activity entry here,
        // once, whatever the handler then does with the result.
        if let Message::ForcePushFinished(key, Ok(guard)) = &message {
            let lane = crate::activity::Lane::Worktree(key.path.clone());
            self.activity.restate_running(&lane, |record| crate::activity::record_force_guard(record, *guard));
        }
        let finished = finished_outcome(&message);
        let git_action_ended = finished.is_some();
        let saved = match finished {
            Some((lane, outcome)) => self.finish_activity(&lane, outcome),
            None => Task::none(),
        };
        let handled = self.handle(message);
        // A git action may have moved what a branch would push: the Outgoing window, if it is
        // on, reads its list again, and sends it only if it changed.
        let outgoing = if git_action_ended { self.read_outgoing_list() } else { Task::none() };
        // A parked repository's failure held while the worktree dialog was open: its turn now.
        if self.worktree_prompt.is_none() {
            if let Some(held) = self.parked_error.take() {
                self.error = Some(held);
            }
        }
        // However the tab in front changed (a click, the picker, a closed tab, a restore, another
        // repository), the Diff window follows it, and stops acting on the last tab's diff.
        let front = self.active_session().map(|session| session.id);
        let followed = if matches!(self.diff_window, crate::diff_window::DiffWindowState::On { .. })
            && self.diff_window.following() != front
        {
            self.follow_selection()
        } else {
            Task::none()
        };
        // A quiet load ends with the load, whichever handler ended it, so the next load the
        // user starts is covered as usual.
        for session in &mut self.sessions {
            if session.quiet_load && !session.state.loading {
                session.quiet_load = false;
            }
        }
        // The welcome screen has no Settings, so it goes with the last tab.
        let closed = if self.sessions.is_empty() && self.settings_panel.open {
            self.update(Message::CloseSettings)
        } else {
            Task::none()
        };
        // An open drop-down's list is drawn over everything, so it cannot stay under a layer.
        if self.settings_panel.menu.is_some() && self.drawn_over_settings() {
            self.settings_panel.shut_menu();
        }
        self.rebuild_sidebar();
        let strip_followed = self.follow_front_tab();
        self.note_last_in_front();
        let remembered = self.remember_open_tabs();
        let previewed = self.sync_merge_preview();
        // Before the hold is judged, so a tab brought forward unloaded is covered at once.
        let shown = self.load_shown_tabs();
        let mut probes = Task::none();
        if self.holding_label().is_none() {
            if self.held_since.take().is_some() {
                crate::perf::hold_ended();
            }
            // Probes asked for while the window was held start now, behind the load.
            if self.probes_pending {
                probes = self.start_probes();
            }
        } else if self.held_since.is_none() {
            self.held_since = Some(std::time::Instant::now());
        }
        let loaded = self.load_activity_once();
        let reread = self.follow_head_in_file_history();
        let configured = self.follow_repository_in_settings();
        let restored = if std::mem::take(&mut self.scroll_restore) {
            self.restore_scroll()
        } else {
            Task::none()
        };
        Task::batch([saved, handled, outgoing, followed, strip_followed, closed, remembered, previewed, shown, probes, loaded, reread, configured, restored])
    }

    /// Scroll the tab strip to the tab in front when that is another tab than the one it was last
    /// scrolled to: a press, an open, a close, a workspace pick, a warm switch. Nothing is sent while
    /// the same tab stays in front, so a rebuild or a pointer move never moves the strip.
    pub(crate) fn follow_front_tab(&mut self) -> Task<Message> {
        let strip = &self.sidebar.strip;
        let front = strip
            .pinned
            .iter()
            .chain(strip.groups.iter().flat_map(|group| &group.tabs))
            .find(|tab| tab.in_front)
            .map(|tab| tab.folder.clone());
        if front == self.strip_front {
            return Task::none();
        }
        self.strip_front = front;
        match strip.front_share {
            Some(y) => iced::widget::scrollable::snap_to(
                iced::widget::scrollable::Id::new(TAB_STRIP_SCROLL_ID),
                iced::widget::scrollable::RelativeOffset { x: 0.0, y },
            ),
            None => Task::none(),
        }
    }

    /// Load the tabs waiting to be shown that now are: the one in front and the one inspected.
    /// Whichever way a tab came forward (a click, the picker, the end of a restore, a closed
    /// tab beside it), this is where its first load starts.
    fn load_shown_tabs(&mut self) -> Task<Message> {
        let mut keys: Vec<SessionKey> = Vec::new();
        // While another tab is on its way to the front, the one on screen only stands in for it.
        if let Some(front) = self.active_session().filter(|session| session.load_on_show && !self.front_tab_awaited) {
            keys.push(front.key());
        }
        if let Some(inspected) = self.inspected_path() {
            if let Some(session) = self
                .sessions
                .iter()
                .find(|session| session.load_on_show && same_path(&session.path, inspected))
            {
                if keys.iter().all(|key| key.id != session.id) {
                    keys.push(session.key());
                }
            }
        }
        let loads: Vec<Task<Message>> = keys
            .iter()
            .map(|key| {
                crate::perf::mark("tab-shown-load", &key.path);
                // A tab of a repository come back to warm keeps what it shows while git is read.
                let quiet = self.session_mut_for(key).is_some_and(|session| session.quiet_on_show);
                let load = self.begin_refresh_for(key, false);
                if let Some(session) = self.session_mut_for(key).filter(|_| quiet) {
                    session.quiet_load = session.state.loading;
                }
                load
            })
            .collect();
        Task::batch(loads)
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::RefreshRepository => {
                // An explicit refresh is the one load that reads every probe again.
                self.mark_probes_stale();
                // And the one that reads the history again whether or not a branch moved.
                if let Some(key) = self.active_session().map(WorktreeSession::key) {
                    if let Some(session) = self.session_mut_for(&key) {
                        session.state.history_roots = None;
                    }
                }
                Task::batch([self.begin_refresh(true), self.load_catalogue()])
            }
            Message::LaunchLoad => self.launch_load(),
            Message::RefreshSession(path) => self.begin_refresh_for(&path, true),
            Message::RepositoryLoaded(path, events) => {
                if crate::perf::enabled() {
                    let active = self.session().id == path.id;
                    crate::perf::mark("repository-loaded", format_args!("{} active={active}", path.path));
                }
                let mut saw_error = None;
                let Some(session) = self.session_mut_for(&path) else {
                    return Task::none();
                };
                if events.iter().any(|event| matches!(event, ViewEvent::LogUpdated(_))) {
                    // The log was read again from the top: older pages continue from it.
                    session.history_more_pending = false;
                    session.restart_history();
                }
                // A file's diff depends on status: when status is still on its way, the
                // changes part reads the diff once it lands, so it is not read twice.
                let status_follows = !events.iter().any(|event| matches!(event, ViewEvent::StatusUpdated(_)))
                    && matches!(session.selection, Some(Selection::File { .. }));
                let rows_change = events.iter().any(|event| session.state.changes_history(event));
                for event in events {
                    if let ViewEvent::ErrorOccurred(error) = &event {
                        saw_error.get_or_insert_with(|| error_message(error));
                    }
                    session.state.apply_event(event);
                }
                if rows_change {
                    session.history_generation = session.history_generation.wrapping_add(1);
                }
                session.reconcile_selection();
                session.retain_marks();
                if let Some(message) = saw_error {
                    self.error.get_or_insert(message);
                }
                // Older history streams in behind the first page, without waiting to be asked.
                let stream = self.stream_history(&path, false);
                let patch = if self.session().id != path.id {
                    Task::none()
                } else if !status_follows {
                    self.start_patch()
                } else if !self.session().changes_pending {
                    // The status landed first and its diff may be on show already, naming the
                    // branch from before this graph.
                    self.follow_selection()
                } else {
                    Task::none()
                };
                let extras = self.load_extras_after_graph(&path);
                Task::batch([patch, stream, extras])
            }
            Message::RepositoryDetailsLoaded(path, generation, part, events) => {
                self.details_loaded(&path, generation, part, events)
            }
            Message::FileRowClicked { path, place } => {
                let file = MarkedFile { path: path.clone(), place };
                let now = std::time::Instant::now();
                let double = self
                    .last_file_click
                    .replace((file.clone(), now))
                    .is_some_and(|(last, at)| last == file && now.duration_since(at) <= DOUBLE_CLICK);
                let plain = !self.modifiers.shift() && !self.modifiers.command();
                let alone = self.active_session().is_some_and(|session| {
                    session.marked_files == [file.clone()]
                        && matches!(
                            &session.selection,
                            Some(Selection::File { path: shown, place: at }) if *shown == path && *at == place
                        )
                });
                match (plain && alone, double) {
                    (true, false) => self.update(Message::ClearFileSelection),
                    (true, true) => Task::none(),
                    _ => self.update(Message::FocusFile { path, place }),
                }
            }
            Message::ToggleFolderMark { prefix, place } => {
                let Some(session) = self.active_session_mut() else {
                    return Task::none();
                };
                let Some(status) = session.state.current_status.as_ref() else {
                    return Task::none();
                };
                // What the folder row counts: the files the filter shows, folded away or not.
                let files = crate::changes::matching_filtered_paths(status, place, &prefix, true, &session.change_filter);
                let marked: std::collections::HashSet<&str> =
                    session.marked_files.iter().filter(|mark| mark.place == place).map(|mark| mark.path.as_str()).collect();
                let missing: Vec<MarkedFile> = files
                    .iter()
                    .filter(|path| !marked.contains(path.as_str()))
                    .map(|path| MarkedFile { path: path.clone(), place })
                    .collect();
                if missing.is_empty() {
                    let gone: std::collections::HashSet<&str> = files.iter().map(String::as_str).collect();
                    session.marked_files.retain(|mark| mark.place != place || !gone.contains(mark.path.as_str()));
                } else {
                    session.marked_files.extend(missing);
                }
                session.selection_anchor = None;
                Task::none()
            }
            Message::FocusFile { path, place } => {
                let modifiers = self.modifiers;
                let as_tree = self.files_as_tree;
                if let Some(session) = self.active_session_mut() {
                    let file = MarkedFile { path: path.clone(), place };
                    // Picking a file the filter hides (from the palette) clears the filter,
                    // so the file is drawn and no mark is ever hidden.
                    if session.change_filter.is_active() {
                        let hidden = session.state.current_status.as_ref().is_some_and(|status| {
                            !crate::changes::filter_matches(
                                &session.change_filter,
                                &path,
                                place,
                                status.kinds.of(place, &path),
                            )
                        });
                        if hidden {
                            session.change_filter = crate::changes::ChangeFilter::default();
                        }
                    }
                    session.marked_files = select_files(session, file, modifiers, as_tree);
                }
                self.update(Message::Select(Selection::File { path, place }))
            }
            Message::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers;
                Task::none()
            }
            Message::ChangeContextMenu { path, place } => {
                let Some(session) = self.active_session_mut() else {
                    return Task::none();
                };
                let file = MarkedFile { path: path.clone(), place };
                // Right-clicking outside the selection selects that row first (JetBrains).
                if !session.marked_files.contains(&file) {
                    session.marked_files = vec![file.clone()];
                    session.selection_anchor = Some(file);
                }
                let target = if session.marked_files.len() > 1 {
                    crate::context_menu::ContextTarget::Changes { files: session.marked_files.clone() }
                } else {
                    crate::context_menu::ContextTarget::ChangePath { path, place, is_dir: false }
                };
                self.update(Message::OpenContextMenu { target })
            }
            Message::ToggleFileMark { path, place } => {
                if let Some(session) = self.active_session_mut() {
                    if let Some(index) = session
                        .marked_files
                        .iter()
                        .position(|mark| mark.path == path && mark.place == place)
                    {
                        session.marked_files.remove(index);
                    } else {
                        session.marked_files.push(MarkedFile {
                            path: path.clone(),
                            place,
                        });
                    }
                }
                self.update(Message::Select(Selection::File { path, place }))
            }
            Message::SelectAllFiles => {
                let Some(session) = self.active_session_mut() else {
                    return Task::none();
                };
                session.marked_files = session.all_changed_files();
                if session.marked_files.is_empty() {
                    return Task::none();
                }
                let needs_file = !matches!(session.selection, Some(Selection::File { .. }));
                if needs_file {
                    let first = session.marked_files[0].clone();
                    return self.update(Message::Select(Selection::File {
                        path: first.path,
                        place: first.place,
                    }));
                }
                Task::none()
            }
            Message::ClearFileSelection => {
                if let Some(session) = self.active_session_mut() {
                    session.marked_files.clear();
                    session.selection_anchor = None;
                }
                self.update(Message::ShowWorkingTree)
            }
            Message::ChangeFilterChanged(text) => {
                if let Some(session) = self.active_session_mut() {
                    session.change_filter.text = text;
                    session.drop_hidden_marks();
                }
                Task::none()
            }
            Message::ToggleChangeChip(chip) => {
                if let Some(session) = self.active_session_mut() {
                    if !session.change_filter.chips.remove(&chip) {
                        session.change_filter.chips.insert(chip);
                    }
                    session.drop_hidden_marks();
                }
                Task::none()
            }
            Message::SetFileTree(as_tree) => {
                self.files_as_tree = as_tree;
                Task::none()
            }
            Message::ToggleChangeDir { prefix, place } => {
                if let Some(session) = self.active_session_mut() {
                    let key = (place, prefix);
                    if !session.collapsed_dirs.remove(&key) {
                        session.collapsed_dirs.insert(key);
                    }
                }
                Task::none()
            }
            Message::ToggleChangeSection(place) => {
                // One fold for every tab, kept between runs.
                self.settings.change_folds.toggle(place);
                let folds = self.settings.change_folds;
                for session in &mut self.sessions {
                    session.collapsed_sections = folds.places().collect();
                }
                self.persist_settings(self.settings.clone())
            }
            Message::FocusDiffPath(path) => {
                if let Some(session) = self.active_session_mut() {
                    session.focused_diff_path = Some(path);
                    session.diff_change = None;
                    session.blame = None;
                }
                Task::batch([self.follow_selection(), self.read_shown_file(crate::diff_select::Surface::Pane)])
            }
            Message::ClearDiffFocus => {
                if let Some(session) = self.active_session_mut() {
                    session.blame = None;
                    session.focused_diff_path = None;
                    session.diff_change = None;
                }
                Task::batch([self.follow_selection(), self.read_shown_file(crate::diff_select::Surface::Pane)])
            }
            Message::ToggleDiffSplit => {
                self.diff_split = !self.diff_split;
                if let Some(session) = self.active_session_mut() {
                    session.diff_change = None;
                }
                Task::none()
            }
            Message::ToggleDiffUnchanged => self.toggle_diff_unchanged(),
            Message::OpenDiffFold { surface, path, first } => self.open_diff_fold(surface, path, first),
            Message::DiffFileRead(read) => self.diff_file_read(read),
            Message::DiffColoursRead(read) => self.diff_colours_read(read),
            Message::WindowColoursRead { seq, colours } => {
                if let Some(colours) = colours {
                    self.diff_window.colours(seq, colours);
                }
                Task::none()
            }
            Message::ShowDiffLine { surface, line } => {
                let layout = self.diff_layout(surface);
                let at = layout.changes().iter().position(|start| *start == line);
                if let Some(session) = self.active_session_mut().filter(|_| surface == crate::diff_select::Surface::Pane) {
                    session.diff_change = at;
                }
                self.scroll_diff(surface, layout.offset_of(line))
            }
            Message::StepDiffChange(forward) => self.step_diff_change(forward),
            Message::ToggleDiffWindow => self.toggle_diff_window(),
            Message::DiffWindowStarted(result) => self.diff_window_started(result),
            Message::DiffWindowEvent(event) => self.diff_window_event(event),
            Message::DiffTextsLoaded { session, generation, result } => self.diff_texts_loaded(&session, generation, result),
            Message::EditorOpened(result) => self.editor_opened(result),
            Message::Outgoing(message) => self.on_outgoing(message),
            Message::ClearError => {
                self.error = None;
                self.error_expanded = false;
                Task::none()
            }
            Message::ToggleErrorDetail => {
                if self.error.is_some() {
                    self.error_expanded = !self.error_expanded;
                }
                Task::none()
            }
            Message::CycleLayout => {
                let next = self.layout.next();
                self.update(Message::SetLayout(next))
            }
            Message::SetHunkMode(mode) => {
                self.apply_hunk_mode(mode);
                Task::none()
            }
            Message::CycleHunkMode => {
                let next = if self.hunk_mode == HunkMode::Focus {
                    HunkMode::Beside
                } else {
                    self.hunk_mode.cycle()
                };
                self.apply_hunk_mode(next);
                Task::none()
            }
            // Ctrl+Enter in the palette activates its row; Commit must not fire behind it.
            Message::RunAction(crate::actions::ActionId::Commit) if self.palette.is_some() => {
                Task::none()
            }
            // A dialog is what the user is acting on: a git chord behind it does nothing, and
            // says nothing either.
            Message::RunAction(id) if self.modal_open() && crate::actions::touches_git(id) => Task::none(),
            // Nor does one pressed in Settings: Ctrl+Enter in its search box is not a commit.
            Message::RunAction(id) if self.settings_panel.has_keys && crate::actions::touches_git(id) => Task::none(),
            Message::RunAction(id) => match crate::actions::availability(id, &self.action_context()) {
                Ok(()) => {
                    let message = self.message_for(id);
                    self.update(message)
                }
                Err(reason) => {
                    self.error = Some(reason.to_string());
                    Task::none()
                }
            },
            Message::ToggleShortcuts => {
                self.shortcuts_open = !self.shortcuts_open;
                Task::none()
            }
            Message::FindLostStashes => self.find_lost_stashes(),
            Message::LostStashesFound(key, result) => {
                self.show_lost_stashes(&key, result);
                Task::none()
            }
            Message::ApplyLostStash(commit_id) => self.apply_lost_stash(commit_id),
            Message::LostStashApplied(key, commit_id, result) => {
                // Only an apply of the open repository's tabs is the one the dialog waits for: one
                // started before a repository switch lands on its parked tab, or nowhere.
                if self.session_mut_for(&key).is_some() {
                    self.lost_stash_applying = false;
                }
                if result.is_ok() && self.lost_stashes_session.as_ref() == Some(&key) {
                    self.lost_stashes_applied.push(commit_id);
                }
                self.finish_reload(&key, result)
            }
            Message::CloseLostStashes => {
                self.close_lost_stashes();
                Task::none()
            }
            Message::Escape => match self.handle_escape() {
                Some(dismissed) => dismissed,
                // Nothing was open: let go of the chosen files.
                None => self.clear_chosen_files(),
            },
            // Escape leaves the field; what is chosen in the list is not what was escaped from.
            Message::EscapeWhileTyping => self.handle_escape().unwrap_or_else(Task::none),
            Message::HistoryQueryChanged(query) => {
                self.history_query = query;
                Task::none()
            }
            Message::FocusHistorySearch => {
                if self.sessions.is_empty() {
                    return Task::none();
                }
                self.palette = None;
                // The search is the graph's.
                let back = self.close_file_history();
                Task::batch([
                    back,
                    iced::widget::text_input::focus(HISTORY_SEARCH_ID),
                    iced::widget::text_input::select_all(HISTORY_SEARCH_ID),
                ])
            }
            Message::TogglePalette(prefill) => {
                // Over Compare, Ctrl+P finds the file to compare: the rest is hidden behind it.
                if self.compare.is_some() {
                    return self.update(Message::OpenComparePicker(crate::palette::PalettePurpose::CompareFile));
                }
                if self.sessions.is_empty() || self.palette.take().is_some() {
                    return Task::none();
                }
                self.open_palette(prefill, crate::palette::PalettePurpose::Go)
            }
            Message::OpenComparePicker(purpose) => {
                if self.compare.is_none() || self.palette.take().is_some_and(|open| open.purpose == purpose) {
                    return Task::none();
                }
                self.open_palette(String::new(), purpose)
            }
            Message::PaletteQueryChanged(query) => {
                if let Some(palette) = &mut self.palette {
                    palette.query = query;
                    palette.selected = 0;
                }
                // The best match is first: it must show, wherever the list was.
                self.show_palette_row(0, 0)
            }
            Message::PaletteScrolled(scroll) => {
                if let Some(palette) = &mut self.palette {
                    palette.scroll = scroll;
                }
                Task::none()
            }
            Message::PaletteMove(step) => {
                let count = self.palette_results().1.len();
                if let Some(palette) = &mut self.palette {
                    palette.selected = step_selection(palette.selected, step, count);
                    // A press on the palette moves by nothing, and must not scroll it.
                    return if step == 0 { Task::none() } else { let selected = palette.selected; self.show_palette_row(selected, count) };
                }
                // No palette: ask what has focus. The terminal's line recalls commands, another
                // field keeps its arrows, and with nothing focused the list walks
                // (`ShellHistory { focus: Nothing }`). A prompt or modal owns the keys.
                if self.tidy_list_open() {
                    return self.step_tidy(step, false);
                }
                if self.modal_open() {
                    return Task::none();
                }
                when_key_focus(move |focus| Message::ShellHistory { step, focus })
            }
            Message::ListKey { key, shift } => self.walk_list(key, shift),
            Message::CtrlCPressed => {
                if self.shell_busy {
                    when_shell_focused(|focused| Message::ShellCtrlC { focused })
                } else {
                    Task::none()
                }
            }
            Message::PaletteSubmit => {
                let selected = self.palette.as_ref().map_or(0, |palette| palette.selected);
                self.update(Message::PaletteActivate(selected))
            }
            Message::PaletteActivate(position) => {
                let (items, ranked) = self.palette_results();
                let Some(item) = ranked.get(position).and_then(|&index| items.get(index)) else {
                    return Task::none();
                };
                // An unavailable command stays put: its row already says why.
                if let crate::palette::PaletteTarget::Command(id) = &item.target {
                    if crate::actions::availability(*id, &self.palette_action_context()).is_err() {
                        return Task::none();
                    }
                }
                let next = palette_message(item.target.clone());
                self.palette = None;
                // Picked by name, so it is meant, though the panel has the keys.
                let has_keys = std::mem::take(&mut self.settings_panel.has_keys);
                let picked = self.update(next);
                self.settings_panel.has_keys = has_keys && self.settings_panel.open;
                picked
            }
            // Ctrl+S would act on the active tab while the Inspector shows another worktree.
            Message::StageMarked | Message::UnstageMarked if self.inspected_path().is_some() => {
                Task::none()
            }
            Message::StageMarked => self.edit_marked(true),
            Message::UnstageMarked => self.edit_marked(false),
            Message::CheckoutBranch(branch) => {
                let Some(session) = self.active_session() else {
                    return Task::none();
                };
                let key = session.key();
                if !session.state.loading && self.switch_would_carry_changes(&branch) {
                    if self.settings.git.stash_on_switch {
                        return self.stash_and_checkout_for(&key, branch);
                    }
                    self.confirm_discard = None;
                    self.confirm_drop = None;
                    self.history_prompt = None;
                    self.branch_prompt = Some(BranchPrompt::Switch { name: branch });
                    return Task::none();
                }
                self.checkout_for(&key, branch)
            }
            Message::SwitchBringingChanges => {
                let Some(BranchPrompt::Switch { name }) = self.branch_prompt.take() else {
                    return Task::none();
                };
                let Some(key) = self.active_session().map(WorktreeSession::key) else {
                    return Task::none();
                };
                self.checkout_for(&key, name)
            }
            Message::SwitchStashingChanges => {
                let Some(BranchPrompt::Switch { name }) = self.branch_prompt.take() else {
                    return Task::none();
                };
                let Some(key) = self.active_session().map(WorktreeSession::key) else {
                    return Task::none();
                };
                self.stash_and_checkout_for(&key, name)
            }
            Message::CheckoutFinished(path, result) => {
                // Its repository was parked (or the tab closed): the chain stops there, and a
                // publish waiting for this checkout is dropped with it. Nothing is read.
                if self.session_mut_for(&path).is_none() {
                    return self.finish_reload(&path, result);
                }
                // A checkout moves this worktree's branch, which the explorer lists.
                let moved = result.is_ok();
                // A create with Publish ticked publishes once its checkout lands; a failed
                // checkout drops it. A failed publish leaves the new branch as it is.
                let publish = self.session_mut_for(&path).and_then(|session| session.pending_publish.take());
                if let (true, Some(pending)) = (moved, publish) {
                    if let Some(session) = self.session_mut_for(&path) {
                        session.chained_publish = true;
                    }
                    let publish = self.start_publish(&path, pending.remote, pending.branch);
                    return Task::batch([publish, self.load_catalogue_for(&path)]);
                }
                // The hook failed after the switch, so the screen still shows the old branch.
                if matches!(result, Err(DomainError::SwitchedWithWarning(_))) {
                    let _ = self.finish_reload(&path, result);
                    return Task::batch([self.begin_refresh_for(&path, false), self.load_catalogue_for(&path)]);
                }
                let reload = self.finish_reload(&path, result);
                if moved {
                    Task::batch([reload, self.load_catalogue_for(&path)])
                } else {
                    reload
                }
            }
            Message::Fetch => {
                let Some(session) = self.active_session() else {
                    return Task::none();
                };
                if session.state.loading {
                    return Task::none();
                }
                let repo = session.adapter.clone();
                let key = session.key();
                let path = key.path.clone();
                let prune = self.git_here().fetch_prune;
                self.session_mut().state.loading = true;
                self.error = None;
                self.begin_activity(
                    &path,
                    crate::activity::Action::new("Fetch", "default remote", crate::activity::fetch_command(prune)),
                );
                // Asked for: the reload runs whether or not git reported anything.
                Task::perform(fetch_in_background(repo, prune, None), move |result| {
                    Message::FetchFinished(key.clone(), result.map(|_| ()))
                })
            }
            Message::FetchFinished(path, result) => self.finish_reload(&path, result),
            Message::AutoFetchTick => self.auto_fetch(),
            Message::AutoFetchFinished(key, result) => self.finish_auto_fetch(&key, result),
            Message::Push => {
                let Some(session) = self.active_session() else {
                    return Task::none();
                };
                if session.state.loading {
                    return Task::none();
                }
                let repo = session.adapter.clone();
                let key = session.key();
                let path = key.path.clone();
                self.session_mut().state.loading = true;
                self.error = None;
                let branch = crate::view::current_branch(&self.session().state.branches);
                self.begin_activity(&path, crate::activity::Action::new("Push", branch, "git push"));
                Task::perform(push_in_background(repo), move |result| {
                    Message::PushFinished(key.clone(), result)
                })
            }
            Message::Publish(remote) => {
                let Some(session) = self.active_session() else {
                    return Task::none();
                };
                if session.state.loading {
                    return Task::none();
                }
                let key = session.key();
                let branch = crate::view::current_branch(&session.state.branches).to_string();
                self.start_publish(&key, remote, branch)
            }
            Message::PushFinished(path, result) => {
                let chained = self.session_mut_for(&path).is_some_and(|session| std::mem::take(&mut session.chained_publish));
                match result {
                    // Asked only over the tab it was pressed in, and never over another question.
                    Err(DomainError::UpstreamHasAnotherName { branch, remote, upstream })
                        if self.active_session().is_some_and(|session| session.key() == path) && !self.modal_open() =>
                    {
                        self.session_mut().state.loading = false;
                        self.history_prompt = Some(HistoryPrompt::PushElsewhere { branch, remote, upstream });
                        Task::none()
                    }
                    // A publish chained after a create fails with the new branch already
                    // checked out: re-read anyway, keeping the error, or the screen still says
                    // detached. Any other failed push leaves the repository as it was.
                    Err(error) if chained => {
                        let _ = self.finish_reload(&path, Err(error));
                        self.begin_refresh_for(&path, false)
                    }
                    result => self.finish_reload(&path, result),
                }
            }
            Message::AskForcePush => self.ask_force_push(),
            Message::ConfirmForcePush => self.confirm_force_push(),
            Message::ForcePushFinished(path, result) => self.finish_reload(&path, result.map(|_| ())),
            Message::Pull => {
                let Some(session) = self.active_session() else {
                    return Task::none();
                };
                if session.state.loading {
                    return Task::none();
                }
                let repo = session.adapter.clone();
                let key = session.key();
                let path = key.path.clone();
                let mode = self.git_here().pull_mode;
                self.session_mut().state.loading = true;
                self.error = None;
                let branch = crate::view::current_branch(&self.session().state.branches);
                self.begin_activity(
                    &path,
                    crate::activity::Action::new("Pull", branch, crate::activity::pull_command(mode)),
                );
                Task::perform(pull_in_background(repo, mode), move |result| {
                    Message::PullFinished(key.clone(), result)
                })
            }
            Message::PullFinished(path, result) => self.finish_reload(&path, result),
            Message::CommitMessageChanged(message) => {
                if let Some(session) = self.active_session_mut() {
                    session.commit_message = message;
                }
                Task::none()
            }
            Message::CommitBodyEdited(action) => {
                if let Some(session) = self.active_session_mut() {
                    session.commit_body.perform(action);
                }
                Task::none()
            }
            Message::FocusCommitBody => iced::widget::focus_next(),
            Message::EditWorktree(edit) => {
                if let WorktreeEdit::Amend { message, expected_head } = &edit {
                    let asks_first = self.active_session().is_some_and(|session| {
                        !session.state.loading
                            && !message.trim().is_empty()
                            && !expected_head.is_empty()
                            && session.head_is_on_a_remote(expected_head)
                    });
                    if asks_first {
                        self.close_prompts();
                        self.history_prompt = Some(HistoryPrompt::AmendPushed { id: expected_head.clone() });
                        return Task::none();
                    }
                }
                self.run_worktree_edit(edit)
            }
            Message::WorktreeEditFinished(path, edit, result) => {
                let Some(session) = self.session_mut_for(&path) else {
                    // Parked: the draft is cleared after a commit there, as it would be in front.
                    if let Some((_, session)) = self.parked_session_mut_for(&path) {
                        match &result {
                            Ok(()) if matches!(edit, WorktreeEdit::Commit(_) | WorktreeEdit::Amend { .. }) => {
                                session.clear_commit_message();
                                session.amending = None;
                            }
                            Err(DomainError::HeadMoved { .. }) if matches!(edit, WorktreeEdit::Amend { .. }) => {
                                session.amending = None;
                            }
                            _ => {}
                        }
                    }
                    let failure = result.err().map(|error| error_message(&error));
                    return self.land_parked(&path, failure).unwrap_or_else(Task::none);
                };
                session.state.loading = false;
                match result {
                    Ok(()) => {
                        if matches!(edit, WorktreeEdit::Commit(_) | WorktreeEdit::Amend { .. }) {
                            session.clear_commit_message();
                            session.amending = None;
                        }
                        Task::done(Message::RefreshSession(path))
                    }
                    Err(error) => {
                        // The draft was written for a HEAD that is gone: untick Amend so the
                        // next click cannot amend the new HEAD with it. The text stays.
                        let head_moved = matches!(error, DomainError::HeadMoved { .. });
                        if head_moved && matches!(edit, WorktreeEdit::Amend { .. }) {
                            session.amending = None;
                        }
                        self.error = Some(error_message(&error));
                        // Show the HEAD that is there now, keeping the error on screen.
                        if head_moved {
                            self.begin_refresh_for(&path, false)
                        } else {
                            Task::none()
                        }
                    }
                }
            }
            Message::PaneResized(event) => {
                let slot = self
                    .split_slots
                    .iter()
                    .find(|(split, _)| *split == event.split)
                    .map(|(_, slot)| *slot);
                if let Some(slot) = slot {
                    let ratios = &mut self.ratios[self.layout.index()];
                    ratios.clamp_slot(slot, event.ratio);
                    let clamped = match slot {
                        RatioSlot::Graph => ratios.graph,
                        RatioSlot::Middle => ratios.middle,
                        RatioSlot::Files => ratios.files,
                    };
                    self.panes.resize(event.split, clamped);
                    let grid = self.grid_width();
                    if slot == RatioSlot::Files && self.files_split_is_a_width() && grid > 0.0 {
                        self.files_px = clamped * grid;
                    }
                } else {
                    self.panes.resize(event.split, event.ratio);
                }
                Task::none()
            }
            Message::WindowResized(size) => {
                self.window_width = size.width;
                self.window_height = size.height;
                self.keep_files_width();
                Task::none()
            }
            Message::WindowOpened(id) => match self.settings.window_placement {
                Some(placement) => {
                    iced::window::run_with_handle(id, move |handle| crate::window_place::restore(handle, &placement)).discard()
                }
                None => Task::none(),
            },
            Message::WindowCloseRequested(id) => {
                if std::mem::replace(&mut self.closing, true) {
                    return iced::exit();
                }
                iced::window::run_with_handle(id, crate::window_place::read).map(Message::WindowPlacementRead)
            }
            Message::WindowPlacementRead(placement) => {
                // A system that cannot say keeps what was saved before.
                let typed = self.write_repository_drafts();
                if !self.must_save_on_close(placement) {
                    return typed.chain(iced::exit());
                }
                if placement.is_some() {
                    self.settings.window_placement = placement;
                }
                Task::batch([typed, self.persist_settings(self.settings.clone())]).chain(iced::exit())
            }
            Message::SetLayout(preset) => {
                if self.layout != preset {
                    self.layout = preset;
                    self.install_layout();
                }
                self.remember_layout()
            }
            Message::ToggleFilesRail => {
                self.files_rail_open = !self.files_rail_open;
                self.install_layout();
                self.remember_layout()
            }
            Message::ToggleInspector => {
                self.inspector_open = !self.inspector_open;
                self.settings.inspector_open = self.inspector_open;
                self.install_layout();
                // The panes are rebuilt: put the history and the diff back where they were.
                self.scroll_restore = true;
                self.persist_settings(self.settings.clone())
            }
            Message::ToggleExplorerSection(section) => {
                self.session_mut().toggle_explorer(section);
                Task::none()
            }
            Message::RefFilterChanged(filter) => {
                self.ref_filter = filter;
                Task::none()
            }
            Message::ToggleRefFolder(key) => {
                self.session_mut().toggle_ref_folder(&key);
                Task::none()
            }
            Message::RefClicked { name, remote } => self.ref_clicked(name, remote),
            Message::ClearBranchFilter => {
                if let Some(session) = self.active_session_mut() {
                    session.branch_filter = None;
                    session.focus_current_branch = false;
                }
                Task::none()
            }
            Message::BranchChoicePicked(choice) => {
                use crate::log_filter::LogChoice;
                if let Some(session) = self.active_session_mut() {
                    session.focus_current_branch = choice == LogChoice::Head;
                    session.branch_filter = match choice {
                        LogChoice::Named(name) => Some(name),
                        LogChoice::All | LogChoice::Head => None,
                    };
                }
                Task::none()
            }
            Message::AuthorChoicePicked(choice) => {
                use crate::log_filter::LogChoice;
                if let Some(session) = self.active_session_mut() {
                    session.author_filter = match choice {
                        LogChoice::Named(name) => Some(name),
                        LogChoice::All | LogChoice::Head => None,
                    };
                }
                Task::none()
            }
            Message::ToggleBranchList => {
                // The top-bar branch chip opens the JetBrains-style branches popup.
                self.branch_list_open = !self.branch_list_open && !self.sessions.is_empty();
                self.branch_popup_filter.clear();
                self.context_menu = None;
                if self.branch_list_open {
                    iced::widget::text_input::focus(BRANCH_POPUP_ID)
                } else {
                    Task::none()
                }
            }
            Message::BranchPopupFilterChanged(filter) => {
                self.branch_popup_filter = filter;
                Task::none()
            }
            Message::BranchPopupPick { name, remote } => {
                self.branch_list_open = false;
                let Some(session) = self.active_session() else {
                    return Task::none();
                };
                let tip = session
                    .state
                    .branches
                    .iter()
                    .find(|branch| branch.is_remote == remote && branch.name == name)
                    .map(|branch| branch.tip.clone())
                    .unwrap_or_default();
                let target = if remote {
                    ContextTarget::RemoteBranch { name, tip }
                } else {
                    ContextTarget::LocalBranch { name, tip }
                };
                self.update(Message::OpenContextMenu { target })
            }
            Message::ShowWorkingTree => {
                self.inspect = None;
                let Some(session) = self.active_session_mut() else {
                    return Task::none();
                };
                session.focused_diff_path = None;
                let name = session
                    .state
                    .branches
                    .iter()
                    .find(|branch| branch.is_head && !branch.is_remote)
                    .map(|branch| branch.name.clone())
                    .unwrap_or_else(|| "Detached HEAD".to_string());
                session.selection = Some(Selection::Branch {
                    name,
                    current: true,
                });
                self.start_patch()
            }
            Message::ChooseRepositoryFolder => {
                if self.opening {
                    return Task::none();
                }
                Task::perform(
                    choose_repository_folder("Open repository"),
                    Message::RepositoryFolderChosen,
                )
            }
            Message::RepositoryFolderChosen(None) => Task::none(),
            Message::RepositoryFolderChosen(Some(path)) => {
                self.update(Message::OpenRepository(path))
            }
            Message::OpenRepository(path) => {
                if self.opening {
                    return Task::none();
                }
                if path.trim().is_empty() {
                    self.error = Some("Choose a repository folder.".to_string());
                    return Task::none();
                }
                // Left earlier this run: its tabs and connections were kept, so no opener runs.
                // The switch is done within this update, so `opening` is never set for it.
                if self.parked_adapter(&path).is_some() {
                    return self.switch_to_parked(path);
                }
                self.opening = true;
                self.open_progress = Some(crate::opening::OpenProgress::new(path.clone()));
                self.open_failure = None;
                self.error = None;
                let open = Arc::clone(&self.open_repository);
                Task::perform(
                    open_repository_in_background(open, path),
                    |(path, result)| Message::RepositoryOpened(path, result),
                )
            }
            Message::RepositoryOpened(path, Ok(opened)) => {
                // Everything that could fail has run: the adapter opened and its status read.
                // Only now is the workspace on screen replaced.
                let crate::opening::OpenedWorkspace { repo, events } = opened;
                let (returning, carried) = self.switch_repository(path, Arc::clone(&repo));
                // A window already on follows this repository's tab in front: see `update`.
                if let Some(workspace) = returning {
                    return Task::batch([carried, self.take_back(workspace, Some((repo, events)))]);
                }
                let key = self.session().key();
                let loaded = self.update(Message::RepositoryLoaded(key, events));
                Task::batch([carried, loaded, self.load_catalogue()])
            }
            Message::RepositoryOpened(_, Err(mut failure)) => {
                self.opening = false;
                self.front_after_open = None;
                self.add_after_open = None;
                self.open_progress = None;
                failure.last_completed = self.activity.last_finished_title();
                self.open_failure = Some(failure);
                Task::none()
            }
            Message::RetryOpen => match self.open_failure.as_ref() {
                Some(failure) => {
                    let path = failure.path.clone();
                    self.update(Message::OpenRepository(path))
                }
                None => Task::none(),
            },
            Message::DismissOpenFailure => {
                self.open_failure = None;
                Task::none()
            }
            Message::CopyOpenDiagnostics => match self.open_failure.as_ref() {
                Some(failure) => iced::clipboard::write(failure.diagnostics()),
                None => Task::none(),
            },
            Message::ChooseInitFolder => {
                if self.opening {
                    return Task::none();
                }
                Task::perform(
                    choose_repository_folder("Init repository"),
                    Message::InitFolderChosen,
                )
            }
            Message::InitFolderChosen(None) => Task::none(),
            Message::InitFolderChosen(Some(path)) => self.update(Message::InitRepository(path)),
            Message::InitRepository(path) => {
                if self.opening {
                    return Task::none();
                }
                if path.trim().is_empty() {
                    self.error = Some("Choose a folder to init.".to_string());
                    return Task::none();
                }
                self.opening = true;
                self.error = None;
                let initialise = Arc::clone(&self.initialise);
                let finished = path.clone();
                Task::perform(init_in_background(initialise, path), move |result| {
                    Message::InitFinished(finished.clone(), result)
                })
            }
            Message::InitFinished(path, Ok(())) => {
                self.opening = false;
                self.update(Message::OpenRepository(path))
            }
            Message::InitFinished(_, Err(error)) => {
                self.opening = false;
                self.error = Some(error_message(&error));
                Task::none()
            }
            Message::OpenClone => {
                if self.opening || self.clone_dialog.is_some() {
                    return Task::none();
                }
                self.close_prompts();
                self.context_menu = None;
                self.palette = None;
                self.diff_focus = None;
                self.clone_dialog = Some(CloneDialog::new(self.default_clone_parent()));
                iced::widget::text_input::focus(iced::widget::text_input::Id::new(CLONE_URL_ID))
            }
            Message::CloneInputChanged(input) => {
                if let Some(dialog) = self.clone_dialog.as_mut().filter(|dialog| dialog.running.is_none()) {
                    dialog.set_input(input);
                }
                Task::none()
            }
            Message::CloneParentChanged(parent) => {
                if let Some(dialog) = self.clone_dialog.as_mut().filter(|dialog| dialog.running.is_none()) {
                    dialog.parent = parent;
                    dialog.refresh();
                }
                Task::none()
            }
            Message::CloneNameChanged(name) => {
                if let Some(dialog) = self.clone_dialog.as_mut().filter(|dialog| dialog.running.is_none()) {
                    dialog.name = name;
                    dialog.name_edited = true;
                    dialog.refresh();
                }
                Task::none()
            }
            Message::CloneBranchChanged(branch) => {
                if let Some(dialog) = self.clone_dialog.as_mut().filter(|dialog| dialog.running.is_none()) {
                    dialog.branch = branch;
                    dialog.branch_edited = true;
                }
                Task::none()
            }
            Message::CloneBrowse => {
                let Some(dialog) = self.clone_dialog.as_ref().filter(|dialog| dialog.running.is_none()) else {
                    return Task::none();
                };
                let start = Some(dialog.parent.clone()).filter(|parent| !parent.trim().is_empty());
                Task::perform(crate::jobs::choose_folder_in("Clone into folder", start), Message::CloneParentChosen)
            }
            Message::CloneParentChosen(Some(parent)) => self.update(Message::CloneParentChanged(parent)),
            Message::CloneParentChosen(None) => Task::none(),
            Message::StartClone => {
                let Some(dialog) = self.clone_dialog.as_mut() else {
                    return Task::none();
                };
                let Some(request) = dialog.request() else {
                    return Task::none();
                };
                dialog.error = None;
                dialog.cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
                dialog.running = Some(CloneRun::new(&request.name));
                let cancel = Arc::clone(&dialog.cancel);
                self.last_clone_parent = Some(request.parent.clone());
                let clone_repository = Arc::clone(&self.clone_repository);
                Task::run(crate::jobs::clone_stream(clone_repository, request, cancel), Message::CloneEvent)
            }
            Message::CancelClone => {
                match self.clone_dialog.as_ref() {
                    // git is stopped; the window closes when it reports back, with the folder gone.
                    Some(dialog) if dialog.running.is_some() => dialog.cancel.store(true, std::sync::atomic::Ordering::Relaxed),
                    Some(_) => self.clone_dialog = None,
                    None => {}
                }
                Task::none()
            }
            Message::CloneEvent(crate::jobs::CloneEvent::Line(line)) => {
                if let Some(run) = self.clone_dialog.as_mut().and_then(|dialog| dialog.running.as_mut()) {
                    let (stage, percent) = crate::clone_source::progress_of(&line);
                    if !stage.is_empty() {
                        run.stage = stage;
                        run.percent = percent;
                    }
                }
                Task::none()
            }
            Message::CloneEvent(crate::jobs::CloneEvent::Done(result)) => {
                let Some(dialog) = self.clone_dialog.as_mut() else {
                    return Task::none();
                };
                let cancelled = dialog.cancelling();
                dialog.running = None;
                match result {
                    Ok(path) => {
                        self.clone_dialog = None;
                        self.update(Message::OpenRepository(path))
                    }
                    // Cancelled by the user: nothing to explain, the window simply closes.
                    Err(_) if cancelled => {
                        self.clone_dialog = None;
                        Task::none()
                    }
                    Err(error) => {
                        dialog.error = Some(error_message(&error));
                        Task::none()
                    }
                }
            }
            Message::Select(selection) => {
                self.inspect = None;
                self.branch_list_open = false;
                self.confirm_discard = None;
                self.confirm_drop = None;
                self.branch_prompt = None;
                match &selection {
                    Selection::Commit { .. } => self.key_list = KeyList::Graph,
                    Selection::File { .. } => self.key_list = KeyList::Changes,
                    _ => {}
                }
                if let Some(session) = self.active_session_mut() {
                    session.selection = Some(selection);
                    session.focused_diff_path = None;
                    session.blame = None;
                }
                self.start_patch()
            }
            Message::PointerPressed => {
                let (x, y) = crate::pointer::position();
                self.press_at(iced::Point::new(x, y))
            }
            Message::SettingsMenuOpened(id) => {
                self.settings_panel.menu = Some(id);
                if id == crate::settings_panel::SettingId::KiloModel {
                    // iced marks the row that was the model's when the list held it alone: the first.
                    if let Some(at) = self.agent_models.iter().position(|model| *model == self.settings.agent_model) {
                        self.agent_models[..=at].rotate_right(1);
                    }
                }
                Task::none()
            }
            Message::SettingsMenuClosed(id) => {
                // One press can open another list before it closes this one.
                if self.settings_panel.menu == Some(id) {
                    self.settings_panel.menu = None;
                }
                Task::none()
            }
            Message::SettingsChosen(choice) => {
                self.settings_panel.choice_press = self.settings_panel.menu.take().is_some();
                self.update(*choice)
            }
            Message::SettingsDragStarted => {
                let (x, y) = crate::pointer::position();
                self.grab_settings(iced::Point::new(x, y));
                Task::none()
            }
            Message::SettingsDragMoved(at) => {
                if let Some(grabbed) = self.settings_panel.drag {
                    let corner = at - grabbed;
                    let wanted = core_domain::PanelPlace { x: corner.x.round() as u16, y: corner.y.round() as u16 };
                    // Kept where it can be drawn, so it follows the pointer back at once.
                    let drawn = crate::settings_panel::panel_rect(Some(wanted), self.window_size());
                    self.settings_panel.place = Some(core_domain::PanelPlace { x: drawn.x.round() as u16, y: drawn.y.round() as u16 });
                }
                Task::none()
            }
            Message::OpenSettings => {
                let shown = if std::mem::replace(&mut self.settings_panel.open, true) {
                    Task::none()
                } else {
                    Task::batch([self.read_gits(), self.show_settings_section(self.settings_panel.section)])
                };
                // A tip the panel covers would be drawn over it until the pointer next moved.
                self.tip_hover = None;
                self.tip_ready_key = None;
                let models = if self.agent_models.is_empty() { self.refresh_models() } else { Task::none() };
                Task::batch([shown, models])
            }
            Message::RefreshAgentModels => self.refresh_models(),
            Message::AgentTokenChanged(token) => {
                // Keep typing responsive: update state only; persist on closing.
                self.settings_unsaved = true;
                self.store_agent(token, self.settings.agent_model.clone(), false)
            }
            Message::AgentModelChosen(model) => {
                self.store_agent(self.settings.agent_token.clone(), model, true)
            }
            Message::AgentModelsLoaded(result) => {
                self.agent_models_loading = false;
                let change = self.console.record(result.exchange);
                self.mirror_console(change);
                match result.ids {
                    Ok(mut ids) => {
                        self.agent_models_error = None;
                        let current = self.settings.agent_model.clone();
                        let persist = if !current.is_empty() && !ids.iter().any(|id| id == &current)
                        {
                            ids.insert(0, current);
                            Task::none()
                        } else if self.settings.agent_model.is_empty() {
                            let chosen = ids
                                .iter()
                                .find(|id| id.as_str() == AppSettings::DEFAULT_AGENT_MODEL)
                                .cloned()
                                .unwrap_or_else(|| {
                                    ids.first()
                                        .cloned()
                                        .unwrap_or_else(|| AppSettings::DEFAULT_AGENT_MODEL.into())
                                });
                            self.store_agent(self.settings.agent_token.clone(), chosen, true)
                        } else {
                            Task::none()
                        };
                        self.agent_models = ids;
                        persist
                    }
                    Err(error) => {
                        self.agent_models_error = Some(error_message(&error));
                        Task::none()
                    }
                }
            }
            Message::SuggestCommit => self.suggest_commit_message(),
            Message::CommitSuggested(path, result) => {
                // The agent is a global resource and the transcript a global log, so both
                // settle even when the originating tab is gone. Session state does not.
                self.agent_busy = false;
                let change = self.console.record(result.exchange);
                self.mirror_console(change);
                if self.session_mut_for(&path).is_none() {
                    return Task::none();
                }
                match result.message {
                    Ok(message) => {
                        if let Some(session) = self.session_mut_for(&path) {
                            let (summary, body) = crate::session::split_summary_and_body(&message);
                            session.commit_message = summary;
                            session.commit_body = text_editor::Content::with_text(&body);
                        }
                        // Kept, but with something to say: a cut-off reply lost its body.
                        if let Some(note) = result.note {
                            self.error = Some(note);
                        }
                    }
                    Err(error) => self.error = Some(error_message(&error)),
                }
                Task::none()
            }
            Message::ToggleTerminal => {
                // Folding the panel keeps the shell running; unfolding brings it back focused.
                self.terminal_open = !self.terminal_open;
                if self.terminal_open && self.bottom_tab == BottomTab::Terminal {
                    self.open_shell()
                } else {
                    Task::none()
                }
            }
            Message::TerminalEdited(action) => {
                // The log is read-only: select, scroll and copy, never type.
                if !action.is_edit() {
                    self.terminal_log.perform(action);
                }
                Task::none()
            }
            Message::ClearTerminal => {
                // Ctrl+L: the shell's own clear-screen, so a half-typed line is kept.
                self.write_to_shell(b"\x0c");
                self.open_shell()
            }
            Message::ShellInputChanged(value) => {
                self.shell_input = value;
                Task::none()
            }
            Message::ShellSubmit => self.submit_shell(),
            Message::Shell(run, event) => self.shell_event(run, event),
            Message::ShellInterrupt => {
                if self.pty.is_some() {
                    self.write_to_shell(b"\x03");
                    return self.open_shell();
                }
                if let Some(pid) = self.shell_pid.take() {
                    self.shell_stopped = true;
                    stop_shell(pid);
                    self.console_line(LineKind::Error, "^C");
                }
                Task::none()
            }
            Message::ShellCtrlC { focused } => {
                if focused && self.shell_busy {
                    self.update(Message::ShellInterrupt)
                } else {
                    Task::none()
                }
            }
            Message::ShellHistory { step, focus: KeyFocus::Nothing } => {
                self.update(Message::ListKey { key: vertical_key(step), shift: self.modifiers.shift() })
            }
            Message::ShellHistory { focus: KeyFocus::Field, .. } => Task::none(),
            Message::ShellHistory { step, focus: KeyFocus::Shell } => {
                if !self.shell_busy {
                    if let Some(line) = self.console.step_history(step) {
                        self.shell_input = line;
                        // Put the caret at the end, like a shell recalling a line.
                        return iced::widget::text_input::move_cursor_to_end(
                            iced::widget::text_input::Id::new(SHELL_INPUT_ID),
                        );
                    }
                }
                Task::none()
            }
            Message::FocusShell => self.open_shell(),
            Message::Pty(terminal_widget::Event::BackendCall(_, command)) => {
                let Some(shell) = self.pty.as_mut() else {
                    return Task::none();
                };
                if shell.handle(terminal_widget::Command::ProxyToBackend(command))
                    == terminal_widget::actions::Action::Shutdown
                {
                    self.pty = None;
                    self.pty_error = Some("The shell exited. Click here to start a new one.".to_string());
                }
                Task::none()
            }
            Message::RestartShell => {
                self.pty = None;
                self.pty_error = None;
                self.open_shell()
            }
            Message::TerminalDragStart => {
                self.terminal_drag = Some((crate::pointer::position().1, self.shown_terminal_height()));
                Task::none()
            }
            Message::PointerReleased => {
                if let Some(dialog) = &mut self.tidy {
                    dialog.dragging = None;
                }
                self.terminal_drag = None;
                self.sidebar_drag = None;
                self.diff_autoscroll = None;
                self.settings_panel.drag = None;
                self.dock.let_go();
                // So is a pane's, the sidebar's or the terminal's size, if this release ended a
                // drag of one.
                let laid_out = self.remember_layout();
                // A column's new width is saved once, when the drag ends.
                let sized = match self.column_drag.take() {
                    Some(_) => self.persist_settings(self.settings.clone()),
                    None => Task::none(),
                };
                let dropped = match self.list_drag.take() {
                    Some(drag) => self.drop_list(drag),
                    None => Task::none(),
                };
                Task::batch([laid_out, sized, dropped])
            }
            Message::ListDragCancelled => {
                self.list_drag = None;
                // The sidebar's edge stays where it was let go, as on a release.
                match self.sidebar_drag.take() {
                    Some(_) => self.remember_layout(),
                    None => Task::none(),
                }
            }
            Message::SidebarEdgePressed => {
                let now = std::time::Instant::now();
                if self.last_sidebar_press.take().is_some_and(|last| now.duration_since(last) <= DOUBLE_CLICK) {
                    self.sidebar_px = layout::SIDEBAR_PX;
                    self.keep_files_width();
                    return self.remember_layout();
                }
                self.last_sidebar_press = Some(now);
                self.sidebar_drag = Some(SidebarEdge {
                    from_x: crate::pointer::position().0,
                    from_width: self.shown_sidebar_width(),
                    moved: false,
                });
                Task::none()
            }
            Message::SidebarEdgeMoved { x } => {
                // Sent only while the edge is held (see `subscription`).
                if let Some(edge) = &mut self.sidebar_drag {
                    let by = x - edge.from_x;
                    // A click that jitters is not a drag, and a drag is not half a double click.
                    edge.moved |= by.abs() >= COLUMN_DRAG_THRESHOLD;
                    if edge.moved {
                        let most = layout::most_sidebar_px(self.window_width);
                        let wanted = (edge.from_width + by).clamp(layout::MIN_SIDEBAR_PX, most).round();
                        // Pulled outward in a window too narrow for the chosen width: nothing can
                        // move, so the choice stands.
                        if wanted < most || self.sidebar_px < most {
                            self.sidebar_px = wanted;
                        }
                        self.last_sidebar_press = None;
                        self.keep_files_width();
                    }
                }
                Task::none()
            }
            Message::HistoryColumnPressed { column, drawn } => {
                let now = std::time::Instant::now();
                let double = self
                    .last_column_press
                    .is_some_and(|(last, at)| last == column && now.duration_since(at) <= DOUBLE_CLICK);
                if double {
                    self.last_column_press = None;
                    self.column_drag = None;
                    *self.dragged_width(column) = None;
                    return self.persist_settings(self.settings.clone());
                }
                self.last_column_press = Some((column, now));
                self.column_drag = Some((column, crate::pointer::position().0, drawn));
                Task::none()
            }
            Message::HistoryColumnDragMoved { x } => {
                // Sent only while a column edge is dragged (see `subscription`).
                if let Some((column, start_x, drawn)) = self.column_drag {
                    // A click that jitters is not a drag: it must not pin a fitted column.
                    let dragging = self.dragged_width(column).is_some() && self.last_column_press.is_none();
                    if !dragging && (x - start_x).abs() < COLUMN_DRAG_THRESHOLD {
                        return Task::none();
                    }
                    // Description would hand over the same pixels and hold the edge still, so
                    // sizing a column after it settles its width where it is drawn.
                    if column.follows_description() && self.settings.history_columns.description.is_none() {
                        self.settings.history_columns.description = Some(drawn.description.round() as u16);
                    }
                    let width = (column.width_in(&drawn) + (x - start_x)).clamp(column.min_width(), crate::view::MAX_DRAGGED_COLUMN);
                    *self.dragged_width(column) = Some(width.round() as u16);
                    // A press that became a drag is not the first half of a double-click.
                    self.last_column_press = None;
                }
                Task::none()
            }
            Message::ListPressed { list, item, click } => {
                self.list_drag = Some(crate::sidebar::ListDrag { list, item, click, over: None, moved: false });
                Task::none()
            }
            Message::ListDragOver(path) => {
                // A list that cannot be reordered right now (sorted, or filtered) still records the
                // press, so the release clicks; the pointer crossing rows never makes it a drag.
                let draggable = self.list_drag.as_ref().is_some_and(|drag| self.can_drag(drag.list));
                // In groups, a row lands only among its own kind: over another kind's row there is
                // no landing, and letting go drops nothing (and is not a click either).
                let strays = self.list_drag.as_ref().is_some_and(|drag| self.in_another_group(drag, &path));
                if let Some(drag) = &mut self.list_drag {
                    if strays {
                        drag.moved |= draggable;
                        drag.over = None;
                        return Task::none();
                    }
                    if draggable {
                        drag.moved |= !core_domain::same_repository_path(&path, &drag.item);
                    }
                    drag.over = Some(path);
                }
                Task::none()
            }
            Message::ListDragLeft => {
                let draggable = self.list_drag.as_ref().is_some_and(|drag| self.can_drag(drag.list));
                if let Some(drag) = &mut self.list_drag {
                    drag.moved |= draggable;
                    drag.over = None;
                }
                Task::none()
            }
            Message::ListMoved { list, item, to } => self.move_listed(list, &item, to),
            Message::RepositorySortChosen(sort) => {
                if self.settings.sidebar.repository_sort == sort {
                    return Task::none();
                }
                self.settings.sidebar.repository_sort = sort;
                self.persist_settings(self.settings.clone())
            }
            Message::KindFoldToggled(kind) => {
                self.settings.sidebar.toggle_kind_fold(kind);
                self.persist_settings(self.settings.clone())
            }
            Message::OrgFoldToggled { kind, org } => {
                self.settings.sidebar.toggle_org_fold(kind, org.as_deref());
                self.persist_settings(self.settings.clone())
            }
            Message::SetGroupFoldToggled { set, kind, org } => {
                self.settings.sidebar.toggle_set_fold(set, kind, org.as_deref());
                self.persist_settings(self.settings.clone())
            }
            Message::SetRepositoryFoldToggled { set, repository } => {
                self.settings.sidebar.toggle_set_repository_fold(set, &repository);
                self.persist_settings(self.settings.clone())
            }
            // The list on screen: the picked workspace's, else the Repositories.
            Message::GroupByKindToggled => {
                let sidebar = &mut self.settings.sidebar;
                match sidebar.picked_set().map(|set| set.id) {
                    Some(set) => {
                        sidebar.toggle_set_grouping(set);
                    }
                    None => sidebar.group_by_kind_off = !sidebar.group_by_kind_off,
                }
                self.persist_settings(self.settings.clone())
            }
            Message::AskKind(repository) => {
                // A repository that is not listed has no row to move: its choice would only be tidied away.
                if !self.settings.recent_repositories.iter().any(|known| core_domain::same_repository_path(known, &repository)) {
                    return Task::none();
                }
                let opened = self.open_palette(String::new(), crate::palette::PalettePurpose::Kind);
                if let Some(palette) = &mut self.palette {
                    palette.kind_of = Some(repository);
                }
                opened
            }
            Message::AskOrganisation(repository) => {
                let listed = self.settings.recent_repositories.iter().any(|known| core_domain::same_repository_path(known, &repository));
                // Only a Backend or a Frontend has one.
                let organisable =
                    matches!(self.repository_kind(&repository), core_domain::RepoKind::Backend | core_domain::RepoKind::Frontend);
                if !listed || !organisable {
                    return Task::none();
                }
                let opened = self.open_palette(String::new(), crate::palette::PalettePurpose::Organisation);
                if let Some(palette) = &mut self.palette {
                    palette.kind_of = Some(repository);
                }
                opened
            }
            Message::OrganisationChosen { repository, choice } => {
                let listed = self.settings.recent_repositories.iter().any(|known| core_domain::same_repository_path(known, &repository));
                if listed && self.settings.sidebar.choose_org(&repository, choice) {
                    self.persist_settings(self.settings.clone())
                } else {
                    Task::none()
                }
            }
            Message::KindChosen { repository, kind } => {
                let listed = self.settings.recent_repositories.iter().any(|known| core_domain::same_repository_path(known, &repository));
                if listed && self.settings.sidebar.choose_kind(&repository, kind) {
                    self.persist_settings(self.settings.clone())
                } else {
                    Task::none()
                }
            }
            Message::SidebarFoldToggled(fold) => {
                use crate::sidebar::SidebarFold;
                if fold == SidebarFold::Worktrees {
                    self.worktrees_room_held = Some(self.worktrees_make_room());
                }
                let folds = &mut self.settings.sidebar.folds;
                let flag = match fold {
                    SidebarFold::Repositories => &mut folds.repositories_folded,
                    SidebarFold::Worktrees => &mut folds.worktrees_folded,
                    SidebarFold::Pinned => &mut folds.pinned_folded,
                    SidebarFold::Open => &mut folds.open_folded,
                    SidebarFold::Other => &mut folds.other_open,
                    SidebarFold::Hidden => &mut folds.hidden_open,
                };
                *flag = !*flag;
                self.persist_settings(self.settings.clone())
            }
            Message::WorktreesHeaderLeft => {
                self.worktrees_room_held = None;
                Task::none()
            }
            Message::WorktreeSortToggled => {
                let sidebar = &mut self.settings.sidebar;
                sidebar.worktree_sort = match sidebar.worktree_sort {
                    core_domain::ListSort::Manual => core_domain::ListSort::Name,
                    core_domain::ListSort::Name => core_domain::ListSort::Manual,
                };
                self.arrange_worktrees();
                self.persist_settings(self.settings.clone())
            }
            Message::WorktreePinToggled { repository, path } => {
                let sidebar = &mut self.settings.sidebar;
                if sidebar.is_pinned(&path) {
                    sidebar.unpin(&path);
                } else {
                    sidebar.pin(&repository, &path);
                }
                self.persist_settings(self.settings.clone())
            }
            Message::WorktreeHiddenToggled { path } => {
                let Some(root) = self.repository_root() else {
                    return Task::none();
                };
                let sidebar = &mut self.settings.sidebar;
                if sidebar.is_hidden(&root, &path) {
                    sidebar.show(&root, &path);
                } else {
                    sidebar.hide(&root, &path);
                }
                // The model is rebuilt after this message; the list and the tabs keep their order.
                self.arrange_worktrees();
                self.persist_settings(self.settings.clone())
            }
            Message::SidebarWorktreeClicked { repository, path } => self.open_worktree_in(repository, path, true),
            Message::WorkingSetPicked(id) => {
                self.set_list = None;
                self.pick_working_set(id)
            }
            Message::SetListToggled => {
                // The chips wait while a repository opens, and so does the list they open from.
                self.set_list = match self.set_list {
                    None if !self.opening && !self.sessions.is_empty() => Some(crate::pointer::position()),
                    _ => None,
                };
                self.context_menu = None;
                Task::none()
            }
            Message::SetRowClicked { folder } => match self.settings.sidebar.picked {
                Some(set) => self.open_set_row(set, &folder, true),
                None => Task::none(),
            },
            Message::RemoveFromSet { set, folder } => {
                if self.settings.sidebar.remove_from_set(set, &folder) {
                    self.persist_settings(self.settings.clone())
                } else {
                    Task::none()
                }
            }
            Message::ToggleRepositoriesPinned => {
                self.settings.repositories_pinned = !self.settings.repositories_pinned;
                self.repositories_flyout = false;
                self.worktrees_room_held = None;
                // The grid just got wider or narrower; keep the Explorer's pixel width.
                self.keep_files_width();
                self.persist_settings(self.settings.clone())
            }
            Message::ToggleRepositoriesFlyout => {
                self.repositories_flyout = !self.repositories_flyout;
                self.worktrees_room_held = None;
                if self.repositories_flyout {
                    iced::widget::text_input::focus(iced::widget::text_input::Id::new(
                        REPOSITORY_FILTER_ID,
                    ))
                } else {
                    Task::none()
                }
            }
            Message::RepositoryFilterChanged(value) => {
                self.repository_filter = value;
                Task::none()
            }
            Message::ForgetRepository(path) => {
                // The open repository is never forgotten.
                if self.is_current_repository(&path) {
                    return Task::none();
                }
                // What he arranged for it would go too: ask first, and change nothing yet.
                if self.settings.sidebar.arranged_summary(&path).is_some() {
                    self.confirm_forget = Some(path);
                    return Task::none();
                }
                self.forget_repository(&path)
            }
            Message::ConfirmForgetRepository => match self.confirm_forget.take() {
                Some(path) => self.forget_repository(&path),
                None => Task::none(),
            },
            Message::CancelForgetRepository => {
                self.confirm_forget = None;
                Task::none()
            }
            Message::AskNewSet { filing } => {
                self.set_list = None;
                let (colour, icon) = self.settings.sidebar.unused_look();
                self.open_set_prompt(SetPrompt::Edit { id: None, name: String::new(), colour, icon, filing })
            }
            Message::AskEditSet(id) => match self.settings.sidebar.set(id) {
                Some(set) => {
                    self.set_list = None;
                    let prompt = SetPrompt::Edit {
                        id: Some(id),
                        name: set.name.clone(),
                        colour: set.colour,
                        icon: set.icon,
                        filing: None,
                    };
                    self.open_set_prompt(prompt)
                }
                None => Task::none(),
            },
            Message::AskDeleteSet(id) => match self.settings.sidebar.set(id).map(|set| set.items.len()) {
                None => Task::none(),
                Some(0) => self.delete_working_set(id),
                Some(_) => self.open_set_prompt(SetPrompt::Delete { id }),
            },
            Message::AskAddToSet(set) => {
                // The window is a palette, which an open does not carry over: it would vanish.
                if self.opening || self.settings.sidebar.set(set).is_none() {
                    return Task::none();
                }
                let places = self.places();
                let opened = self.open_palette(String::new(), crate::palette::PalettePurpose::AddToSet(set));
                if let Some(palette) = &mut self.palette {
                    palette.places = places;
                }
                opened
            }
            Message::AskFileInSet(item) => {
                let opened = self.open_palette(String::new(), crate::palette::PalettePurpose::FileInSet);
                if let Some(palette) = &mut self.palette {
                    palette.filing = Some(item);
                }
                opened
            }
            Message::AddToSet { set, item } => {
                if self.settings.sidebar.add_to_set(set, item) {
                    self.persist_settings(self.settings.clone())
                } else {
                    Task::none()
                }
            }
            Message::ChooseFolderForSet(set) => {
                if self.opening {
                    return Task::none();
                }
                Task::perform(choose_repository_folder("Add a repository"), move |path| {
                    Message::FolderForSetChosen(set, path)
                })
            }
            Message::FolderForSetChosen(_, None) => Task::none(),
            Message::FolderForSetChosen(set, Some(path)) => {
                if self.opening {
                    return Task::none();
                }
                self.add_after_open = Some((set, path.clone()));
                let opening = self.update(Message::OpenRepository(path));
                if !self.opening {
                    // The open never started (an empty folder): nothing may stay pending.
                    self.add_after_open = None;
                }
                opening
            }
            Message::AskRenameSetRow { set, folder } => {
                let shown = self
                    .settings
                    .sidebar
                    .set(set)
                    .and_then(|set| set.item(&folder))
                    .map(|item| item.shown_name().to_string());
                match shown {
                    Some(name) => self.open_set_prompt(SetPrompt::RenameRow { set, folder, name }),
                    None => Task::none(),
                }
            }
            Message::SetPromptName(typed) => {
                let typed: String = typed.chars().take(core_domain::MAX_SET_NAME).collect();
                if let Some(SetPrompt::Edit { name, .. } | SetPrompt::RenameRow { name, .. }) = self.set_prompt.as_mut() {
                    *name = typed;
                }
                self.set_prompt_fault = None;
                Task::none()
            }
            Message::SetPromptColour(chosen) => {
                if let Some(SetPrompt::Edit { colour, .. }) = self.set_prompt.as_mut() {
                    *colour = chosen;
                }
                Task::none()
            }
            Message::SetPromptIcon(chosen) => {
                if let Some(SetPrompt::Edit { icon, .. }) = self.set_prompt.as_mut() {
                    *icon = chosen;
                }
                Task::none()
            }
            Message::SetPromptSubmitted => self.submit_set_prompt(),
            Message::SetPromptCancelled => {
                self.set_prompt = None;
                self.set_prompt_fault = None;
                Task::none()
            }
            Message::SetMoved { id, to } => {
                if self.settings.sidebar.move_set(id, to) {
                    self.persist_settings(self.settings.clone())
                } else {
                    Task::none()
                }
            }
            Message::HeaderMarkChosen(mark) => {
                self.settings.header_mark = mark;
                self.persist_settings(self.settings.clone())
            }
            Message::OpenCompare { path, against } => self.open_compare(path, against),
            Message::ComparePathChanged(value) => {
                if let Some(compare) = &mut self.compare {
                    compare.path = value;
                }
                Task::none()
            }
            Message::ComparePathSubmitted => self.run_compare(),
            Message::ComparePathPicked(path) => {
                // A conflicted file reopens on yours against theirs; anything else keeps the sides.
                let conflicted = self
                    .active_session()
                    .is_some_and(|session| crate::compare::is_conflicted(session.state.current_status.as_ref(), &path));
                let was_conflicted = self.compare.as_ref().is_some_and(|compare| {
                    compare.left == CompareSide::Revision(crate::compare::STAGE_YOURS.to_string())
                });
                if conflicted || was_conflicted {
                    return self.open_compare(Some(path), None);
                }
                if let Some(compare) = &mut self.compare {
                    compare.path = path;
                }
                self.run_compare()
            }
            Message::CompareSidePicked { left, side } => {
                if let Some(compare) = &mut self.compare {
                    if left {
                        compare.left = side;
                    } else {
                        compare.right = side;
                    }
                }
                self.run_compare()
            }
            Message::CompareDraftChanged { left, text } => {
                if let Some(compare) = &mut self.compare {
                    if left {
                        compare.left_draft = text;
                    } else {
                        compare.right_draft = text;
                    }
                }
                Task::none()
            }
            Message::CompareDraftSubmitted { left } => {
                if let Some(compare) = &mut self.compare {
                    let draft = if left { &compare.left_draft } else { &compare.right_draft };
                    let revision = draft.trim().to_string();
                    if !revision.is_empty() {
                        let side = CompareSide::Revision(revision);
                        if left {
                            compare.left = side;
                        } else {
                            compare.right = side;
                        }
                    }
                }
                self.run_compare()
            }
            Message::MergePreviewLoaded { name, result } => {
                // An answer for a name no longer asked about is dropped.
                if let Some((asked, state)) = &mut self.merge_preview {
                    if *asked == name {
                        *state = match result {
                            Ok(preview) => MergePreviewState::Ready(preview),
                            Err(error) => MergePreviewState::Failed(error_message(&error)),
                        };
                    }
                }
                Task::none()
            }
            Message::ResolveNextConflict => {
                let next = self
                    .active_session()
                    .and_then(|session| session.state.current_status.as_ref())
                    .and_then(|status| status.conflicted_files.first().cloned());
                match next {
                    Some(path) => self.run_history(HistoryAction::ResolveInTool { path }),
                    None => Task::none(),
                }
            }
            Message::MergeToolFound { session_path, result } => {
                if let Some(compare) = &mut self.compare {
                    if compare.session_path == session_path {
                        compare.merge_tool = match result {
                            Ok(Some(tool)) => crate::compare::MergeTool::Named(tool),
                            Ok(None) => crate::compare::MergeTool::Unset,
                            Err(error) => crate::compare::MergeTool::Failed(error_message(&error)),
                        };
                    }
                }
                Task::none()
            }
            Message::OpenMergeTool(path) => {
                let Some(crate::compare::MergeTool::Named(tool)) = self.compare.as_ref().map(|compare| compare.merge_tool.clone())
                else {
                    return Task::none();
                };
                // The tool owns the file until it closes; the refresh after it shows the outcome.
                self.close_compare();
                self.run_history(HistoryAction::MergeTool { path, tool })
            }
            Message::CompareSwap => {
                if let Some(compare) = &mut self.compare {
                    compare.swap();
                }
                self.run_compare()
            }
            Message::CompareLoaded { generation, result } => {
                if let Some(compare) = &mut self.compare {
                    if compare.generation == generation {
                        compare.loading = false;
                        compare.result = Some(result.map_err(|error| error_message(&error)));
                        // Another diff: the old selection points at lines that are gone.
                        compare.selection = None;
                        compare.columns.first = 0;
                        compare.folds = Default::default();
                        compare.colours = Default::default();
                        return Task::batch([
                            self.scroll_diff(crate::diff_select::Surface::Compare, 0.0),
                            self.read_shown_file(crate::diff_select::Surface::Compare),
                        ]);
                    }
                }
                Task::none()
            }
            Message::CloseCompare => {
                self.close_compare();
                Task::none()
            }
            Message::ActivityLoaded(repository, records) => {
                self.activity.restore(&repository, records);
                Task::none()
            }
            Message::ActivitySaved | Message::ActivityTick => Task::none(),
            Message::DiffScrolled(offset) => {
                if let Some(session) = self.active_session_mut() {
                    // A restore in flight owns the offset until it lands.
                    if !session.diff_restore_pending {
                        session.diff_offset = offset;
                    }
                }
                Task::none()
            }
            Message::HistoryScrolled { x, offset, height, content } => {
                self.history_scroll = offset;
                self.history_viewport = height;
                self.history_x = x;
                let Some(session) = self.active_session_mut() else {
                    return Task::none();
                };
                session.note_history_scroll(offset);
                // Within two screens of the end of what has arrived: the user is outrunning the
                // stream. Ask for bigger chunks; past the cap, scrolling is what reads more.
                if content - (offset + height) < height * 2.0 {
                    if session.history_more_pending {
                        session.history_urgent = true;
                        return Task::none();
                    }
                    let key = session.key();
                    return self.stream_history(&key, true);
                }
                Task::none()
            }
            Message::DiffViewport { offset, height } => {
                self.diff_viewport = height;
                self.handle(Message::DiffScrolled(offset))
            }
            Message::DiffPress { surface, pane, pos, grain, visible } => {
                let extend = self.modifiers.shift();
                if let Some(columns) = self.diff_columns_mut(surface) {
                    columns.visible = visible;
                }
                let layout = self.diff_layout(surface);
                let Some((selection, _, _)) = self.diff_view_state(surface) else {
                    return Task::none();
                };
                if let Some(held) = crate::diff_select::pressed(&layout, *selection, pane, pos, grain, extend) {
                    *selection = Some(held);
                    self.diff_focus = Some(surface);
                }
                Task::none()
            }
            Message::DiffDrag { surface, pos, y } => {
                let layout = self.diff_layout(surface);
                let Some((selection, offset, viewport)) = self.diff_view_state(surface) else {
                    return Task::none();
                };
                *selection = selection.map(|held| crate::diff_select::dragged(&layout, held, pos));
                // At the top or bottom edge the list keeps scrolling while the button is held: the
                // pointer may leave the list, and then no more moves arrive to drive it.
                self.diff_autoscroll = if y < *offset + AUTOSCROLL_EDGE {
                    Some((surface, false))
                } else if y > *offset + viewport - AUTOSCROLL_EDGE {
                    Some((surface, true))
                } else {
                    None
                };
                Task::none()
            }
            Message::DiffAutoscroll => {
                let Some((surface, down)) = self.diff_autoscroll else {
                    return Task::none();
                };
                let layout = self.diff_layout(surface);
                let Some((selection, _, _)) = self.diff_view_state(surface) else {
                    self.diff_autoscroll = None;
                    return Task::none();
                };
                let Some(held) = *selection else {
                    self.diff_autoscroll = None;
                    return Task::none();
                };
                let motion = if down { crate::diff_select::Motion::Down } else { crate::diff_select::Motion::Up };
                let moved = crate::diff_select::moved(&layout, held, motion, true);
                if moved == held {
                    // At the first or last line: nothing more to scroll to.
                    self.diff_autoscroll = None;
                    return Task::none();
                }
                *selection = Some(moved);
                self.scroll_diff_to(surface, moved.caret.line)
            }
            Message::DiffScrollX { surface, by } => {
                let longest = crate::diff_select::longest_line(&self.diff_layout(surface));
                if let Some(columns) = self.diff_columns_mut(surface) {
                    *columns = columns.scrolled(by, longest);
                }
                Task::none()
            }
            Message::DiffScrollXTo { surface, first, visible } => {
                let longest = crate::diff_select::longest_line(&self.diff_layout(surface));
                if let Some(columns) = self.diff_columns_mut(surface) {
                    columns.visible = visible;
                    columns.first = first.min(longest.saturating_sub(visible.max(1)));
                }
                Task::none()
            }
            Message::DiffZoom { surface, by } => {
                // Only the diff under the pointer: the code size of the settings stays as it is.
                let key = self.diff_zoom_key(surface);
                let before = self.diff_zooms.get(&key).copied().unwrap_or(0);
                let steps = before.saturating_add(by).clamp(crate::appearance::MIN_ZOOM_STEPS, crate::appearance::MAX_ZOOM_STEPS);
                let shared = crate::appearance::FontRole::Code.size(&self.settings);
                if crate::appearance::zoomed(shared, steps) == crate::appearance::zoomed(shared, before) {
                    // At the largest or smallest size already: a step that shows nothing is not
                    // kept, or it would take as many unseen steps to come back.
                    return Task::none();
                }
                if steps == 0 {
                    self.diff_zooms.remove(&key);
                } else {
                    self.diff_zooms.insert(key, steps);
                }
                Task::none()
            }
            Message::CompareDiffScrolled { offset, height } => {
                if let Some(compare) = &mut self.compare {
                    compare.offset = offset;
                    compare.viewport = height;
                }
                Task::none()
            }
            Message::DiffFindChanged(query) => {
                if let Some(find) = &mut self.diff_find {
                    find.query = query;
                }
                self.diff_find_step(true, true)
            }
            Message::DiffFindStep(forward) => {
                // Enter steps forward, Shift+Enter back.
                let forward = forward && !self.modifiers.shift();
                self.diff_find_step(forward, false)
            }
            Message::DiffFindClose => {
                if let Some(find) = self.diff_find.take() {
                    // Back to the diff, with the match still selected.
                    self.diff_focus = Some(find.surface);
                }
                Task::none()
            }
            Message::DiffBlur(surface) => {
                if self.diff_focus == Some(surface) {
                    self.diff_focus = None;
                }
                Task::none()
            }
            Message::DiffKey(key) => self.diff_key(key),
            Message::HistoryScrollTo { offset, end, height, content } => {
                // The same bookkeeping as a wheel scroll (the window drawn, the anchor row,
                // reading more near the end), then move the list itself.
                let scrolled = self.handle(Message::HistoryScrolled { x: self.history_x, offset, height, content });
                let y = if end { content + height } else { offset };
                Task::batch([
                    scrolled,
                    iced::widget::scrollable::scroll_to(
                        iced::widget::scrollable::Id::new(HISTORY_SCROLL_ID),
                        iced::widget::scrollable::AbsoluteOffset { x: self.history_x, y },
                    ),
                ])
            }
            Message::HistoryPageLoaded(key, result) => {
                let Some(session) = self.session_mut_for(&key) else {
                    return Task::none();
                };
                session.history_more_pending = false;
                match result {
                    Ok(page) => {
                        if crate::perf::enabled() {
                            let waited = session.history_asked_at.take().map_or(0.0, |asked| asked.elapsed().as_secs_f64() * 1_000.0);
                            crate::perf::mark(
                                "history-page",
                                format_args!("commits={} loaded={} waited={waited:.1}ms", page.len(), session.state.commits.len()),
                            );
                        }
                        // Only the log changes: a git action running in this tab keeps its
                        // busy state (applying the log alone used to clear it).
                        let busy = session.state.loading;
                        if session.append_history(page) {
                            session.state.loading = busy;
                            session.history_generation = session.history_generation.wrapping_add(1);
                            session.reconcile_selection();
                        }
                        let urgent = std::mem::take(&mut session.history_urgent);
                        let found = self.settle_blame_seek(&key);
                        let urgent = urgent || self.blame_seeks(&key);
                        let next = Task::batch([found, self.stream_history(&key, urgent)]);
                        // A tab behind the one in front keeps its walk only while it is filling.
                        let front = self.active_session().map(|session| session.id);
                        if let Some(session) = self.session_mut_for(&key).filter(|session| Some(session.id) != front) {
                            session.release_history();
                        }
                        next
                    }
                    Err(error) => {
                        // Streaming stops; scrolling to the end tries again, and so does the next refresh.
                        session.history_urgent = false;
                        session.state.history_roots = None;
                        self.error.get_or_insert(error_message(&error));
                        Task::none()
                    }
                }
            }
            Message::ShowActivity => {
                self.terminal_open = true;
                self.bottom_tab = BottomTab::Activity;
                Task::none()
            }
            Message::SetBottomTab(tab) => {
                self.bottom_tab = tab;
                self.terminal_open = true;
                if tab == BottomTab::Terminal {
                    self.open_shell()
                } else {
                    Task::none()
                }
            }
            Message::ToggleActivityFailuresOnly => {
                self.activity_failures_only = !self.activity_failures_only;
                Task::none()
            }
            Message::ClearActivity => {
                let Some(repository) = self.repository_root() else {
                    return Task::none();
                };
                self.activity.clear(&repository);
                let store = Arc::clone(&self.activity_store);
                Task::perform(
                    crate::jobs::save_activity_in_background(store, repository, None),
                    |_| Message::ActivitySaved,
                )
            }
            Message::CloseSettings => {
                self.settings_panel.size_draft = None;
                self.settings_panel.open = false;
                self.settings_panel.query.clear();
                self.settings_panel.has_keys = false;
                self.settings_panel.choice_press = false;
                self.settings_panel.shut_menu();
                // The cross goes from under the pointer, so it never says it was left.
                self.tip_hover = None;
                self.tip_ready_key = None;
                self.settings_unsaved = false;
                if self.settings_panel.drag.take().is_some() {
                    self.settings.window_layout.settings_panel = self.settings_panel.place;
                }
                self.persist_settings(self.settings.clone())
            }
            Message::SettingsSectionChosen(section) => {
                let panel = &mut self.settings_panel;
                if crate::settings_panel::found(&panel.query).all(|setting| setting.section != section) {
                    panel.query.clear();
                }
                self.show_settings_section(section)
            }
            Message::SettingsSearchChanged(query) => {
                let panel = &mut self.settings_panel;
                panel.query = query;
                panel.chosen = None;
                if let Some(first) = crate::settings_panel::found(&panel.query).next() {
                    panel.section = first.section;
                }
                scroll_settings_to(0.0)
            }
            Message::SettingsScrolled { offset, reach } => {
                iced::advanced::widget::operate(crate::settings_panel::MeasureHeadings::default())
                    .map(move |tops| Message::SettingsMeasured { tops, offset, reach })
            }
            Message::SettingsMeasured { tops, offset, reach } => {
                let panel = &mut self.settings_panel;
                if let Some(front) = crate::settings_panel::section_in_front(&tops, offset, reach, panel.chosen) {
                    panel.section = front;
                }
                Task::none()
            }
            Message::DockDragStarted => {
                let (x, y) = crate::pointer::position();
                if self.dock.press(iced::Point::new(x, y), std::time::Instant::now(), DOUBLE_CLICK) {
                    return self.remember_layout();
                }
                iced::advanced::widget::operate(crate::dock_drag::MeasureDock::default()).map(Message::DockMeasured)
            }
            Message::DockMeasured(card) => {
                self.dock.take_hold(card);
                Task::none()
            }
            Message::DockDragMoved(at) => {
                self.dock.move_to(at, self.window_size());
                Task::none()
            }
            Message::SyncDockPlaced(place) => {
                self.settings.sync_dock = place;
                self.persist_settings(self.settings.clone())
            }
            Message::HistoryCardsChanged(cards) => {
                self.settings.history_cards = cards;
                // Every row has a new height: lay each tab's history out again.
                for session in &mut self.sessions {
                    session.history_generation = session.history_generation.wrapping_add(1);
                }
                self.persist_settings(self.settings.clone())
            }
            Message::ChangeCheckboxesChanged(show) => {
                self.settings.change_checkboxes = show;
                self.apply_settings_to_sessions();
                self.persist_settings(self.settings.clone())
            }
            Message::ShowUntrackedChanged(show) => {
                self.settings.show_untracked = show;
                self.apply_settings_to_sessions();
                for session in &mut self.sessions {
                    session.drop_hidden_marks();
                }
                // The diff of an Unversioned File the list no longer shows is closed with it.
                let diffing_hidden = !show
                    && self.active_session().is_some_and(|session| {
                        matches!(session.selection, Some(Selection::File { place: FileDisposition::Untracked, .. }))
                    });
                let shown = if diffing_hidden { self.update(Message::ShowWorkingTree) } else { Task::none() };
                Task::batch([shown, self.persist_settings(self.settings.clone())])
            }
            Message::SettingsSaved | Message::RepositoryRemembered => Task::none(),
            Message::FontChosen { role, name } => {
                role.choose(&mut self.settings, &name);
                if matches!(role, crate::appearance::FontRole::Text | crate::appearance::FontRole::Code) {
                    self.tell_diff_window_settings();
                }
                self.appearance_changed()
            }
            Message::OpenFontPicker(role) => {
                self.open_palette(String::new(), crate::palette::PalettePurpose::Font(role))
            }
            Message::SettingsSizeTyped(id, text) => {
                let digits: String = text.chars().filter(char::is_ascii_digit).take(3).collect();
                let typed = digits.parse().ok().filter(|size| size_range(id).contains(size));
                let applied = typed.map_or_else(Task::none, |size| self.set_size(id, size));
                self.settings_panel.size_draft = Some((id, digits));
                applied
            }
            Message::SettingsSizeSubmitted => self.finish_typed_size(),
            Message::FontSizeChosen { role, size } => {
                self.settings_panel.size_draft = None;
                let before = role.own_size(&self.settings);
                role.choose_size(&mut self.settings, size);
                if role.own_size(&self.settings) == before {
                    return Task::none();
                }
                // The windows draw their code at the code size and the rest at the UI size.
                self.tell_diff_window_settings();
                self.appearance_changed()
            }
            Message::WorktreeRetentionChosen(mode) => {
                self.settings.worktree_tab_retention = mode;
                self.apply_settings_to_sessions();
                self.persist_settings(self.settings.clone())
            }
            Message::GitBehaviourChanged(git) => {
                // Read when each command starts, so nothing running changes under the user.
                self.settings.git = git;
                self.apply_settings_to_sessions();
                self.persist_settings(self.settings.clone())
            }
            Message::DiffsChosen(diffs) => self.choose_diffs(diffs),
            Message::LookChosen(look) => {
                // Half a colour typed: what is on screen stays until it is a whole one.
                let half = look.accent == core_domain::AccentChoice::Own && look.own_accent_rgb().is_none();
                let same_theme = look.theme == self.settings.look.theme;
                self.settings.look = look;
                if !(half && same_theme) {
                    self.show_look(follows_system(&self.settings) && crate::system_theme::light());
                }
                self.apply_settings_to_sessions();
                self.persist_settings(self.settings.clone())
            }
            Message::SystemThemeSeen { light } => {
                if follows_system(&self.settings) && light != self.tokens.is_light() {
                    self.show_look(light);
                }
                Task::none()
            }
            Message::SummaryGuideChosen(characters) => {
                self.settings.summary_guide = characters;
                self.persist_settings(self.settings.clone())
            }
            Message::RepositoryChoicesChosen(choices) => {
                self.settings.set_repository_choices(choices);
                self.persist_settings(self.settings.clone())
            }
            Message::RepositorySettingTyped(key, text) => {
                self.type_repository_setting(key, text);
                Task::none()
            }
            Message::RepositorySettingsDone => self.write_repository_drafts(),
            Message::RepositorySettingChosen(key, value) => self.choose_repository_setting(key, value),
            Message::RepositoryConfigRead { root, refused, config, line_ends } => {
                self.repository_config_read(&root, refused, config, line_ends)
            }
            Message::DatesChosen(dates) => {
                self.settings.dates = dates;
                self.apply_settings_to_sessions();
                self.persist_settings(self.settings.clone())
            }
            Message::EditorCommandChanged(command) => {
                // Saved when Settings closes, as the Kilo key is, so typing stays responsive.
                self.settings.editor_command = command;
                self.settings_unsaved = true;
                Task::none()
            }
            Message::TerminalCommandChanged(command) => {
                self.settings.terminal_command = command;
                self.settings_unsaved = true;
                Task::none()
            }
            Message::TerminalCommandChosen(command) => {
                self.settings.terminal_command = command;
                self.persist_settings(self.settings.clone())
            }
            Message::CloneFolderChanged(folder) => {
                self.settings.clone_folder = folder;
                self.settings_unsaved = true;
                Task::none()
            }
            Message::CloneFolderBrowse => Task::perform(
                crate::jobs::choose_folder_in("Clone into", Some(self.default_clone_parent())),
                Message::CloneFolderChosen,
            ),
            Message::CloneFolderChosen(None) => Task::none(),
            Message::GitsRead(gits) => {
                self.gits = Some(gits);
                Task::none()
            }
            Message::GitProgramBrowse => {
                Task::perform(crate::jobs::choose_program("Choose git"), Message::GitProgramPicked)
            }
            Message::GitProgramPicked(None) => Task::none(),
            Message::GitProgramPicked(Some(path)) => self.choose_git(path),
            Message::GitProgramChosen(path, result) => self.git_chosen(path, result),
            Message::CloneFolderChosen(Some(folder)) => {
                self.settings.clone_folder = folder;
                self.persist_settings(self.settings.clone())
            }
            Message::EditorCommandChosen(command) => {
                self.settings.editor_command = command;
                self.persist_settings(self.settings.clone())
            }
            Message::PatchLoaded {
                session: path,
                generation,
                result,
            } => {
                let Some(session) = self.session_mut_for(&path) else {
                    return Task::none();
                };
                if generation != session.patch_generation {
                    return Task::none();
                }
                session.patch_pending = false;
                let restoring = std::mem::take(&mut session.diff_restore_pending);
                match result {
                    Ok(patches) => {
                        session.diff_folds.keep_for(&patches);
                        session.patches = patches;
                        // Another diff: the old selection points at lines that are gone.
                        session.diff_selection = None;
                        session.diff_columns.first = 0;
                        session.patch_error = None;
                        if !restoring {
                            session.diff_change = None;
                        }
                    }
                    Err(error) => {
                        session.patches.clear();
                        session.patch_error = Some(error_message(&error));
                    }
                }
                // Another diff starts at its top.
                let offset = if restoring { session.diff_offset } else { 0.0 };
                // The Diff window shows the active tab's selection only.
                let window = if self.active_session().is_some_and(|session| session.id == path.id) {
                    self.follow_selection()
                } else {
                    Task::none()
                };
                if self.active_session().is_none_or(|session| session.id != path.id) {
                    if let Some(session) = self.session_mut_for(&path) {
                        session.diff_offset = offset;
                    }
                    return window;
                }
                let scroll = self.scroll_diff(crate::diff_select::Surface::Pane, offset);
                let read = self.read_shown_file(crate::diff_select::Surface::Pane);
                Task::batch([scroll, window, read])
            }
            Message::ShowMoreDiff => {
                if let Some(session) = self.active_session_mut() {
                    session.diff_lines_limit =
                        session.diff_lines_limit.saturating_add(DIFF_LINES_PER_PAGE);
                }
                Task::none()
            }
            Message::AskDiscard => {
                let Some(session) = self.active_session() else {
                    return Task::none();
                };
                // The selection when there is one, else the file shown in the diff.
                if !session.marked_files.is_empty() {
                    self.confirm_discard = Some(session.marked_files.clone());
                } else if let Selection::File { path, place } = session.shown_selection() {
                    self.confirm_discard = Some(vec![MarkedFile { path, place }]);
                }
                Task::none()
            }
            Message::CancelDiscard => {
                self.confirm_discard = None;
                Task::none()
            }
            Message::ConfirmDiscard => {
                let Some(files) = self.confirm_discard.clone() else {
                    return Task::none();
                };
                let Some(session) = self.active_session() else {
                    return Task::none();
                };
                if session.state.loading || files.is_empty() {
                    return Task::none();
                }
                let repo = session.adapter.clone();
                let session_key = session.key();
                let session_path = session_key.path.clone();
                self.confirm_discard = None;
                self.session_mut().state.loading = true;
                self.error = None;
                let detail = match files.as_slice() {
                    [one] => one.path.clone(),
                    many => format!("{} files", many.len()),
                };
                self.begin_activity(
                    &session_path,
                    crate::activity::Action::new("Discard", detail, "git restore / git clean"),
                );
                Task::perform(
                    discard_paths_in_background(repo, files),
                    move |result| Message::DiscardFinished(session_key.clone(), result),
                )
            }
            Message::DiscardFinished(path, result) => self.finish_reload(&path, result),
            Message::IgnoreFinished(path, result) => self.finish_reload(&path, result),
            Message::StageHunk { path, index, lines } => self.edit_hunk(path, index, lines, true),
            Message::DiscardHunk { path, index, lines } => self.edit_hunk(path, index, lines, false),
            Message::HunkFinished(path, result) => {
                // Only a tab in front has a diff on screen to read again.
                let failed = result.is_err() && self.session_mut_for(&path).is_some();
                let reload = self.finish_reload(&path, result);
                // A window request spends the diff it was made on. One that failed changed
                // nothing and reloads nothing: read the diff again, so it can be tried again.
                let again = if failed { self.follow_selection() } else { Task::none() };
                Task::batch([reload, again])
            }
            Message::StashPush => self.update(Message::AskStash(Vec::new())),
            Message::AskStash(paths) => {
                self.stash_prompt = Some(StashPrompt { message: String::new(), include_untracked: false, paths });
                iced::widget::text_input::focus(STASH_MESSAGE_ID)
            }
            Message::StashMessageChanged(message) => {
                if let Some(prompt) = self.stash_prompt.as_mut() {
                    prompt.message = message;
                }
                Task::none()
            }
            Message::StashUntrackedToggled(on) => {
                if let Some(prompt) = self.stash_prompt.as_mut() {
                    prompt.include_untracked = on;
                }
                Task::none()
            }
            Message::CancelStash => {
                self.stash_prompt = None;
                Task::none()
            }
            Message::ConfirmStash => {
                let Some(prompt) = self.stash_prompt.take() else {
                    return Task::none();
                };
                let message = prompt.message.trim().to_string();
                if prompt.paths.is_empty() {
                    self.run_stash(StashAction::Push { message, include_untracked: prompt.include_untracked })
                } else {
                    self.run_stash(StashAction::PushPaths { message, paths: prompt.paths })
                }
            }
            Message::MergeTargetPicked(target) => {
                if let Some(HistoryPrompt::Merge { name, .. }) = self.history_prompt.as_mut() {
                    *name = target;
                }
                Task::none()
            }
            Message::MergeNoFfToggled(on) => {
                if let Some(HistoryPrompt::Merge { no_ff, .. }) = self.history_prompt.as_mut() {
                    *no_ff = on;
                }
                Task::none()
            }
            Message::AbortOperation => match self.current_operation() {
                Some(operation) => self.ask_about_operation(HistoryPrompt::Abort(operation)),
                None => Task::none(),
            },
            Message::ConfirmAbort => match self.history_prompt.clone() {
                Some(HistoryPrompt::Abort(operation)) => self.run_history(HistoryAction::Abort(operation)),
                _ => Task::none(),
            },
            Message::SkipOperation => self.skip_operation(),
            Message::ConfirmSkip => match self.history_prompt.clone() {
                Some(HistoryPrompt::Skip(operation)) => self.run_history(HistoryAction::Skip(operation)),
                _ => Task::none(),
            },
            Message::ConfirmPushOwnName => self.confirm_push_elsewhere(true),
            Message::ConfirmPushUpstream => self.confirm_push_elsewhere(false),
            Message::CancelRemote => {
                if let (Some(session), Some(_)) = (self.active_session(), self.cancellable()) {
                    session.adapter.cancel_remote();
                }
                Task::none()
            }
            Message::ContinueOperation => match self.current_operation() {
                Some(operation) => self.run_history(HistoryAction::Continue(operation)),
                None => Task::none(),
            },
            Message::ResolveConflict { path, side } => {
                self.close_compare();
                let kept = self.rebase_sides().map(|sides| sides.name(side).to_string());
                self.run_history(HistoryAction::Resolve { path, side, kept })
            }
            Message::MarkResolved(path) => {
                self.close_compare();
                self.update(Message::EditWorktree(WorktreeEdit::Stage(vec![path])))
            }
            Message::StashApply(stash) => self.run_stash(StashAction::Apply(stash)),
            Message::StashPop(stash) => self.run_stash(StashAction::Pop(stash)),
            Message::AskDropStash => {
                let Some(session) = self.active_session() else {
                    return Task::none();
                };
                if session.state.loading {
                    return Task::none();
                }
                // The selection shown is always one that is listed.
                if let Some(stash) = session.shown_selection().as_stash() {
                    self.confirm_discard = None;
                    self.confirm_drop = Some(stash);
                }
                Task::none()
            }
            Message::CancelDropStash => {
                self.confirm_drop = None;
                Task::none()
            }
            Message::ConfirmDropStash => {
                let Some(stash) = self.confirm_drop.clone() else {
                    return Task::none();
                };
                let still_there = self.active_session().is_some_and(|session| {
                    session
                        .state
                        .stashes
                        .iter()
                        .any(|entry| entry.commit_id == stash.commit_id)
                });
                if !still_there {
                    self.confirm_drop = None;
                    self.error = Some("That stash is no longer there.".to_string());
                    return Task::none();
                }
                self.run_stash(StashAction::Drop(stash))
            }
            Message::StashFinished(path, result) => self.finish_reload(&path, result),
            Message::AskCreateBranch => self.ask_branch(BranchAsk::Create),
            Message::AskRenameBranch => self.ask_branch(BranchAsk::Rename),
            Message::AskDeleteBranch => match self.branch_to_delete() {
                Some(name) if !self.session().state.loading => {
                    self.read_for(crate::ref_admin::RefQuestion::DeleteBranch { name, moved: false })
                }
                _ => Task::none(),
            },
            Message::AskCreateBranchFrom(start) => {
                self.branch_list_open = false;
                if self.active_session().is_none_or(|session| session.state.loading) {
                    return Task::none();
                }
                self.branch_prompt = Some(self.new_branch_prompt(start));
                Task::none()
            }
            Message::BranchCheckoutToggled(on) => {
                if let Some(BranchPrompt::Create { checkout, publish, .. }) = &mut self.branch_prompt {
                    *checkout = on;
                    // Publishing pushes HEAD, which is the new branch only after the checkout.
                    *publish &= on;
                }
                Task::none()
            }
            Message::BranchPublishToggled(on) => {
                let allowed = self.publish_box_remote().is_some();
                if let Some(BranchPrompt::Create { checkout, publish, .. }) = &mut self.branch_prompt {
                    *publish = on && allowed && *checkout;
                }
                Task::none()
            }
            Message::BranchNameChanged(name) => {
                match &mut self.branch_prompt {
                    Some(BranchPrompt::Create { name: field, .. }) => *field = name,
                    Some(BranchPrompt::Rename { to, .. }) => *to = name,
                    _ => {}
                }
                Task::none()
            }
            Message::CancelBranch => {
                self.branch_prompt = None;
                if let Some(session) = self.active_session_mut() {
                    session.pending_checkout = None;
                    session.pending_publish = None;
                }
                Task::none()
            }
            Message::ConfirmBranch => self.confirm_branch(),
            Message::Refs(message) => self.on_ref_message(message),
            Message::Custom(message) => self.on_custom_message(message),
            Message::FileHistory(message) => self.on_file_history(message),
            Message::Blame(message) => self.on_blame(message),
            Message::BranchRemoval(message) => self.on_branch_removal(message),
            Message::Tidy(message) => self.on_tidy(message),
            Message::BranchFinished(path, result) => {
                // An unknown path (closed or foreign tab) is dropped whole: no checkout,
                // no error, no refresh.
                let Some(session) = self.session_mut_for(&path) else {
                    // Parked: the chain stops here, with its checkout and publish.
                    return self.land_parked(&path, result.err().map(|error| error_message(&error))).unwrap_or_else(Task::none);
                };
                session.state.loading = false;
                let pending = session.pending_checkout.take();
                if result.is_err() || pending.is_none() {
                    // Nothing was checked out, so there is nothing to publish.
                    session.pending_publish = None;
                }
                match result {
                    Ok(()) => match pending {
                        Some(name) => self.checkout_for(&path, name),
                        None => Task::done(Message::RefreshSession(path)),
                    },
                    Err(error) => {
                        self.error = Some(error_message(&error));
                        Task::none()
                    }
                }
            }
            Message::AskCherryPick => self.ask_history(HistoryAsk::CherryPick),
            Message::AskRevert => self.ask_revert(),
            Message::AskReset => self.ask_history(HistoryAsk::Reset),
            Message::AskMerge => self.ask_history(HistoryAsk::Merge),
            Message::AskRebase => self.ask_history(HistoryAsk::Rebase),
            Message::CancelHistory => {
                self.history_prompt = None;
                Task::none()
            }
            Message::ConfirmCherryPick => self.confirm_cherry_pick(),
            Message::ConfirmRevert => self.confirm_revert(),
            Message::ConfirmReset(mode) => self.confirm_reset(mode),
            Message::ConfirmMerge => self.confirm_merge(),
            Message::ConfirmRebase => self.confirm_rebase(),
            Message::ToggleAmend => self.toggle_amend(),
            Message::AmendMessageLoaded(key, head, result) => {
                self.fill_amend_draft(&key, &head, result);
                Task::none()
            }
            Message::ConfirmAmend => self.confirm_amend(),
            Message::AskUndoCommit => {
                let Some(head) = self.active_session().and_then(|s| s.seen_head()).map(str::to_string) else {
                    return Task::none();
                };
                self.ask_undo_commit(head)
            }
            Message::ConfirmUndoCommit => {
                let Some(HistoryPrompt::UndoPushed { id }) = self.history_prompt.clone() else {
                    return Task::none();
                };
                self.run_undo_commit(id)
            }
            Message::UndoCommitFinished(path, result) => {
                let Some(session) = self.session_mut_for(&path) else {
                    // Parked: the undone message becomes the draft there, as it would in front.
                    let mut failure = None;
                    match (&result, self.parked_session_mut_for(&path)) {
                        (Ok(message), Some((_, session))) => {
                            if session.draft_is_empty() {
                                let (summary, body) = crate::session::split_summary_and_body(message);
                                session.commit_message = summary;
                                session.commit_body = text_editor::Content::with_text(&body);
                            }
                            session.amending = None;
                        }
                        (Err(error), _) => failure = Some(error_message(error)),
                        (Ok(_), None) => {}
                    }
                    return self.land_parked(&path, failure).unwrap_or_else(Task::none);
                };
                session.state.loading = false;
                match result {
                    Ok(message) => {
                        // The undone commit's message becomes the draft, ready to commit again,
                        // unless the user has typed one (Amend's prefill rule). The activity
                        // entry names the undone subject, so keeping the draft loses nothing.
                        if session.draft_is_empty() {
                            let (summary, body) = crate::session::split_summary_and_body(&message);
                            session.commit_message = summary;
                            session.commit_body = text_editor::Content::with_text(&body);
                        }
                        session.amending = None;
                        self.begin_refresh_for(&path, true)
                    }
                    Err(error) => {
                        self.error = Some(error_message(&error));
                        self.begin_refresh_for(&path, false)
                    }
                }
            }
            Message::HistoryFinished(path, result) => {
                let Some(session) = self.session_mut_for(&path) else {
                    let failure = result.err().map(|error| history_failure(&error));
                    return self.land_parked(&path, failure).unwrap_or_else(Task::none);
                };
                session.state.loading = false;
                match result {
                    Ok(()) => {
                        let landed = self.land_stopped_tidy(&path);
                        Task::batch([self.begin_refresh_for(&path, true), landed])
                    }
                    Err(error) => {
                        self.error = Some(history_failure(&error));
                        self.begin_refresh_for(&path, false)
                    }
                }
            }
            Message::SelectWorktreeTab(index) => {
                self.activate(index);
                self.tab_picker_open = false;
                // The Diff window follows the tab in front: see `update`.
                Task::none()
            }
            Message::WorktreeClicked(path) => {
                let now = std::time::Instant::now();
                let double = self.last_worktree_click.as_ref().is_some_and(|(last, at)| {
                    same_path(last, &path) && now.duration_since(*at) <= DOUBLE_CLICK
                });
                if double {
                    self.last_worktree_click = None;
                    return self.update(Message::OpenWorktree(path));
                }
                self.last_worktree_click = Some((path.clone(), now));
                self.inspect_worktree(path)
            }
            Message::InspectWorktree(path) => self.inspect_worktree(path),
            Message::ClearInspect => {
                self.inspect = None;
                Task::none()
            }
            Message::WorktreeProbed(path, generation, result) => self.worktree_probed(path, generation, result),
            Message::ProbeTick => self.probe_unopened_worktrees(),
            Message::CloseWorktreeTab(index) => {
                // The last tab stays, and so does a tab with a job running: its finish
                // would have nowhere to land.
                if self.sessions.len() <= 1
                    || self
                        .sessions
                        .get(index)
                        .is_none_or(|session| session.state.loading)
                {
                    return Task::none();
                }
                self.drop_session(index);
                // The worktree has no tab now: read it like any other. It has no probe yet, so
                // it is the only one read; the others keep their cached status.
                self.probe_unopened_worktrees()
            }
            Message::ToggleTabPicker => {
                self.tab_picker_open = !self.tab_picker_open;
                Task::none()
            }
            Message::OpenWorktree(path) => self.open_worktree_tab(path, true),
            Message::WorktreeOpened(path, result) => self.worktree_opened(path, result),
            Message::WorktreesLoaded(path, result) => {
                // A result for a closed tab or a replaced repository is dropped.
                if self.session_mut_for(&path).is_none() {
                    return Task::none();
                }
                match result {
                    Ok(list) => {
                        crate::perf::mark("worktrees-loaded", format_args!("{} worktrees", list.len()));
                        self.worktree_catalogue = list;
                        self.catalogue_error = None;
                        // In his order, before any tab is put back or opened.
                        self.arrange_worktrees();
                        let restore = self.begin_tab_restore();
                        return Task::batch([restore, self.probe_unopened_worktrees(), self.glance_sidebar()]);
                    }
                    // Keep the last good catalogue; the explorer shows why it is stale.
                    Err(error) => {
                        self.catalogue_error = Some(error_message(&error));
                        // No tab can be put back without the list: the one on screen stays.
                        self.front_tab_awaited = false;
                        // Without the list a pin's tab cannot be found: nothing stays pending.
                        if self.front_after_open.as_ref().is_some_and(|(repository, _, _)| self.is_current_repository(repository)) {
                            self.front_after_open = None;
                        }
                    }
                }
                Task::none()
            }
            Message::GlanceSidebar => self.glance_sidebar(),
            Message::SidebarGlanced(found) => {
                // Good for a window that has since switched repository: it is about the listed
                // repositories, the open one included (its row still shows what is loaded).
                for (key, glance) in found {
                    match self.glances.iter_mut().find(|(kept, _)| *kept == key) {
                        Some(entry) => entry.1 = glance,
                        None => self.glances.push((key, glance)),
                    }
                }
                self.glance_in_flight = false;
                // Asked for while this one ran: exactly one more.
                if std::mem::take(&mut self.glance_again) {
                    return self.glance_sidebar();
                }
                Task::none()
            }
            Message::AskCreateWorktree => self.ask_create_worktree(None, None, None),
            Message::WorktreeChoicesRead { ask, result } => {
                let Some(prompt) = self.create_prompt_mut().filter(|prompt| prompt.choices == Read::Running(ask)) else {
                    return Task::none();
                };
                match result {
                    Ok(choices) => prompt.choices_read(choices),
                    Err(error) => prompt.choices = Read::Failed(error_message(&error)),
                }
                self.check_new_worktree(false)
            }
            Message::PickForWorktree(purpose) => {
                let Some(prompt) = self.create_prompt() else {
                    return Task::none();
                };
                // A new branch's name can be put right where it was typed.
                let query = match &prompt.branch {
                    Some(core_domain::WorktreeBranch::New { name, .. })
                        if purpose == crate::palette::PalettePurpose::WorktreeBranch =>
                    {
                        name.clone()
                    }
                    _ => String::new(),
                };
                self.open_palette(query, purpose)
            }
            Message::WorktreeRepositoryPicked(repository) => {
                if let Some(prompt) = self.create_prompt_mut() {
                    prompt.choose_repository(repository);
                }
                self.error = None;
                self.read_worktree_choices()
            }
            Message::WorktreeBranchPicked(branch) => self.change_new_worktree(false, |prompt| prompt.choose_branch(branch)),
            Message::WorktreeStartPicked(start) => self.change_new_worktree(false, |prompt| prompt.choose_start(start)),
            Message::WorktreePathChanged(path) => self.change_new_worktree(true, |prompt| prompt.type_folder(path)),
            Message::WorktreePathSuggested(path) => self.change_new_worktree(false, |prompt| prompt.type_folder(path)),
            Message::WorktreeChecked { ask, result } => {
                if let Some(prompt) = self.create_prompt_mut().filter(|prompt| prompt.check == Read::Running(ask)) {
                    match result {
                        Some(Ok(faults)) => prompt.check = Read::Done(faults),
                        Some(Err(error)) => prompt.check = Read::Failed(error_message(&error)),
                        // A later check was asked for, whose answer is on its way.
                        None => {}
                    }
                }
                Task::none()
            }
            Message::WorktreeAddToSetToggled(value) => {
                if let Some(prompt) = self.create_prompt_mut() {
                    prompt.add_to_set = value;
                }
                Task::none()
            }
            Message::WorktreeOpenTabToggled(value) => {
                if let Some(prompt) = self.create_prompt_mut() {
                    prompt.open_tab = value;
                }
                Task::none()
            }
            Message::OpenHoldingWorktree(path) => {
                let Some(repository) = self.create_prompt().map(|prompt| prompt.repository.clone()) else {
                    return Task::none();
                };
                self.worktree_prompt = None;
                self.open_worktree_in(repository, path, true)
            }
            Message::WorktreeUpkeep { repository, path, upkeep } => self.run_upkeep(repository, path, upkeep),
            Message::WorktreeUpkept { session, path, upkeep, result } => {
                let failure = result.err().map(|error| error_message(&error));
                if self.parked_session_mut_for(&session).is_some() {
                    return self.land_parked(&session, failure).unwrap_or_else(Task::none);
                }
                self.worktree_busy = false;
                let done = failure.is_none();
                let reload = self.load_catalogue_for(&session);
                // Asked for from the dialog, the worktree it wanted is there now.
                let asked_by = self.create_prompt().map(|prompt| prompt.repository.clone());
                if let Some(repository) = asked_by.filter(|_| done && upkeep == Upkeep::CreateAgain) {
                    self.worktree_prompt = None;
                    return Task::batch([reload, self.open_made_worktree(repository, path)]);
                }
                let checked = self.check_new_worktree(false);
                self.error = failure;
                Task::batch([reload, checked])
            }
            Message::MissingWorktreesLoaded(session, missing) => {
                if self.session_mut_for(&session).is_some() {
                    self.missing_worktrees = missing;
                }
                Task::none()
            }
            Message::AskRemoveWorktree { path } => self.ask_remove_worktree(&path),
            Message::WorktreeForceToggled(value) => {
                if let Some(WorktreePrompt::Remove(prompt)) = &mut self.worktree_prompt {
                    prompt.agreed = value;
                }
                Task::none()
            }
            Message::WorktreeKeepBranchChanged(value) => {
                if let Some(WorktreePrompt::Remove(prompt)) = &mut self.worktree_prompt {
                    prompt.keep_on = value;
                }
                Task::none()
            }
            Message::WorktreeLossesRead { path, result } => {
                if let Some(WorktreePrompt::Remove(prompt)) = &mut self.worktree_prompt {
                    if same_path(&prompt.path, &path) && prompt.check == RemovalCheck::Reading {
                        match result {
                            Ok(losses) => prompt.show(losses),
                            Err(error) => prompt.check = RemovalCheck::Failed(error_message(&error)),
                        }
                    }
                }
                Task::none()
            }
            Message::ChooseWorktreeFolder => {
                let Some(prompt) = self.create_prompt() else {
                    return Task::none();
                };
                // The repository's worktrees folder, once there is one, else where it would be made.
                let beside = std::path::PathBuf::from(core_domain::worktrees_folder(&crate::session::shown_path(&prompt.repository)));
                let start = if beside.is_dir() { Some(beside.as_path()) } else { beside.parent() };
                Task::perform(
                    crate::jobs::choose_folder_in(
                        "Make the worktree's folder in",
                        start.map(|start| start.to_string_lossy().into_owned()),
                    ),
                    Message::WorktreeFolderChosen,
                )
            }
            Message::WorktreeFolderChosen(None) => Task::none(),
            Message::WorktreeFolderChosen(Some(folder)) => {
                self.change_new_worktree(false, |prompt| prompt.choose_parent(folder))
            }
            Message::ConfirmCreateWorktree => self.confirm_create_worktree(),
            Message::ConfirmRemoveWorktree => self.confirm_remove_worktree(),
            Message::CancelWorktree => {
                self.worktree_prompt = None;
                Task::none()
            }
            Message::ToggleFocusCurrentBranch => {
                let back = self.close_file_history();
                if let Some(session) = self.active_session_mut() {
                    session.focus_current_branch = !session.focus_current_branch;
                    session.branch_filter = None;
                }
                back
            }
            Message::OpenContextMenu { target } => {
                let (x, y) = crate::pointer::position();
                let asked = self.branch_page_question(&target);
                let page = if asked.is_some() { PageLink::Reading } else { PageLink::NotAsked };
                let tidy = match (&target, self.active_session()) {
                    (crate::context_menu::ContextTarget::Commit { id, .. }, Some(session)) => {
                        crate::tidy::reach(session.seen_head(), id, &session.state.commits)
                    }
                    _ => crate::tidy::TidyReach::default(),
                };
                self.context_menu = Some(crate::context_menu::ContextMenuState { target: target.clone(), x, y, page, tidy });
                let Some((repo, branch, is_remote)) = asked else {
                    return Task::none();
                };
                Task::perform(branch_page_in_background(repo, branch, is_remote), move |page| Message::BranchPageRead {
                    target: target.clone(),
                    page,
                })
            }
            Message::BranchPageRead { target, page } => {
                // The menu may have closed, or opened on something else, since it was asked.
                if let Some(menu) = self.context_menu.as_mut().filter(|menu| menu.target == target) {
                    menu.page = page.map_or(PageLink::Missing, PageLink::Found);
                }
                Task::none()
            }
            Message::CloseContextMenu => {
                self.context_menu = None;
                Task::none()
            }
            Message::TerminalDragMoved { y } => {
                // Sent only while the terminal edge is being dragged (see `subscription`).
                if let Some((start_y, start_height)) = self.terminal_drag {
                    // The edge is on top, so dragging up (smaller y) makes the terminal taller.
                    self.terminal_height = (start_height + (start_y - y))
                        .clamp(TERMINAL_MIN_HEIGHT, TERMINAL_MAX_HEIGHT);
                }
                Task::none()
            }
            Message::ContextMenuAction(kind) => {
                let target = self.context_menu.take().map(|menu| menu.target);
                let scoped = target.as_ref().and_then(|target| {
                    let session = self.active_session()?;
                    Some(crate::context_menu::scoped_to_filter(
                        kind.clone(),
                        target,
                        session.state.current_status.as_ref(),
                        &session.change_filter,
                    ))
                });
                // None from the scoping: the filter leaves nothing for a folder action.
                let kind = match scoped {
                    Some(Some(scoped)) => scoped,
                    Some(None) => return Task::none(),
                    None => kind,
                };
                match kind {
                    crate::context_menu::ContextActionKind::OpenAsWorktree(branch) => {
                        self.ask_create_worktree(None, None, Some(branch))
                    }
                    crate::context_menu::ContextActionKind::DetachHead { commit_id } => {
                        self.update(Message::AskDetachHead { commit_id })
                    }
                    crate::context_menu::ContextActionKind::StageChange { path, unstage } => {
                        if unstage {
                            self.update(Message::EditWorktree(WorktreeEdit::Unstage(vec![path])))
                        } else {
                            self.update(Message::EditWorktree(WorktreeEdit::Stage(vec![path])))
                        }
                    }
                    crate::context_menu::ContextActionKind::DiscardChange {
                        path,
                        place,
                        is_dir,
                    } => self.ask_discard_change(path, place, is_dir),
                    crate::context_menu::ContextActionKind::IgnoreChange { path, is_dir } => {
                        self.run_ignore_change(path, is_dir)
                    }
                    crate::context_menu::ContextActionKind::StashChange { path } => {
                        self.update(Message::AskStash(vec![path]))
                    }
                    crate::context_menu::ContextActionKind::OpenInOs { path, is_dir } => {
                        self.open_change_in_os(&path, is_dir);
                        Task::none()
                    }
                    other => self.run_object_action(other),
                }
            }
            Message::AskDetachHead { commit_id } => self.ask_detach_head(commit_id),
            Message::ConfirmDetachHead => self.run_detach_head(),
            Message::CancelDetach => {
                self.confirm_detach = None;
                Task::none()
            }
            Message::IconTipEnter { key, title } => {
                self.tip_hover = Some((key, title, std::time::Instant::now()));
                self.tip_ready_key = None;
                Task::none()
            }
            Message::IconTipLeave { key } => {
                if self
                    .tip_hover
                    .as_ref()
                    .is_some_and(|(hover_key, _, _)| hover_key == &key)
                {
                    self.tip_hover = None;
                    self.tip_ready_key = None;
                }
                Task::none()
            }
            Message::IconTipTick => {
                if let Some((key, _, started)) = &self.tip_hover {
                    if started.elapsed() >= std::time::Duration::from_secs(2) {
                        self.tip_ready_key = Some(key.clone());
                    }
                }
                Task::none()
            }
            Message::WorktreeCreated { session, repository, path, set, open_tab, result } => {
                let mut filed = None;
                if let (Ok(_), Some(set)) = (&result, set) {
                    let item = core_domain::WorkingSetItem::new(&repository, &path);
                    if self.settings.sidebar.add_to_set(set, item) {
                        filed = Some(self.persist_settings(self.settings.clone()));
                    }
                }
                let (made, words) = match &result {
                    Ok(None) => (true, None),
                    Ok(Some(warning)) => {
                        (true, Some(format!("The worktree is ready, but a hook of the repository failed: {warning}")))
                    }
                    Err(error) => (false, Some(error_message(error))),
                };
                // Left running when its repository was parked: the dialog and the busy flag on
                // screen are the open repository's, so only the error line may change.
                if self.parked_session_mut_for(&session).is_some() {
                    let landed = self.land_parked(&session, words).unwrap_or_else(Task::none);
                    return with_first(filed, landed);
                }
                self.worktree_busy = false;
                self.error = words;
                if !made {
                    // The prompt stays open with git's message, and says what is in the way now.
                    return self.check_new_worktree(false);
                }
                self.worktree_prompt = None;
                let mut next = vec![with_first(filed, self.load_catalogue_for(&session))];
                // Open the new tab only when the session that asked is still here: otherwise
                // another repository is on screen, and it is not pulled back.
                if open_tab && self.sessions.iter().any(|open| open.id == session.id) {
                    next.push(self.open_made_worktree(repository, path));
                }
                Task::batch(next)
            }
            Message::WorktreeRemoved {
                session,
                path,
                result,
            } => {
                let gone = matches!(result, Ok(RemovalOutcome::Removed | RemovalOutcome::FolderLeft));
                let unfiled = (gone && self.settings.sidebar.drop_worktree(&path))
                    .then(|| self.persist_settings(self.settings.clone()));
                if self.parked_session_mut_for(&session).is_some() {
                    if gone {
                        self.drop_parked_tabs_at(&session, &path);
                    }
                    let failure = match result {
                        Ok(RemovalOutcome::Removed) => None,
                        Ok(RemovalOutcome::FolderLeft) => Some(format!("{path}: {FOLDER_LEFT}")),
                        Ok(RemovalOutcome::Changed(_)) => Some(WORKTREE_CHANGED.to_string()),
                        Err(error) => Some(error_message(&error)),
                    };
                    let landed = self.land_parked(&session, failure).unwrap_or_else(Task::none);
                    return with_first(unfiled, landed);
                }
                self.worktree_busy = false;
                match result {
                    Ok(RemovalOutcome::Removed) => {
                        self.worktree_prompt = None;
                        self.drop_sessions_at(&path);
                        with_first(unfiled, self.load_catalogue_for(&session))
                    }
                    Ok(RemovalOutcome::FolderLeft) => {
                        // Dropping a tab closes the dialog, so it is put back to offer the rest.
                        let prompt = self.worktree_prompt.take();
                        self.drop_sessions_at(&path);
                        if let Some(WorktreePrompt::Remove(mut prompt)) = prompt {
                            prompt.check = RemovalCheck::FolderLeft;
                            self.worktree_prompt = Some(WorktreePrompt::Remove(prompt));
                        }
                        with_first(unfiled, self.load_catalogue_for(&session))
                    }
                    Ok(RemovalOutcome::Changed(losses)) => {
                        if let Some(WorktreePrompt::Remove(prompt)) = &mut self.worktree_prompt {
                            prompt.show(losses);
                        }
                        self.error = Some(WORKTREE_CHANGED.to_string());
                        Task::none()
                    }
                    // Stay open, with git's message.
                    Err(error) => {
                        self.error = Some(error_message(&error));
                        Task::none()
                    }
                }
            }
        }
    }

    /// Close every modal that belongs to the window rather than a tab.
    pub(crate) fn close_prompts(&mut self) {
        self.ref_prompt = None;
        self.tidy = None;
        self.context_menu = None;
        self.confirm_detach = None;
        self.confirm_discard = None;
        self.confirm_drop = None;
        self.branch_prompt = None;
        self.history_prompt = None;
        self.worktree_prompt = None;
    }

    /// Drop the session at `index`. A no-op when it is the last one, so a tab always remains.
    /// The active index follows: a closed active tab hands over to the main worktree's tab
    /// when it is open, otherwise to its neighbour.
    fn drop_session(&mut self, index: usize) {
        if index >= self.sessions.len() || self.sessions.len() <= 1 {
            return;
        }
        let was_active = index == self.active;
        let closed = self.sessions.remove(index);
        // A closed tab's refresh never lands: nothing is left to check.
        if self.warm_check.as_ref().is_some_and(|(_, id)| *id == closed.id) {
            self.warm_check = None;
        }
        if was_active {
            self.active = self.successor_of_closed(index);
            self.reset_transient_ui();
        } else if index < self.active {
            self.active -= 1;
        }
    }

    /// The index to focus after the session at `closed` left the list.
    fn successor_of_closed(&self, closed: usize) -> usize {
        let main = self
            .worktree_catalogue
            .iter()
            .find(|entry| entry.is_main)
            .and_then(|entry| {
                self.sessions
                    .iter()
                    .position(|session| same_path(&session.path, &entry.path))
            });
        main.unwrap_or_else(|| closed.min(self.sessions.len() - 1))
    }

    /// Drop every session that opened `path`. Removing the last one leaves the welcome screen.
    fn drop_sessions_at(&mut self, path: &str) {
        while let Some(index) = self
            .sessions
            .iter()
            .position(|session| same_path(&session.path, path))
        {
            if self.sessions.len() == 1 {
                self.sessions.clear();
                self.active = 0;
                self.warm_check = None;
                self.worktree_catalogue.clear();
                self.reset_transient_ui();
                return;
            }
            self.drop_session(index);
        }
    }

    /// The worktree at `path` was removed while the repository of `key`'s tab was parked: its
    /// tabs go, but the repository keeps one.
    fn drop_parked_tabs_at(&mut self, key: &SessionKey, path: &str) {
        let Some(entry) = self.parked.iter_mut().find(|entry| entry.sessions.iter().any(|session| session.id == key.id)) else {
            return;
        };
        let front = entry.sessions.get(entry.active).map(|session| session.id);
        while entry.sessions.len() > 1 {
            let Some(index) = entry.sessions.iter().position(|session| same_path(&session.path, path)) else {
                break;
            };
            entry.sessions.remove(index);
        }
        entry.active = entry
            .sessions
            .iter()
            .position(|session| Some(session.id) == front)
            .unwrap_or_default();
    }

    /// Whether a drag may reorder `list` now. Sorted A–Z, a list has no order of its own to
    /// change; a filtered Repositories list would drop the row where the user cannot see.
    pub(crate) fn can_drag(&self, list: crate::sidebar::ListId) -> bool {
        use core_domain::ListSort::Manual;
        use crate::sidebar::ListId;
        match list {
            ListId::Repositories => {
                self.settings.sidebar.repository_sort == Manual && self.repository_filter.is_empty()
            }
            ListId::Pinned => true,
            ListId::Worktrees => self.settings.sidebar.worktree_sort == Manual,
            // The Manual / A–Z choice is the Repositories list's, shared by All and every workspace.
            ListId::Set(_) => {
                self.settings.sidebar.repository_sort == Manual && self.repository_filter.is_empty()
            }
        }
    }

    /// Whether `over` is in another group than the row `drag` holds: another group of the
    /// Repositories list, or of the picked workspace's rows, while it is in groups (a kind, or one organisation of a split kind), or
    /// another group of the strip (the pinned row is a place of its own) for a tab held there. Any
    /// other list, or no groups, has no such thing.
    fn in_another_group(&self, drag: &crate::sidebar::ListDrag, over: &str) -> bool {
        use crate::sidebar::{ListClick, ListId};
        if matches!(drag.click, ListClick::SelectTab | ListClick::OpenRowTab) {
            let strip = &self.sidebar.strip;
            return match (strip.place_of(&drag.item), strip.place_of(over)) {
                (Some(held), Some(over)) => held != over,
                _ => false,
            };
        }
        if !matches!(drag.list, ListId::Repositories | ListId::Set(_)) || self.sidebar.kind_groups.is_empty() {
            return false;
        }
        match (self.repository_group(&drag.item), self.repository_group(over)) {
            (Some(held), Some(over)) => held != over,
            _ => false,
        }
    }

    /// The group the Repositories or workspace row on `path` is drawn in: the rows' range.
    fn repository_group(&self, path: &str) -> Option<std::ops::Range<usize>> {
        let at = self.sidebar.repositories.iter().position(|row| core_domain::same_repository_path(&row.path, path))?;
        self.sidebar.kind_groups.iter().find(|group| group.rows.contains(&at)).map(|group| group.rows.clone())
    }

    /// The row a menu's step or move to the top would put the Repositories row `item` before or after,
    /// among the rows of its own group. `None` when it is as far as it goes in its group.
    fn kind_neighbour(&self, item: &str, to: core_domain::ListMove) -> Option<String> {
        let group = self.repository_group(item)?;
        let mut mates = self.sidebar.repositories[group].iter();
        let place = mates.clone().position(|row| core_domain::same_repository_path(&row.path, item))?;
        let target = match to {
            core_domain::ListMove::Up => place.checked_sub(1)?,
            core_domain::ListMove::Down => place + 1,
            core_domain::ListMove::Top if place > 0 => 0,
            core_domain::ListMove::Top => return None,
        };
        mates.nth(target).map(|row| row.path.clone())
    }

    /// Move a workspace's row as a menu says, in the list as it is drawn: among its repository's
    /// rows, and past the end of them with its whole repository, never out of its kind's group. To
    /// the top is to the top of its repository's rows, and that repository's to the top.
    fn step_in_set(&mut self, set: u32, item: &str, to: core_domain::ListMove) -> bool {
        use core_domain::{same_repository_path, ListMove};
        let rows = &self.sidebar.repositories;
        let Some(at) = rows.iter().position(|row| same_repository_path(&row.path, item)) else {
            return false;
        };
        let mates = self.repository_group(item).unwrap_or(0..rows.len());
        let own = |other: &usize| same_repository_path(&rows[*other].repository, &rows[at].repository);
        let onto: Vec<usize> = match to {
            ListMove::Up => at.checked_sub(1).filter(|above| mates.contains(above)).into_iter().collect(),
            ListMove::Down => Some(at + 1).filter(|below| mates.contains(below)).into_iter().collect(),
            ListMove::Top => {
                let first_own = mates.clone().find(own).filter(|first| *first != at);
                first_own.into_iter().chain(Some(mates.start).filter(|first| !own(first))).collect()
            }
        };
        let onto: Vec<String> = onto.into_iter().map(|place| rows[place].path.clone()).collect();
        // Every move is made, so this is no `any`, which would stop at the first: to the top can take two.
        let mut moved = false;
        for onto in &onto {
            moved |= self.settings.sidebar.move_in_set(set, item, onto);
        }
        moved
    }

    /// Let go of a held row. Over another row of its own list, it takes that row's place and the
    /// new order is saved once. Never moved off its own row, it was a click: what a click on that
    /// kind of row does. A row the list no longer has (reloaded or forgotten mid-drag) moves
    /// nothing, because the drop looks `over` up in the item's own list only.
    fn drop_list(&mut self, drag: crate::sidebar::ListDrag) -> Task<Message> {
        use crate::sidebar::{ListClick, ListId};
        if !drag.moved {
            return match drag.click {
                ListClick::OpenRepository => {
                    if self.is_current_repository(&drag.item) || self.opening {
                        Task::none()
                    } else {
                        self.update(Message::OpenRepository(drag.item))
                    }
                }
                // Task 8 gives this row its own message.
                ListClick::OpenWorktree { repository } => {
                    self.update(Message::SidebarWorktreeClicked { repository, path: drag.item })
                }
                ListClick::SelectTab => {
                    match self.sessions.iter().position(|session| same_path(&session.path, &drag.item)) {
                        Some(index) => self.update(Message::SelectWorktreeTab(index)),
                        None => Task::none(),
                    }
                }
                ListClick::InspectWorktree => self.update(Message::WorktreeClicked(drag.item)),
                ListClick::OpenSetRow | ListClick::OpenRowTab => self.update(Message::SetRowClicked { folder: drag.item }),
            };
        }
        let Some(onto) = drag.over else {
            return Task::none();
        };
        let changed = match drag.list {
            ListId::Repositories => self.settings.move_repository(&drag.item, &onto),
            ListId::Pinned => self.settings.sidebar.move_pin(&drag.item, &onto),
            ListId::Worktrees => {
                let Some(root) = self.repository_root() else {
                    return Task::none();
                };
                let moved = self.settings.sidebar.move_worktree(&root, &self.worktree_catalogue, &drag.item, &onto);
                if moved {
                    self.arrange_worktrees();
                }
                moved
            }
            ListId::Set(set) => self.settings.sidebar.move_in_set(set, &drag.item, &onto),
        };
        if changed {
            self.persist_settings(self.settings.clone())
        } else {
            Task::none()
        }
    }

    /// Take a repository off the Repositories list, with its order, hidden marks and pins, and
    /// save. The folder is left alone.
    fn forget_repository(&mut self, path: &str) -> Task<Message> {
        // Its kept tabs go too: coming back to it is a full open again.
        let key = core_domain::repository_key(path);
        self.parked.retain(|entry| entry.key != key);
        if self.settings.forget_recent(path) {
            self.persist_settings(self.settings.clone())
        } else {
            Task::none()
        }
    }

    /// Open a workspace dialog, with the keys in its name field.
    fn open_set_prompt(&mut self, prompt: SetPrompt) -> Task<Message> {
        self.set_prompt = Some(prompt);
        self.set_prompt_fault = None;
        self.focus_set_prompt()
    }

    /// The keys to the open workspace dialog's name field, when it has one.
    fn focus_set_prompt(&self) -> Task<Message> {
        if self.set_prompt.as_ref().is_some_and(SetPrompt::has_field) {
            iced::widget::text_input::focus(iced::widget::text_input::Id::new(SET_NAME_ID))
        } else {
            Task::none()
        }
    }

    /// Delete a workspace and save. The repositories, worktrees, tabs and pins are left alone;
    /// when it was picked, All is.
    fn delete_working_set(&mut self, id: u32) -> Task<Message> {
        if self.settings.sidebar.delete_set(id) {
            self.persist_settings(self.settings.clone())
        } else {
            Task::none()
        }
    }

    /// What the workspace dialog's main button does. A refused name keeps the dialog open and
    /// says why; a dialog about a workspace that has gone is dropped.
    fn submit_set_prompt(&mut self) -> Task<Message> {
        let Some(prompt) = self.set_prompt.clone() else {
            return Task::none();
        };
        let sidebar = &mut self.settings.sidebar;
        let changed = match prompt {
            SetPrompt::Edit { id: None, name, colour, icon, filing } => match sidebar.create_set(&name, colour, icon) {
                Err(fault) => {
                    self.set_prompt_fault = Some(fault);
                    return Task::none();
                }
                Ok(made) => {
                    if let Some(item) = filing {
                        // Filing a row away, not going there: nothing is picked or opened.
                        sidebar.add_to_set(made, item);
                    } else {
                        self.note_last_in_front();
                        self.settings.sidebar.pick_set(Some(made));
                        self.repository_filter.clear();
                    }
                    true
                }
            },
            SetPrompt::Edit { id: Some(id), name, colour, icon, .. } => {
                if sidebar.set(id).is_none() {
                    false
                } else {
                    match sidebar.edit_set(id, &name, colour, icon) {
                        Err(fault) => {
                            self.set_prompt_fault = Some(fault);
                            return Task::none();
                        }
                        Ok(changed) => changed,
                    }
                }
            }
            SetPrompt::RenameRow { set, folder, name } => sidebar.name_in_set(set, &folder, &name),
            SetPrompt::Delete { id } => sidebar.delete_set(id),
        };
        self.set_prompt = None;
        self.set_prompt_fault = None;
        if changed {
            self.persist_settings(self.settings.clone())
        } else {
            Task::none()
        }
    }

    /// Remember, in the picked workspace, the row the window is on, so a later pick of it comes
    /// back there. Not while a repository opens or the tabs are being put back: a tab shown for a
    /// moment on the way is not where he was. Saves nothing itself: the settings go out with the
    /// next save, and `last` is drawn nowhere.
    fn note_last_in_front(&mut self) {
        if self.tab_restore != TabRestore::Done || self.opening {
            return;
        }
        let Some(set) = self.settings.sidebar.picked_set() else {
            return;
        };
        let front = self.sessions.get(self.active).map(|session| session.path.as_str());
        let Some(folder) = set.outlined(front).map(|item| item.folder().to_string()) else {
            return;
        };
        let id = set.id;
        self.settings.sidebar.note_last(id, &folder);
    }

    /// Pick a workspace, or All with `None`: saved, the filter cleared, and the row that was last in
    /// front there opened as a click on it would, unless a row of it is in front already. Ignored
    /// while a repository opens, so two presses in a row leave nothing half done.
    fn pick_working_set(&mut self, id: Option<u32>) -> Task<Message> {
        if self.opening || id.is_some_and(|id| self.settings.sidebar.set(id).is_none()) {
            return Task::none();
        }
        // Where he was in the workspace he leaves, before the choice moves on.
        self.note_last_in_front();
        self.settings.sidebar.pick_set(id);
        self.repository_filter.clear();
        // The rows of the picked workspace, to tell which of them is missing.
        self.rebuild_sidebar();
        let saved = self.persist_settings(self.settings.clone());
        let to_open = self.settings.sidebar.picked_set().and_then(|set| {
            let front = self.sessions.get(self.active).map(|session| session.path.as_str());
            Some((set.id, set.to_open(front)?.folder().to_string()))
        });
        match to_open {
            // The app's choice of row, not his press: its tab is not marked as his.
            Some((set, folder)) => Task::batch([saved, self.open_set_row(set, &folder, false)]),
            None => saved,
        }
    }

    /// Open the row of workspace `set` whose folder is `folder`, as a click on it does: that
    /// folder's own tab comes forward, and a row of another repository opens the repository with
    /// that tab in front. A whole-repository row always means its own folder. Nothing for the
    /// outlined row and for a missing one. `by_hand` for his press, not for a pick's own choice.
    fn open_set_row(&mut self, set: u32, folder: &str, by_hand: bool) -> Task<Message> {
        let Some(row) = self.sidebar.repositories.iter().find(|row| core_domain::same_repository_path(&row.path, folder))
        else {
            return Task::none();
        };
        if row.current || row.missing || self.settings.sidebar.set(set).and_then(|set| set.item(folder)).is_none() {
            return Task::none();
        }
        let repository = row.repository.clone();
        self.open_worktree_in(repository, folder.to_string(), by_hand)
    }

    /// Bring forward the tab on `path` of `repository`: the open repository's comes forward or
    /// opens; another repository opens with that tab in front. `by_hand` when he pressed for it (a
    /// pin, a row, a row's tab), so the tab is marked his; not when the app chose it.
    fn open_worktree_in(&mut self, repository: String, path: String, by_hand: bool) -> Task<Message> {
        if self.is_current_repository(&repository) {
            // A worktree git no longer lists has no tab to open.
            if !self.worktree_catalogue.iter().any(|entry| same_path(&entry.path, &path)) {
                return Task::none();
            }
            return self.open_worktree_tab(path, by_hand);
        }
        if self.opening {
            return Task::none();
        }
        self.front_after_open = Some((repository.clone(), path, by_hand));
        let opening = self.update(Message::OpenRepository(repository));
        if !self.opening {
            // The open never started (an empty folder): nothing may stay pending.
            self.front_after_open = None;
        }
        opening
    }

    /// Whether the repositories take the room a folded Worktrees section leaves. A long list
    /// then grows and moves the Worktrees header down, so this waits until the pointer is off
    /// that header: a second press in the same place must unfold the section, not open the
    /// repository that slid under the pointer.
    pub(crate) fn worktrees_make_room(&self) -> bool {
        self.worktrees_room_held.unwrap_or(self.settings.sidebar.folds.worktrees_folded)
    }

    /// The pointer is on the Worktrees header after a press there, and the layout is held.
    pub(crate) fn worktrees_header_held(&self) -> bool {
        self.worktrees_room_held.is_some()
    }

    /// The Forget question's title and body, while one is asked.
    pub(crate) fn forget_prompt(&self) -> Option<(String, String)> {
        let path = self.confirm_forget.as_deref()?;
        let arranged = self.settings.sidebar.arranged_summary(path)?;
        Some(crate::sidebar::forget_question(core_domain::folder_name(path), arranged))
    }

    /// Run a pin, unpin, hide or show chosen from a menu. The rules change settings only; the
    /// lists and the tabs are put back in order, and the settings saved when something changed.
    fn edit_pins_and_hidden(&mut self, kind: crate::context_menu::ContextActionKind) -> Task<Message> {
        use crate::context_menu::ContextActionKind as Kind;
        let open = self.repository_root();
        let sidebar = &mut self.settings.sidebar;
        let changed = match kind {
            Kind::PinWorktree { repository, path } => sidebar.pin(&repository, &path),
            Kind::UnpinWorktree { path } => sidebar.unpin(&path),
            Kind::HideWorktree { path } => open.is_some_and(|root| sidebar.hide(&root, &path)),
            Kind::ShowWorktree { path } => open.is_some_and(|root| sidebar.show(&root, &path)),
            _ => false,
        };
        self.arrange_worktrees();
        if changed {
            self.persist_settings(self.settings.clone())
        } else {
            Task::none()
        }
    }

    /// A menu's one step, or move to the top. Does nothing while the list is sorted A–Z. A filter
    /// typed in the Repositories box does not stop it: the filter rule exists because a drag in a
    /// filtered list lands where the user cannot see, which a step does not suffer from.
    fn move_listed(&mut self, list: crate::sidebar::ListId, item: &str, to: core_domain::ListMove) -> Task<Message> {
        use crate::sidebar::ListId;
        let sorted = |sort: core_domain::ListSort| sort != core_domain::ListSort::Manual;
        let changed = match list {
            // In groups a step is among the kind's own rows: one step in the saved order could be
            // past a row of another kind, which looks like nothing happening.
            ListId::Repositories if !self.sidebar.kind_groups.is_empty() => {
                !sorted(self.settings.sidebar.repository_sort)
                    && self.kind_neighbour(item, to).is_some_and(|onto| self.settings.move_repository(item, &onto))
            }
            ListId::Repositories => {
                !sorted(self.settings.sidebar.repository_sort) && self.settings.move_repository_to(item, to)
            }
            ListId::Pinned => self.settings.sidebar.move_pin_to(item, to),
            ListId::Worktrees => {
                let Some(root) = self.repository_root() else {
                    return Task::none();
                };
                let moved = !sorted(self.settings.sidebar.worktree_sort)
                    && self.settings.sidebar.move_worktree_to(&root, &self.worktree_catalogue, item, to);
                if moved {
                    self.arrange_worktrees();
                }
                moved
            }
            ListId::Set(set) => !sorted(self.settings.sidebar.repository_sort) && self.step_in_set(set, item, to),
        };
        if changed {
            self.persist_settings(self.settings.clone())
        } else {
            Task::none()
        }
    }

    /// Reload the catalogue through the active session.
    fn load_catalogue(&mut self) -> Task<Message> {
        let Some(key) = self.active_session().map(WorktreeSession::key) else {
            return Task::none();
        };
        self.load_catalogue_for(&key)
    }

    /// Read, off the window's thread, the branch, worktrees and top-level names of every listed
    /// repository, the open one too; one [`Message::SidebarGlanced`] answers.
    /// Only one runs at a time: one asked for meanwhile is remembered and started on the answer.
    fn glance_sidebar(&mut self) -> Task<Message> {
        if self.glance_in_flight {
            self.glance_again = true;
            return Task::none();
        }
        // Every listed repository, the open one too: its row still draws its branch and count from
        // what is loaded (`sidebar::folder_facts`), and only its top-level names come from the read.
        let targets: Vec<String> = self.settings.recent_repositories.clone();
        if targets.is_empty() {
            return Task::none();
        }
        self.glance_in_flight = true;
        Task::perform(glance_in_background(Arc::clone(&self.glancer), targets), Message::SidebarGlanced)
    }

    /// Reload the catalogue through the session at `path`. An unknown path is dropped.
    fn load_catalogue_for(&mut self, key: &SessionKey) -> Task<Message> {
        let Some(session) = self.session_mut_for(key) else {
            return Task::none();
        };
        let repo = session.adapter.clone();
        let key = session.key();
        let missing_key = key.clone();
        Task::batch([
            Task::perform(missing_worktrees_in_background(repo.clone()), move |missing| {
                Message::MissingWorktreesLoaded(missing_key.clone(), missing)
            }),
            Task::perform(worktrees_in_background(repo), move |result| Message::WorktreesLoaded(key.clone(), result)),
        ])
    }

    /// Focus the tab for `path`, or build an adapter for it off-thread. `by_hand` when he asked
    /// for it (the Explorer, `+`, Ctrl+P, a menu, a pin or a row, a new worktree): the tab is
    /// marked so, and shows in every workspace from then on. Never when the app puts tabs back.
    fn open_worktree_tab(&mut self, path: String, by_hand: bool) -> Task<Message> {
        self.tab_picker_open = false;
        if let Some(index) = self
            .sessions
            .iter()
            .position(|session| same_path(&session.path, &path))
        {
            self.sessions[index].opened_by_hand |= by_hand;
            self.activate(index);
            return Task::none();
        }
        if self.sessions.is_empty() || self.worktree_opening.is_some() || path.trim().is_empty() {
            return Task::none();
        }
        self.worktree_opening = Some(path.clone());
        self.worktree_opening_by_hand = by_hand;
        self.error = None;
        let open = Arc::clone(&self.open_worktree);
        Task::perform(
            open_worktree_in_background(open, path),
            |(path, result)| Message::WorktreeOpened(path, result.map(OpenedRepository)),
        )
    }

    /// Ask for a probe pass. While the window is held (a repository opening, tabs being put
    /// back, the front tab loading) the pass waits, and [`Self::update`] starts it once the
    /// window is free.
    fn probe_unopened_worktrees(&mut self) -> Task<Message> {
        if self.holding_label().is_some() {
            self.probes_pending = true;
            return Task::none();
        }
        self.start_probes()
    }

    /// Drop the probes of worktrees that left the catalogue or gained a tab, then read the
    /// inspected worktree when it has no tab and its probe wants a read (new, stale, or old).
    ///
    /// Only the inspected worktree is ever shown from a probe (its WIP row and the
    /// Inspector), so no other is read: a repository with fifty worktrees reads none of them
    /// until one is clicked. Probes of worktrees inspected earlier stay as a cache.
    fn start_probes(&mut self) -> Task<Message> {
        self.probes_pending = false;
        let unopened: Vec<String> = self
            .worktree_catalogue
            .iter()
            .filter(|entry| !self.sessions.iter().any(|session| same_path(&session.path, &entry.path)))
            .map(|entry| entry.path.clone())
            .collect();
        self.worktree_probes
            .retain(|probe| unopened.iter().any(|path| same_path(path, &probe.path)));
        let Some(path) = self
            .inspected_path()
            .filter(|inspected| unopened.iter().any(|path| same_path(path, inspected)))
            .map(str::to_string)
        else {
            return Task::none();
        };
        let index = match self.worktree_probes.iter().position(|probe| same_path(&probe.path, &path)) {
            Some(index) => index,
            None => {
                self.worktree_probes.push(WorktreeProbe::unread(path.clone()));
                self.worktree_probes.len() - 1
            }
        };
        if !self.worktree_probes[index].wants_read(std::time::Instant::now()) {
            return Task::none();
        }
        self.probe_generation += 1;
        let generation = self.probe_generation;
        // Keep the last status on screen until the new read lands.
        let probe = &mut self.worktree_probes[index];
        probe.generation = generation;
        probe.reading = true;
        probe.stale = false;
        // The Inspector waits on a first read; a re-read only refreshes what it already shows.
        let kind = if probe.read_at.is_none() { ReadKind::Foreground } else { ReadKind::Background };
        crate::perf::mark("probe-pass", format_args!("{kind:?} {path}"));
        let open = Arc::clone(&self.open_worktree);
        Task::perform(
            probe_worktree_in_background(open, path, generation, kind),
            |(path, generation, result)| Message::WorktreeProbed(path, generation, result),
        )
    }

    /// Have the next probe pass read every worktree again, even those with a read running.
    fn mark_probes_stale(&mut self) {
        for probe in &mut self.worktree_probes {
            probe.stale = true;
        }
    }

    /// Store a probe's result unless a newer read was started or the worktree has gone. When
    /// the worktree is still inspected and this read settles what the Inspector shows (its
    /// first read, or one that turns it clean or dirty), inspect it again: a clean worktree
    /// then shows its branch tip, a dirty one its changes.
    fn worktree_probed(
        &mut self,
        path: String,
        generation: u64,
        result: Result<core_domain::RepoStatus, DomainError>,
    ) -> Task<Message> {
        let Some(probe) = self
            .worktree_probes
            .iter_mut()
            .find(|probe| same_path(&probe.path, &path) && probe.generation == generation)
        else {
            return Task::none();
        };
        let first = probe.read_at.is_none();
        let was_dirty = probe.status.as_ref().map(crate::wip::is_dirty);
        probe.reading = false;
        probe.read_at = Some(std::time::Instant::now());
        match result {
            Ok(status) => {
                probe.status = Some(status);
                probe.error = None;
            }
            // A worktree removed on disk, or one git can no longer read: no row, no panic.
            Err(error) => {
                probe.status = None;
                probe.error = Some(error_message(&error));
            }
        }
        let settled = first || probe.status.as_ref().map(crate::wip::is_dirty) != was_dirty;
        let inspected = self.inspected_path().is_some_and(|inspected| same_path(inspected, &path));
        if settled && inspected {
            return self.inspect_worktree(path);
        }
        Task::none()
    }

    /// The worktree's status has not been read yet, so the Inspector says so instead of
    /// guessing clean: a tab not loaded yet, or one whose first status is on its way, or a
    /// worktree without a tab whose probe has not landed.
    pub(crate) fn worktree_status_unread(&self, path: &str) -> bool {
        if let Some(session) = self.sessions.iter().find(|session| same_path(&session.path, path)) {
            return session.load_on_show
                || (session.changes_pending && session.state.current_status.is_none());
        }
        self.worktree_probes
            .iter()
            .find(|probe| same_path(&probe.path, path))
            .is_none_or(|probe| probe.read_at.is_none())
    }

    /// Status of a worktree from its tab, else from its probe.
    pub(crate) fn worktree_status(&self, path: &str) -> Option<&core_domain::RepoStatus> {
        match self.sessions.iter().find(|session| same_path(&session.path, path)) {
            Some(session) => session.state.current_status.as_ref(),
            None => self
                .worktree_probes
                .iter()
                .find(|probe| same_path(&probe.path, path))
                .and_then(|probe| probe.status.as_ref()),
        }
    }

    /// Branch checked out at `path`: its tab's HEAD branch, else the catalogue's entry.
    /// `None` when detached.
    pub(crate) fn worktree_branch(&self, path: &str) -> Option<String> {
        self.sessions
            .iter()
            .find(|session| same_path(&session.path, path))
            .and_then(|session| {
                session
                    .state
                    .branches
                    .iter()
                    .find(|branch| branch.is_head && !branch.is_remote)
                    .map(|branch| branch.name.clone())
            })
            .or_else(|| {
                self.worktree_catalogue
                    .iter()
                    .find(|entry| same_path(&entry.path, path))
                    .map(|entry| entry.branch.clone())
            })
            .filter(|name| !name.is_empty())
    }

    /// Commit at `path`'s HEAD: its status when read, else its branch tip in the active tab.
    pub(crate) fn worktree_tip(&self, path: &str) -> Option<String> {
        self.worktree_status(path)
            .and_then(|status| status.head_commit_id.clone())
            .or_else(|| {
                let branch = self.worktree_branch(path)?;
                self.active_session()?
                    .local_branch(&branch)
                    .map(|branch| branch.tip.clone())
            })
    }

    /// Every worktree path the window knows, for folder labels: the catalogue, then any tab
    /// it does not list.
    fn known_worktree_paths(&self) -> Vec<&str> {
        let mut paths: Vec<&str> =
            self.worktree_catalogue.iter().map(|entry| entry.path.as_str()).collect();
        for session in &self.sessions {
            if !paths.iter().any(|path| same_path(path, &session.path)) {
                paths.push(session.path.as_str());
            }
        }
        paths
    }

    /// Folder name of a worktree, told apart from its namesakes by parent folders.
    pub(crate) fn worktree_folder(&self, path: &str) -> String {
        crate::wip::folder_label(&self.known_worktree_paths(), path)
    }

    /// "WIP · branch · folder" for a worktree.
    pub(crate) fn worktree_label(&self, path: &str) -> String {
        crate::wip::wip_label(self.worktree_branch(path).as_deref(), &self.worktree_folder(path))
    }

    /// Working changes rows: the active worktree's, plus the one being inspected, when dirty.
    /// Every other worktree is listed in the Explorer; giving each a graph row buried the
    /// history under a screenful of WIP rows.
    pub(crate) fn wip_rows(&self) -> Vec<WipRow> {
        let inspected = self.inspected_path().map(str::to_string);
        let active_path = self.active_session().map(|session| session.path.clone());
        self.all_wip_rows()
            .into_iter()
            .filter(|row| {
                row.active
                    || active_path.as_deref().is_some_and(|path| same_path(path, &row.path))
                    || inspected.as_deref().is_some_and(|path| same_path(path, &row.path))
            })
            .collect()
    }

    /// Every dirty worktree's row: open tabs in tab order, then worktrees without a tab.
    pub(crate) fn all_wip_rows(&self) -> Vec<WipRow> {
        let inspected = self.inspected_path();
        let mut paths: Vec<(String, Option<usize>)> = self
            .sessions
            .iter()
            .enumerate()
            .map(|(index, session)| (session.path.clone(), Some(index)))
            .collect();
        for probe in &self.worktree_probes {
            if !paths.iter().any(|(path, _)| same_path(path, &probe.path)) {
                paths.push((probe.path.clone(), None));
            }
        }
        paths
            .into_iter()
            .filter_map(|(path, session)| {
                let status = self.worktree_status(&path)?;
                if !crate::wip::is_dirty(status) {
                    return None;
                }
                let active = session == Some(self.active);
                let head = status.head_commit_id.as_deref().map(|id| {
                    let subject = self
                        .active_session()
                        .and_then(|tab| tab.state.commits.iter().find(|commit| commit.id == id))
                        .and_then(|commit| commit.message.lines().next())
                        .unwrap_or_default();
                    (id, subject)
                });
                let branch = self.worktree_branch(&path);
                Some(WipRow {
                    label: self.worktree_label(&path),
                    tooltip: crate::wip::wip_tooltip(&path, branch.as_deref(), head, active),
                    changes: crate::wip::change_count(status),
                    inspected: inspected.is_some_and(|target| same_path(target, &path)),
                    active,
                    session,
                    path,
                })
            })
            .collect()
    }

    /// Show `path` in the Inspector without moving `active`, the terminal or the mutation
    /// target: its changes when dirty, else its branch tip. The active tab's own row shows
    /// its working tree, as before.
    fn inspect_worktree(&mut self, path: String) -> Task<Message> {
        self.tab_picker_open = false;
        let Some(active) = self.active_session() else {
            return Task::none();
        };
        if same_path(&active.path, &path) {
            return self.update(Message::ShowWorkingTree);
        }
        let session = self
            .sessions
            .iter()
            .find(|session| same_path(&session.path, &path))
            .map(|session| session.id);
        let catalogued = self.worktree_catalogue.iter().any(|entry| same_path(&entry.path, &path));
        if session.is_none() && !catalogued {
            return Task::none();
        }
        let dirty = self.worktree_status(&path).is_some_and(crate::wip::is_dirty);
        // A clean worktree shows its tip as a commit of the active tab: the repository and
        // its history are shared. Selecting it ends any earlier inspection first. Until its
        // status is read, nothing is selected; the read inspects it again when it lands.
        let unread = self.worktree_status_unread(&path);
        let shown = match (dirty || unread, self.worktree_tip(&path)) {
            (false, Some(id)) => self.update(Message::Select(Selection::Commit { id })),
            _ => Task::none(),
        };
        let selection_at = self.active_session().and_then(|tab| tab.selection.clone());
        self.inspect = Some(InspectTarget {
            worktree_path: path,
            session,
            selection_at,
        });
        // Read it now: an inspected worktree without a tab is the only one probes read.
        Task::batch([shown, self.probe_unopened_worktrees()])
    }

    /// The inspected worktree's path while inspection is live: another worktree than the
    /// active one, still open or catalogued, and the active tab's selection unchanged since.
    pub(crate) fn inspected_path(&self) -> Option<&str> {
        let target = self.inspect.as_ref()?;
        let active = self.active_session()?;
        if same_path(&active.path, &target.worktree_path) || active.selection != target.selection_at {
            return None;
        }
        let present = match target.session {
            Some(id) => self.sessions.iter().any(|session| session.id == id),
            None => self
                .worktree_catalogue
                .iter()
                .any(|entry| same_path(&entry.path, &target.worktree_path)),
        };
        present.then_some(target.worktree_path.as_str())
    }

    fn worktree_opened(
        &mut self,
        path: String,
        result: Result<OpenedRepository, DomainError>,
    ) -> Task<Message> {
        let landed = self.land_worktree(path, result);
        // A restore opens its tabs one after another: this one landing frees the next.
        Task::batch([landed, self.continue_tab_restore()])
    }

    /// The first load after launch. When the tab remembered in front is another worktree's, the
    /// tab on screen is left unread and only the worktree list is: two tabs loading at once share
    /// the read slots, and the one he waits for came second.
    fn launch_load(&mut self) -> Task<Message> {
        if !self.another_tab_is_coming_forward() {
            return self.update(Message::RefreshRepository);
        }
        crate::perf::mark("launch-load", "the front tab is awaited");
        self.front_tab_awaited = true;
        self.session_mut().load_on_show = true;
        self.load_catalogue()
    }

    /// The tabs remembered for this repository are still to be put back, and end with another
    /// one in front than the tab on screen. One not among them is never opened.
    fn another_tab_is_coming_forward(&self) -> bool {
        let (Some(root), Some(on_screen)) = (self.workspace_path.as_deref(), self.active_session()) else {
            return false;
        };
        self.tab_restore == TabRestore::Waiting
            && self.settings.tabs_of(root).is_some_and(|known| {
                !same_path(&known.active, &on_screen.path)
                    && known.tabs.iter().any(|tab| same_path(tab, &known.active))
            })
    }

    /// Every remembered tab is back, or cannot be. The tab in front from here on is the one to load.
    fn finish_tab_restore(&mut self) {
        self.tab_restore = TabRestore::Done;
        self.front_tab_awaited = false;
    }

    /// Start putting back the tabs remembered for this repository, once the worktree list
    /// has arrived. Folders git no longer lists as worktrees are left out, silently: a
    /// worktree removed since the last launch is not an error.
    fn begin_tab_restore(&mut self) -> Task<Message> {
        if self.tab_restore != TabRestore::Waiting {
            return Task::none();
        }
        let remembered = self
            .workspace_path
            .as_deref()
            .and_then(|root| self.settings.tabs_of(root))
            .cloned();
        // A pin of this repository was clicked: its tab is put back too, and ends in front.
        let wanted = self.take_front_after_open();
        let (mut queue, mut active): (Vec<String>, String) = match remembered {
            Some(remembered) => (
                remembered
                    .tabs
                    .into_iter()
                    .filter(|path| self.worktree_catalogue.iter().any(|entry| same_path(&entry.path, path)))
                    .collect(),
                remembered.active,
            ),
            None => match &wanted {
                Some(_) => (Vec::new(), String::new()),
                None => {
                    self.finish_tab_restore();
                    return Task::none();
                }
            },
        };
        let by_hand = wanted.as_ref().is_some_and(|(_, by_hand)| *by_hand);
        if let Some((wanted, _)) = wanted {
            if !queue.iter().any(|path| same_path(path, &wanted)) {
                queue.push(wanted.clone());
            }
            active = wanted;
        }
        self.tab_restore = TabRestore::Opening { queue, active, by_hand };
        if let TabRestore::Opening { queue, .. } = &self.tab_restore {
            crate::perf::mark("tab-restore-start", format_args!("{} tabs", queue.len()));
        }
        self.continue_tab_restore()
    }

    /// The worktree to bring forward for the repository now open, when the list has it, and
    /// whether he pressed for it. Consumed here exactly once; one that names another repository
    /// stays for its own.
    fn take_front_after_open(&mut self) -> Option<(String, bool)> {
        let (repository, _, _) = self.front_after_open.as_ref()?;
        if !self.is_current_repository(repository) {
            return None;
        }
        let (_, path, by_hand) = self.front_after_open.take()?;
        let found = self.worktree_catalogue.iter().find(|entry| same_path(&entry.path, &path))?;
        Some((found.path.clone(), by_hand))
    }

    /// Open the next remembered tab, or finish: put the remembered tab in front.
    fn continue_tab_restore(&mut self) -> Task<Message> {
        if self.worktree_opening.is_some() {
            return Task::none();
        }
        loop {
            let TabRestore::Opening { queue, active, by_hand } = &mut self.tab_restore else {
                return Task::none();
            };
            if queue.is_empty() {
                let (active, by_hand) = (std::mem::take(active), *by_hand);
                self.finish_tab_restore();
                crate::perf::mark("tab-restore-done", &active);
                if let Some(index) = self.sessions.iter().position(|session| same_path(&session.path, &active)) {
                    self.sessions[index].opened_by_hand |= by_hand;
                    self.activate(index);
                }
                return Task::none();
            }
            let next = queue.remove(0);
            if self.sessions.iter().any(|session| same_path(&session.path, &next)) {
                continue;
            }
            crate::perf::mark("tab-restore-open", &next);
            return self.open_worktree_tab(next, false);
        }
    }

    /// Save which tabs are open and which is in front, when that changed. Called after every
    /// message, so it compares in place and allocates only when there is something to write.
    fn remember_open_tabs(&mut self) -> Task<Message> {
        if self.tab_restore != TabRestore::Done {
            return Task::none();
        }
        let (Some(root), Some(front)) = (self.workspace_path.as_deref(), self.sessions.get(self.active)) else {
            return Task::none();
        };
        let unchanged = self.settings.tabs_of(root).is_some_and(|known| {
            known.active == front.path
                && known.tabs.len() == self.sessions.len()
                && known.tabs.iter().zip(&self.sessions).all(|(tab, session)| *tab == session.path)
        });
        if unchanged {
            return Task::none();
        }
        let tabs: Vec<String> = self.sessions.iter().map(|session| session.path.clone()).collect();
        let (root, front) = (root.to_string(), front.path.clone());
        self.settings.remember_tabs(&root, &tabs, &front);
        self.persist_settings(self.settings.clone())
    }

    fn land_worktree(
        &mut self,
        path: String,
        result: Result<OpenedRepository, DomainError>,
    ) -> Task<Message> {
        // A result that is not the open in flight belongs to a replaced repository.
        let expected = self
            .worktree_opening
            .as_deref()
            .is_some_and(|pending| same_path(pending, &path));
        if !expected {
            // An empty path is a failure with no echo; it can only be ours, so release the lock.
            if path.trim().is_empty() {
                self.worktree_opening = None;
                if let Err(error) = result {
                    self.error = Some(error_message(&error));
                }
            }
            return Task::none();
        }
        self.worktree_opening = None;
        let by_hand = std::mem::take(&mut self.worktree_opening_by_hand);
        if self.sessions.is_empty() {
            return Task::none();
        }
        match result {
            Ok(OpenedRepository(repo)) => {
                if let Some(index) = self
                    .sessions
                    .iter()
                    .position(|session| same_path(&session.path, &path))
                {
                    self.sessions[index].opened_by_hand |= by_hand;
                    self.activate(index);
                    return Task::none();
                }
                // Its tab reads it from now on.
                self.worktree_probes.retain(|probe| !same_path(&probe.path, &path));
                let mut session = WorktreeSession::new(path, repo, self.settings.clone());
                session.opened_by_hand = by_hand;
                let key = session.key();
                // A tab being put back behind the remembered front one loads when first shown;
                // the front one loads now, behind the tab on screen, and is brought forward
                // once they are all open.
                let behind = match &self.tab_restore {
                    TabRestore::Opening { active, .. } => !same_path(active, &session.path),
                    _ => false,
                };
                session.load_on_show = behind;
                let landed = session.id;
                self.sessions.push(session);
                // At its worktree's place in the list, not at the end.
                self.order_tabs();
                if !matches!(self.tab_restore, TabRestore::Opening { .. }) {
                    if let Some(index) = self.sessions.iter().position(|session| session.id == landed) {
                        self.activate(index);
                    }
                }
                if behind {
                    crate::perf::mark("tab-restore-lazy", &key.path);
                    return Task::none();
                }
                // The last tab put back ends the restore in this same update. Its load starts here, not
                // by a message, so the loading cover does not lift in between.
                if matches!(self.tab_restore, TabRestore::Opening { .. }) {
                    return self.begin_refresh_for(&key, true);
                }
                Task::done(Message::RefreshSession(key))
            }
            Err(error) => {
                self.error = Some(error_message(&error));
                Task::none()
            }
        }
    }

    fn ask_remove_worktree(&mut self, path: &str) -> Task<Message> {
        if self.worktree_busy {
            return Task::none();
        }
        let Some(entry) = self
            .worktree_catalogue
            .iter()
            .find(|entry| same_path(&entry.path, path))
        else {
            return Task::none();
        };
        if entry.is_main {
            self.error = Some("The main worktree cannot be removed.".to_string());
            return Task::none();
        }
        let prompt = RemovePrompt::new(entry.path.clone(), entry.branch.clone());
        if self.only_session_is(path) {
            self.error = Some("Open another worktree tab before removing this one.".to_string());
            return Task::none();
        }
        self.close_prompts();
        self.error = None;
        let Some(repo) = self.active_session().map(|session| session.adapter.clone()) else {
            return Task::none();
        };
        let path = prompt.path.clone();
        self.worktree_prompt = Some(WorktreePrompt::Remove(prompt));
        Task::perform(
            crate::jobs::worktree_losses_in_background(repo, path.clone()),
            move |result| Message::WorktreeLossesRead { path: path.clone(), result },
        )
    }

    /// True when `path` is the only open session, so removing it would leave no tab.
    fn only_session_is(&self, path: &str) -> bool {
        // `sessions[0]` is the only tab here, whichever it is: the length is checked first.
        self.sessions.len() == 1 && same_path(&self.sessions[0].path, path)
    }

    pub(crate) fn create_prompt(&self) -> Option<&CreatePrompt> {
        match &self.worktree_prompt {
            Some(WorktreePrompt::Create(prompt)) => Some(prompt),
            _ => None,
        }
    }

    fn create_prompt_mut(&mut self) -> Option<&mut CreatePrompt> {
        match &mut self.worktree_prompt {
            Some(WorktreePrompt::Create(prompt)) => Some(prompt),
            _ => None,
        }
    }

    /// Open the New worktree dialog, for the repository in front unless one is named.
    fn ask_create_worktree(
        &mut self,
        repository: Option<String>,
        set: Option<u32>,
        branch: Option<core_domain::WorktreeBranch>,
    ) -> Task<Message> {
        let Some(repository) = repository.or_else(|| self.repository_root()) else {
            return Task::none();
        };
        if self.worktree_busy || self.active_session().is_none() {
            return Task::none();
        }
        self.close_prompts();
        self.error = None;
        let set = set.or_else(|| self.settings.sidebar.picked_set().map(|set| set.id));
        self.worktree_prompt = Some(WorktreePrompt::Create(Box::new(CreatePrompt::new(repository, branch, set))));
        self.read_worktree_choices()
    }

    /// Read the chosen repository's branches. The check follows, once a new branch's start is known.
    fn read_worktree_choices(&mut self) -> Task<Message> {
        let open = Arc::clone(&self.open_worktree);
        let Some(prompt) = self.create_prompt_mut() else {
            return Task::none();
        };
        let ask = crate::new_worktree::next_ask();
        prompt.choices = Read::Running(ask);
        prompt.check = Read::Idle;
        Task::perform(worktree_choices_in_background(open, prompt.repository.clone()), move |result| {
            Message::WorktreeChoicesRead { ask, result: result.clone() }
        })
    }

    fn change_new_worktree(&mut self, typed: bool, change: impl FnOnce(&mut CreatePrompt)) -> Task<Message> {
        let Some(prompt) = self.create_prompt_mut() else {
            return Task::none();
        };
        change(prompt);
        // What git said about the last attempt no longer holds.
        self.error = None;
        self.check_new_worktree(typed)
    }

    /// Look for what stands in the way of what the dialog asks for.
    fn check_new_worktree(&mut self, typed: bool) -> Task<Message> {
        let open = Arc::clone(&self.open_worktree);
        let listed = self.settings.recent_repositories.clone();
        let Some(prompt) = self.create_prompt_mut() else {
            return Task::none();
        };
        prompt.place_folder(&listed);
        prompt.check = Read::Idle;
        // Until the branches are read, a new branch may not have its start.
        if matches!(prompt.choices, Read::Running(_)) {
            return Task::none();
        }
        let Some(wanted) = prompt.wanted() else {
            return Task::none();
        };
        let ask = crate::new_worktree::next_ask();
        prompt.check = Read::Running(ask);
        Task::perform(check_worktree_in_background(open, prompt.repository.clone(), wanted, ask, typed), move |result| {
            Message::WorktreeChecked { ask, result }
        })
    }

    fn confirm_create_worktree(&mut self) -> Task<Message> {
        if self.worktree_busy {
            return Task::none();
        }
        let Some(session) = self.active_session().map(WorktreeSession::key) else {
            return Task::none();
        };
        let Some(prompt) = self.create_prompt().filter(|prompt| prompt.ready()) else {
            return Task::none();
        };
        let Some(wanted) = prompt.wanted() else {
            return Task::none();
        };
        let repository = prompt.repository.clone();
        let set = prompt.set.filter(|_| prompt.add_to_set);
        let open_tab = prompt.open_tab;
        self.worktree_busy = true;
        self.error = None;
        let (name, path) = (wanted.branch.name().to_string(), wanted.path.clone());
        let new = !matches!(wanted.branch, core_domain::WorktreeBranch::Existing(_));
        self.activity.begin(
            &repository,
            &repository,
            crate::activity::Lane::Worktrees,
            crate::activity::Action::new(
                "Add worktree",
                format!("{name} at {path}"),
                if new { format!("git worktree add -b {name}") } else { "git worktree add".to_string() },
            ),
        );
        let opener = Arc::clone(&self.open_worktree);
        Task::perform(add_worktree_in_background(opener, repository.clone(), wanted), move |result| {
            Message::WorktreeCreated {
                session: session.clone(),
                repository: repository.clone(),
                path: path.clone(),
                set,
                open_tab,
                result,
            }
        })
    }

    /// Bring a worktree just made in front. The catalogue need not list it yet.
    fn open_made_worktree(&mut self, repository: String, path: String) -> Task<Message> {
        if self.is_current_repository(&repository) {
            Task::done(Message::OpenWorktree(path))
        } else {
            self.open_worktree_in(repository, path, true)
        }
    }

    fn run_upkeep(&mut self, repository: String, path: String, upkeep: Upkeep) -> Task<Message> {
        let Some(session) = self.active_session().map(WorktreeSession::key).filter(|_| !self.worktree_busy) else {
            return Task::none();
        };
        self.worktree_busy = true;
        self.error = None;
        self.activity.begin(&repository, &repository, crate::activity::Lane::Worktrees, upkeep.action(&path));
        let opener = Arc::clone(&self.open_worktree);
        Task::perform(upkeep_in_background(opener, repository, path.clone(), upkeep), move |result| {
            Message::WorktreeUpkept { session: session.clone(), path: path.clone(), upkeep, result }
        })
    }

    fn ask_detach_head(&mut self, commit_id: String) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        if session.state.loading || commit_id.trim().is_empty() {
            return Task::none();
        }
        let dirty = session
            .state
            .current_status
            .as_ref()
            .is_some_and(|status| {
                !status.staged_files.is_empty()
                    || !status.unstaged_files.is_empty()
                    || !status.untracked_files.is_empty()
            });
        if dirty {
            self.confirm_detach = Some(commit_id);
            Task::none()
        } else {
            self.confirm_detach = Some(commit_id);
            self.run_detach_head()
        }
    }

    fn run_detach_head(&mut self) -> Task<Message> {
        let Some(commit_id) = self.confirm_detach.take() else {
            return Task::none();
        };
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        if session.state.loading {
            return Task::none();
        }
        let repo = session.adapter.clone();
        let key = session.key();
        let path = key.path.clone();
        self.session_mut().state.loading = true;
        self.error = None;
        let short = commit_id.get(..8).unwrap_or(&commit_id).to_string();
        self.begin_activity(
            &path,
            crate::activity::Action::new("Checkout", format!("{short} (detached)"), format!("git checkout --detach {short}")),
        );
        use crate::jobs::checkout_detached_in_background;
        Task::perform(
            checkout_detached_in_background(repo, commit_id),
            move |result| Message::CheckoutFinished(key.clone(), result),
        )
    }

    fn confirm_remove_worktree(&mut self) -> Task<Message> {
        let Some(WorktreePrompt::Remove(prompt)) = &self.worktree_prompt else {
            return Task::none();
        };
        let Some(request) = prompt.request() else {
            return Task::none();
        };
        let path = prompt.path.clone();
        let finishing = request == RemovalRequest::Finish;
        if self.worktree_busy {
            return Task::none();
        }
        // The catalogue may have moved while the prompt was open.
        let still_removable = self
            .worktree_catalogue
            .iter()
            .any(|entry| same_path(&entry.path, &path) && !entry.is_main);
        if (!still_removable && !finishing) || self.only_session_is(&path) {
            self.worktree_prompt = None;
            self.error = Some("That worktree can no longer be removed here.".to_string());
            return Task::none();
        }
        // Run git from a tab other than the one being deleted: git cannot remove the folder
        // it is standing in. Prefer the active tab when it is not the target.
        let active = self.active;
        let runner = self
            .sessions
            .iter()
            .enumerate()
            .filter(|(_, session)| !same_path(&session.path, &path))
            .min_by_key(|(index, _)| usize::from(*index != active))
            .map(|(_, session)| (session.adapter.clone(), session.key()));
        let Some((repo, session)) = runner else {
            return Task::none();
        };
        self.worktree_busy = true;
        self.error = None;
        self.begin_activity_in(
            &session.path,
            crate::activity::Lane::Worktrees,
            crate::activity::Action::new(
                "Remove worktree",
                path.clone(),
                if finishing { "delete the folder left on disk" } else { "git worktree remove" },
            ),
        );
        let removed = path.clone();
        Task::perform(
            remove_worktree_in_background(repo, path, request),
            move |result| Message::WorktreeRemoved {
                session: session.clone(),
                path: removed.clone(),
                result,
            },
        )
    }

    /// Stop the session's spinner, then reload on success or surface git's message.
    /// A finish for a closed or unknown path is dropped; one for a parked repository is kept
    /// there (`land_parked`).
    fn finish_reload(&mut self, key: &SessionKey, result: Result<(), DomainError>) -> Task<Message> {
        let Some(session) = self.session_mut_for(key) else {
            return self.land_parked(key, result.err().map(|error| error_message(&error))).unwrap_or_else(Task::none);
        };
        session.state.loading = false;
        match result {
            Ok(()) => Task::done(Message::RefreshSession(key.clone())),
            Err(error) => {
                self.error = Some(error_message(&error));
                Task::none()
            }
        }
    }

    /// The auto-fetch interval came round: fetch the tab in front if nothing else is going on,
    /// else skip this round (the next comes soon enough). It never covers the window, and it
    /// skips any round with a dialog open: a fetch under an open force push confirm would move
    /// the remote-tracking ref the lease compares against.
    fn auto_fetch(&mut self) -> Task<Message> {
        if self.settings.git.auto_fetch_minutes == 0
            || self.modal_open()
            || self.activity.running().is_some()
            || self.holding_label().is_some()
        {
            return Task::none();
        }
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        // No remote (or none read yet): nothing to fetch from.
        if session.state.loading || session.state.remotes.is_empty() {
            return Task::none();
        }
        let repo = session.adapter.clone();
        let key = session.key();
        let path = key.path.clone();
        let prune = self.git_here().fetch_prune;
        let session = self.session_mut();
        // Held like any git action, so nothing else starts under it; quiet, so not covered.
        session.state.loading = true;
        session.quiet_load = true;
        self.begin_activity(
            &path,
            crate::activity::Action::new(AUTO_FETCH_TITLE, "default remote", crate::activity::fetch_command(prune)),
        );
        Task::perform(fetch_in_background(repo, prune, Some(AUTO_FETCH_LIMIT)), move |result| {
            Message::AutoFetchFinished(key.clone(), result)
        })
    }

    /// An automatic fetch ended. Something new: record it and reload, still quietly. Nothing
    /// new: drop its Activity line and skip the reload. Failed: record git's message in
    /// Activity, but leave the status bar to what the user is doing.
    fn finish_auto_fetch(&mut self, key: &SessionKey, result: Result<bool, DomainError>) -> Task<Message> {
        let lane = crate::activity::Lane::Worktree(key.path.clone());
        let saved = match &result {
            Ok(false) => {
                self.activity.discard_running(&lane);
                Task::none()
            }
            Ok(true) => self.finish_activity(&lane, core_domain::ActivityOutcome::Succeeded),
            Err(error) => self.finish_activity(&lane, core_domain::ActivityOutcome::Failed(error_message(error))),
        };
        let Some(session) = self.session_mut_for(key) else {
            // Parked: nothing new to say on the error line (an auto-fetch never does), but the
            // tab stops waiting, and reads again when shown if the fetch brought something.
            if let Some((_, session)) = self.parked_session_mut_for(key) {
                session.state.loading = false;
                session.quiet_load = false;
                if result == Ok(true) {
                    session.load_on_show = true;
                    session.quiet_on_show = true;
                }
            }
            return saved;
        };
        session.state.loading = false;
        session.quiet_load = false;
        if result != Ok(true) {
            return saved;
        }
        let reload = self.begin_refresh_for(key, false);
        // The reload after it is as unasked-for as the fetch.
        if let Some(session) = self.session_mut_for(key) {
            session.quiet_load = session.state.loading;
        }
        Task::batch([saved, reload])
    }

    /// Reload the active session. UI-triggered refresh only.
    pub(crate) fn begin_refresh(&mut self, clear_error: bool) -> Task<Message> {
        let Some(key) = self.active_session().map(WorktreeSession::key) else {
            return Task::none();
        };
        self.begin_refresh_for(&key, clear_error)
    }

    /// Reload the session at `path`, whichever tab is active. An unknown path is dropped.
    /// The history is left as it is while no branch moved since `history_roots` was read.
    ///
    /// The load reads in parts (`LoadPart`). The graph part ends `loading` and so lifts the
    /// loading cover; the changes part runs beside it in the other read slot; the extras part
    /// starts once the graph lands. A part of an older load landing late is dropped.
    pub(crate) fn begin_refresh_for(&mut self, key: &SessionKey, clear_error: bool) -> Task<Message> {
        let Some(session) = self.session_mut_for(key) else {
            return Task::none();
        };
        if session.state.loading {
            return Task::none();
        }
        let repo = session.adapter.clone();
        let key = session.key();
        let limit = session.history_limit;
        let known = session.state.history_roots.clone();
        session.state.loading = true;
        session.load_on_show = false;
        session.quiet_on_show = false;
        session.load_generation = session.load_generation.wrapping_add(1);
        session.extras_after_graph = true;
        session.changes_pending = true;
        let generation = session.load_generation;
        if clear_error {
            self.error = None;
        }
        let graph = {
            let key = key.clone();
            Task::perform(
                load_part_in_background(Arc::clone(&repo), LoadPart::Graph, limit, known, key.path.clone()),
                move |events| Message::RepositoryLoaded(key.clone(), events),
            )
        };
        let changes = Task::perform(
            load_part_in_background(repo, LoadPart::Changes, limit, None, key.path.clone()),
            move |events| Message::RepositoryDetailsLoaded(key.clone(), generation, LoadPart::Changes, events),
        );
        Task::batch([graph, changes])
    }

    /// Start the extras part of the session's current load, if its graph part just landed.
    fn load_extras_after_graph(&mut self, key: &SessionKey) -> Task<Message> {
        let Some(session) = self.session_mut_for(key) else {
            return Task::none();
        };
        if !std::mem::take(&mut session.extras_after_graph) {
            return Task::none();
        }
        let repo = session.adapter.clone();
        let generation = session.load_generation;
        let limit = session.history_limit;
        let key = session.key();
        Task::perform(
            load_part_in_background(repo, LoadPart::Extras, limit, None, key.path.clone()),
            move |events| Message::RepositoryDetailsLoaded(key.clone(), generation, LoadPart::Extras, events),
        )
    }

    /// Apply a part read behind the graph, unless a newer load of the tab has started. The
    /// selection, the marks, the history rows and the Compare lookups catch up with it; the
    /// diff on screen is read again when what it shows depends on what arrived.
    fn details_loaded(
        &mut self,
        key: &SessionKey,
        generation: u64,
        part: LoadPart,
        events: Vec<ViewEvent>,
    ) -> Task<Message> {
        let active = self.active_session().is_some_and(|session| session.id == key.id);
        let inspected = self.inspected_path().is_some_and(|path| same_path(path, &key.path));
        let Some(session) = self.session_mut_for(key) else {
            return Task::none();
        };
        if session.load_generation != generation {
            return Task::none();
        }
        crate::perf::mark("details-loaded", format_args!("{part:?} {} active={active}", key.path));
        // The Inspector waited on this tab's first status; it settles what it shows now.
        let first_status = part == LoadPart::Changes && session.state.current_status.is_none();
        if part == LoadPart::Changes {
            session.changes_pending = false;
        }
        let saw_error = events.iter().find_map(|event| match event {
            ViewEvent::ErrorOccurred(error) => Some(error_message(error)),
            _ => None,
        });
        let status_arrived = events.iter().any(|event| matches!(event, ViewEvent::StatusUpdated(_)));
        let stashes_arrived = events.iter().any(|event| matches!(event, ViewEvent::StashesUpdated(_)));
        let before = session.selection.clone();
        let rows_change = events.iter().any(|event| session.state.changes_history(event));
        session.state.apply_details(events);
        if rows_change {
            session.history_generation = session.history_generation.wrapping_add(1);
        }
        session.reconcile_selection();
        session.retain_marks();
        let reread = session.selection != before
            || match &session.selection {
                Some(Selection::File { .. }) => status_arrived,
                Some(Selection::Stash { .. }) => stashes_arrived,
                _ => false,
            };
        let failed = saw_error.is_some();
        if let Some(message) = saw_error {
            self.error.get_or_insert(message);
        }
        // The status read of a warm return's own refresh: an older load's part never gets here.
        if part == LoadPart::Changes {
            if let Some(reopen) = self.settle_warm_check(key, failed) {
                return reopen;
            }
        }
        let patch = if active && reread { self.start_patch() } else { Task::none() };
        let reinspect = if first_status && inspected && !active {
            self.inspect_worktree(key.path.clone())
        } else {
            Task::none()
        };
        Task::batch([patch, reinspect])
    }

    /// Whether checking out `branch` from the active tab has staged or unstaged changes to
    /// carry or lose. Untracked files travel with any checkout, so they never count. Conflicted
    /// files do not count either: a stash cannot hold unmerged paths, and git refuses the
    /// checkout with its own reason, which the error strip shows. The branch already checked
    /// out is a no-op, so it never asks.
    fn switch_would_carry_changes(&self, branch: &str) -> bool {
        let Some(session) = self.active_session() else {
            return false;
        };
        let on_it = session.state.branches.iter().any(|b| b.is_head && !b.is_remote && b.name == branch);
        !on_it
            && session
                .state
                .current_status
                .as_ref()
                .is_some_and(|status| !status.staged_files.is_empty() || !status.unstaged_files.is_empty())
    }

    /// Check out `branch` in the session at `path`, whichever tab is active.
    fn checkout_for(&mut self, key: &SessionKey, branch: String) -> Task<Message> {
        self.start_checkout(key, branch, false)
    }

    /// Stash the changes (untracked included) and check out `branch`. They stay in the stash,
    /// unless the checkout is refused.
    fn stash_and_checkout_for(&mut self, key: &SessionKey, branch: String) -> Task<Message> {
        self.start_checkout(key, branch, true)
    }

    fn start_checkout(&mut self, key: &SessionKey, branch: String, stash: bool) -> Task<Message> {
        let Some(session) = self.session_mut_for(key) else {
            return Task::none();
        };
        if session.state.loading {
            return Task::none();
        }
        let repo = session.adapter.clone();
        let key = session.key();
        let path = key.path.clone();
        session.state.loading = true;
        session.selection = Some(Selection::Branch {
            name: branch.clone(),
            current: false,
        });
        self.error = None;
        if stash {
            self.begin_activity(
                &path,
                crate::activity::Action::new(
                    "Stash and switch",
                    branch.clone(),
                    format!(
                        "git stash push --include-untracked -m \"Switching to {branch}\" && git checkout {branch}"
                    ),
                ),
            );
            return Task::perform(stash_and_checkout_in_background(repo, branch), move |result| {
                Message::CheckoutFinished(key.clone(), result)
            });
        }
        self.begin_activity(
            &path,
            crate::activity::Action::new("Checkout", branch.clone(), format!("git checkout {branch}")),
        );
        Task::perform(checkout_in_background(repo, branch), move |result| {
            Message::CheckoutFinished(key.clone(), result)
        })
    }

    fn ask_branch(&mut self, ask: BranchAsk) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        if session.state.loading {
            return Task::none();
        }
        let visible = session.shown_selection();
        let prompt = match ask {
            BranchAsk::Create => {
                let start = match &visible {
                    Selection::Branch { name, .. } if session.local_branch(name).is_some() => {
                        name.clone()
                    }
                    Selection::Remote { name } if session.remote_branch(name).is_some() => {
                        name.clone()
                    }
                    Selection::Branch { .. } => "HEAD".to_string(),
                    _ => return Task::none(),
                };
                self.new_branch_prompt(start)
            }
            BranchAsk::Rename => {
                let Selection::Branch { name, .. } = visible else {
                    return Task::none();
                };
                if session.local_branch(&name).is_none() {
                    return Task::none();
                }
                BranchPrompt::Rename {
                    to: name.clone(),
                    from: name,
                }
            }
        };
        self.confirm_discard = None;
        self.confirm_drop = None;
        self.history_prompt = None;
        self.branch_prompt = Some(prompt);
        Task::none()
    }

    /// The folder of the repository the window has open. Worktree tabs belong to it, so their
    /// actions go in the same log. It is the folder the repository was opened from, not where
    /// its own tab sits or whether that tab is still open. Only the test constructors have no
    /// such folder while tabs exist; there the first tab stands in for it.
    pub(crate) fn repository_root(&self) -> Option<String> {
        self.repository_root_path().map(str::to_string)
    }

    /// [`Self::repository_root`] without a copy, for code that runs per row in `view`.
    pub(crate) fn repository_root_path(&self) -> Option<&str> {
        if self.sessions.is_empty() {
            return None;
        }
        // Position is right only here, as the test constructors' stand-in: see above.
        self.workspace_path.as_deref().or_else(|| self.sessions.first().map(|session| session.path.as_str()))
    }

    /// The index of the tab that opened the repository's own folder, if that tab is open.
    pub(crate) fn root_index(&self) -> Option<usize> {
        let root = self.repository_root_path()?;
        self.sessions.iter().position(|session| core_domain::same_repository_path(&session.path, root))
    }

    /// Put the worktree list in the order the sidebar settings give it, forget the order and
    /// hidden marks of worktrees git no longer lists, and make the tabs follow. Pins stay.
    pub(crate) fn arrange_worktrees(&mut self) {
        if let Some(root) = self.repository_root() {
            // An empty list is "not loaded", never "every worktree is gone".
            if !self.worktree_catalogue.is_empty() {
                self.settings.sidebar.prune(&root, &self.worktree_catalogue);
            }
            self.worktree_catalogue = self.settings.sidebar.arranged(&root, &self.worktree_catalogue);
        }
        self.order_tabs();
    }

    /// Sort the tabs by their worktree's place in the list (a stable sort: folders the list
    /// does not have keep their order, after the others). The tab in front stays in front.
    pub(crate) fn order_tabs(&mut self) {
        if self.sessions.len() < 2 {
            return;
        }
        let front = self.sessions.get(self.active).map(|session| session.id);
        let catalogue = &self.worktree_catalogue;
        self.sessions.sort_by_cached_key(|session| {
            catalogue
                .iter()
                .position(|entry| same_path(&entry.path, &session.path))
                .unwrap_or(usize::MAX)
        });
        if let Some(index) = front.and_then(|id| self.sessions.iter().position(|session| session.id == id)) {
            self.active = index;
        }
    }

    /// The window's title: see `sidebar::window_title`. Until the model is first built it is the
    /// app's name alone.
    pub(crate) fn window_title(&self) -> String {
        if self.sidebar.title.is_empty() {
            "GitCthulhu".to_string()
        } else {
            self.sidebar.title.clone()
        }
    }

    /// Work out what the tab strip, the `+` list and the Explorer's Worktrees group draw. Called
    /// after every message, so views only read it.
    pub(crate) fn rebuild_sidebar(&mut self) {
        // The labels that tell same-named folders apart are the dear part, so they are worked
        // out only if the model is rebuilt, and then once for all its rows.
        let known_and_labels = std::cell::OnceCell::new();
        let folder = |path: &str| {
            let (known, labels) = known_and_labels.get_or_init(|| {
                let known = self.known_worktree_paths();
                let labels = crate::wip::folder_labels(&known);
                (known, labels)
            });
            known
                .iter()
                .position(|candidate| same_path(candidate, path))
                .map_or_else(|| basename(path).to_string(), |index| labels[index].clone())
        };
        let source = crate::sidebar::ModelSource {
            repository: self.repository_root_path(),
            settings: &self.settings.sidebar,
            catalogue: &self.worktree_catalogue,
            sessions: crate::sidebar::Sessions::new(&self.sessions),
            active: self.active,
            folder: &folder,
            repositories: &self.settings.recent_repositories,
            glances: &self.glances,
            worktree_colours: self.tokens.worktrees,
        };
        // Most messages change nothing the model is built from: then it stands as it is.
        let inputs = crate::sidebar::fingerprint(&source);
        if self.sidebar_inputs == Some(inputs) {
            return;
        }
        let model = crate::sidebar::build(&source);
        self.sidebar = model;
        self.sidebar_inputs = Some(inputs);
    }

    /// Every listed repository and worktree the Add window can offer, in order. Worked out once, when
    /// the window opens, and kept in its `PaletteState`: `palette_results` runs every frame.
    fn places(&self) -> Vec<crate::sidebar::Place> {
        let folder = |path: &str| path.to_string();
        crate::sidebar::places(&crate::sidebar::ModelSource {
            repository: self.repository_root_path(),
            settings: &self.settings.sidebar,
            catalogue: &self.worktree_catalogue,
            sessions: crate::sidebar::Sessions::new(&self.sessions),
            active: self.active,
            folder: &folder,
            repositories: &self.settings.recent_repositories,
            glances: &self.glances,
            worktree_colours: self.tokens.worktrees,
        })
    }

    /// True when `path` is the folder of the repository the window has open.
    pub(crate) fn is_current_repository(&self, path: &str) -> bool {
        self.repository_root_path().is_some_and(|root| core_domain::same_repository_path(root, path))
    }

    /// Record that `action` started in the worktree at `worktree`.
    pub(crate) fn begin_activity(&mut self, worktree: &str, action: crate::activity::Action) {
        self.begin_activity_in(worktree, crate::activity::Lane::Worktree(worktree.to_string()), action);
    }

    pub(crate) fn begin_activity_in(&mut self, worktree: &str, lane: crate::activity::Lane, action: crate::activity::Action) {
        let Some(repository) = self.repository_root() else {
            return;
        };
        self.activity.begin(&repository, worktree, lane, action);
    }

    /// Close the running entry in `lane` and save it with its repository's log.
    pub(crate) fn finish_activity(&mut self, lane: &crate::activity::Lane, outcome: core_domain::ActivityOutcome) -> Task<Message> {
        let Some((repository, record)) = self.activity.finish(lane, outcome) else {
            return Task::none();
        };
        let store = Arc::clone(&self.activity_store);
        Task::perform(
            crate::jobs::save_activity_in_background(store, repository, Some(record)),
            |_| Message::ActivitySaved,
        )
    }

    /// Read the open repository's saved log the first time it is seen this run.
    fn load_activity_once(&mut self) -> Task<Message> {
        let Some(repository) = self.repository_root() else {
            return Task::none();
        };
        let key = core_domain::repository_key(&repository);
        if self.activity_requested.contains(&key) {
            return Task::none();
        }
        self.activity_requested.push(key);
        let store = Arc::clone(&self.activity_store);
        let finished = repository.clone();
        Task::perform(
            crate::jobs::load_activity_in_background(store, repository),
            move |records| Message::ActivityLoaded(finished.clone(), records),
        )
    }

    /// Ask for one more page of the active tab's history, unless a read is under way or the
    /// last one came back short (there is nothing older).
    /// Read the next chunk of a tab's history in the background, one chunk at a time, while
    /// older commits may exist. Streaming goes on by itself up to `STREAM_CAP`; past it,
    /// `asked` (the user scrolled to the end) is what reads more. `asked` also means the user
    /// is waiting, so the chunk is bigger.
    pub(crate) fn stream_history(&mut self, key: &SessionKey, asked: bool) -> Task<Message> {
        use crate::jobs::{STREAM_CAP, STREAM_CHUNK, STREAM_CHUNK_URGENT};
        let Some(session) = self.session_mut_for(key) else {
            return Task::none();
        };
        if session.history_more_pending || !session.history_may_have_more() {
            return Task::none();
        }
        if session.history_limit >= STREAM_CAP && !asked {
            return Task::none();
        }
        let count = if asked { STREAM_CHUNK_URGENT } else { STREAM_CHUNK };
        session.history_limit += count;
        session.history_more_pending = true;
        session.history_asked_at = Some(std::time::Instant::now());
        let repo = session.adapter.clone();
        let key = session.key();
        let cursor = Arc::clone(&session.history_cursor);
        // A new walk must know what is loaded; a walk under way continues on its own.
        let fresh = cursor.lock().map(|slot| slot.is_none()).unwrap_or(true);
        let already_loaded = if fresh { session.loaded_commit_ids() } else { Vec::new() };
        Task::perform(
            crate::jobs::history_page_in_background(repo, cursor, already_loaded, count),
            move |result| Message::HistoryPageLoaded(key.clone(), result),
        )
    }

    /// Start the shell if there is none, then give it the keyboard.
    pub(crate) fn open_shell(&mut self) -> Task<Message> {
        if self.pty.is_none() {
            let folder = self.shell_folder().unwrap_or_else(|| ".".to_string());
            let (program, args) = crate::jobs::shell_launch(&self.settings.terminal_command);
            let settings = terminal_widget::settings::Settings {
                font: self.terminal_font(),
                theme: terminal_widget::settings::ThemeSettings::new(Box::new(self.tokens.terminal_palette())),
                backend: terminal_widget::settings::BackendSettings {
                    program: program.clone(),
                    args,
                    working_directory: Some(std::path::PathBuf::from(&folder)),
                },
            };
            let id = self.pty_next_id;
            self.pty_next_id += 1;
            match terminal_widget::Terminal::new(id, settings) {
                Ok(shell) => {
                    self.pty = Some(shell);
                    self.pty_program = program;
                    self.pty_error = None;
                }
                Err(error) => {
                    self.pty_error = Some(format!("Could not start {program}: {error}. Click here to try again."));
                    return Task::none();
                }
            }
        }
        match &self.pty {
            Some(shell) => terminal_widget::TerminalView::focus(shell.widget_id()),
            None => Task::none(),
        }
    }

    /// The shell that runs, else the one that would start, for the terminal's header.
    pub(crate) fn shell_name(&self) -> String {
        match &self.pty {
            Some(_) => crate::jobs::shell_name(&self.pty_program),
            None => crate::jobs::shell_name(&crate::jobs::shell_launch(&self.settings.terminal_command).0),
        }
    }

    /// Type `bytes` into the shell, as if pressed.
    fn write_to_shell(&mut self, bytes: &[u8]) {
        if let Some(shell) = self.pty.as_mut() {
            let _ = shell.handle(terminal_widget::Command::ProxyToBackend(
                terminal_widget::backend::Command::Write(bytes.to_vec()),
            ));
        }
    }

    /// Rebuild the window on `repo`, the repository at `path`, as every switch of repository does:
    /// the repository on screen is parked, the window is made again with `Self::new`, and what is
    /// the window's rather than the repository's is carried across. One place for both the full
    /// open and the warm return, so the two never carry different things. Returns `path`'s
    /// parked tabs, taken out of the parked list, when it was left earlier this run, and the
    /// tasks the switch starts.
    fn switch_repository(&mut self, path: String, repo: SharedRepository) -> (Option<ParkedWorkspace>, Task<Message>) {
        let open_repository = Arc::clone(&self.open_repository);
        let open_worktree = Arc::clone(&self.open_worktree);
        let initialise = Arc::clone(&self.initialise);
        let clone_repository = Arc::clone(&self.clone_repository);
        let save_settings = Arc::clone(&self.save_settings);
        // The opener stored this on disk when it opened it; keep the window's copy in step.
        let mut settings = self.settings.clone();
        settings.remember_recent(&path);
        // A folder chosen in a workspace's Add window joins that workspace, as the whole
        // repository, now that it has opened. Any other pending pair is stale.
        let filed = self
            .add_after_open
            .take()
            .filter(|(_, folder)| core_domain::same_repository_path(folder, &path))
            .is_some_and(|(set, _)| settings.sidebar.add_to_set(set, core_domain::WorkingSetItem::new(&path, &path)));
        let list_models = Arc::clone(&self.list_models);
        let suggest_commit = Arc::clone(&self.suggest_commit);
        let remember_repository = Arc::clone(&self.remember_repository);
        // The Diff window is the app's, not the repository's: it stays open.
        let diff_window_launcher = Arc::clone(&self.diff_window_launcher);
        let diff_window_found = self.diff_window_found;
        let diff_window = std::mem::replace(&mut self.diff_window, crate::diff_window::DiffWindowState::Off);
        let diff_window_handoff = Arc::clone(&self.diff_window_handoff);
        // So is the Outgoing window, which stays on the worktree it was opened for.
        let outgoing = std::mem::take(&mut self.outgoing);
        let editor = Arc::clone(&self.editor);
        let hosts = Arc::clone(&self.hosts);
        let glancer = Arc::clone(&self.glancer);
        let git_programs = Arc::clone(&self.git_programs);
        let gits = self.gits.take();
        let glances = std::mem::take(&mut self.glances);
        // A read still running answers after the switch.
        let (glance_in_flight, glance_again) = (self.glance_in_flight, self.glance_again);
        let terminal = self.take_terminal();
        // This repository's tabs are parked, not dropped, and the one being opened is
        // taken back if it was parked earlier: A → B → A finds A as it was left.
        let mut parked = std::mem::take(&mut self.parked);
        if let Some(current) = self.park_current() {
            parked.retain(|entry| entry.key != current.key);
            parked.push(current);
        }
        let returning = parked
            .iter()
            .position(|entry| entry.key == core_domain::repository_key(&path))
            .map(|at| parked.remove(at));
        // The picked workspace's repositories stay warm while it is picked; the limit is the
        // others', oldest dropped first.
        let kept: Vec<String> = settings
            .sidebar
            .picked_set()
            .map(|set| set.items.iter().map(|item| core_domain::repository_key(&item.repository)).collect())
            .unwrap_or_default();
        let droppable = |entry: &ParkedWorkspace| !kept.contains(&entry.key);
        while parked.iter().filter(|entry| droppable(entry)).count() > MAX_PARKED_REPOSITORIES {
            let Some(oldest) = parked.iter().position(droppable) else {
                break;
            };
            parked.remove(oldest);
        }
        // Every repository's log stays: switching back shows it again.
        let activity = std::mem::take(&mut self.activity);
        let activity_store = Arc::clone(&self.activity_store);
        let activity_requested = std::mem::take(&mut self.activity_requested);
        let bottom_tab = self.bottom_tab;
        // The window is the same one: without its size the Explorer's width cannot hold.
        let window = self.window_size();
        // So may be the sidebar's edge, held while the repository opened.
        let (sidebar_px, sidebar_drag) = (self.sidebar_px, self.sidebar_drag);
        // Settings is open beside the work: it stays, with what was typed in it.
        let settings_panel = std::mem::take(&mut self.settings_panel);
        let repository_settings = self.repository_settings.take();
        let settings_unsaved = self.settings_unsaved;
        let agent_models = std::mem::take(&mut self.agent_models);
        let agent_models_loading = self.agent_models_loading;
        // A pin clicked for this very repository survives the switch; any other is stale.
        let front_after_open =
            self.front_after_open.take().filter(|(repository, _, _)| core_domain::same_repository_path(repository, &path));
        // A workspace dialog is the window's, not the repository's: it stays, as typed.
        let set_prompt = self.set_prompt.take();
        let set_prompt_fault = self.set_prompt_fault.take();
        *self = Self::new(
            Some(Arc::clone(&repo)),
            Some(path),
            open_repository,
            open_worktree,
            initialise,
            clone_repository,
            settings,
            save_settings,
        );
        self.window_width = window.width;
        self.window_height = window.height;
        self.sidebar_px = sidebar_px;
        self.sidebar_drag = sidebar_drag;
        self.front_after_open = front_after_open;
        self.set_prompt = set_prompt;
        self.set_prompt_fault = set_prompt_fault;
        self.settings_panel = settings_panel;
        self.repository_settings = repository_settings;
        self.settings_unsaved = settings_unsaved;
        self.agent_models = agent_models;
        self.agent_models_loading = agent_models_loading;
        self.diff_window_launcher = diff_window_launcher;
        self.diff_window_found = diff_window_found;
        self.diff_window = diff_window;
        self.diff_window_handoff = diff_window_handoff;
        self.outgoing = outgoing;
        self.editor = editor;
        self.hosts = hosts;
        self.glancer = glancer;
        self.git_programs = git_programs;
        self.gits = gits;
        self.glances = glances;
        self.glance_in_flight = glance_in_flight;
        self.glance_again = glance_again;
        self.install_layout();
        self.list_models = list_models;
        self.suggest_commit = suggest_commit;
        self.remember_repository = remember_repository;
        self.restore_terminal(terminal);
        self.activity = activity;
        self.activity_store = activity_store;
        self.activity_requested = activity_requested;
        self.bottom_tab = bottom_tab;
        self.parked = parked;
        // Opened from the welcome screen: a window saved as on starts now there is a
        // repository (and a top bar to turn it off). One already on or starting stays.
        let saved_window = self.start_saved_diff_window();
        // A repository was opened, and may be newly listed: every listed one is read, this one too.
        let glanced = self.glance_sidebar();
        let filed = if filed { self.persist_settings(self.settings.clone()) } else { Task::none() };
        // The rebuilt window has lost the keys: a carried dialog's field takes them again.
        let refocused = self.focus_set_prompt();
        (returning, Task::batch([saved_window, glanced, filed, refocused]))
    }

    /// The connection kept by the own-folder tab of `path`, when that repository was left
    /// earlier this run with that tab open: what a warm return needs.
    fn parked_adapter(&self, path: &str) -> Option<SharedRepository> {
        let key = core_domain::repository_key(path);
        let workspace = self.parked.iter().find(|entry| entry.key == key)?;
        let own = workspace.sessions.iter().find(|session| core_domain::same_repository_path(&session.path, path))?;
        Some(Arc::clone(&own.adapter))
    }

    /// Come back to a repository left earlier this run without opening it again: its tabs,
    /// drafts, selections and git connections are put back as they were, then each tab is read
    /// again quietly when it is shown, the one in front at once. Should that first read fail
    /// (the folder has gone), the repository is opened from scratch: see `warm_check`.
    fn switch_to_parked(&mut self, path: String) -> Task<Message> {
        let Some(repo) = self.parked_adapter(&path) else {
            return Task::none();
        };
        let (returning, carried) = self.switch_repository(path.clone(), repo);
        let Some(workspace) = returning else {
            return carried;
        };
        let taken = self.take_back(workspace, None);
        // The opener would have stored it as the repository reopened at launch.
        let remembered = Task::perform(
            remember_in_background(Arc::clone(&self.remember_repository), path.clone()),
            |()| Message::RepositoryRemembered,
        );
        self.warm_check = self.active_session().map(|session| (path, session.id));
        Task::batch([carried, taken, remembered])
    }

    /// The status read of the current load of `key` landed. If it is the first read after a
    /// warm return, it ends the check: read, the kept connections work. Failed (the folder has
    /// gone, the drive is not there): the full open runs, with the tab in front put in front
    /// again. The tabs stay as they are meanwhile: a full open that works takes them back with
    /// its new connection, drafts and selections kept; one that fails shows its failure over
    /// them, as any failed open does. The task of that open, or `None` when nothing more is to
    /// be done.
    fn settle_warm_check(&mut self, key: &SessionKey, failed: bool) -> Option<Task<Message>> {
        if !self.warm_check.as_ref().is_some_and(|(_, id)| *id == key.id) {
            return None;
        }
        let (repository, _) = self.warm_check.take()?;
        // Another repository is opening: it replaces this one anyway, and the tab it brings
        // forward is its own.
        if !failed || self.opening {
            return None;
        }
        let front = self.active_session().map_or_else(|| key.path.clone(), |session| session.path.clone());
        // The app's choice, not his: the tab comes back as it was, unmarked.
        self.front_after_open = Some((repository.clone(), front, false));
        Some(self.update(Message::OpenRepository(repository)))
    }

    /// The open repository's tabs and what goes with them, for [`Self::parked`].
    fn park_current(&mut self) -> Option<ParkedWorkspace> {
        let root = self.repository_root()?;
        // Each tab's log is read again when it is shown, so no walk is of use until then. A page on
        // its way keeps its own hold on the walk and ends with it.
        for session in &mut self.sessions {
            session.restart_history();
        }
        Some(ParkedWorkspace {
            key: core_domain::repository_key(&root),
            sessions: std::mem::take(&mut self.sessions),
            active: self.active,
            worktree_catalogue: std::mem::take(&mut self.worktree_catalogue),
            missing_worktrees: std::mem::take(&mut self.missing_worktrees),
            ref_filter: std::mem::take(&mut self.ref_filter),
            history_query: std::mem::take(&mut self.history_query),
        })
    }

    /// Put a parked repository back on screen. After a full open (`opened`), the tab on the
    /// repository's own folder gets the adapter just opened and the status just read (and is
    /// made again, in front of the others, if it was closed while parked); every other tab
    /// reloads when it is next shown. After a warm return (`None`), every tab keeps its own
    /// adapter and reloads, quietly, when it is next shown: the one in front at once. Either way
    /// what was remembered is checked against git before it is relied on: a gone commit or file
    /// drops its selection, and nothing is checked out.
    fn take_back(
        &mut self,
        workspace: ParkedWorkspace,
        opened: Option<(SharedRepository, Vec<ViewEvent>)>,
    ) -> Task<Message> {
        // `Self::new` made one tab on the folder just opened. It is only used when the
        // parked tabs have none of their own: the repository's tab was closed while parked.
        let fresh = std::mem::take(&mut self.sessions).into_iter().next();
        self.sessions = workspace.sessions;
        // Its tabs are here as they were left: there is nothing to put back.
        self.tab_restore = TabRestore::Done;
        self.active = workspace.active.min(self.sessions.len().saturating_sub(1));
        self.worktree_catalogue = workspace.worktree_catalogue;
        self.missing_worktrees = workspace.missing_worktrees;
        self.ref_filter = workspace.ref_filter;
        self.history_query = workspace.history_query;
        let mut root = self.root_index();
        if root.is_none() {
            if let Some(session) = fresh {
                // In front of the others, as the repository's own tab was; what was in front stays.
                self.sessions.insert(0, session);
                if self.sessions.len() > 1 {
                    self.active += 1;
                }
                root = Some(0);
            }
        }
        let mut tasks = Vec::new();
        let warm = opened.is_none();
        let mut loaded = None;
        if let Some((repo, events)) = opened {
            if let Some(own) = root.and_then(|index| self.sessions.get_mut(index)) {
                own.adapter = repo;
                own.state.loading = false;
                let key = own.key();
                tasks.push(self.update(Message::RepositoryLoaded(key, events)));
                loaded = root;
            }
        }
        // The other tabs are checked against git when each is next shown; the one in front
        // is, at once, by the load-on-show in `update`.
        for (index, session) in self.sessions.iter_mut().enumerate() {
            if Some(index) != loaded {
                session.state.loading = false;
                session.load_on_show = true;
                session.quiet_on_show = warm;
            }
        }
        // The repository's own tab may have just been made: it goes where its worktree is.
        self.order_tabs();
        if let Some(session) = self.sessions.get_mut(self.active) {
            session.diff_restore_pending = true;
            self.history_scroll = session.history_offset;
        }
        self.scroll_restore = true;
        // A tab of this repository was asked for: it comes forward, or opens if it has none.
        if let Some((path, by_hand)) = self.take_front_after_open() {
            tasks.push(self.open_worktree_tab(path, by_hand));
        }
        tasks.push(self.load_catalogue());
        Task::batch(tasks)
    }

    /// Arrow keys on the list last picked from. Up and Down step a row; in the changes tree,
    /// Left folds the selected file's folder and Right unfolds it with the folders above it.
    /// A prompt, dialog, menu or sheet is open: it owns the keys, and selecting underneath
    /// would close it.
    pub(crate) fn modal_open(&self) -> bool {
        self.set_prompt.is_some()
            || self.confirm_discard.is_some()
            || self.confirm_drop.is_some()
            || self.confirm_forget.is_some()
            || self.branch_prompt.is_some()
            || self.ref_prompt.is_some()
            || self.custom_actions.is_open()
            || self.tidy.is_some()
            || self.history_prompt.is_some()
            || self.stash_prompt.is_some()
            || self.confirm_detach.is_some()
            || self.worktree_prompt.is_some()
            || self.context_menu.is_some()
            || self.clone_dialog.is_some()
            || self.compare.is_some()
            || self.shortcuts_open
            || self.lost_stashes.is_some()
    }

    fn walk_list(&mut self, key: ListKeyName, shift: bool) -> Task<Message> {
        if self.palette.is_some() || self.modal_open() {
            return Task::none();
        }
        let step = match key {
            ListKeyName::Up => -1,
            ListKeyName::Down => 1,
            ListKeyName::Left | ListKeyName::Right => 0,
        };
        match self.key_list {
            KeyList::Graph if step != 0 => self.walk_graph(step),
            KeyList::Changes => self.walk_changes(key, step, shift),
            KeyList::Graph => Task::none(),
        }
    }

    fn walk_graph(&mut self, step: i32) -> Task<Message> {
        if let Some(walked) = self.walk_file_history(step) {
            return walked;
        }
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        let current = match &session.selection {
            Some(Selection::Commit { id }) => Some(id.as_str()),
            _ => None,
        };
        let target = session
            .history_index
            .borrow()
            .as_ref()
            .and_then(|index| crate::history_index::step_commit(index, current, step));
        let Some(id) = target else {
            return Task::none();
        };
        let selected = self.update(Message::Select(Selection::Commit { id: id.clone() }));
        Task::batch([selected, self.reveal_commit(&id)])
    }

    /// How high a commit is in the history as it is drawn now.
    pub(crate) fn history_row_height(&self) -> f32 {
        if self.settings.history_cards {
            crate::commit_graph::CARD_HEIGHT
        } else {
            crate::commit_graph::ROW_HEIGHT
        }
    }

    /// Scroll the graph so that the commit `id` is in view.
    pub(crate) fn reveal_commit(&mut self, id: &str) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        let row_height = self.history_row_height();
        let layout = session.history_layout.borrow();
        // Just loaded and not drawn yet: its place in whole rows, which only an unfiltered graph has.
        let unfiltered = session.branch_filter.is_none() && session.author_filter.is_none() && self.history_query.trim().is_empty();
        let nodes = &session.state.dag_nodes;
        let undrawn = || nodes.iter().position(|node| node.commit_id == id).filter(|_| unfiltered).map(|at| at as f32 * row_height);
        let top = layout.top_of(id).or_else(undrawn);
        let drawn = layout.rows.last().map_or(0.0, |(_, last)| last + row_height);
        let content = if unfiltered { drawn.max(nodes.len() as f32 * row_height) } else { drawn };
        drop(layout);
        // The graph says how tall it is once it is scrolled: until then it is taken to be short.
        let height = if self.history_viewport > 0.0 { self.history_viewport } else { UNSCROLLED_ROWS * row_height };
        let Some(y) = top.and_then(|top| reveal_offset_for(top, self.history_scroll, height, row_height)) else {
            return Task::none();
        };
        // The same bookkeeping as a wheel scroll, then move the list itself. The index and its
        // generation are untouched: this is a scroll, not a change.
        let scrolled = self.handle(Message::HistoryScrolled { x: self.history_x, offset: y, height: self.history_viewport, content });
        Task::batch([
            scrolled,
            iced::widget::scrollable::scroll_to(
                iced::widget::scrollable::Id::new(HISTORY_SCROLL_ID),
                iced::widget::scrollable::AbsoluteOffset { x: self.history_x, y },
            ),
        ])
    }

    fn walk_changes(&mut self, key: ListKeyName, step: i32, shift: bool) -> Task<Message> {
        let as_tree = self.files_as_tree;
        let Some(session) = self.active_session_mut() else {
            return Task::none();
        };
        let selected = match &session.selection {
            Some(Selection::File { path, place }) => Some(MarkedFile { path: path.clone(), place: *place }),
            _ => None,
        };
        if step == 0 {
            // Folders exist only in the tree.
            let Some(file) = selected.filter(|_| as_tree) else {
                return Task::none();
            };
            let Some(parent) = crate::changes::parent_prefix(&file.path) else {
                return Task::none();
            };
            if key == ListKeyName::Left {
                session.collapsed_dirs.insert((file.place, parent));
            } else {
                let mut folder = Some(parent);
                while let Some(prefix) = folder {
                    folder = crate::changes::parent_prefix(&prefix);
                    session.collapsed_dirs.remove(&(file.place, prefix));
                }
            }
            return Task::none();
        }
        let Some(status) = session.state.current_status.as_ref() else {
            return Task::none();
        };
        let order = crate::changes::visible_files(
            status,
            as_tree,
            &session.collapsed_sections,
            &session.collapsed_dirs,
            &session.change_filter,
            session.state.settings.show_untracked,
        );
        let Some(target) = crate::changes::step_file(&order, selected.as_ref(), step) else {
            return Task::none();
        };
        // Shift extends from the last plain pick; the first move has only the selection.
        if shift && session.selection_anchor.is_none() {
            session.selection_anchor = selected;
        }
        let modifiers = if shift { iced::keyboard::Modifiers::SHIFT } else { iced::keyboard::Modifiers::empty() };
        session.marked_files = select_files(session, target.clone(), modifiers, as_tree);
        self.update(Message::Select(Selection::File { path: target.path, place: target.place }))
    }

    /// Scroll the history to the active tab's anchor commit and the diff to its offset.
    fn restore_scroll(&mut self) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        let history = session.anchored_history_offset();
        let diff = session.diff_offset;
        // The list is one widget for every tab.
        let file = session.file_history.as_ref().map_or_else(Task::none, |file| crate::file_history::scroll_to(file.offset));
        let blame = session.blame.as_ref().map_or_else(Task::none, |blame| crate::blame::scroll_to(blame.x, blame.offset));
        self.history_scroll = history;
        Task::batch([
            file,
            blame,
            iced::widget::scrollable::scroll_to(
                iced::widget::scrollable::Id::new(HISTORY_SCROLL_ID),
                iced::widget::scrollable::AbsoluteOffset { x: self.history_x, y: history },
            ),
            iced::widget::scrollable::scroll_to(
                iced::widget::scrollable::Id::new(DIFF_SCROLL_ID),
                iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: diff },
            ),
        ])
    }

    /// Lift the terminal out before the window is rebuilt for another repository.
    fn take_terminal(&mut self) -> KeptTerminal {
        KeptTerminal {
            pty: self.pty.take(),
            pty_error: self.pty_error.take(),
            pty_program: std::mem::take(&mut self.pty_program),
            pty_next_id: self.pty_next_id,
            console: std::mem::replace(&mut self.console, crate::terminal::Console::new()),
            log: std::mem::take(&mut self.terminal_log),
            open: self.terminal_open,
            height: self.terminal_height,
            input: std::mem::take(&mut self.shell_input),
            busy: self.shell_busy,
            pid: self.shell_pid,
            run: self.shell_run,
        }
    }

    /// Put the terminal back after a rebuild. The next command runs in the new repository,
    /// like opening a project in an editor; a command still running keeps streaming here.
    fn restore_terminal(&mut self, kept: KeptTerminal) {
        self.pty = kept.pty;
        self.pty_error = kept.pty_error;
        self.pty_program = kept.pty_program;
        self.pty_next_id = kept.pty_next_id;
        self.console = kept.console;
        self.terminal_log = kept.log;
        self.terminal_open = kept.open;
        self.terminal_height = kept.height;
        self.shell_input = kept.input;
        self.shell_busy = kept.busy;
        self.shell_pid = kept.pid;
        self.shell_run = kept.run;
        self.shell_cwd = None;
    }

    /// Copy a console change into the text editor. Appends go on the end, which also scrolls
    /// to the newest line; a trim redraws the whole log.
    fn mirror_console(&mut self, change: ConsoleChange) {
        use text_editor::{Action, Edit, Motion};
        match change {
            ConsoleChange::Trimmed => {
                self.terminal_log = text_editor::Content::with_text(&self.console.text());
                self.terminal_log.perform(Action::Move(Motion::DocumentEnd));
            }
            ConsoleChange::Appended { text, first } => {
                let text = if first { text } else { format!("\n{text}") };
                self.terminal_log.perform(Action::Move(Motion::DocumentEnd));
                self.terminal_log
                    .perform(Action::Edit(Edit::Paste(Arc::new(text))));
            }
        }
    }

    fn console_line(&mut self, kind: LineKind, text: &str) {
        let change = self.console.push(kind, text);
        self.mirror_console(change);
    }

    /// Where the next command runs: the folder the last `cd` left, else the active tab.
    pub(crate) fn shell_folder(&self) -> Option<String> {
        self.shell_cwd
            .clone()
            .or_else(|| self.active_session().map(|session| session.path.clone()))
    }

    /// The prompt for the folder the next command runs in, with the branch when that folder
    /// is inside the active tab's worktree.
    pub(crate) fn shell_prompt(&self) -> String {
        let folder = self.shell_folder().unwrap_or_default();
        let branch = self.active_session().and_then(|session| {
            let inside = folder_is_inside(&folder, &session.path);
            inside.then(|| crate::view::current_branch(&session.state.branches))
        });
        crate::terminal::prompt(&folder, branch.as_deref())
    }

    fn submit_shell(&mut self) -> Task<Message> {
        if self.shell_busy {
            return Task::none();
        }
        let command = self.shell_input.trim().to_string();
        let prompt = self.shell_prompt();
        self.shell_input.clear();
        // An empty line prints a fresh prompt, as a shell does.
        self.console_line(LineKind::Prompt, &format!("{prompt}{command}"));
        if command.is_empty() {
            return Task::none();
        }
        self.console.remember(&command);
        match crate::terminal::builtin(&command) {
            Some(crate::terminal::Builtin::Clear) => return self.update(Message::ClearTerminal),
            Some(crate::terminal::Builtin::Exit) => {
                self.terminal_open = false;
                return Task::none();
            }
            None => {}
        }
        let Some(cwd) = self.shell_folder() else {
            self.console_line(LineKind::Note, "Open a repository before running commands.");
            return Task::none();
        };
        self.shell_busy = true;
        self.shell_run = self.shell_run.wrapping_add(1);
        self.shell_last_error = None;
        self.shell_stopped = false;
        self.begin_activity_in(
            &cwd,
            crate::activity::Lane::Terminal,
            crate::activity::Action::new("Terminal", crate::session::basename(&cwd).to_string(), command.clone()),
        );
        let run = self.shell_run;
        Task::run(shell_stream(cwd, command), move |event| Message::Shell(run, event))
    }

    fn shell_event(&mut self, run: u64, event: ShellEvent) -> Task<Message> {
        if run != self.shell_run {
            return Task::none();
        }
        match event {
            ShellEvent::Started(pid) => {
                self.shell_pid = Some(pid);
                Task::none()
            }
            ShellEvent::Line { error, text } => {
                let kind = if error { LineKind::Error } else { LineKind::Output };
                if error && !text.trim().is_empty() {
                    self.shell_last_error = Some(text.trim().to_string());
                }
                self.console_line(kind, &text);
                Task::none()
            }
            ShellEvent::Finished { cwd, code } => {
                self.shell_busy = false;
                self.shell_pid = None;
                let outcome = match (self.shell_stopped, code) {
                    (true, _) => core_domain::ActivityOutcome::Stopped,
                    (false, Some(0)) => core_domain::ActivityOutcome::Succeeded,
                    (false, code) => core_domain::ActivityOutcome::Failed(
                        self.shell_last_error.take().unwrap_or_else(|| match code {
                            Some(code) => format!("exit code {code}"),
                            None => "ended without an exit code".to_string(),
                        }),
                    ),
                };
                let saved = self.finish_activity(&crate::activity::Lane::Terminal, outcome);
                if let Some(cwd) = cwd {
                    self.shell_cwd = Some(cwd);
                }
                // The command may have changed the repository (checkout, commit, stash…).
                // Reload the tab whose worktree it ran in, so the window catches up.
                let folder = self.shell_folder().unwrap_or_default();
                let refresh = self
                    .sessions
                    .iter()
                    .find(|session| folder_is_inside(&folder, &session.path))
                    .map(WorktreeSession::key);
                let focus = Task::batch([focus_shell(), saved]);
                match refresh {
                    Some(path) => Task::batch([focus, self.update(Message::RefreshSession(path))]),
                    None => focus,
                }
            }
        }
    }

    /// Open the Compare window on `path`, or on the selected file, or on the first change.
    fn open_compare(&mut self, path: Option<String>, against: Option<String>) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        let status = session.state.current_status.as_ref();
        let selected = match session.selection.as_ref() {
            Some(crate::selection::Selection::File { path, .. }) => Some(path.clone()),
            _ => None,
        };
        let path = path
            .or(selected)
            .or_else(|| crate::compare::changed_paths(status).into_iter().next())
            .unwrap_or_default();
        let conflicted = crate::compare::is_conflicted(status, &path);
        let state = CompareState::open(session.path.clone(), path, conflicted, against);
        // Which merge tool a conflicted file could open in: read off-thread, once per opening.
        let repo = session.adapter.clone();
        let session_path = session.path.clone();
        let find_tool = Task::perform(crate::jobs::merge_tool_in_background(repo), move |result| {
            Message::MergeToolFound { session_path: session_path.clone(), result }
        });
        self.close_prompts();
        self.context_menu = None;
        self.compare = Some(state);
        // Keys belong to the Compare window now, not the Diff pane underneath it.
        self.diff_focus = None;
        Task::batch([self.run_compare(), find_tool])
    }

    /// Close the Compare window, and the palette when it was picking for it.
    pub(crate) fn close_compare(&mut self) {
        if self.palette.as_ref().is_some_and(|palette| palette.purpose.for_compare()) {
            self.palette = None;
        }
        if self.diff_focus == Some(crate::diff_select::Surface::Compare) {
            self.diff_focus = None;
        }
        if self.diff_find.as_ref().is_some_and(|find| find.surface == crate::diff_select::Surface::Compare) {
            self.diff_find = None;
        }
        self.compare = None;
    }

    /// Ask git for the open compare. A newer request makes an older answer stale.
    fn run_compare(&mut self) -> Task<Message> {
        let Some(compare) = &self.compare else {
            return Task::none();
        };
        let path = compare.path.trim().to_string();
        let query = crate::compare::query(&compare.left, &compare.right);
        let repo = self
            .sessions
            .iter()
            .find(|session| session.path == compare.session_path)
            .map(|session| session.adapter.clone());
        self.compare_generation = self.compare_generation.wrapping_add(1);
        let generation = self.compare_generation;
        let Some(compare) = &mut self.compare else {
            return Task::none();
        };
        compare.generation = generation;
        let (Some(repo), Some((left, right, reversed)), false) = (repo, query, path.is_empty()) else {
            compare.loading = false;
            compare.result = None;
            return Task::none();
        };
        compare.loading = true;
        Task::perform(compare_in_background(repo, path, left, right, self.settings.diffs.line_ends), move |result| {
            Message::CompareLoaded {
                generation,
                result: result.map(|patch| {
                    if reversed {
                        crate::compare::reverse(patch)
                    } else {
                        patch
                    }
                }),
            }
        })
    }

    /// What the window is working on right now, in words, or `None` when it is idle. The
    /// most specific thing known wins: a named git action before a plain "Loading".
    pub(crate) fn busy_label(&self) -> Option<String> {
        if let Some(progress) = &self.open_progress {
            return Some(format!("Opening {}…", basename(&progress.path)));
        }
        if self.opening {
            return Some("Setting up the repository…".to_string());
        }
        if let Some(path) = &self.worktree_opening {
            return Some(match &self.tab_restore {
                TabRestore::Opening { queue, .. } if queue.is_empty() => {
                    format!("Restoring worktree tabs: {}…", basename(path))
                }
                TabRestore::Opening { queue, .. } => {
                    format!("Restoring worktree tabs: {} ({} more)…", basename(path), queue.len())
                }
                _ => format!("Opening worktree {}…", basename(path)),
            });
        }
        if let Some(entry) = self.activity.running() {
            return Some(crate::activity::running_label(&entry.record));
        }
        if let Some((dialog, run)) = self.clone_dialog.as_ref().and_then(|dialog| Some((dialog, dialog.running.as_ref()?))) {
            return Some(match run.percent {
                Some(percent) => format!("Cloning {}: {} {percent}%…", dialog.name.trim(), run.stage),
                None => format!("Cloning {}…", dialog.name.trim()),
            });
        }
        if self.shell_busy {
            return Some("Running command…".to_string());
        }
        if self.worktree_busy {
            return Some("Updating worktrees…".to_string());
        }
        if self.agent_busy {
            return Some("Writing a commit message…".to_string());
        }
        if self.agent_models_loading {
            return Some("Loading models…".to_string());
        }
        if self.front_tab_awaited {
            return Some("Restoring worktree tabs…".to_string());
        }
        let front = self.active_session();
        if let Some(session) = front.filter(|session| session.state.loading) {
            return Some(format!("Loading {}…", basename(&session.path)));
        }
        if let Some(session) = self.sessions.iter().find(|session| session.state.loading) {
            return Some(format!("Loading {} in the background…", basename(&session.path)));
        }
        if self.compare.as_ref().is_some_and(|compare| compare.loading) {
            return Some("Comparing…".to_string());
        }
        if let Some(session) = front.filter(|session| session.history_more_pending) {
            return Some(format!("Reading history: {} commits so far…", session.state.commits.len()));
        }
        None
    }

    /// The work the window must not be disturbed during, in words: opening a repository or a
    /// worktree, putting tabs back, and anything the tab in front is running or reading.
    /// Background tabs and older history streaming in never hold the window.
    pub(crate) fn holding_label(&self) -> Option<String> {
        let held = self.opening
            || self.open_progress.is_some()
            || self.worktree_opening.is_some()
            || matches!(self.tab_restore, TabRestore::Opening { .. })
            || self.front_tab_awaited
            || self.active_session().is_some_and(|session| session.state.loading && !session.quiet_load);
        if !held {
            return None;
        }
        Some(self.busy_label().unwrap_or_else(|| "Working…".to_string()))
    }

    /// The loading card's text and how long the work has run, once it has run long enough to
    /// be worth covering the window for. A refresh that lands at once never flashes a card.
    pub(crate) fn loading_card(&self) -> Option<(String, u64)> {
        let since = self.held_since?;
        let elapsed = since.elapsed();
        if elapsed < HOLD_CARD_AFTER {
            return None;
        }
        Some((self.holding_label()?, elapsed.as_secs()))
    }

    /// Where the Clone window starts: the folder in Settings, else where the last clone went, else beside the repository on
    /// screen, else beside a known one, else the home folder.
    fn default_clone_parent(&self) -> String {
        let beside = |path: &str| std::path::Path::new(path).parent().map(|parent| parent.to_string_lossy().into_owned());
        let chosen = self.settings.clone_folder.trim();
        Some(chosen.to_string())
            .filter(|chosen| !chosen.is_empty())
            .or_else(|| self.last_clone_parent.clone())
            .or_else(|| self.workspace_path.as_deref().and_then(beside))
            .or_else(|| self.settings.recent_repositories.first().and_then(|path| beside(path)))
            .or_else(|| std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).ok())
            .unwrap_or_default()
    }

    /// Label for the status strip: the work in flight, or "Ready".
    pub(crate) fn activity_label(&self) -> String {
        self.busy_label().unwrap_or_else(|| "Ready".to_string())
    }

    pub(crate) fn activity_busy(&self) -> bool {
        self.busy_label().is_some()
    }

    fn confirm_branch(&mut self) -> Task<Message> {
        let Some(prompt) = self.branch_prompt.clone() else {
            return Task::none();
        };
        let action = match prompt {
            BranchPrompt::Create {
                start,
                name,
                checkout,
                publish,
            } => {
                let name = name.trim().to_string();
                if name.is_empty() {
                    return Task::none();
                }
                if !self.start_point_exists(&start) {
                    return self.branch_is_gone();
                }
                let remote = self.publish_box_remote().map(str::to_string);
                let branch = name.clone();
                let follow = self.name_from_remote(&start) == Some(name.as_str());
                let task = self.run_branch_then(BranchAction::Create { name, start, follow }, checkout);
                if let (true, true, Some(remote)) = (checkout, publish, remote) {
                    if let Some(session) = self.active_session_mut().filter(|session| session.pending_checkout.is_some()) {
                        session.pending_publish = Some(crate::session::PendingPublish { remote, branch });
                    }
                }
                return task;
            }
            BranchPrompt::Rename { from, to } => {
                let to = to.trim().to_string();
                if to.is_empty() || to == from {
                    return Task::none();
                }
                if !self.has_local_branch(&from) {
                    return self.branch_is_gone();
                }
                BranchAction::Rename { from, to }
            }
            // Enter on the prompt takes the default: bring the changes along.
            BranchPrompt::Switch { .. } => return self.update(Message::SwitchBringingChanges),
        };
        self.run_branch(action)
    }

    fn branch_is_gone(&mut self) -> Task<Message> {
        self.branch_prompt = None;
        self.history_prompt = None;
        self.error = Some("That branch is no longer there.".to_string());
        Task::none()
    }

    /// A start point the window still lists: HEAD, a local or remote branch, a tag, a stash
    /// commit, or a loaded commit. Remote starts used to be refused here although the dialog
    /// offered them, so "New branch" from a remote failed with "no longer there".
    fn start_point_exists(&self, start: &str) -> bool {
        let Some(session) = self.active_session() else {
            return false;
        };
        start == "HEAD"
            || session.local_branch(start).is_some()
            || session.remote_branch(start).is_some()
            || session.state.tags.iter().any(|tag| tag.name == start)
            || session.state.stashes.iter().any(|stash| stash.commit_id == start)
            || session.commit_loaded(start)
    }

    fn has_local_branch(&self, name: &str) -> bool {
        self.active_session()
            .is_some_and(|session| session.local_branch(name).is_some())
    }

    fn local_branch_is_head(&self, name: &str) -> Option<bool> {
        self.active_session()
            .and_then(|session| session.local_branch(name).map(|branch| branch.is_head))
    }

    fn commit_is_loaded(&self, id: &str) -> bool {
        self.active_session()
            .is_some_and(|session| session.commit_loaded(id))
    }

    /// The local branch whose tip is `id`, when exactly one is.
    fn only_local_branch_at(&self, id: &str) -> Option<String> {
        let session = self.active_session()?;
        let mut at = session.state.branches.iter().filter(|branch| !branch.is_remote && branch.tip == id);
        match (at.next(), at.next()) {
            (Some(branch), None) => Some(branch.name.clone()),
            _ => None,
        }
    }

    fn edit_marked(&mut self, stage: bool) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        let paths = filtered_marked_paths(session, stage);
        if paths.is_empty() {
            Task::none()
        } else if stage {
            self.update(Message::EditWorktree(WorktreeEdit::Stage(paths)))
        } else {
            self.update(Message::EditWorktree(WorktreeEdit::Unstage(paths)))
        }
    }

    fn run_branch(&mut self, action: BranchAction) -> Task<Message> {
        self.run_branch_then(action, true)
    }

    /// `git push --set-upstream -- <remote> HEAD` in `key`'s worktree, held like any git
    /// action. `branch` names what is published in the activity entry. The caller checks
    /// that no git action is running; this sets `loading` for the publish.
    fn start_publish(&mut self, key: &SessionKey, remote: String, branch: String) -> Task<Message> {
        let Some(session) = self.session_mut_for(key) else {
            return Task::none();
        };
        let repo = session.adapter.clone();
        let key = session.key();
        let path = key.path.clone();
        session.state.loading = true;
        self.error = None;
        self.begin_activity(
            &path,
            crate::activity::Action::new(
                "Publish",
                format!("{branch} to {remote}"),
                format!("git push --set-upstream {remote} HEAD"),
            ),
        );
        Task::perform(publish_in_background(repo, remote), move |result| {
            Message::PushFinished(key.clone(), result)
        })
    }

    /// The name a new branch from `start` takes, and follows it under: a remote branch's own,
    /// while Settings has it so.
    fn name_from_remote<'a>(&self, start: &'a str) -> Option<&'a str> {
        let session = self.active_session().filter(|_| self.settings.git.branch_from_remote_follows)?;
        session.remote_branch(start).map(|_| crate::context_menu::local_name_for_remote(start))
    }

    fn new_branch_prompt(&self, start: String) -> BranchPrompt {
        let name = self.name_from_remote(&start).filter(|name| !self.has_local_branch(name)).unwrap_or_default().to_string();
        BranchPrompt::Create { start, name, checkout: true, publish: false }
    }

    /// What the Create dialog says of a remote start's name and upstream.
    pub(crate) fn new_branch_note(&self) -> Option<String> {
        let Some(BranchPrompt::Create { start, name, .. }) = &self.branch_prompt else {
            return None;
        };
        let own = self.name_from_remote(start)?;
        let name = name.trim();
        Some(if self.has_local_branch(own) && (name.is_empty() || name == own) {
            format!("You already have a branch named {own}, so give this one another name.")
        } else if name == own {
            format!("Follows {start}: Pull and Push use it.")
        } else {
            format!("Under another name it does not follow {start}. Push publishes it under its own.")
        })
    }

    /// The remote the Create dialog offers to publish to: none without a remote, or with
    /// several and none of them `origin` (as Push's Publish).
    pub(crate) fn publish_box_remote(&self) -> Option<&str> {
        crate::tracking::publish_remote(&self.active_session()?.state.remotes)
    }

    /// Runs a branch job. A create checks the new branch out afterwards only when `checkout`.
    fn run_branch_then(&mut self, action: BranchAction, checkout: bool) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        if session.state.loading {
            return Task::none();
        }
        let repo = session.adapter.clone();
        let key = session.key();
        let path = key.path.clone();
        let session = self.session_mut();
        session.pending_checkout = match &action {
            BranchAction::Create { name, .. } if checkout => Some(name.clone()),
            BranchAction::Create { .. } | BranchAction::Rename { .. } => None,
        };
        // A create that publishes sets this again after; nothing else publishes.
        session.pending_publish = None;
        session.state.loading = true;
        self.branch_prompt = None;
        self.history_prompt = None;
        self.confirm_discard = None;
        self.confirm_drop = None;
        self.error = None;
        self.begin_activity(&path, crate::activity::branch_action(&action));
        Task::perform(branch_in_background(repo, action), move |result| {
            Message::BranchFinished(key.clone(), result)
        })
    }

    fn ask_history(&mut self, ask: HistoryAsk) -> Task<Message> {
        self.branch_list_open = false;
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        if session.state.loading {
            self.error = Some(WAIT_FOR_GIT.to_string());
            return Task::none();
        }
        let visible = session.shown_selection();
        let prompt = match ask {
            HistoryAsk::CherryPick | HistoryAsk::Revert | HistoryAsk::Reset => {
                let Selection::Commit { id } = visible else {
                    return Task::none();
                };
                if !session.commit_loaded(&id) {
                    return Task::none();
                }
                match ask {
                    HistoryAsk::CherryPick => HistoryPrompt::CherryPick { id },
                    HistoryAsk::Revert => HistoryPrompt::Revert { id },
                    _ => HistoryPrompt::Reset { id },
                }
            }
            HistoryAsk::Merge | HistoryAsk::Rebase => {
                // A local branch other than the current one, or a remote-tracking branch
                // (merging origin/development is the everyday case).
                let picked = match visible {
                    Selection::Branch { name, current } if !current && session.local_branch(&name).is_some() => Some(name),
                    Selection::Remote { name } if session.remote_branch(&name).is_some() => Some(name),
                    _ => None,
                };
                // Merge opens with no branch chosen and lets the user pick one in the dialog.
                let name = match (picked, ask) {
                    (Some(name), _) => name,
                    (None, HistoryAsk::Merge) => String::new(),
                    (None, _) => return Task::none(),
                };
                if matches!(ask, HistoryAsk::Merge) {
                    // The box starts as Settings → Git says; the dialog can still change it.
                    HistoryPrompt::Merge { name, no_ff: self.settings.git.merge_no_ff }
                } else {
                    HistoryPrompt::Rebase { name }
                }
            }
        };
        self.confirm_discard = None;
        self.confirm_drop = None;
        self.branch_prompt = None;
        self.history_prompt = Some(prompt);
        Task::none()
    }

    /// Ask before what cannot be taken back in the merge, rebase… that is stopped.
    fn ask_about_operation(&mut self, prompt: HistoryPrompt) -> Task<Message> {
        if self.active_session().is_some_and(|session| !session.state.loading) {
            self.history_prompt = Some(prompt);
        }
        Task::none()
    }

    fn skip_operation(&mut self) -> Task<Message> {
        let Some(operation) = self.current_operation().filter(|operation| operation.can_skip()) else {
            return Task::none();
        };
        let status = self.active_session().and_then(|session| session.state.current_status.as_ref());
        let loses = status.is_some_and(|status| {
            [&status.conflicted_files, &status.staged_files, &status.unstaged_files].iter().any(|files| !files.is_empty())
        });
        if loses {
            self.ask_about_operation(HistoryPrompt::Skip(operation))
        } else {
            self.run_history(HistoryAction::Skip(operation))
        }
    }

    /// Push where the user chose. The adapter refuses when the branch no longer follows `upstream`.
    fn confirm_push_elsewhere(&mut self, own_name: bool) -> Task<Message> {
        let Some(HistoryPrompt::PushElsewhere { branch, remote, upstream }) = self.history_prompt.clone() else {
            return Task::none();
        };
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        if session.state.loading {
            self.error = Some(WAIT_FOR_GIT.to_string());
            return Task::none();
        }
        let key = session.key();
        let repo = session.adapter.clone();
        self.history_prompt = None;
        if crate::view::current_branch(&self.session().state.branches) != branch {
            self.error = Some(format!("{branch} is no longer checked out here, so nothing was pushed."));
            return Task::none();
        }
        if own_name {
            return self.start_publish(&key, remote, branch);
        }
        self.session_mut().state.loading = true;
        self.error = None;
        let there = upstream.strip_prefix(&format!("{remote}/")).unwrap_or(&upstream);
        let command = format!("git push {remote} HEAD:{there}");
        self.begin_activity(&key.path, crate::activity::Action::new("Push", format!("{branch} to {upstream}"), command));
        Task::perform(push_to_upstream_in_background(repo, upstream), move |result| {
            Message::PushFinished(key.clone(), result)
        })
    }

    /// What the tab in front is waiting on a server for, by its title in Activity.
    pub(crate) fn cancellable(&self) -> Option<&str> {
        let session = self.active_session().filter(|session| session.state.loading)?;
        self.activity.talking_to_a_server(&crate::activity::Lane::Worktree(session.key().path))
    }

    fn confirm_cherry_pick(&mut self) -> Task<Message> {
        let Some(HistoryPrompt::CherryPick { id }) = self.history_prompt.clone() else {
            return Task::none();
        };
        if !self.commit_is_loaded(&id) {
            return self.commit_is_gone();
        }
        self.run_history(HistoryAction::CherryPick { id })
    }

    /// Ask to revert the selected commit. While a merge, rebase, cherry-pick or revert is in
    /// progress git would refuse, so the reason is shown instead of a dialog.
    fn ask_revert(&mut self) -> Task<Message> {
        if self.active_session().is_none_or(|session| session.state.loading) {
            return Task::none();
        }
        if let Some(operation) = self.current_operation() {
            self.error = Some(crate::actions::finish_operation_reason(operation).to_string());
            return Task::none();
        }
        self.ask_history(HistoryAsk::Revert)
    }

    fn confirm_revert(&mut self) -> Task<Message> {
        let Some(HistoryPrompt::Revert { id }) = self.history_prompt.clone() else {
            return Task::none();
        };
        if !self.commit_is_loaded(&id) {
            return self.commit_is_gone();
        }
        self.run_history(HistoryAction::Revert { id })
    }

    fn confirm_reset(&mut self, mode: ResetMode) -> Task<Message> {
        let Some(HistoryPrompt::Reset { id }) = self.history_prompt.clone() else {
            return Task::none();
        };
        if !self.commit_is_loaded(&id) {
            return self.commit_is_gone();
        }
        self.run_history(HistoryAction::Reset { id, mode })
    }

    /// Keep the merge preview in step with the Merge dialog: read it when a name is chosen or
    /// changed, drop it when the dialog closes. Called after every message; it does nothing
    /// unless the name asked about changed.
    fn sync_merge_preview(&mut self) -> Task<Message> {
        let asked = match &self.history_prompt {
            Some(HistoryPrompt::Merge { name, .. }) if !name.is_empty() => name.clone(),
            _ => {
                self.merge_preview = None;
                return Task::none();
            }
        };
        if self.merge_preview.as_ref().is_some_and(|(name, _)| *name == asked) {
            return Task::none();
        }
        let Some(repo) = self.active_session().map(|session| session.adapter.clone()) else {
            return Task::none();
        };
        self.merge_preview = Some((asked.clone(), MergePreviewState::Looking));
        Task::perform(crate::jobs::merge_preview_in_background(repo, asked.clone()), move |result| {
            Message::MergePreviewLoaded { name: asked.clone(), result }
        })
    }

    fn confirm_merge(&mut self) -> Task<Message> {
        let Some(HistoryPrompt::Merge { name, no_ff }) = self.history_prompt.clone() else {
            return Task::none();
        };
        let preview = self.merge_preview.as_ref().filter(|(asked, _)| *asked == name).map(|(_, state)| state);
        if !merge_button_state(&name, preview).0 {
            return Task::none();
        }
        self.confirm_branch_history(name, Some(no_ff))
    }

    fn confirm_rebase(&mut self) -> Task<Message> {
        let Some(HistoryPrompt::Rebase { name }) = self.history_prompt.clone() else {
            return Task::none();
        };
        self.confirm_branch_history(name, None)
    }

    /// `merge` is `Some(no_ff)` for a merge, `None` for a rebase.
    fn confirm_branch_history(&mut self, name: String, merge: Option<bool>) -> Task<Message> {
        match self.local_branch_is_head(&name) {
            Some(true) => {
                self.history_prompt = None;
                self.error = Some(if merge.is_some() {
                    "The current branch cannot be merged.".to_string()
                } else {
                    "The current branch cannot be rebased.".to_string()
                });
                Task::none()
            }
            Some(false) => match merge {
                Some(no_ff) => self.run_history(HistoryAction::Merge { name, no_ff }),
                None => self.run_history(HistoryAction::Rebase { name }),
            },
            None if self
                .active_session()
                .is_some_and(|session| session.remote_branch(&name).is_some()) =>
            {
                match merge {
                    Some(no_ff) => self.run_history(HistoryAction::Merge { name, no_ff }),
                    None => self.run_history(HistoryAction::Rebase { name }),
                }
            }
            // A commit from the graph merges by its id; a rebase still needs a branch.
            None if merge.is_some() && is_hex_commit_id(&name) && self.commit_is_loaded(&name) => {
                self.run_history(HistoryAction::Merge { name, no_ff: merge.unwrap_or(false) })
            }
            None => self.branch_is_gone(),
        }
    }

    fn commit_is_gone(&mut self) -> Task<Message> {
        self.history_prompt = None;
        self.error = Some("That commit is no longer there.".to_string());
        Task::none()
    }

    fn run_history(&mut self, action: HistoryAction) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        // The dialog stays open, so the action can be confirmed again once git is done.
        if session.state.loading {
            self.error = Some(WAIT_FOR_GIT.to_string());
            return Task::none();
        }
        let repo = session.adapter.clone();
        let key = session.key();
        let path = key.path.clone();
        self.follow_stopped_tidy(action.goes_on());
        self.history_prompt = None;
        self.branch_prompt = None;
        self.confirm_discard = None;
        self.confirm_drop = None;
        self.session_mut().state.loading = true;
        self.error = None;
        self.begin_activity(&path, crate::activity::history_action(&action));
        let look = self.merge_tool_look();
        Task::perform(history_in_background(repo, action, look), move |result| {
            Message::HistoryFinished(key.clone(), result)
        })
    }

    /// Stage, unstage, untrack, commit or amend in the active tab. A blank message, or an
    /// amend with no HEAD to check against, runs nothing.
    fn run_worktree_edit(&mut self, edit: WorktreeEdit) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        if session.state.loading {
            return Task::none();
        }
        let refused = match &edit {
            WorktreeEdit::Commit(message) => message.trim().is_empty(),
            WorktreeEdit::Amend { message, expected_head } => {
                message.trim().is_empty() || expected_head.is_empty()
            }
            WorktreeEdit::Stage(_) | WorktreeEdit::Unstage(_) | WorktreeEdit::Untrack { .. } => false,
        };
        if refused {
            return Task::none();
        }
        let repo = session.adapter.clone();
        let key = session.key();
        let path = key.path.clone();
        self.session_mut().state.loading = true;
        self.error = None;
        self.begin_activity(&path, crate::activity::edit_action(&edit));
        let report = edit.clone();
        Task::perform(edit_in_background(repo, edit), move |result| {
            Message::WorktreeEditFinished(key.clone(), report.clone(), result)
        })
    }

    /// Tick or untick Amend. Ticking fills an empty draft from the HEAD commit, so its
    /// message is edited rather than retyped: at once from the history (the summary line), then
    /// with the full message once it is read. Before the first commit there is nothing to amend.
    fn toggle_amend(&mut self) -> Task<Message> {
        let Some(session) = self.active_session_mut() else {
            return Task::none();
        };
        if session.amending.take().is_some() {
            return Task::none();
        }
        let Some(head) = session.seen_head().map(str::to_string) else {
            return Task::none();
        };
        session.amending = Some(head.clone());
        if !session.draft_is_empty() {
            return Task::none();
        }
        let (summary, body) = listed_amend_draft(session, &head);
        session.commit_message = summary;
        session.commit_body = text_editor::Content::with_text(&body);
        let repo = session.adapter.clone();
        let key = session.key();
        Task::perform(commit_message_in_background(repo, head.clone()), move |result| {
            Message::AmendMessageLoaded(key.clone(), head.clone(), result)
        })
    }

    /// The full HEAD message arrived. It replaces the quick fill only while that fill is
    /// untouched and Amend is still ticked on `head`. A failed read keeps the
    /// quick fill and says nothing: the summary is there to edit.
    fn fill_amend_draft(&mut self, key: &SessionKey, head: &str, result: Result<String, DomainError>) {
        let Ok(message) = result else {
            return;
        };
        let Some(session) = self.session_mut_for(key) else {
            return;
        };
        let typed = (
            session.commit_message.clone(),
            session.commit_body.text().trim_end().to_string(),
        ) != listed_amend_draft(session, head);
        if session.amending.as_deref() != Some(head) || typed {
            return;
        }
        let (summary, body) = crate::session::split_summary_and_body(&message);
        session.commit_message = summary;
        session.commit_body = text_editor::Content::with_text(&body);
    }

    /// The user said yes to amending a pushed HEAD. The amend is checked against the HEAD
    /// the prompt was opened for, not whatever the tab shows now.
    fn confirm_amend(&mut self) -> Task<Message> {
        let Some(HistoryPrompt::AmendPushed { id }) = self.history_prompt.clone() else {
            return Task::none();
        };
        self.history_prompt = None;
        let Some(WorktreeEdit::Amend { message, .. }) = self.active_session().map(WorktreeSession::commit_edit) else {
            return Task::none();
        };
        self.run_worktree_edit(WorktreeEdit::Amend { message, expected_head: id })
    }

    /// Open the force push confirm when the active tab's branch has diverged from its
    /// upstream because it was rewritten here. With Settings → Git → "push with lease without
    /// asking" on, go straight to the push instead: the same checks below decide it may run, and
    /// the same lease (and includes check) guards it, so only the question is skipped.
    fn ask_force_push(&mut self) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        if session.state.loading {
            return Task::none();
        }
        let Some(tracking) = session.state.current_status.as_ref().and_then(|status| status.tracking.as_ref()) else {
            return Task::none();
        };
        // The Push button's own decision: diverged, and rewritten here.
        let plan = crate::tracking::push_kind(session.state.current_status.as_ref(), &session.state.remotes);
        if plan != Ok(crate::tracking::PushKind::ForcePush) {
            return Task::none();
        }
        let prompt = HistoryPrompt::ForcePush {
            upstream: tracking.upstream.clone(),
            ahead: tracking.ahead,
            behind: tracking.behind,
        };
        self.close_prompts();
        self.history_prompt = Some(prompt);
        if self.settings.git.push_rewritten_without_asking {
            return self.confirm_force_push();
        }
        Task::none()
    }

    /// The user said yes to the force push confirm.
    fn confirm_force_push(&mut self) -> Task<Message> {
        let Some(HistoryPrompt::ForcePush { upstream, .. }) = self.history_prompt.clone() else {
            return Task::none();
        };
        self.history_prompt = None;
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        if session.state.loading {
            return Task::none();
        }
        let repo = session.adapter.clone();
        let key = session.key();
        let path = key.path.clone();
        self.session_mut().state.loading = true;
        self.error = None;
        let action = crate::activity::force_push_action(&upstream, &self.session().state.remotes);
        self.begin_activity(&path, action);
        // The upstream the dialog named, not whatever the tab shows now: the adapter refuses
        // when the branch no longer tracks it.
        Task::perform(force_push_in_background(repo, upstream), move |result| {
            Message::ForcePushFinished(key.clone(), result)
        })
    }

    /// Undo the HEAD commit the view showed as `seen`: at once when it is on no remote,
    /// after a confirmation when it is. Either way `seen` is the HEAD the adapter expects.
    fn ask_undo_commit(&mut self, seen: String) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        if session.state.loading || seen.is_empty() {
            return Task::none();
        }
        if let Some(operation) = session.state.current_status.as_ref().and_then(|status| status.operation) {
            self.error = Some(crate::actions::finish_operation_reason(operation).to_string());
            return Task::none();
        }
        if session.head_is_merge() {
            self.error = Some(crate::actions::MERGE_HEAD_REASON.to_string());
            return Task::none();
        }
        if session.head_is_on_a_remote(&seen) {
            self.close_prompts();
            self.history_prompt = Some(HistoryPrompt::UndoPushed { id: seen });
            return Task::none();
        }
        self.run_undo_commit(seen)
    }

    fn run_undo_commit(&mut self, expected_head: String) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        if session.state.loading {
            return Task::none();
        }
        let repo = session.adapter.clone();
        let key = session.key();
        let path = key.path.clone();
        let (subject, _) = listed_amend_draft(session, &expected_head);
        self.close_prompts();
        self.session_mut().state.loading = true;
        self.error = None;
        self.begin_activity(&path, crate::activity::undo_commit_action(&expected_head, &subject));
        Task::perform(undo_commit_in_background(repo, expected_head), move |result| {
            Message::UndoCommitFinished(key.clone(), result)
        })
    }

    /// The names of a rebase's two sides, while the tab in front is stopped in one.
    pub(crate) fn rebase_sides(&self) -> Option<&core_domain::RebaseSides> {
        self.active_session()?.state.current_status.as_ref()?.rebase.as_ref()
    }

    fn ask_discard_change(
        &mut self,
        path: String,
        place: FileDisposition,
        is_dir: bool,
    ) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        let Some(status) = session.state.current_status.as_ref() else {
            return Task::none();
        };
        let paths = matching_change_paths(status, place, &path, is_dir);
        if paths.is_empty() {
            return Task::none();
        }
        self.confirm_drop = None;
        self.confirm_discard = Some(paths.into_iter().map(|path| MarkedFile { path, place }).collect());
        Task::none()
    }

    /// Append one `.gitignore` line per unversioned file.
    fn run_ignore_paths(&mut self, paths: Vec<String>) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        if session.state.loading || paths.is_empty() {
            return Task::none();
        }
        let patterns: Vec<String> = paths.iter().map(|path| gitignore_pattern(path, false)).collect();
        let repo = session.adapter.clone();
        let session_key = session.key();
        let session_path = session_key.path.clone();
        self.session_mut().state.loading = true;
        self.error = None;
        self.begin_activity(
            &session_path,
            crate::activity::Action::new("Ignore", patterns.join(", "), "append to .gitignore"),
        );
        Task::perform(append_gitignore_in_background(repo, patterns), move |result| {
            Message::IgnoreFinished(session_key.clone(), result)
        })
    }

    fn run_ignore_change(&mut self, path: String, is_dir: bool) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        if session.state.loading {
            return Task::none();
        }
        let pattern = gitignore_pattern(&path, is_dir);
        let repo = session.adapter.clone();
        let session_key = session.key();
        let session_path = session_key.path.clone();
        self.session_mut().state.loading = true;
        self.error = None;
        self.begin_activity(
            &session_path,
            crate::activity::Action::new("Ignore", pattern.clone(), "append to .gitignore"),
        );
        Task::perform(
            append_gitignore_in_background(repo, vec![pattern]),
            move |result| Message::IgnoreFinished(session_key.clone(), result),
        )
    }

    /// One click selects a branch and filters the log to it (JetBrains). A second click on the
    /// same local branch within [`DOUBLE_CLICK`] checks it out; a click never checks out alone.
    fn ref_clicked(&mut self, name: String, remote: bool) -> Task<Message> {
        let now = std::time::Instant::now();
        let double = self
            .last_ref_click
            .as_ref()
            .is_some_and(|(last, at)| *last == name && now.duration_since(*at) <= DOUBLE_CLICK);
        self.last_ref_click = Some((name.clone(), now));
        // The log filtered to a branch is the graph's. What closing asks for is about the old
        // selection, which this click replaces.
        drop(self.close_file_history());
        let Some(session) = self.active_session_mut() else {
            return Task::none();
        };
        let current = !remote
            && session
                .state
                .branches
                .iter()
                .any(|branch| !branch.is_remote && branch.is_head && branch.name == name);
        session.focus_current_branch = false;
        session.branch_filter = Some(name.clone());
        session.selection = Some(if remote {
            Selection::Remote { name: name.clone() }
        } else {
            Selection::Branch {
                name: name.clone(),
                current,
            }
        });
        if double && !remote && !current {
            self.last_ref_click = None;
            return self.update(Message::CheckoutBranch(name));
        }
        Task::none()
    }

    /// Context-menu actions on refs, stashes and worktrees. Each maps onto an existing message;
    /// actions that ask about "the selection" select their target first, so the dialog is
    /// about the row that was right-clicked.
    /// Whose web page the menu on `target` offers: the repository to ask, the branch, and whether
    /// that is a remote-tracking name. `None` when the menu is for no branch, or for a
    /// repository not opened this run, whose configuration is not read from here.
    fn branch_page_question(&self, target: &ContextTarget) -> Option<(SharedRepository, String, bool)> {
        match target {
            ContextTarget::LocalBranch { name, .. } => Some((Arc::clone(&self.active_session()?.adapter), name.clone(), false)),
            ContextTarget::RemoteBranch { name, .. } => Some((Arc::clone(&self.active_session()?.adapter), name.clone(), true)),
            ContextTarget::Worktree { branch, repository, .. } => {
                if branch.is_empty() || branch.starts_with(crate::sidebar::DETACHED) {
                    return None;
                }
                // Any tab of the repository will do: its worktrees share their configuration.
                let key = core_domain::repository_key(repository);
                let open = self.repository_root().is_some_and(|root| core_domain::repository_key(&root) == key);
                let session = if open {
                    self.active_session()?
                } else {
                    self.parked.iter().find(|entry| entry.key == key)?.sessions.first()?
                };
                Some((Arc::clone(&session.adapter), branch.clone(), false))
            }
            ContextTarget::Repository { path, .. } => self.branch_page_question_at(path),
            ContextTarget::SetRow { item, .. } => self.branch_page_question_at(item.folder()),
            ContextTarget::StripTab { tab, .. } => self.branch_page_question(tab),
            _ => None,
        }
    }

    /// [`Self::branch_page_question`] for the branch checked out in `folder`, when a tab of this
    /// run, on screen or parked, is open on it.
    fn branch_page_question_at(&self, folder: &str) -> Option<(SharedRepository, String, bool)> {
        let parked = self.parked.iter().flat_map(|entry| &entry.sessions);
        let session = self.sessions.iter().chain(parked).find(|session| same_path(&session.path, folder))?;
        let head = session.state.branches.iter().find(|branch| branch.is_head && !branch.is_remote)?;
        Some((Arc::clone(&session.adapter), head.name.clone(), false))
    }

    fn run_object_action(&mut self, kind: crate::context_menu::ContextActionKind) -> Task<Message> {
        use crate::context_menu::ContextActionKind as Kind;
        use crate::ref_admin::RefMessage;
        let select = |this: &mut Self, selection: Selection| {
            if let Some(session) = this.active_session_mut() {
                session.selection = Some(selection);
            }
        };
        match kind {
            Kind::StageFiles(paths) => self.update(Message::EditWorktree(WorktreeEdit::Stage(paths))),
            Kind::UnstageFiles(paths) => self.update(Message::EditWorktree(WorktreeEdit::Unstage(paths))),
            Kind::DiscardFiles(files) => {
                self.confirm_drop = None;
                self.confirm_discard = Some(files);
                Task::none()
            }
            Kind::StashFiles(paths) => self.update(Message::AskStash(paths)),
            Kind::IgnoreFiles(paths) => self.run_ignore_paths(paths),
            Kind::Untrack { paths, ignore } => {
                self.update(Message::EditWorktree(WorktreeEdit::Untrack { paths, ignore }))
            }
            Kind::ResolveConflict { path, side } => self.update(Message::ResolveConflict { path, side }),
            Kind::MarkResolved(path) => self.update(Message::MarkResolved(path)),
            Kind::CheckoutBranch { name } => self.update(Message::CheckoutBranch(name)),
            Kind::CheckoutRemote { remote, local } => {
                if self.has_local_branch(&local) {
                    self.update(Message::CheckoutBranch(local))
                } else {
                    // `git branch <local> <remote>` sets the upstream (branch.autoSetupMerge).
                    self.run_branch_then(BranchAction::Create { name: local, start: remote, follow: true }, true)
                }
            }
            Kind::NewBranchFrom { start } => self.update(Message::AskCreateBranchFrom(start)),
            Kind::NewTag { commit_id } => self.on_ref_message(RefMessage::AskNewTag { commit_id }),
            Kind::DeleteTag { name } => self.on_ref_message(RefMessage::AskDeleteTag { name }),
            Kind::PushTag { remote, name } => self.on_ref_message(RefMessage::PushTag { remote, name }),
            Kind::BlameBefore(version) => version.map_or_else(Task::none, |version| {
                self.update(Message::Blame(crate::blame::BlameMessage::Before(version)))
            }),
            Kind::FileHistory { path, from } => {
                self.update(Message::FileHistory(crate::file_history::FileHistoryMessage::Open { path, from }))
            }
            Kind::Reflog { branch } => {
                self.update(Message::FileHistory(crate::file_history::FileHistoryMessage::OpenReflog { branch: Some(branch) }))
            }
            Kind::AskRef(question) => self.on_ref_message(RefMessage::Ask(question)),
            Kind::FetchAll => self.on_ref_message(RefMessage::FetchAll),
            Kind::MergeIntoCurrent { name } => {
                select(self, branch_or_remote(&name, self.has_local_branch(&name)));
                self.update(Message::AskMerge)
            }
            Kind::RebaseCurrentOnto { name } => {
                select(self, branch_or_remote(&name, self.has_local_branch(&name)));
                self.update(Message::AskRebase)
            }
            Kind::RenameBranch { name } => {
                let current = self.local_branch_is_head(&name).unwrap_or(false);
                select(self, Selection::Branch { name, current });
                self.update(Message::AskRenameBranch)
            }
            Kind::DeleteBranch { name } => {
                select(self, Selection::Branch { name, current: false });
                self.update(Message::AskDeleteBranch)
            }
            Kind::Upstream { branch } => {
                self.update(Message::Refs(crate::ref_admin::RefMessage::Ask(crate::ref_admin::RefQuestion::Upstream(branch))))
            }
            Kind::CherryPick { id } => {
                select(self, Selection::Commit { id });
                self.update(Message::AskCherryPick)
            }
            Kind::Revert { id } => {
                select(self, Selection::Commit { id });
                self.update(Message::AskRevert)
            }
            Kind::MergeCommit { id } => {
                if self.active_session().is_none_or(|session| session.state.loading) {
                    return Task::none();
                }
                // The one local branch at this commit names the merge ("Merge branch 'x'").
                let name = self.only_local_branch_at(&id).unwrap_or(id);
                self.close_prompts();
                self.history_prompt = Some(HistoryPrompt::Merge { name, no_ff: self.settings.git.merge_no_ff });
                Task::none()
            }
            Kind::ResetTo { id } => {
                select(self, Selection::Commit { id });
                self.update(Message::AskReset)
            }
            Kind::UndoCommit { id } => self.ask_undo_commit(id),
            Kind::Tidy { ask, id } => self.on_tidy(crate::tidy::TidyMessage::Ask { ask, id }),
            Kind::CopyText { text } => iced::clipboard::write(text),
            Kind::OpenWorktreeTab { path } => self.update(Message::OpenWorktree(path)),
            Kind::ReviewOutgoing { worktree, branch } => {
                self.on_outgoing(crate::outgoing_window::OutgoingMessage::Review { worktree, branch })
            }
            Kind::NewWorktree { repository, set } => self.ask_create_worktree(Some(repository), set, None),
            Kind::Upkeep { repository, path, upkeep } => self.run_upkeep(repository, path, upkeep),
            Kind::RemoveWorktree { path } => self.update(Message::AskRemoveWorktree { path }),
            Kind::OpenFolder { path } => {
                open_in_file_manager(std::path::Path::new(&path));
                Task::none()
            }
            Kind::PinWorktree { .. } | Kind::UnpinWorktree { .. } | Kind::HideWorktree { .. } | Kind::ShowWorktree { .. } => {
                self.edit_pins_and_hidden(kind)
            }
            Kind::MoveInList { list, item, to } => self.update(Message::ListMoved { list, item, to }),
            Kind::ForgetRepository { path } => self.update(Message::ForgetRepository(path)),
            Kind::EditSet { id } => self.update(Message::AskEditSet(id)),
            Kind::MoveSet { id, to } => self.update(Message::SetMoved { id, to }),
            Kind::DeleteSet { id } => self.update(Message::AskDeleteSet(id)),
            Kind::AddToSet { item } => self.update(Message::AskFileInSet(item)),
            Kind::AddToWorkspace { set, item } => self.update(Message::AddToSet { set, item }),
            Kind::AskKind { repository } => self.update(Message::AskKind(repository)),
            Kind::AskOrganisation { repository } => self.update(Message::AskOrganisation(repository)),
            Kind::SetRepositorySort(sort) => self.update(Message::RepositorySortChosen(sort)),
            Kind::ToggleGroupByKind => self.update(Message::GroupByKindToggled),
            Kind::RenameInSet { set, folder } => self.update(Message::AskRenameSetRow { set, folder }),
            Kind::RemoveFromSet { set, folder } => self.update(Message::RemoveFromSet { set, folder }),
            Kind::StashApply(stash) => {
                select(self, Selection::stash(&stash));
                self.update(Message::StashApply(stash))
            }
            Kind::StashPop(stash) => {
                select(self, Selection::stash(&stash));
                self.update(Message::StashPop(stash))
            }
            Kind::StashDrop(stash) => {
                select(self, Selection::stash(&stash));
                self.update(Message::AskDropStash)
            }
            // Handled by the caller.
            Kind::OpenAsWorktree { .. }
            | Kind::DetachHead { .. }
            | Kind::StageChange { .. }
            | Kind::DiscardChange { .. }
            | Kind::IgnoreChange { .. }
            | Kind::StashChange { .. }
            | Kind::OpenInOs { .. } => Task::none(),
        }
    }

    fn open_change_in_os(&self, rel_path: &str, is_dir: bool) {
        let Some(session) = self.active_session() else {
            return;
        };
        let root = std::path::Path::new(&session.path);
        let target = root.join(rel_path.trim_end_matches(['/', '\\']));
        let open_path = if is_dir {
            target
        } else {
            target
                .parent()
                .unwrap_or(root)
                .to_path_buf()
        };
        open_in_file_manager(&open_path);
    }

    /// Open the dialog on the active tab and search in the background.
    fn find_lost_stashes(&mut self) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        let repo = session.adapter.clone();
        let key = session.key();
        self.error = None;
        self.lost_stashes = Some(LostStashesView::Searching);
        self.lost_stashes_session = Some(key.clone());
        self.lost_stashes_applied.clear();
        Task::perform(lost_stashes_in_background(repo), move |result| {
            Message::LostStashesFound(key.clone(), result)
        })
    }

    /// A search result opens its dialog only on the tab that asked, and only while that
    /// search is still the one on screen: a closed dialog, or one reopened on another tab,
    /// drops it. A tab that is no longer active closes the dialog rather than cover another tab.
    fn show_lost_stashes(&mut self, key: &SessionKey, result: Result<Vec<core_domain::LostStash>, DomainError>) {
        if self.lost_stashes_session.as_ref() != Some(key)
            || !matches!(self.lost_stashes, Some(LostStashesView::Searching))
        {
            return;
        }
        if self.active_session().map(WorktreeSession::key).as_ref() != Some(key) {
            self.close_lost_stashes();
            return;
        }
        self.lost_stashes = Some(match result {
            Ok(found) => LostStashesView::Found(found),
            Err(error) => LostStashesView::Failed(error_message(&error)),
        });
    }

    fn apply_lost_stash(&mut self, commit_id: String) -> Task<Message> {
        let Some(key) = self.lost_stashes_session.clone() else {
            return Task::none();
        };
        if self.lost_stash_applying {
            return Task::none();
        }
        let Some(session) = self.session_mut_for(&key) else {
            return Task::none();
        };
        if session.state.loading {
            return Task::none();
        }
        session.state.loading = true;
        let repo = session.adapter.clone();
        let path = key.path.clone();
        self.lost_stash_applying = true;
        self.error = None;
        let short: String = commit_id.chars().take(8).collect();
        self.begin_activity(
            &path,
            crate::activity::Action::new("Stash apply", short.clone(), format!("git stash apply {short}")),
        );
        Task::perform(apply_stash_commit_in_background(repo, commit_id.clone()), move |result| {
            Message::LostStashApplied(key.clone(), commit_id.clone(), result)
        })
    }

    fn close_lost_stashes(&mut self) {
        self.lost_stashes = None;
        self.lost_stashes_session = None;
        self.lost_stashes_applied.clear();
    }

    fn run_stash(&mut self, action: StashAction) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        if session.state.loading {
            return Task::none();
        }
        let repo = session.adapter.clone();
        let key = session.key();
        let path = key.path.clone();
        self.confirm_drop = None;
        self.confirm_discard = None;
        self.session_mut().state.loading = true;
        self.error = None;
        self.begin_activity(&path, crate::activity::stash_action(&action));
        Task::perform(stash_in_background(repo, action), move |result| {
            Message::StashFinished(key.clone(), result)
        })
    }

    /// Stages or takes back a hunk, or only `lines` of it. Lines the hunk no longer has do
    /// nothing: they never widen to the whole hunk.
    fn edit_hunk(&mut self, path: String, index: usize, lines: Option<core_domain::LineChoice>, stage: bool) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        if session.state.loading {
            return Task::none();
        }
        let Some(hunk) = session.hunk_at(&path, index) else {
            return Task::none();
        };
        // Hunk edits act on the working tree and index. A commit's or stash's hunks must never
        // reach them: reverse-applying HEAD's own hunk would silently undo that commit on disk.
        let Some(place) = session.hunk_place() else {
            return Task::none();
        };
        if stage && place == FileDisposition::Staged {
            return Task::none();
        }
        let (hunk, [stage_title, unstage_title, discard_title]) = match &lines {
            None => (hunk, ["Stage hunk", "Unstage hunk", "Discard hunk"]),
            Some(lines) => {
                let base = if stage { core_domain::HunkBase::Old } else { core_domain::HunkBase::New };
                let Some(chosen) = hunk.only(lines, base) else {
                    return Task::none();
                };
                (chosen.hunk, ["Stage lines", "Unstage lines", "Discard lines"])
            }
        };
        let repo = session.adapter.clone();
        let session_key = session.key();
        let session_path = session_key.path.clone();
        self.session_mut().state.loading = true;
        self.error = None;
        self.begin_activity(
            &session_path,
            if stage {
                crate::activity::Action::new(stage_title, path.clone(), "git apply --cached")
            } else if place == FileDisposition::Staged {
                // For a staged file the hunk discard only takes the hunk out of the index.
                crate::activity::Action::new(unstage_title, path.clone(), "git apply --cached --reverse")
            } else {
                crate::activity::Action::new(discard_title, path.clone(), "git apply --reverse")
            },
        );
        if stage {
            let finish_key = session_key.clone();
            Task::perform(stage_hunk_in_background(repo, path, hunk), move |result| {
                Message::HunkFinished(finish_key.clone(), result)
            })
        } else {
            Task::perform(
                discard_hunk_in_background(repo, path, hunk, place),
                move |result| Message::HunkFinished(session_key.clone(), result),
            )
        }
    }

    pub(crate) fn subscription(&self) -> iced::Subscription<Message> {
        let keys = iced::keyboard::on_key_press(shortcut_message);
        // A focused text input captures every key but Tab and the vertical arrows, and
        // `on_key_press` only sees ignored keys. These few must work while typing.
        let typing_keys = iced::event::listen_with(|event, status, _id| match (event, status) {
            (
                iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { key, modifiers, .. }),
                iced::event::Status::Captured,
            ) => typing_shortcut(&key, modifiers),
            _ => None,
        });
        let cursor = iced::event::listen_with(|event, _status, id| match event {
            // A move is recorded, never sent: a message would rebuild the whole window.
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                crate::pointer::record(position);
                None
            }
            iced::Event::Window(iced::window::Event::Resized(size)) => Some(Message::WindowResized(size)),
            iced::Event::Window(iced::window::Event::Opened { .. }) => Some(Message::WindowOpened(id)),
            iced::Event::Window(iced::window::Event::CloseRequested) => Some(Message::WindowCloseRequested(id)),
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
                Some(Message::PointerReleased)
            }
            iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(modifiers)) => {
                Some(Message::ModifiersChanged(modifiers))
            }
            _ => None,
        });
        let waiting_tip = self.tip_hover.is_some()
            && self.tip_ready_key.as_ref()
                != self.tip_hover.as_ref().map(|(key, _, _)| key);
        let mut subscriptions = vec![keys, typing_keys, cursor];
        // The menu's backdrop lets a right press through to the row under it, which opens
        // that row's menu. A press no row takes lands here and closes the menu.
        if self.context_menu.is_some() {
            subscriptions.push(iced::event::listen_with(|event, status, _id| close_on_unclaimed_right_press(event, status)));
        }
        // A row or the sidebar's edge held when the window loses focus (Alt+Tab, a system prompt):
        // the release is never heard, so the drag ends there. Listened for only while one is held.
        if self.list_drag.is_some() || self.sidebar_drag.is_some() {
            subscriptions.push(iced::event::listen_with(|event, _status, _id| match event {
                iced::Event::Window(iced::window::Event::Unfocused) => Some(Message::ListDragCancelled),
                _ => None,
            }));
        }
        // Windows' own choice is changed in another window, so coming back is when to look.
        if follows_system(&self.settings) {
            subscriptions.push(iced::event::listen_with(|event, _status, _id| match event {
                iced::Event::Window(iced::window::Event::Focused) => {
                    Some(Message::SystemThemeSeen { light: crate::system_theme::light() })
                }
                _ => None,
            }));
        }
        // The sidebar's edge follows the pointer only while it is held.
        if self.sidebar_drag.is_some() {
            subscriptions.push(iced::event::listen_with(|event, _status, _id| match event {
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                    Some(Message::SidebarEdgeMoved { x: position.x })
                }
                _ => None,
            }));
        }
        // The one time a move must reach `update`: the terminal edge follows the pointer.
        if self.terminal_drag.is_some() {
            subscriptions.push(iced::event::listen_with(|event, _status, _id| match event {
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                    Some(Message::TerminalDragMoved { y: position.y })
                }
                _ => None,
            }));
        }
        if self.settings_panel.open {
            subscriptions.push(iced::event::listen_with(|event, _status, _id| match event {
                iced::Event::Mouse(iced::mouse::Event::ButtonPressed(_)) => Some(Message::PointerPressed),
                _ => None,
            }));
        }
        // Settings follows the pointer too, while it is held by its title bar.
        if self.settings_panel.drag.is_some() {
            subscriptions.push(iced::event::listen_with(|event, _status, _id| match event {
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                    Some(Message::SettingsDragMoved(position))
                }
                _ => None,
            }));
        }
        // And the dock, while it is held by its grip.
        if self.dock.is_held() {
            subscriptions.push(iced::event::listen_with(|event, _status, _id| match event {
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => Some(Message::DockDragMoved(position)),
                _ => None,
            }));
        }
        // Likewise a history column's edge follows the pointer only while it is dragged.
        if self.column_drag.is_some() {
            subscriptions.push(iced::event::listen_with(|event, _status, _id| match event {
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                    Some(Message::HistoryColumnDragMoved { x: position.x })
                }
                _ => None,
            }));
        }
        if waiting_tip {
            subscriptions.push(
                iced::time::every(iced::time::Duration::from_millis(200)).map(|_| Message::IconTipTick),
            );
        }
        // Keep the running time counting and let a finished result fade out of the status bar.
        if self.clone_dialog.as_ref().is_some_and(|dialog| dialog.running.is_some()) {
            // The elapsed seconds keep counting while git waits, for a sign-in say.
            subscriptions.push(iced::time::every(iced::time::Duration::from_millis(500)).map(|_| Message::ActivityTick));
        }
        if self.diff_autoscroll.is_some() {
            subscriptions.push(
                iced::time::every(iced::time::Duration::from_millis(AUTOSCROLL_EVERY_MS)).map(|_| Message::DiffAutoscroll),
            );
        }
        if self.held_since.is_some() {
            // Held: tick often enough for the loading card to appear on time and count.
            subscriptions.push(
                iced::time::every(iced::time::Duration::from_millis(150)).map(|_| Message::ActivityTick),
            );
        } else if self.activity.running().is_some()
            || self.activity.recent_result().is_some()
            || self.open_progress.is_some()
        {
            subscriptions.push(
                iced::time::every(iced::time::Duration::from_millis(500)).map(|_| Message::ActivityTick),
            );
        }
        if let Some(shell) = &self.pty {
            subscriptions.push(iced::Subscription::run_with_id(shell.id, shell.subscription()).map(Message::Pty));
        }
        if self.settings.dates.graph == core_domain::GraphDates::HowLongAgo && !self.sessions.is_empty() {
            subscriptions.push(iced::time::every(iced::time::Duration::from_secs(AGO_EVERY_SECS)).map(|_| Message::ActivityTick));
        }
        // Settings → Git → auto-fetch. A changed interval is a new subscription, so it restarts.
        if self.settings.git.auto_fetch_minutes > 0 && !self.sessions.is_empty() {
            let every = iced::time::Duration::from_secs(u64::from(self.settings.git.auto_fetch_minutes) * 60);
            subscriptions.push(iced::time::every(every).map(|_| Message::AutoFetchTick));
        }
        // Probed worktrees change behind our back; read them again now and then, not on every load.
        if !self.worktree_probes.is_empty() {
            subscriptions.push(iced::time::every(crate::wip::PROBE_MAX_AGE).map(|_| Message::ProbeTick));
        }
        iced::Subscription::batch(subscriptions)
    }

    /// True when the hover tip for `key` should be drawn (two seconds elapsed).
    pub(crate) fn tip_ready(&self, key: &str) -> bool {
        self.tip_ready_key.as_deref() == Some(key)
    }

    /// Dismiss the front-most thing Escape dismisses. `None` when nothing was open.
    fn handle_escape(&mut self) -> Option<Task<Message>> {
        if self.shortcuts_open {
            self.shortcuts_open = false;
            return Some(Task::none());
        }
        if self.lost_stashes.is_some() {
            self.close_lost_stashes();
            return Some(Task::none());
        }
        if self.palette.take().is_some() {
            return Some(Task::none());
        }
        // A running clone is stopped with its own button, never by Escape.
        if self.clone_dialog.as_ref().is_some_and(|dialog| dialog.running.is_none()) {
            self.clone_dialog = None;
            return Some(Task::none());
        }
        if self.compare.is_some() {
            self.close_compare();
            return Some(Task::none());
        }
        if self.repositories_flyout {
            self.repositories_flyout = false;
            self.worktrees_room_held = None;
            return Some(Task::none());
        }
        if self.confirm_detach.is_some() {
            return Some(self.update(Message::CancelDetach));
        }
        if self.context_menu.is_some() {
            return Some(self.update(Message::CloseContextMenu));
        }
        if self.confirm_discard.is_some() {
            return Some(self.update(Message::CancelDiscard));
        }
        if self.confirm_drop.is_some() {
            return Some(self.update(Message::CancelDropStash));
        }
        if self.confirm_forget.is_some() {
            return Some(self.update(Message::CancelForgetRepository));
        }
        if self.ref_prompt.is_some() {
            return Some(self.update(Message::Refs(crate::ref_admin::RefMessage::Cancel)));
        }
        if self.custom_actions.is_open() {
            return Some(self.update(Message::Custom(crate::custom_actions::CustomMessage::Back)));
        }
        if self.tidy.is_some() {
            return Some(self.update(Message::Tidy(crate::tidy::TidyMessage::Cancel)));
        }
        if self.branch_prompt.is_some() {
            return Some(self.update(Message::CancelBranch));
        }
        if self.history_prompt.is_some() {
            return Some(self.update(Message::CancelHistory));
        }
        if self.stash_prompt.is_some() {
            return Some(self.update(Message::CancelStash));
        }
        if self.set_prompt.is_some() {
            return Some(self.update(Message::SetPromptCancelled));
        }
        if self.worktree_prompt.is_some() {
            return Some(self.update(Message::CancelWorktree));
        }
        if self.branch_list_open {
            self.branch_list_open = false;
            return Some(Task::none());
        }
        if self.set_list.is_some() {
            self.set_list = None;
            return Some(Task::none());
        }
        // Everything above is drawn over Settings; everything below is the app under it. A
        // running clone and the loading cover are over both, and Escape closes neither.
        if self.settings_panel.open && (self.clone_dialog.is_some() || self.loading_card().is_some()) {
            return Some(Task::none());
        }
        if self.diff_find.is_some() {
            return Some(self.update(Message::DiffFindClose));
        }
        if self.settings_panel.menu.is_some() {
            self.settings_panel.shut_menu();
            return Some(Task::none());
        }
        if self.settings_panel.size_draft.take().is_some() {
            return Some(Task::none());
        }
        if !self.settings_panel.query.trim().is_empty() {
            return Some(self.update(Message::SettingsSearchChanged(String::new())));
        }
        if self.settings_panel.open {
            return Some(self.update(Message::CloseSettings));
        }
        if self.restore_focus_mode() {
            return Some(Task::none());
        }
        if self.tip_hover.is_some() || self.tip_ready_key.is_some() {
            self.tip_hover = None;
            self.tip_ready_key = None;
            return Some(Task::none());
        }
        if self.tab_picker_open {
            self.tab_picker_open = false;
            return Some(Task::none());
        }
        if self.error.is_some() {
            return Some(self.update(Message::ClearError));
        }
        if self.active_session().is_some_and(|session| session.blame.is_some()) {
            return Some(self.close_blame());
        }
        // Before the diff's file: a row of the history chose that one.
        if self.active_session().is_some_and(|session| session.file_history.is_some()) {
            return Some(self.close_file_history());
        }
        if self
            .active_session()
            .is_some_and(|session| session.focused_diff_path.is_some())
        {
            return Some(self.update(Message::ClearDiffFocus));
        }
        None
    }

    /// Let go of the files marked or shown in the changes list, if any are.
    fn clear_chosen_files(&mut self) -> Task<Message> {
        let chosen = self.active_session().is_some_and(|session| {
            !session.marked_files.is_empty() || matches!(session.selection, Some(Selection::File { .. }))
        });
        if chosen {
            self.update(Message::ClearFileSelection)
        } else {
            Task::none()
        }
    }
}

/// Global shortcuts. Text inputs still receive keys; iced delivers both.
/// Escape and the arrows are special (the catalogue holds no arrow chords); every other chord
/// comes from the catalogue.
fn shortcut_message(
    key: iced::keyboard::Key,
    modifiers: iced::keyboard::Modifiers,
) -> Option<Message> {
    use iced::keyboard::key::Named;
    use iced::keyboard::Key;

    match key {
        Key::Named(Named::Escape) => Some(Message::Escape),
        Key::Named(Named::ArrowDown) if modifiers.alt() => Some(Message::Tidy(crate::tidy::TidyMessage::Carry(1))),
        Key::Named(Named::ArrowUp) if modifiers.alt() => Some(Message::Tidy(crate::tidy::TidyMessage::Carry(-1))),
        Key::Named(Named::ArrowDown) => Some(Message::PaletteMove(1)),
        Key::Named(Named::ArrowUp) => Some(Message::PaletteMove(-1)),
        Key::Named(Named::ArrowLeft | Named::ArrowRight) if !modifiers.command() && !modifiers.alt() => {
            let key = if matches!(key, Key::Named(Named::ArrowLeft)) { ListKeyName::Left } else { ListKeyName::Right };
            Some(Message::ListKey { key, shift: modifiers.shift() })
        }
        _ => typing_shortcut(&key, modifiers).or_else(|| {
            crate::actions::action_for(&key, modifiers).map(Message::RunAction)
        }),
    }
}

/// Two clicks on the same branch within this window are a double-click.
const DOUBLE_CLICK: std::time::Duration = std::time::Duration::from_millis(400);
/// How far, in px, a press on a history column's edge must move to become a drag.
const COLUMN_DRAG_THRESHOLD: f32 = 4.0;

/// Put the caret on the terminal's command line.
fn focus_shell() -> Task<Message> {
    iced::widget::text_input::focus(iced::widget::text_input::Id::new(SHELL_INPUT_ID))
}

/// Ask which widget has focus, then `to_message(true)` when it is the command line and
/// `to_message(false)` otherwise, nothing focused included.
fn when_shell_focused(to_message: impl Fn(bool) -> Message + Send + 'static) -> Task<Message> {
    when_key_focus(move |focus| to_message(focus == KeyFocus::Shell))
}

/// What has keyboard focus, as far as the arrow keys care.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyFocus {
    /// No input has focus: the arrows belong to the lists.
    Nothing,
    /// The terminal's command line.
    Shell,
    /// Any other focusable widget (a text field): it keeps its keys.
    Field,
}

/// The sizes a size setting can have.
fn size_range(_id: crate::settings_panel::SettingId) -> std::ops::RangeInclusive<u8> {
    AppSettings::MIN_UI_SIZE..=AppSettings::MAX_UI_SIZE
}

/// A size as the windows are told it: a whole number of points. The sizes of Settings are whole
/// already, but for the terminal's eased one, which no window is told.
fn whole_size(size: f32) -> u8 {
    size.round().clamp(f32::from(AppSettings::MIN_UI_SIZE), f32::from(AppSettings::MAX_UI_SIZE)) as u8
}

/// Scroll Settings' page to `top` pixels from its start, or as near as it goes.
fn scroll_settings_to(top: f32) -> Task<Message> {
    use iced::widget::scrollable;
    scrollable::scroll_to(
        scrollable::Id::new(crate::settings_panel::PAGE_ID),
        scrollable::AbsoluteOffset { x: 0.0, y: top },
    )
}

/// Ask which widget has focus and answer with `to_message`.
fn when_key_focus(to_message: impl Fn(KeyFocus) -> Message + Send + 'static) -> Task<Message> {
    iced::advanced::widget::operate(FindFocus::new()).map(to_message)
}

/// `find_focused`, but it answers `Nothing` when nothing is focused instead of staying silent,
/// and it counts a focused widget without an id (the Summary, the changes filter) as a `Field`.
struct FindFocus {
    shell: iced::advanced::widget::Id,
    found: KeyFocus,
}

impl FindFocus {
    fn new() -> Self {
        Self {
            shell: iced::widget::text_input::Id::new(SHELL_INPUT_ID).into(),
            found: KeyFocus::Nothing,
        }
    }
}

impl iced::advanced::widget::Operation<KeyFocus> for FindFocus {
    fn focusable(
        &mut self,
        state: &mut dyn iced::advanced::widget::operation::Focusable,
        id: Option<&iced::advanced::widget::Id>,
    ) {
        if state.is_focused() {
            self.found = if id == Some(&self.shell) { KeyFocus::Shell } else { KeyFocus::Field };
        }
    }

    fn container(
        &mut self,
        _id: Option<&iced::advanced::widget::Id>,
        _bounds: iced::Rectangle,
        operate_on_children: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation<KeyFocus>),
    ) {
        operate_on_children(self);
    }

    fn finish(&self) -> iced::advanced::widget::operation::Outcome<KeyFocus> {
        iced::advanced::widget::operation::Outcome::Some(self.found)
    }
}

fn vertical_key(step: i32) -> ListKeyName {
    if step < 0 { ListKeyName::Up } else { ListKeyName::Down }
}

/// Where to scroll the history so the row at `top` (px in the scrolled content) is drawn: its
/// own top when it is above the view, or far enough that it ends the view when it is below.
/// `None` when it already shows. With no pane height known only the upward case scrolls.
pub(crate) fn reveal_offset(top: f32, scroll: f32, viewport: f32) -> Option<f32> {
    reveal_offset_for(top, scroll, viewport, crate::commit_graph::ROW_HEIGHT)
}

/// [`reveal_offset`] for rows `row` high.
pub(crate) fn reveal_offset_for(top: f32, scroll: f32, viewport: f32, row: f32) -> Option<f32> {
    if top < scroll {
        Some(top)
    } else if viewport > 0.0 && top + row > scroll + viewport {
        Some(top + row - viewport)
    } else {
        None
    }
}

/// True when `folder` is `root` or below it. Separators and (on Windows) case are ignored.
fn folder_is_inside(folder: &str, root: &str) -> bool {
    fn key(path: &str) -> String {
        let unified = path.trim().replace('\\', "/");
        let trimmed = unified.trim_end_matches('/').to_string();
        if cfg!(windows) {
            trimmed.to_lowercase()
        } else {
            trimmed
        }
    }
    let (folder, root) = (key(folder), key(root));
    !root.is_empty() && (folder == root || folder.starts_with(&format!("{root}/")))
}

/// Reveal `path` in the platform file manager. Fire and forget: a missing tool is not an error.
fn open_in_file_manager(path: &std::path::Path) {
        #[cfg(windows)]
        {
            #[expect(clippy::disallowed_methods, reason = "C1: predates the rule. To move behind a port; see the fitness-tests spec, Non-goals.")]
            let _ = std::process::Command::new("explorer")
                .arg(path.as_os_str())
                .spawn();
        }
        #[cfg(target_os = "macos")]
        {
            #[expect(clippy::disallowed_methods, reason = "C1: predates the rule. To move behind a port; see the fitness-tests spec, Non-goals.")]
            let _ = std::process::Command::new("open")
                .arg(path.as_os_str())
                .spawn();
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            #[expect(clippy::disallowed_methods, reason = "C1: predates the rule. To move behind a port; see the fitness-tests spec, Non-goals.")]
            let _ = std::process::Command::new("xdg-open")
                .arg(path.as_os_str())
                .spawn();
        }
}

/// The selection a merge/rebase dialog reads for `name`: a local branch, else a remote one.
/// Git's output when a merge, rebase, cherry-pick or revert stopped on conflicts starts with
/// whatever it was doing ("Auto-merging Config.cs"), which reads as the error. Say what happened.
const STOPPED_ON_CONFLICTS: &str =
    "Stopped on conflicts. Resolve the files under Merge Conflicts, then use the bar at the top to continue or abort.";

/// A right press that no widget took: on empty space, it closes an open context menu.
fn close_on_unclaimed_right_press(event: iced::Event, status: iced::event::Status) -> Option<Message> {
    match (event, status) {
        (
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Right)),
            iced::event::Status::Ignored,
        ) => Some(Message::CloseContextMenu),
        _ => None,
    }
}

/// Said when a history action is asked for while another git action runs in the tab.
pub(crate) const WAIT_FOR_GIT: &str = "Wait for the current git action to finish.";

/// A commit id as the graph lists it: hex digits only, never a branch-like name or an option.
fn is_hex_commit_id(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_hexdigit())
}

fn stopped_on_conflicts(git_output: &str) -> Option<&'static str> {
    let markers = ["CONFLICT (", "Automatic merge failed", "could not apply", "after resolving the conflicts"];
    markers.iter().any(|marker| git_output.contains(marker)).then_some(STOPPED_ON_CONFLICTS)
}

/// The working-tree selection after a click on `file`: alone, toggled with Ctrl (Cmd), or the
/// range from the last plain click with Shift.
fn select_files(
    session: &mut WorktreeSession,
    file: MarkedFile,
    modifiers: iced::keyboard::Modifiers,
    as_tree: bool,
) -> Vec<MarkedFile> {
    let mut marks = session.marked_files.clone();
    if modifiers.shift() {
        if let (Some(anchor), Some(status)) = (session.selection_anchor.clone(), session.state.current_status.as_ref()) {
            let order = crate::changes::visible_files(status, as_tree, &session.collapsed_sections, &session.collapsed_dirs, &session.change_filter, session.state.settings.show_untracked);
            return crate::changes::selection_range(&order, &anchor, &file);
        }
    }
    session.selection_anchor = Some(file.clone());
    if modifiers.command() {
        match marks.iter().position(|mark| *mark == file) {
            Some(at) => {
                marks.remove(at);
            }
            None => marks.push(file),
        }
        marks
    } else {
        vec![file]
    }
}

fn branch_or_remote(name: &str, is_local: bool) -> Selection {
    if is_local {
        Selection::Branch {
            name: name.to_string(),
            current: false,
        }
    } else {
        Selection::Remote {
            name: name.to_string(),
        }
    }
}

/// Shortcuts honoured even while a text input has focus: Escape, Ctrl+C, and the catalogue
/// actions that [`crate::actions::works_while_typing`] names (palette, history search,
/// terminal, shortcuts sheet, commit).
fn typing_shortcut(
    key: &iced::keyboard::Key,
    modifiers: iced::keyboard::Modifiers,
) -> Option<Message> {
    use iced::keyboard::key::Named;
    use iced::keyboard::Key;

    let ctrl = modifiers.control() || modifiers.logo();
    match key {
        Key::Named(Named::Escape) => Some(Message::EscapeWhileTyping),
        Key::Character(c) if ctrl && !modifiers.shift() && c.as_str().eq_ignore_ascii_case("c") => {
            Some(Message::CtrlCPressed)
        }
        _ => crate::actions::action_for(key, modifiers)
            .filter(|&id| crate::actions::works_while_typing(id))
            .map(Message::RunAction),
    }
}

/// Wrap-around move of the highlighted palette row. An empty list stays at 0.
fn step_selection(selected: usize, step: i32, count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    let count = count as i64;
    (selected as i64 + step as i64).rem_euclid(count) as usize
}

/// `task`, with `first` beside it when there is one.
fn with_first(first: Option<Task<Message>>, task: Task<Message>) -> Task<Message> {
    match first {
        Some(first) => Task::batch([first, task]),
        None => task,
    }
}

/// The existing message each palette row stands for. Nothing here checks out or edits:
/// branches, tags, commits, and stashes are selected; worktrees and repositories open.
fn palette_message(target: crate::palette::PaletteTarget) -> Message {
    use crate::palette::PaletteTarget;
    match target {
        PaletteTarget::Branch { name, current } => {
            Message::Select(Selection::Branch { name, current })
        }
        PaletteTarget::Remote { name } => Message::Select(Selection::Remote { name }),
        PaletteTarget::Tag { name, commit_id } => {
            Message::Select(Selection::Tag { name, commit_id })
        }
        PaletteTarget::Stash(stash) => Message::Select(Selection::stash(&stash)),
        PaletteTarget::Commit { id } => Message::Select(Selection::Commit { id }),
        PaletteTarget::File { path, place } => Message::FocusFile { path, place },
        // Same rule as a single click: inspect, never activate.
        PaletteTarget::Worktree { path } => Message::InspectWorktree(path),
        PaletteTarget::Repository { path } => Message::OpenRepository(path),
        PaletteTarget::Command(id) => Message::RunAction(id),
        PaletteTarget::CompareSide { left, side } => Message::CompareSidePicked { left, side },
        PaletteTarget::ComparePath { path } => Message::ComparePathPicked(path),
        PaletteTarget::Font { role, name } => Message::FontChosen { role, name },
        PaletteTarget::AddItem { set, item } | PaletteTarget::FileIn { set: Some(set), item } => {
            Message::AddToSet { set, item }
        }
        PaletteTarget::OtherFolder { set } => Message::ChooseFolderForSet(set),
        PaletteTarget::FileIn { set: None, item } => Message::AskNewSet { filing: Some(item) },
        PaletteTarget::PickSet(set) => Message::WorkingSetPicked(set),
        PaletteTarget::KindIs { repository, kind } => Message::KindChosen { repository, kind },
        PaletteTarget::OrganisationIs { repository, choice } => Message::OrganisationChosen { repository, choice },
        PaletteTarget::WorktreeRepository(path) => Message::WorktreeRepositoryPicked(path),
        PaletteTarget::WorktreeBranch(branch) => Message::WorktreeBranchPicked(branch),
        PaletteTarget::WorktreeStart(name) => Message::WorktreeStartPicked(name),
    }
}

impl GitApp {
    /// What the window knows that decides which actions can run now.
    pub(crate) fn action_context(&self) -> crate::actions::ActionContext {
        let Some(session) = self.active_session() else {
            return crate::actions::ActionContext::default();
        };
        let status = session.state.current_status.as_ref();
        let running_here = self.activity.running().is_some_and(|entry| {
            matches!(
                &entry.running,
                Some((crate::activity::Lane::Worktree(path), _)) if *path == session.path
            )
        });
        crate::actions::ActionContext {
            has_session: true,
            loading: status.is_none(),
            busy: running_here || session.state.loading,
            head_born: status.is_some_and(|status| status.head_commit_id.is_some()),
            has_upstream: status.is_some_and(|status| status.tracking.is_some()),
            has_staged: status.is_some_and(|status| !status.staged_files.is_empty()),
            has_summary: !session.commit_message.trim().is_empty(),
            has_marked: !session.marked_files.is_empty(),
            inspecting_other: self.inspected_path().is_some(),
            palette_open: self.palette.is_some(),
            modal_open: self.modal_open(),
            diff_window_on: !self.diff_window.is_off(),
            amending: session.amending.is_some(),
            head_is_merge: session.head_is_merge(),
            operation: status.and_then(|status| status.operation),
            has_changes: status.is_some_and(|status| {
                !status.staged_files.is_empty() || !status.unstaged_files.is_empty()
            }),
            // On a detached HEAD the palette's Push, Publish and Force push say what the top
            // bar does: git cannot push it, Create makes a branch to push.
            push: if status.is_some_and(|status| crate::tracking::detached(status, crate::tracking::on_branch(&session.state.branches))) {
                Err(crate::tracking::DETACHED_LINE)
            } else {
                crate::tracking::push_kind(status, &session.state.remotes)
            },
        }
    }

    /// The context a palette row is judged by. The palette is open by definition, and
    /// activating a row closes it before the action runs, so it does not count against it.
    pub(crate) fn palette_action_context(&self) -> crate::actions::ActionContext {
        crate::actions::ActionContext {
            palette_open: false,
            ..self.action_context()
        }
    }

    /// The existing message each catalogue action stands for.
    pub(crate) fn message_for(&self, id: crate::actions::ActionId) -> Message {
        use crate::actions::ActionId;
        match id {
            ActionId::Fetch => Message::Fetch,
            ActionId::FetchAll => Message::Refs(crate::ref_admin::RefMessage::FetchAll),
            ActionId::Reflog => Message::FileHistory(crate::file_history::FileHistoryMessage::OpenReflog { branch: None }),
            ActionId::Pull => Message::Pull,
            ActionId::Push => Message::Push,
            ActionId::ReviewOutgoing => {
                Message::Outgoing(crate::outgoing_window::OutgoingMessage::Review { worktree: None, branch: None })
            }
            ActionId::Publish => Message::Publish(
                self.active_session()
                    .and_then(|session| crate::tracking::publish_remote(&session.state.remotes))
                    .unwrap_or_default()
                    .to_string(),
            ),
            ActionId::ForcePush => Message::AskForcePush,
            ActionId::Refresh => Message::RefreshRepository,
            ActionId::StageMarked => Message::StageMarked,
            ActionId::UnstageMarked => Message::UnstageMarked,
            ActionId::Stash => Message::StashPush,
            ActionId::Commit => Message::EditWorktree(
                self.active_session()
                    .map(|session| session.commit_edit())
                    .unwrap_or_else(|| WorktreeEdit::Commit(String::new())),
            ),
            ActionId::AmendLastCommit => Message::ToggleAmend,
            ActionId::UndoLastCommit => Message::AskUndoCommit,
            ActionId::FindLostStashes => Message::FindLostStashes,
            ActionId::ToggleTerminal => Message::ToggleTerminal,
            ActionId::CycleLayout => Message::CycleLayout,
            ActionId::CycleHunkMode => Message::CycleHunkMode,
            ActionId::QuickOpen => Message::TogglePalette(String::new()),
            ActionId::CommandPalette => Message::TogglePalette(crate::palette::COMMAND_SCOPE.into()),
            ActionId::FocusHistorySearch => Message::FocusHistorySearch,
            ActionId::ShowShortcuts => Message::ToggleShortcuts,
            ActionId::ToggleDiffSplit => Message::ToggleDiffSplit,
            ActionId::ToggleFileTree => Message::SetFileTree(!self.files_as_tree),
            ActionId::ToggleInspector => Message::ToggleInspector,
            ActionId::OpenSettings => Message::OpenSettings,
        }
    }

    /// Scroll the palette's list of `count` rows so that the one at `selected` shows.
    fn show_palette_row(&mut self, selected: usize, count: usize) -> Task<Message> {
        use iced::widget::scrollable;
        let y = crate::view::palette_scroll(selected, count);
        if let Some(palette) = &mut self.palette {
            palette.scroll = y;
        }
        scrollable::scroll_to(scrollable::Id::new(PALETTE_LIST_ID), scrollable::AbsoluteOffset { x: 0.0, y })
    }

    /// Open the palette for `purpose` with `query` typed, its field focused.
    fn open_palette(&mut self, query: String, purpose: crate::palette::PalettePurpose) -> Task<Message> {
        self.context_menu = None;
        self.palette = Some(PaletteState {
            query,
            selected: 0,
            purpose,
            scroll: 0.0,
            filing: None,
            places: Vec::new(),
            kind_of: None,
        });
        // The lookup for a font opens on the one in use; any other list on its first row. One
        // scroll, not two: a batch runs its tasks in no set order.
        let (current, count) = if matches!(purpose, crate::palette::PalettePurpose::Font(_)) {
            let (items, ranked) = self.palette_results();
            (ranked.iter().position(|&index| !items[index].detail.is_empty()).unwrap_or(0), ranked.len())
        } else {
            (0, 0)
        };
        if let Some(palette) = &mut self.palette {
            palette.selected = current;
        }
        Task::batch([
            iced::widget::text_input::focus(PALETTE_INPUT_ID),
            iced::widget::text_input::move_cursor_to_end(PALETTE_INPUT_ID),
            // One picker can open straight from another, whose list was scrolled.
            self.show_palette_row(current, count),
        ])
    }

    /// The kind of a listed repository: his choice, else what its names say.
    pub(crate) fn repository_kind(&self, repository: &str) -> core_domain::RepoKind {
        let top_names = crate::sidebar::glance_in(&self.glances, repository).map_or(&[][..], |glance| glance.top_names.as_slice());
        self.settings.sidebar.kind_of(repository, top_names)
    }

    /// The organisations the Organisation list offers: every one chosen, then those the folder
    /// names of the listed Backend and Frontend repositories say, once each ignoring case (the
    /// first spelling kept), sorted ignoring case. Worked out when the list is built, not in view.
    fn organisation_names(&self) -> Vec<String> {
        let mut names = self.settings.sidebar.known_orgs();
        for repository in &self.settings.recent_repositories {
            let kind = self.repository_kind(repository);
            if let Some(name) = core_domain::detect_organisation(repository, kind) {
                if !names.iter().any(|known| known.to_lowercase() == name.to_lowercase()) {
                    names.push(name);
                }
            }
        }
        names.sort_by_key(|name| name.to_lowercase());
        names
    }

    /// What the New worktree dialog's palette lists. Every branch is there, however many.
    fn worktree_palette(&self, palette: &PaletteState) -> (Vec<crate::palette::PaletteItem>, Vec<usize>) {
        use crate::palette::PalettePurpose;
        let Some(prompt) = self.create_prompt() else {
            return (Vec::new(), Vec::new());
        };
        if palette.purpose == PalettePurpose::WorktreeRepository {
            let items = crate::new_worktree::repository_items(&self.settings.recent_repositories, &prompt.repository);
            let ranked = crate::palette::rank_all(&items, &palette.query);
            return (items, ranked);
        }
        let Read::Done(choices) = &prompt.choices else {
            return (Vec::new(), Vec::new());
        };
        if palette.purpose == PalettePurpose::WorktreeStart {
            let items = crate::new_worktree::start_items(choices);
            let ranked = crate::palette::rank_all(&items, &palette.query);
            return (items, ranked);
        }
        let items = crate::new_worktree::branch_items(choices, prompt.start().as_deref(), &palette.query);
        let ranked = if crate::new_worktree::offers_new(&items) {
            crate::palette::rank_with_last(&items, &palette.query)
        } else {
            crate::palette::rank_all(&items, &palette.query)
        };
        (items, ranked)
    }

    /// Palette index and its ranking for the current query: for the active session, or when
    /// picking for Compare, for the tab Compare was opened from. Built from what that tab has
    /// loaded each time it is asked, so new branches and changed files are there at once.
    pub(crate) fn palette_results(&self) -> (Vec<crate::palette::PaletteItem>, Vec<usize>) {
        use crate::palette::PalettePurpose;
        let Some(palette) = self.palette.as_ref() else {
            return (Vec::new(), Vec::new());
        };
        if let PalettePurpose::Font(role) = palette.purpose {
            let items = crate::palette::font_items(crate::appearance::installed(), role, role.chosen(&self.settings));
            let ranked = crate::palette::rank_fonts(&items, &palette.query);
            return (items, ranked);
        }
        match palette.purpose {
            PalettePurpose::AddToSet(set) => {
                let have = self.settings.sidebar.set(set);
                let items = crate::palette::add_items(set, &palette.places, have);
                let ranked = crate::palette::rank_with_last(&items, &palette.query);
                return (items, ranked);
            }
            PalettePurpose::FileInSet => {
                let items = match &palette.filing {
                    Some(item) => crate::palette::file_items(item, &self.settings.sidebar.sets),
                    None => Vec::new(),
                };
                let ranked = crate::palette::rank_with_last(&items, &palette.query);
                return (items, ranked);
            }
            PalettePurpose::Kind => {
                let items = match &palette.kind_of {
                    Some(repository) => {
                        let top_names = crate::sidebar::glance_in(&self.glances, repository)
                            .map_or(&[][..], |glance| glance.top_names.as_slice());
                        crate::palette::kind_items(
                            repository,
                            core_domain::classify(repository, top_names),
                            self.settings.sidebar.chosen_kind(repository),
                        )
                    }
                    None => Vec::new(),
                };
                let ranked = crate::palette::rank_all(&items, &palette.query);
                return (items, ranked);
            }
            PalettePurpose::Organisation => {
                let items = match &palette.kind_of {
                    Some(repository) => {
                        let sidebar = &self.settings.sidebar;
                        crate::palette::organisation_items(
                            repository,
                            core_domain::detect_organisation(repository, self.repository_kind(repository)).as_deref(),
                            &self.organisation_names(),
                            sidebar.chosen_org(repository),
                            &palette.query,
                        )
                    }
                    None => Vec::new(),
                };
                let ranked = crate::palette::rank_organisations(&items, &palette.query);
                return (items, ranked);
            }
            _ => {}
        }
        if palette.purpose.for_worktree() {
            return self.worktree_palette(palette);
        }
        if palette.purpose != PalettePurpose::Go {
            let Some(compare) = &self.compare else {
                return (Vec::new(), Vec::new());
            };
            let Some(session) = self.sessions.iter().find(|session| session.path == compare.session_path) else {
                return (Vec::new(), Vec::new());
            };
            let status = session.state.current_status.as_ref();
            let items = match palette.purpose {
                PalettePurpose::CompareSide { left } => crate::palette::compare_side_items(
                    left,
                    &session.state.branches,
                    &session.state.tags,
                    &session.state.commits,
                    crate::compare::is_conflicted(status, &compare.path),
                    status.and_then(|status| status.rebase.as_ref()),
                ),
                _ => crate::palette::compare_file_items(status),
            };
            let ranked = crate::palette::rank(&items, &palette.query);
            return (items, ranked);
        }
        let Some(session) = self.active_session() else {
            return (Vec::new(), Vec::new());
        };
        // Command rows exist only under the ">" scope, so plain quick-open never builds them.
        let commands = palette
            .query
            .trim_start()
            .starts_with(crate::palette::COMMAND_SCOPE)
            .then(|| self.palette_action_context());
        let items = crate::palette::palette_items(&crate::palette::PaletteSource {
            branches: &session.state.branches,
            tags: &session.state.tags,
            stashes: &session.state.stashes,
            worktrees: &self.worktree_catalogue,
            commits: &session.state.commits,
            status: session.state.current_status.as_ref(),
            recent_repositories: &self.settings.recent_repositories,
            current_path: &session.path,
            commands: commands.as_ref(),
            show_untracked: self.settings.show_untracked,
            sets: &self.settings.sidebar.sets,
        });
        let ranked = crate::palette::rank(&items, &palette.query);
        (items, ranked)
    }
}

#[cfg(test)]
fn unavailable_opener() -> RepositoryOpener {
    Arc::new(|_| Err(DomainError::Unknown("no repository opener".into())))
}

fn unavailable_model_lister() -> crate::ModelLister {
    Arc::new(|_| crate::ModelList {
        ids: Ok(vec![AppSettings::DEFAULT_AGENT_MODEL.to_string()]),
        exchange: crate::ProviderExchange::kilo("model list is not connected"),
    })
}

fn unavailable_suggester() -> crate::CommitSuggester {
    Arc::new(|_, _, _| crate::CommitSuggestion {
        message: Err(DomainError::Unknown("No model is configured.".to_string())),
        note: None,
        exchange: crate::ProviderExchange::kilo("No model is configured."),
    })
}

#[cfg(test)]
fn ignore_settings() -> SettingsSaver {
    Arc::new(|_| {})
}

#[cfg(test)]
fn unavailable_initialiser() -> RepositoryInitialiser {
    Arc::new(|_| Err(DomainError::Unknown("no initialiser".into())))
}

#[cfg(test)]
fn unavailable_cloner() -> RepositoryCloner {
    Arc::new(|_, _, _| Err(DomainError::Unknown("no cloner".into())))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::jobs::load_repository;
    use core_domain::{Branch, Commit, DomainError};
    use test_support::FakeGitRepository;

    fn commit(id: &str) -> Commit {
        Commit {
            id: id.to_string(),
            parent_ids: vec![],
            author: "Test Author".to_string(),
            message: format!("commit {id}"),
            timestamp: 0,
        }
    }

    fn branch(name: &str, is_head: bool) -> Branch {
        Branch {
            name: name.to_string(),
            is_remote: false,
            is_head,
            tip: String::new(),
        ahead: 0,
        behind: 0,
        }
    }

    pub(crate) fn populated_repo() -> FakeGitRepository {
        FakeGitRepository {
            log_result: Ok(vec![commit("aaaaaaa1"), commit("bbbbbbb2")]),
            branches_result: Ok(vec![branch("main", true), branch("feature/x", false)]),
            ..FakeGitRepository::ok()
        }
    }

    /// The mandatory return-restores-context scenario: A → B → A brings back the draft,
    /// selection, marks, graph anchor and diff position, and a late result for a tab of the
    /// repository that is now parked cannot touch what is on screen.
    #[test]
    fn leaving_a_repository_and_coming_back_restores_its_context() {
        const A: &str = r"D:\Repos\A";
        const B: &str = r"D:\Repos\B";
        let changed = || {
            Arc::new(FakeGitRepository {
                status_result: Ok(core_domain::RepoStatus {
                    staged_files: vec![],
                    unstaged_files: vec!["a.rs".into()],
                    untracked_files: vec![],
                    tracking: None,
                    head_commit_id: None,
                    kinds: Default::default(),
                    operation: None,
                    conflicted_files: vec![],
                    rebase: None,
                }),
                ..populated_repo()
            })
        };
        let mut app = GitApp::with_repo(changed());
        let _ = app.update(Message::RepositoryOpened(A.to_string(), Ok(opened(changed()))));
        assert_eq!(app.repository_root().as_deref(), Some(A));

        let _ = app.update(Message::Select(Selection::Commit { id: "bbbbbbb2".into() }));
        let _ = app.update(Message::CommitMessageChanged("half-written message".into()));
        app.session_mut().marked_files =
            vec![MarkedFile { path: "a.rs".into(), place: FileDisposition::Unstaged }];
        let row = crate::commit_graph::ROW_HEIGHT;
        let _ = app.update(Message::HistoryScrolled { x: 0.0, offset: row + 5.0, height: 400.0, content: 100_000.0 });
        let _ = app.update(Message::DiffScrolled(120.0));
        let a_id = app.session().id;
        assert_eq!(app.session().history_anchor.as_deref(), Some("bbbbbbb2"));

        let _ = app.update(Message::RepositoryOpened(B.to_string(), Ok(opened(Arc::new(populated_repo())))));
        assert_eq!(app.repository_root().as_deref(), Some(B));
        assert!(app.session().commit_message.is_empty(), "B starts as B");
        let b_key = app.session().key();

        let _ = app.update(Message::RepositoryOpened(A.to_string(), Ok(opened(changed()))));
        let session = app.session();
        assert_eq!(app.repository_root().as_deref(), Some(A));
        assert_eq!(session.id, a_id, "the same tab came back, not a fresh one");
        assert_eq!(session.commit_message, "half-written message");
        assert_eq!(session.selection, Some(Selection::Commit { id: "bbbbbbb2".into() }));
        assert_eq!(session.marked_files.len(), 1);
        assert_eq!(session.anchored_history_offset(), row + 5.0);
        assert_eq!(session.diff_offset, 120.0);

        // A diff for B's tab, finishing after B was left, is dropped.
        let before = app.session().patches.clone();
        let _ = app.update(Message::PatchLoaded {
            session: b_key,
            generation: 0,
            result: Ok(vec![core_domain::Patch { path: "stale.rs".into(), hunks: vec![], binary: false, kind: core_domain::ChangeKind::Modified, old_path: None }]),
        });
        assert_eq!(app.session().patches, before, "a parked repository's result never reaches A");
    }

    #[test]
    fn the_checked_out_branch_shows_the_headers_counts_everywhere() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let mut main = branch("main", true);
        (main.ahead, main.behind) = (9, 9);
        let mut other = branch("feature/x", false);
        (other.ahead, other.behind) = (4, 0);
        app.session_mut().state.branches = vec![main.clone(), other.clone()];
        app.session_mut().state.current_status = Some(core_domain::RepoStatus {
            staged_files: vec![],
            unstaged_files: vec![],
            untracked_files: vec![],
            tracking: Some(core_domain::TrackingStatus {
                upstream: "origin/main".into(),
                ahead: 1,
                behind: 3,
                rewritten_locally: false,
            }),
            head_commit_id: None,
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        });
        assert_eq!(app.session().branch_counts(&main), (1, 3), "the header's numbers, not a second read");
        assert_eq!(app.session().branch_counts(&other), (4, 0), "other branches keep their own");
    }

    #[test]
    fn the_history_anchor_follows_its_commit_when_newer_ones_arrive() {
        let mut app = GitApp::with_repo(Arc::new(populated_repo()));
        let key = app.active_key();
        let _ = app.update(Message::RepositoryLoaded(key.clone(), load_repository(&populated_repo())));
        let row = crate::commit_graph::ROW_HEIGHT;
        let _ = app.update(Message::HistoryScrolled { x: 0.0, offset: row, height: 400.0, content: 100_000.0 });
        assert_eq!(app.session().history_anchor.as_deref(), Some("bbbbbbb2"));
        let mut newer = vec![commit("ccccccc3")];
        newer.extend([commit("aaaaaaa1"), commit("bbbbbbb2")]);
        let _ = app.update(Message::RepositoryLoaded(key, vec![ViewEvent::LogUpdated(newer)]));
        assert_eq!(app.session().anchored_history_offset(), 2.0 * row, "one row lower, same commit on top");
    }

    #[test]
    fn repository_loaded_populates_app_state() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(populated_repo()));
        let _ = app.update(Message::RefreshRepository);
        let _ = app.update(Message::RepositoryLoaded(
            app.active_key(),
            load_repository(&populated_repo()),
        ));
        assert!(!app.session_mut().state.loading);
        assert!(app.session_mut().state.current_status.is_some());
        assert_eq!(app.session_mut().state.commits.len(), 2);
        assert_eq!(app.session_mut().state.dag_nodes.len(), 2);
        assert_eq!(
            app.session_mut().state.branches,
            vec![branch("main", true), branch("feature/x", false)]
        );
    }

    #[test]
    fn with_repo_opens_the_repository_view() {
        let app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        assert_eq!(app.sessions.len(), 1);
    }

    #[test]
    fn welcome_has_no_repository() {
        assert!(GitApp::welcome().sessions.is_empty());
    }

    /// A successful background open of `repo`, with the first load it would have read.
    pub(crate) fn opened(repo: SharedRepository) -> crate::opening::OpenedWorkspace {
        let events = load_repository(repo.as_ref());
        crate::opening::OpenedWorkspace { repo, events }
    }

    pub(crate) fn open_failure(path: &str, message: &str) -> crate::opening::OpenFailure {
        crate::opening::OpenFailure::new(
            path,
            crate::opening::OpenStage::Opening,
            &DomainError::Unknown(message.to_string()),
            std::time::Duration::from_millis(5),
        )
    }

    #[test]
    fn delayed_results_from_an_obsolete_session_are_dropped_after_reopening_the_same_folder() {
        // Reopening the repository on screen takes its own tab back (context is kept), so the
        // obsolete session here is one from a repository left behind and pushed out of the
        // parked list: its tabs are gone for good, and so is anything they still had running.
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::RepositoryOpened(r"D:\gone".to_string(), Ok(opened(Arc::new(FakeGitRepository::ok())))));
        let obsolete = app.active_key();
        for index in 0..=MAX_PARKED_REPOSITORIES {
            let _ = app.update(Message::RepositoryOpened(
                format!(r"D:\other{index}"),
                Ok(opened(Arc::new(FakeGitRepository::ok()))),
            ));
        }
        let _ = app.update(Message::RepositoryOpened(obsolete.path.clone(), Ok(opened(Arc::new(FakeGitRepository::ok())))));
        assert_ne!(app.active_key().id, obsolete.id, "evicted from the parked list: a new session");
        assert_eq!(app.active_key().path, obsolete.path);
        app.session_mut().commit_message = "draft".to_string();
        app.session_mut().state.loading = true;
        let commits = app.session().state.commits.len();

        let _ = app.update(Message::RepositoryLoaded(
            obsolete.clone(),
            load_repository(&populated_repo()),
        ));
        let _ = app.update(Message::CheckoutFinished(
            obsolete,
            Err(DomainError::Unknown("stale".to_string())),
        ));

        assert_eq!(app.session().state.commits.len(), commits);
        assert!(app.session().state.loading, "the new session's own job is still running");
        assert_eq!(app.session().commit_message, "draft");
        assert_eq!(app.error, None);
    }

    #[test]
    fn a_patch_for_a_closed_tab_never_reaches_a_tab_reopened_on_the_same_folder() {
        let mut app = two_session_app();
        let closed = app.key_of(SECOND);
        let _ = app.update(Message::CloseWorktreeTab(1));
        app.sessions.push(WorktreeSession::new(
            SECOND.to_string(),
            Arc::new(populated_repo()),
            AppSettings::default(),
        ));
        app.sessions[1].patch_pending = true;
        let generation = app.sessions[1].patch_generation;

        let _ = app.update(Message::PatchLoaded {
            session: closed,
            generation,
            result: Err(DomainError::Unknown("stale".to_string())),
        });

        assert!(app.sessions[1].patch_pending);
        assert_eq!(app.sessions[1].patch_error, None);
    }

    #[test]
    fn a_failed_open_keeps_the_workspace_and_offers_retry() {
        let mut app = GitApp::with_repo(Arc::new(populated_repo()));
        app.session_mut().commit_message = "draft".to_string();
        let kept = app.active_key();

        let _ = app.update(Message::OpenRepository("D:/other".to_string()));
        assert!(app.opening);
        assert_eq!(app.open_progress.as_ref().map(|p| p.path.as_str()), Some("D:/other"));
        let _ = app.update(Message::RepositoryOpened(
            "D:/other".to_string(),
            Err(open_failure("D:/other", "not a git repository")),
        ));

        assert_eq!(app.active_key(), kept);
        assert_eq!(app.session().commit_message, "draft");
        assert!(!app.opening);
        assert!(app.open_progress.is_none());
        let failure = app.open_failure.as_ref().expect("failure banner");
        assert!(failure.diagnostics().contains("Repository: D:/other"));

        let _ = app.update(Message::RetryOpen);
        assert!(app.opening);
        assert!(app.open_failure.is_none());
        assert_eq!(app.open_progress.as_ref().map(|p| p.path.as_str()), Some("D:/other"));
    }

    #[test]
    fn a_successful_open_arrives_already_loaded() {
        let mut app = GitApp::welcome();
        app.opening = true;

        let _ = app.update(Message::RepositoryOpened(
            "D:/repo".to_string(),
            Ok(opened(Arc::new(populated_repo()))),
        ));

        assert_eq!(app.session().state.commits.len(), 2);
        assert!(app.open_progress.is_none());
        assert!(app.open_failure.is_none());
    }

    #[test]
    fn open_repository_starts_loading_without_blocking() {
        let mut app = GitApp::welcome_with(
            unavailable_opener(),
            unavailable_opener(),
            unavailable_initialiser(),
            unavailable_cloner(),
            AppSettings::default(),
            ignore_settings(),
        );
        app.error = Some("previous failure".to_string());

        let _ = app.update(Message::OpenRepository(r"D:\repo".to_string()));

        assert!(app.opening);
        assert!(app.sessions.is_empty());
        assert_eq!(app.error, None);
    }

    #[test]
    fn repository_opened_replaces_the_welcome_screen() {
        let mut app = GitApp::welcome();
        app.opening = true;

        let _ = app.update(Message::RepositoryOpened(
            r"D:\repo".to_string(),
            Ok(opened(Arc::new(FakeGitRepository::ok()))),
        ));

        assert!(!app.sessions.is_empty());
        assert_eq!(app.error, None);
        assert_eq!(app.session().path, r"D:\repo");
    }

    #[test]
    fn opening_a_repository_keeps_the_kilo_connection() {
        let mut app = GitApp::welcome();
        app.list_models = Arc::new(|_| crate::ModelList {
            ids: Ok(vec!["kilo-auto/free".to_string()]),
            exchange: crate::ProviderExchange::kilo("connected"),
        });
        app.opening = true;

        let _ = app.update(Message::RepositoryOpened(
            r"D:\repo".to_string(),
            Ok(opened(Arc::new(FakeGitRepository::ok()))),
        ));

        let listed = (app.list_models)(String::new());
        assert_eq!(listed.exchange.text, "connected");
        assert!(!app.sessions.is_empty());
    }

    struct ObservedSplit {
        axis: pane_grid::Axis,
        ratio: f32,
        left: Vec<WorkspacePane>,
        right: Vec<WorkspacePane>,
        id: pane_grid::Split,
    }

    fn splits_of(state: &pane_grid::State<WorkspacePane>) -> Vec<ObservedSplit> {
        fn panes(
            node: &pane_grid::Node,
            state: &pane_grid::State<WorkspacePane>,
        ) -> Vec<WorkspacePane> {
            match node {
                pane_grid::Node::Split { a, b, .. } => {
                    let mut all = panes(a, state);
                    all.extend(panes(b, state));
                    all
                }
                pane_grid::Node::Pane(pane) => vec![*state.panes.get(pane).expect("pane")],
            }
        }
        fn walk(
            node: &pane_grid::Node,
            state: &pane_grid::State<WorkspacePane>,
            out: &mut Vec<ObservedSplit>,
        ) {
            if let pane_grid::Node::Split {
                axis,
                ratio,
                a,
                b,
                id,
            } = node
            {
                out.push(ObservedSplit {
                    axis: *axis,
                    ratio: *ratio,
                    left: panes(a, state),
                    right: panes(b, state),
                    id: *id,
                });
                walk(a, state, out);
                walk(b, state, out);
            }
        }
        let mut out = Vec::new();
        walk(state.layout(), state, &mut out);
        out
    }

    /// Same panes regardless of tree order (Log puts the Inspector before the Diff).
    fn same_panes(found: &[WorkspacePane], wanted: &[WorkspacePane]) -> bool {
        found.len() == wanted.len() && wanted.iter().all(|pane| found.contains(pane))
    }

    fn split_between(
        state: &pane_grid::State<WorkspacePane>,
        left: &[WorkspacePane],
        right: &[WorkspacePane],
    ) -> (pane_grid::Axis, f32, pane_grid::Split) {
        let found: Vec<_> = splits_of(state)
            .into_iter()
            .filter(|split| same_panes(&split.left, left) && same_panes(&split.right, right))
            .collect();
        assert_eq!(found.len(), 1, "expected one split {left:?} | {right:?}");
        (found[0].axis, found[0].ratio, found[0].id)
    }

    fn assert_open_preset(app: &GitApp, preset: LayoutPreset) {
        let ratios = app.ratios[preset.index()];
        let outer = match preset {
            LayoutPreset::Log | LayoutPreset::Columns | LayoutPreset::InspectorOverDiff => pane_grid::Axis::Vertical,
            LayoutPreset::Stacked => pane_grid::Axis::Horizontal,
        };
        let middle = match preset {
            LayoutPreset::Columns => pane_grid::Axis::Vertical,
            LayoutPreset::Log | LayoutPreset::InspectorOverDiff | LayoutPreset::Stacked => pane_grid::Axis::Horizontal,
        };
        let (files_axis, files_ratio, _) = split_between(
            &app.panes,
            &[WorkspacePane::Files],
            &[
                WorkspacePane::Graph,
                WorkspacePane::Diff,
                WorkspacePane::Inspector,
            ],
        );
        let (graph_axis, graph_ratio, middle_axis, middle_ratio) = match preset {
            LayoutPreset::Log => {
                let (graph_axis, graph_ratio, _) =
                    split_between(&app.panes, &[WorkspacePane::Graph], &[WorkspacePane::Inspector]);
                let (middle_axis, middle_ratio, _) = split_between(
                    &app.panes,
                    &[WorkspacePane::Graph, WorkspacePane::Inspector],
                    &[WorkspacePane::Diff],
                );
                (graph_axis, graph_ratio, middle_axis, middle_ratio)
            }
            LayoutPreset::Columns => {
                let (graph_axis, graph_ratio, _) = split_between(
                    &app.panes,
                    &[WorkspacePane::Graph],
                    &[WorkspacePane::Diff, WorkspacePane::Inspector],
                );
                let (middle_axis, middle_ratio, _) = split_between(
                    &app.panes,
                    &[WorkspacePane::Diff],
                    &[WorkspacePane::Inspector],
                );
                (graph_axis, graph_ratio, middle_axis, middle_ratio)
            }
            LayoutPreset::InspectorOverDiff | LayoutPreset::Stacked => {
                let (graph_axis, graph_ratio, _) = split_between(
                    &app.panes,
                    &[WorkspacePane::Graph, WorkspacePane::Diff],
                    &[WorkspacePane::Inspector],
                );
                let (middle_axis, middle_ratio, _) = split_between(
                    &app.panes,
                    &[WorkspacePane::Graph],
                    &[WorkspacePane::Diff],
                );
                (graph_axis, graph_ratio, middle_axis, middle_ratio)
            }
        };
        assert_eq!(files_axis, outer);
        assert_eq!(files_ratio, ratios.files);
        assert_eq!(graph_axis, outer);
        assert_eq!(graph_ratio, ratios.graph);
        assert_eq!(middle_axis, middle);
        assert_eq!(middle_ratio, ratios.middle);
        assert_eq!(splits_of(&app.panes).len(), 3);
    }

    #[test]
    fn the_jetbrains_log_is_the_default_layout() {
        let app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        assert_eq!(app.layout, LayoutPreset::Log);
        assert!(!app.terminal_open, "the terminal starts collapsed");
        assert!(app.files_rail_open);
        assert_eq!(layout::GRAPH_RATIO, 0.68);
        assert_eq!(layout::COLUMNS_MIDDLE_RATIO, 0.50);
        assert_eq!(layout::STACKED_MIDDLE_RATIO, 0.62);
        assert_eq!(layout::FILES_RATIO, 0.22);
        assert_eq!(layout::MIN_GRAPH_RATIO, 0.50);
        assert_eq!(layout::LOG_MIDDLE_RATIO, 0.64);
        assert_open_preset(&app, LayoutPreset::Log);
    }

    #[test]
    fn the_log_middle_split_resizes_the_log_ratio_only() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let middle = mapped_slot(&app, RatioSlot::Middle);
        let _ = app.update(Message::PaneResized(pane_grid::ResizeEvent { split: middle, ratio: 0.55 }));
        assert_eq!(app.ratios[LayoutPreset::Log.index()].middle, 0.55);
        assert_eq!(
            app.ratios[LayoutPreset::InspectorOverDiff.index()].middle,
            layout::STACKED_MIDDLE_RATIO
        );
    }

    #[test]
    fn inspector_over_diff_is_still_available() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::SetLayout(LayoutPreset::InspectorOverDiff));
        assert_open_preset(&app, LayoutPreset::InspectorOverDiff);
    }

    #[test]
    fn columns_place_the_four_panes_side_by_side() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::SetLayout(LayoutPreset::Columns));
        assert_eq!(app.layout, LayoutPreset::Columns);
        assert_open_preset(&app, LayoutPreset::Columns);
    }

    #[test]
    fn stacked_places_every_pane_on_the_horizontal_axis() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::SetLayout(LayoutPreset::Stacked));
        assert_eq!(app.layout, LayoutPreset::Stacked);
        assert_open_preset(&app, LayoutPreset::Stacked);
    }

    #[test]
    fn cycle_layout_walks_the_four_presets() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        assert_eq!(app.layout, LayoutPreset::Log);
        for expected in [
            LayoutPreset::Columns,
            LayoutPreset::InspectorOverDiff,
            LayoutPreset::Stacked,
            LayoutPreset::Log,
        ] {
            let _ = app.update(Message::CycleLayout);
            assert_eq!(app.layout, expected);
        }
    }

    #[test]
    fn escape_clears_an_error_then_does_nothing() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.error = Some("boom".into());
        app.error_expanded = true;
        let _ = app.update(Message::Escape);
        assert!(app.error.is_none());
        assert!(!app.error_expanded);
        let _ = app.update(Message::Escape);
        assert!(app.error.is_none());
    }

    #[test]
    fn resizing_the_middle_split_changes_only_that_presets_ratio() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        // Written against the InspectorOverDiff topology; Log has its own coverage.
        let _ = app.update(Message::SetLayout(LayoutPreset::InspectorOverDiff));
        let middle = app
            .split_slots
            .iter()
            .find(|(_, slot)| *slot == RatioSlot::Middle)
            .map(|(split, _)| *split)
            .expect("middle split");

        let _ = app.update(Message::PaneResized(pane_grid::ResizeEvent {
            split: middle,
            ratio: 0.55,
        }));

        assert_eq!(
            app.ratios[LayoutPreset::InspectorOverDiff.index()].middle,
            0.55
        );
        assert_eq!(
            app.ratios[LayoutPreset::InspectorOverDiff.index()].graph,
            layout::GRAPH_RATIO
        );
        assert_eq!(
            app.ratios[LayoutPreset::InspectorOverDiff.index()].files,
            layout::FILES_RATIO
        );
        assert_eq!(
            app.ratios[LayoutPreset::Columns.index()].middle,
            layout::COLUMNS_MIDDLE_RATIO
        );
        assert_eq!(
            app.ratios[LayoutPreset::Stacked.index()].middle,
            layout::STACKED_MIDDLE_RATIO
        );
        let (_, middle_ratio, _) = split_between(
            &app.panes,
            &[WorkspacePane::Graph],
            &[WorkspacePane::Diff],
        );
        assert_eq!(middle_ratio, 0.55);

        let _ = app.update(Message::SetLayout(LayoutPreset::Columns));
        let (_, columns_middle, _) = split_between(
            &app.panes,
            &[WorkspacePane::Diff],
            &[WorkspacePane::Inspector],
        );
        assert_eq!(columns_middle, layout::COLUMNS_MIDDLE_RATIO);

        let _ = app.update(Message::SetLayout(LayoutPreset::InspectorOverDiff));
        let (_, restored, _) = split_between(
            &app.panes,
            &[WorkspacePane::Graph],
            &[WorkspacePane::Diff],
        );
        assert_eq!(restored, 0.55);
    }

    #[test]
    fn resizing_the_graph_split_respects_the_minimum_width() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        // Written against the InspectorOverDiff topology; Log has its own coverage.
        let _ = app.update(Message::SetLayout(LayoutPreset::InspectorOverDiff));
        let graph = mapped_slot(&app, RatioSlot::Graph);

        let _ = app.update(Message::PaneResized(pane_grid::ResizeEvent {
            split: graph,
            ratio: 0.20,
        }));

        assert_eq!(
            app.ratios[LayoutPreset::InspectorOverDiff.index()].graph,
            layout::MIN_GRAPH_RATIO
        );
        let (_, graph_ratio, _) = split_between(
            &app.panes,
            &[WorkspacePane::Graph, WorkspacePane::Diff],
            &[WorkspacePane::Inspector],
        );
        assert_eq!(graph_ratio, layout::MIN_GRAPH_RATIO);
    }

    #[test]
    fn enter_focus_remembers_rails_and_escape_restores() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        assert!(app.files_rail_open);
        assert!(app.inspector_open);
        assert_eq!(app.hunk_mode, HunkMode::Beside);

        let _ = app.update(Message::SetHunkMode(HunkMode::Focus));
        assert_eq!(app.hunk_mode, HunkMode::Focus);
        assert!(!app.files_rail_open);
        assert!(!app.inspector_open);
        assert!(splits_of(&app.panes)
            .iter()
            .all(|split| !split.left.contains(&WorkspacePane::Inspector)
                && !split.right.contains(&WorkspacePane::Inspector)
                && !split.left.contains(&WorkspacePane::Files)
                && !split.right.contains(&WorkspacePane::Files)));

        let _ = app.update(Message::Escape);
        assert_eq!(app.hunk_mode, HunkMode::Beside);
        assert!(app.files_rail_open);
        assert!(app.inspector_open);
    }

    #[test]
    fn cycle_hunk_mode_skips_focus() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        assert_eq!(app.hunk_mode, HunkMode::Beside);
        let _ = app.update(Message::CycleHunkMode);
        assert_eq!(app.hunk_mode, HunkMode::Wide);
        let _ = app.update(Message::CycleHunkMode);
        assert_eq!(app.hunk_mode, HunkMode::Beside);
        let _ = app.update(Message::SetHunkMode(HunkMode::Focus));
        assert_eq!(app.hunk_mode, HunkMode::Focus);
        let _ = app.update(Message::CycleHunkMode);
        assert_eq!(app.hunk_mode, HunkMode::Beside);
        assert!(app.files_rail_open);
    }

    #[test]
    fn wide_mode_expands_the_diff_split() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        // Written against the InspectorOverDiff topology; Log has its own coverage.
        let _ = app.update(Message::SetLayout(LayoutPreset::InspectorOverDiff));
        let (_, beside_middle, _) = split_between(
            &app.panes,
            &[WorkspacePane::Graph],
            &[WorkspacePane::Diff],
        );
        let _ = app.update(Message::SetHunkMode(HunkMode::Wide));
        assert_eq!(app.hunk_mode, HunkMode::Wide);
        assert!(app.files_rail_open);
        assert!(app.inspector_open);
        let (_, wide_middle, _) = split_between(
            &app.panes,
            &[WorkspacePane::Graph],
            &[WorkspacePane::Diff],
        );
        assert!(wide_middle < beside_middle);
    }

    #[test]
    fn toggling_the_files_rail_hides_and_restores_it() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        // Written against the InspectorOverDiff topology; Log has its own coverage.
        let _ = app.update(Message::SetLayout(LayoutPreset::InspectorOverDiff));
        app.ratios[LayoutPreset::InspectorOverDiff.index()].files = 0.30;
        assert!(app.files_rail_open);

        let _ = app.update(Message::ToggleFilesRail);
        assert!(!app.files_rail_open);
        let (graph_axis, _, graph_split) = split_between(
            &app.panes,
            &[WorkspacePane::Graph, WorkspacePane::Diff],
            &[WorkspacePane::Inspector],
        );
        assert_eq!(graph_axis, pane_grid::Axis::Vertical);
        let (_, _, middle_split) = split_between(
            &app.panes,
            &[WorkspacePane::Graph],
            &[WorkspacePane::Diff],
        );
        assert!(splits_of(&app.panes).iter().all(|split| {
            !split.left.contains(&WorkspacePane::Files)
                && !split.right.contains(&WorkspacePane::Files)
        }));
        assert_eq!(mapped_slot(&app, RatioSlot::Graph), graph_split);
        assert_eq!(mapped_slot(&app, RatioSlot::Middle), middle_split);
        assert!(app
            .split_slots
            .iter()
            .all(|(_, slot)| *slot != RatioSlot::Files));

        let _ = app.update(Message::SetLayout(LayoutPreset::Stacked));
        assert!(!app.files_rail_open);
        let (stacked_axis, _, _) = split_between(
            &app.panes,
            &[WorkspacePane::Graph, WorkspacePane::Diff],
            &[WorkspacePane::Inspector],
        );
        assert_eq!(stacked_axis, pane_grid::Axis::Horizontal);
        assert!(splits_of(&app.panes).iter().all(|split| {
            !split.left.contains(&WorkspacePane::Files)
                && !split.right.contains(&WorkspacePane::Files)
        }));

        let _ = app.update(Message::ToggleFilesRail);
        assert!(app.files_rail_open);
        assert_eq!(app.layout, LayoutPreset::Stacked);
        assert_eq!(
            app.ratios[LayoutPreset::Stacked.index()].files,
            layout::FILES_RATIO
        );
        assert_eq!(
            app.ratios[LayoutPreset::InspectorOverDiff.index()].files,
            0.30
        );
        assert_open_preset(&app, LayoutPreset::Stacked);
    }

    fn mapped_slot(app: &GitApp, slot: RatioSlot) -> pane_grid::Split {
        app.split_slots
            .iter()
            .find(|(_, found)| *found == slot)
            .map(|(split, _)| *split)
            .expect("slot")
    }

    #[test]
    fn creating_a_branch_then_switches_to_it() {
        let mut app = on_branch("main", true);
        app.branch_prompt = Some(BranchPrompt::Create {
            start: "main".to_string(),
            name: "topic".to_string(),
            checkout: true,
            publish: false,
        });

        let _ = app.update(Message::ConfirmBranch);
        assert!(app.session_mut().state.loading);
        assert_eq!(app.session().pending_checkout.as_deref(), Some("topic"));

        let _ = app.update(Message::BranchFinished(app.active_key(), Ok(())));
        assert!(app.session().pending_checkout.is_none());
        assert!(app.session_mut().state.loading);
        assert_eq!(
            app.session_mut().selection,
            Some(Selection::Branch {
                name: "topic".to_string(),
                current: false,
            })
        );
    }

    #[test]
    fn creating_from_a_remote_uses_that_ref_as_the_start() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.branches = vec![
            branch("main", true),
            Branch {
                name: "origin/main".to_string(),
                is_remote: true,
                is_head: false,
                tip: String::new(),
            ahead: 0,
            behind: 0,
            },
        ];
        app.session_mut().selection = Some(Selection::Remote {
            name: "origin/main".to_string(),
        });

        let _ = app.update(Message::AskCreateBranch);

        assert_eq!(
            app.branch_prompt,
            Some(BranchPrompt::Create {
                start: "origin/main".to_string(),
                name: String::new(),
                checkout: true,
                publish: false,
            })
        );
    }

    #[test]
    fn suggest_with_no_changes_explains_why() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::SuggestCommit);
        assert!(!app.agent_busy);
        assert_eq!(app.error.as_deref(), Some("There are no changes to describe."));
        assert!(app.session_mut().commit_message.is_empty());
    }

    #[test]
    fn the_agent_token_is_kept_on_the_settings() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::AgentTokenChanged("kilo-token".to_string()));
        assert_eq!(app.session_mut().state.settings.agent_token, "kilo-token");
        assert_eq!(
            app.session_mut().state.settings.agent_model,
            AppSettings::DEFAULT_AGENT_MODEL
        );
    }

    #[test]
    fn select_all_marks_every_change_and_clear_drops_them() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(core_domain::RepoStatus {
            staged_files: vec!["a.rs".to_string()],
            unstaged_files: vec!["b.rs".to_string()],
            untracked_files: vec![],
            tracking: None,
            head_commit_id: None,
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        });

        let _ = app.update(Message::SelectAllFiles);
        assert_eq!(app.session_mut().marked_files.len(), 2);

        let _ = app.update(Message::ToggleFileMark {
            path: "b.rs".to_string(),
            place: FileDisposition::Unstaged,
        });
        assert_eq!(app.session_mut().marked_files.len(), 1);

        let _ = app.update(Message::ClearFileSelection);
        assert!(app.session_mut().marked_files.is_empty());
        assert!(matches!(app.session_mut().selection, Some(Selection::Branch { .. })));
    }

    fn filter_status() -> core_domain::RepoStatus {
        core_domain::RepoStatus {
            staged_files: vec![],
            unstaged_files: vec!["a.rs".to_string(), "b.md".to_string(), "c.rs".to_string()],
            untracked_files: vec![],
            tracking: None,
            head_commit_id: None,
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        }
    }

    #[test]
    fn a_folded_section_of_the_changes_list_is_kept_and_a_new_tab_starts_with_it() {
        use core_domain::FileDisposition::{Staged, Untracked};
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));

        let _ = app.update(Message::ToggleChangeSection(Untracked));

        assert!(app.settings.change_folds.untracked, "kept in the settings");
        assert!(app.session().collapsed_sections.contains(&Untracked));
        let tab = WorktreeSession::new("D:/other".to_string(), Arc::new(FakeGitRepository::ok()), app.settings.clone());
        assert!(tab.collapsed_sections.contains(&Untracked), "a tab opened later starts folded too");
        assert!(!tab.collapsed_sections.contains(&Staged));

        let _ = app.update(Message::ToggleChangeSection(Untracked));
        assert!(!app.settings.change_folds.untracked);
        assert!(!app.session().collapsed_sections.contains(&Untracked));
    }

    #[test]
    fn the_sync_buttons_start_in_the_header_and_can_float_or_hide() {
        use core_domain::DockPlace;
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        assert_eq!(app.settings.sync_dock, DockPlace::Bar, "as before, until asked");

        let _ = app.update(Message::SyncDockPlaced(DockPlace::Floating));
        assert_eq!(app.settings.sync_dock, DockPlace::Floating);

        let _ = app.update(Message::SyncDockPlaced(DockPlace::Hidden));
        assert_eq!(app.settings.sync_dock, DockPlace::Hidden);
    }

    /// Take the dock by its grip and move the pointer by `by`. Its card is 500 by 48.
    fn drag_dock(app: &mut GitApp, by: iced::Vector) {
        let card = iced::Rectangle::new(iced::Point::new(391.0, 720.0), iced::Size::new(500.0, 48.0));
        let (x, y) = crate::pointer::position();
        let _ = app.update(Message::DockDragStarted);
        let _ = app.update(Message::DockMeasured(card));
        let _ = app.update(Message::DockDragMoved(iced::Point::new(x, y) + by));
    }

    #[test]
    fn a_drag_moves_the_dock_and_is_saved_when_it_ends() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::WindowResized(iced::Size::new(1_282.0, 832.0)));
        let _ = app.update(Message::SyncDockPlaced(core_domain::DockPlace::Floating));
        drag_dock(&mut app, iced::Vector::new(-383.0, -712.0));
        let corner = Some(core_domain::DockSpot { across: 0, down: 0 });
        assert_eq!(app.dock.place, corner, "at the top left");
        assert_eq!(app.settings.window_layout.dock, None, "not while it is held");

        let _ = app.update(Message::PointerReleased);
        assert_eq!(app.settings.window_layout.dock, corner);
        let _ = app.update(Message::DockDragMoved(iced::Point::new(900.0, 700.0)));
        assert_eq!(app.dock.place, corner, "let go");
        assert_eq!(reopened_with(app.settings.clone()).dock.place, corner, "and there in the next run");

        let _ = app.update(Message::DockDragStarted);
        let _ = app.update(Message::PointerReleased);
        let _ = app.update(Message::DockDragStarted);
        assert_eq!((app.dock.place, app.settings.window_layout.dock), (None, None), "a double click puts it back");
    }

    #[test]
    fn a_press_on_the_docks_grip_without_a_move_sets_no_place() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::DockDragStarted);
        let _ = app.update(Message::DockMeasured(iced::Rectangle::with_size(iced::Size::new(500.0, 48.0))));
        let _ = app.update(Message::PointerReleased);
        assert_eq!(app.dock.place, None);
    }

    #[test]
    fn the_history_can_be_cards_and_a_commit_is_then_higher_and_still_revealed() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        assert_eq!(app.history_row_height(), crate::commit_graph::ROW_HEIGHT, "the table first");
        let before = app.session().history_generation;

        let _ = app.update(Message::HistoryCardsChanged(true));

        assert!(app.settings.history_cards);
        assert_eq!(app.history_row_height(), crate::commit_graph::CARD_HEIGHT);
        assert_ne!(app.session().history_generation, before, "the rows are laid out again at their new height");
        let card = crate::commit_graph::CARD_HEIGHT;
        assert_eq!(reveal_offset_for(10.0 * card, 0.0, 10.0 * card, card), Some(card), "a card below the view ends it");
    }

    #[test]
    fn the_boxes_of_the_changes_list_can_be_hidden_and_marks_are_kept() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(status_with(&[], &["a.rs"], &[], &[]));
        let _ = app.update(Message::SelectAllFiles);
        assert!(app.settings.change_checkboxes, "shown until one says otherwise");

        let _ = app.update(Message::ChangeCheckboxesChanged(false));

        assert!(!app.settings.change_checkboxes);
        assert_eq!(app.session().marked_files.len(), 1, "what was marked stays marked");
    }

    #[test]
    fn hiding_unversioned_files_drops_them_from_marks_select_all_and_the_diff() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(status_with(&[], &["a.rs"], &["new.txt"], &[]));
        let _ = app.update(Message::SelectAllFiles);
        assert_eq!(app.session().marked_files.len(), 2);
        let _ = app.update(Message::Select(Selection::File { path: "new.txt".into(), place: FileDisposition::Untracked }));

        let _ = app.update(Message::ShowUntrackedChanged(false));

        assert!(!app.settings.show_untracked);
        assert!(!app.session().state.settings.show_untracked, "every tab follows the setting");
        let paths: Vec<_> = app.session().marked_files.iter().map(|mark| mark.path.as_str()).collect();
        assert_eq!(paths, ["a.rs"], "no action can reach a file the list no longer shows");
        assert!(
            !matches!(app.session().selection, Some(Selection::File { place: FileDisposition::Untracked, .. })),
            "the diff of a hidden file is closed"
        );
        let _ = app.update(Message::SelectAllFiles);
        assert_eq!(app.session().marked_files.len(), 1, "select all leaves them out");

        let _ = app.update(Message::ShowUntrackedChanged(true));
        let _ = app.update(Message::SelectAllFiles);
        assert_eq!(app.session().marked_files.len(), 2, "shown again, they are back");
    }

    fn drawn_columns() -> crate::history_index::Columns {
        crate::history_index::Columns { refs: 160.0, graph: 120.0, description: 300.0, when: 128.0, author: 110.0, hash: 76.0 }
    }

    #[test]
    fn every_history_column_drags_and_one_after_the_description_holds_it_still() {
        use HistoryColumn::*;
        for column in HistoryColumn::ALL {
            let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
            let _ = app.update(Message::HistoryColumnPressed { column, drawn: drawn_columns() });
            let (_, start_x, _) = app.column_drag.expect("a drag started");
            let _ = app.update(Message::HistoryColumnDragMoved { x: start_x + 50.0 });
            let _ = app.update(Message::PointerReleased);

            let wanted = column.width_in(&drawn_columns()) as u16 + 50;
            assert_eq!(*app.dragged_width(column), Some(wanted), "{column:?}");
            let description = app.settings.history_columns.description;
            match column {
                Description => assert_eq!(description, Some(350)),
                Date | Author | Commit => assert_eq!(description, Some(300), "so {column:?}'s edge follows the pointer"),
                Refs | Graph => assert_eq!(description, None, "it still fills what is left"),
            }
        }
    }

    #[test]
    fn dragging_a_history_column_edge_sizes_it_and_a_double_click_fits_it_again() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        assert_eq!(app.settings.history_columns.graph, None, "fitted until dragged");

        let _ = app.update(Message::HistoryColumnPressed { column: HistoryColumn::Graph, drawn: drawn_columns() });
        let (_, start_x, _) = app.column_drag.expect("a drag started");
        let _ = app.update(Message::HistoryColumnDragMoved { x: start_x + 2.0 });
        assert_eq!(app.settings.history_columns.graph, None, "a click that jitters pins nothing");
        let _ = app.update(Message::HistoryColumnDragMoved { x: start_x + 30.0 });
        assert_eq!(app.settings.history_columns.graph, Some(150), "the edge follows the pointer");
        let _ = app.update(Message::HistoryColumnDragMoved { x: start_x - 5_000.0 });
        assert_eq!(
            app.settings.history_columns.graph,
            Some(crate::view::MIN_GRAPH_COL_WIDTH as u16),
            "never narrower than one lane"
        );
        let _ = app.update(Message::PointerReleased);
        assert!(app.column_drag.is_none());
        assert_eq!(app.settings.history_columns.refs, None, "the other column keeps fitting");

        // Two presses in a row on the same edge: fit it to its rows again.
        let _ = app.update(Message::HistoryColumnPressed { column: HistoryColumn::Graph, drawn: drawn_columns() });
        let _ = app.update(Message::PointerReleased);
        let _ = app.update(Message::HistoryColumnPressed { column: HistoryColumn::Graph, drawn: drawn_columns() });
        assert_eq!(app.settings.history_columns.graph, None);
        assert!(app.column_drag.is_none());
    }

    fn a_branch_prompt() -> BranchPrompt {
        BranchPrompt::Create { start: "HEAD".into(), name: String::new(), checkout: true, publish: false }
    }

    /// Settings open in a window of grego's usual size.
    fn app_with_settings() -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::WindowResized(iced::Size::new(1_282.0, 832.0)));
        let _ = app.update(Message::OpenSettings);
        assert!(app.settings_panel.open);
        app
    }

    #[test]
    fn a_theme_is_shown_at_once_everywhere_and_kept() {
        use core_domain::{LookChoices, ThemeChoice};
        let mut app = app_with_settings();
        let folder = "/r/a";
        let before = (app.tokens, app.sidebar.inks.colour(folder));
        let light = LookChoices { theme: ThemeChoice::Light, ..Default::default() };

        let _ = app.update(Message::LookChosen(light.clone()));

        assert_eq!(app.settings.look, light);
        assert_eq!(app.session().state.settings.look, light, "a tab's own copy would write the old one back");
        assert_ne!(app.tokens.bg_app, before.0.bg_app);
        assert_ne!(app.sidebar.inks.colour(folder), before.1, "the worktrees' colours are kept with the sidebar");
        assert_eq!(app.iced_theme(), iced::Theme::Light);
    }

    #[test]
    fn a_code_theme_is_shown_at_once_and_kept() {
        use core_domain::{CodeTheme, LookChoices};
        let mut app = app_with_settings();
        let before = app.tokens;
        let nord = LookChoices { code_theme: CodeTheme::Nord, ..Default::default() };

        let _ = app.update(Message::LookChosen(nord.clone()));

        assert_eq!(app.session().state.settings.look, nord);
        assert_eq!(app.tokens.diff_bg, crate::theme::hex_color(0x2E3440));
        assert_eq!(app.tokens.bg_app, before.bg_app, "the window keeps its own theme");
    }

    #[test]
    fn as_windows_follows_the_system_and_a_fixed_theme_does_not() {
        use core_domain::{LookChoices, ThemeChoice};
        let mut app = app_with_settings();
        let _ = app.update(Message::SystemThemeSeen { light: true });
        assert_eq!(app.tokens.theme, ThemeChoice::Dark);
        let _ = app.update(Message::LookChosen(LookChoices { theme: ThemeChoice::System, ..Default::default() }));
        let _ = app.update(Message::SystemThemeSeen { light: true });
        assert_eq!(app.tokens.theme, ThemeChoice::Light);
        let _ = app.update(Message::SystemThemeSeen { light: false });
        assert_eq!(app.tokens.theme, ThemeChoice::Dark);
    }

    #[test]
    fn a_colour_half_typed_keeps_the_one_on_screen() {
        use core_domain::{AccentChoice, LookChoices};
        let mut app = app_with_settings();
        let own = |typed: &str| {
            Message::LookChosen(LookChoices { accent: AccentChoice::Own, own_accent: typed.to_string(), ..Default::default() })
        };
        let _ = app.update(own("4C9AFF"));
        let _ = app.update(own("4C9AF"));
        assert_eq!(app.tokens.accent_primary, crate::theme::hex_color(0x4C9AFF));
        assert_eq!(app.settings.look.own_accent, "4C9AF");
    }

    /// Take the panel by its title bar and move the pointer by `by`.
    fn drag_settings(app: &mut GitApp, by: iced::Vector) {
        let grabbed = app.settings_rect().position() + iced::Vector::new(60.0, 12.0);
        app.grab_settings(grabbed);
        let _ = app.update(Message::SettingsDragMoved(grabbed + by));
    }

    #[test]
    fn a_drag_moves_the_panel_and_is_saved_once() {
        let mut app = app_with_settings();
        let before = app.settings_rect();
        drag_settings(&mut app, iced::Vector::new(-200.0, 50.0));
        assert_eq!(app.settings_rect().position(), before.position() + iced::Vector::new(-200.0, 50.0));
        assert_eq!(app.settings.window_layout.settings_panel, None, "not while it is held");

        let _ = app.update(Message::PointerReleased);
        let place = Some(core_domain::PanelPlace { x: 354, y: 129 });
        assert_eq!(app.settings.window_layout.settings_panel, place);
        let _ = app.update(Message::SettingsDragMoved(iced::Point::ORIGIN));
        assert_eq!(app.settings_panel.place, place, "let go");

        let _ = app.update(Message::SetLayout(LayoutPreset::Stacked));
        assert_eq!(app.settings.window_layout.settings_panel, place, "another layout save keeps it");
        assert_eq!(reopened_with(app.settings.clone()).settings_panel.place, place);
    }

    #[test]
    fn a_press_without_a_move_sets_no_place() {
        let mut app = app_with_settings();
        app.grab_settings(app.settings_rect().position());
        let _ = app.update(Message::PointerReleased);
        assert_eq!(app.settings_panel.place, None);
    }

    #[test]
    fn a_smaller_window_moves_it_and_a_larger_one_brings_it_back() {
        let mut app = app_with_settings();
        drag_settings(&mut app, iced::Vector::new(0.0, 200.0));
        let _ = app.update(Message::PointerReleased);
        let placed = app.settings_rect();

        let _ = app.update(Message::WindowResized(iced::Size::new(900.0, 600.0)));
        let squeezed = app.settings_rect();
        assert!(squeezed.x + squeezed.width <= 892.0 && squeezed.y + squeezed.height <= 592.0, "{squeezed:?}");
        let _ = app.update(Message::WindowResized(iced::Size::new(1_282.0, 832.0)));
        assert_eq!(app.settings_rect(), placed);
    }

    #[test]
    fn closing_ends_the_drag() {
        let mut app = app_with_settings();
        drag_settings(&mut app, iced::Vector::new(-100.0, 0.0));
        let place = app.settings_panel.place;
        let _ = app.update(Message::CloseSettings);
        assert!(app.settings_panel.drag.is_none());
        let _ = app.update(Message::SettingsDragMoved(iced::Point::ORIGIN));
        assert_eq!(app.settings_panel.place, place);
        assert_eq!(app.settings.window_layout.settings_panel, place, "and where it got to is saved");
    }

    #[test]
    fn switching_tabs_keeps_settings() {
        let mut app = two_session_app();
        let _ = app.update(Message::OpenSettings);
        let _ = app.update(Message::AgentTokenChanged("half a k".into()));
        let _ = app.update(Message::SelectWorktreeTab(1));
        assert_eq!(app.active, 1);
        assert!(app.settings_panel.open);
        assert_eq!(app.settings.agent_token, "half a k");
    }

    #[test]
    fn opening_another_repository_keeps_settings() {
        let mut app = app_with_settings();
        drag_settings(&mut app, iced::Vector::new(-100.0, 0.0));
        let _ = app.update(Message::PointerReleased);
        let rect = app.settings_rect();
        let _ = app.update(Message::AgentTokenChanged("half a k".into()));
        app.agent_models = vec!["a".into(), "b".into()];
        let _ = app.update(Message::RepositoryOpened(r"D:\other".into(), Ok(opened(Arc::new(FakeGitRepository::ok())))));
        assert!(app.settings_panel.open);
        assert_eq!(app.settings_rect(), rect);
        assert_eq!(app.settings.agent_token, "half a k");
        assert!(app.must_save_on_close(None), "still to be saved");
        assert_eq!(app.agent_models.len(), 2);
    }

    #[test]
    fn the_button_toggles_and_the_palette_only_opens() {
        let mut app = app_with_settings();
        assert!(matches!(app.settings_button(), Message::CloseSettings));
        let _ = app.update(Message::RunAction(crate::actions::ActionId::OpenSettings));
        assert!(app.settings_panel.open, "Ctrl+P's Settings never closes it");
        let _ = app.update(app.settings_button());
        assert!(!app.settings_panel.open);
        assert!(matches!(app.settings_button(), Message::OpenSettings));
    }

    #[test]
    fn closing_the_last_tab_closes_settings() {
        let mut app = app_with_settings();
        let _ = app.update(Message::AgentTokenChanged("kilo".into()));
        let path = app.session().path.clone();
        app.drop_sessions_at(&path);
        let _ = app.update(Message::PointerReleased);
        assert!(app.sessions.is_empty() && !app.settings_panel.open);
        assert!(!app.must_save_on_close(None), "closed as ever: what was typed is saved");
    }

    #[test]
    fn settings_is_not_a_dialog() {
        let mut app = app_diverged(0, 0);
        app.settings.git.auto_fetch_minutes = 5;
        let _ = app.update(Message::OpenSettings);
        assert!(!app.modal_open(), "the list keeps the arrow keys and git its shortcuts");

        app.branch_prompt = Some(a_branch_prompt());
        let _ = app.update(Message::AutoFetchTick);
        assert!(!app.session().state.loading, "a confirm still holds a fetch back");
        app.branch_prompt = None;
        let _ = app.update(Message::AutoFetchTick);
        assert!(app.session().state.loading, "Settings does not");
    }

    #[test]
    fn escape_closes_front_first() {
        let escape = |app: &mut GitApp| drop(app.update(Message::Escape));

        let mut app = app_with_settings();
        app.branch_prompt = Some(a_branch_prompt());
        escape(&mut app);
        assert!(app.branch_prompt.is_none() && app.settings_panel.open);

        app.branch_list_open = true;
        escape(&mut app);
        assert!(!app.branch_list_open && app.settings_panel.open);

        let target = crate::context_menu::ContextTarget::LocalBranch { name: "main".into(), tip: String::new() };
        app.context_menu = Some(crate::context_menu::ContextMenuState { target, x: 0.0, y: 0.0, page: PageLink::default(), tidy: Default::default() });
        escape(&mut app);
        assert!(app.context_menu.is_none() && app.settings_panel.open);

        let _ = app.update(Message::TogglePalette(String::new()));
        escape(&mut app);
        assert!(app.palette.is_none() && app.settings_panel.open);

        app.diff_find = Some(DiffFind { surface: crate::diff_select::Surface::Pane, query: String::new(), at: None, count: 0 });
        escape(&mut app);
        assert!(app.diff_find.is_none() && app.settings_panel.open);

        app.apply_hunk_mode(HunkMode::Focus);
        escape(&mut app);
        assert!(!app.settings_panel.open, "then Settings");
        assert!(app.focus_restore.is_some(), "before focus mode");
        escape(&mut app);
        assert!(app.focus_restore.is_none());
    }

    /// Ready to commit, with Settings open and last pressed inside.
    fn ready_to_commit_from_settings() -> GitApp {
        let mut app = app_ready_to_commit();
        app.error = None;
        let _ = app.update(Message::WindowResized(iced::Size::new(1_282.0, 832.0)));
        let _ = app.update(Message::OpenSettings);
        let _ = app.press_at(app.settings_rect().center());
        app
    }

    #[test]
    fn ctrl_enter_never_commits_from_settings() {
        use crate::actions::ActionId;
        let mut app = ready_to_commit_from_settings();
        let _ = app.update(Message::RunAction(ActionId::Commit));
        assert!(!app.session().state.loading, "the last press was on the panel");
        assert_eq!(app.error, None, "and nothing is said about it");

        let _ = app.press_at(iced::Point::new(100.0, 400.0));
        let _ = app.update(Message::RunAction(ActionId::Commit));
        assert!(app.session().state.loading, "back in the app, it commits");
    }

    #[test]
    fn git_keys_work_again_once_settings_closes() {
        let mut app = ready_to_commit_from_settings();
        let _ = app.update(Message::CloseSettings);
        let _ = app.update(Message::RunAction(crate::actions::ActionId::Commit));
        assert!(app.session().state.loading);
    }

    #[test]
    fn a_command_picked_in_the_palette_still_runs() {
        let mut app = ready_to_commit_from_settings();
        let _ = app.update(Message::TogglePalette("> commit".into()));
        let (items, ranked) = app.palette_results();
        let commit = crate::palette::PaletteTarget::Command(crate::actions::ActionId::Commit);
        let at = ranked.iter().position(|&index| items[index].target == commit).expect("Commit is listed");
        let _ = app.update(Message::PaletteActivate(at));
        assert!(app.session().state.loading, "it was chosen by name");
        assert!(app.settings_panel.has_keys, "the keys are still the panel's");
    }

    #[test]
    fn a_font_is_looked_up_among_all_that_are_installed() {
        use crate::appearance::{installed, FontRole};
        let mut app = app_with_settings();
        let _ = app.update(Message::OpenFontPicker(FontRole::Text));
        let (items, ranked) = app.palette_results();
        assert_eq!(ranked.len(), installed().fonts().len() + 1, "every one of them, and the default");
        assert_eq!(items[ranked[0]].label, "System monospace");
        let monospaced = installed().fonts().iter().filter(|font| font.monospaced).count();
        let badges: Vec<&str> = ranked.iter().map(|&index| items[index].kind.badge()).collect();
        assert!(badges[1..=monospaced].iter().all(|badge| *badge == "mono"), "fonts whose columns line up come first");

        let wanted = installed().fonts().last().expect("a font").name;
        let _ = app.update(Message::PaletteQueryChanged(wanted.to_string()));
        let (items, ranked) = app.palette_results();
        assert_eq!(items[ranked[0]].label, wanted);
        let _ = app.update(Message::PaletteActivate(0));
        assert_eq!(app.settings.text_font, wanted);
        assert!(app.palette.is_none() && app.settings_panel.open);
        assert_eq!(app.session().state.settings.text_font, wanted);
    }

    #[test]
    fn each_role_keeps_its_own_font_and_can_go_back_to_its_default() {
        use crate::appearance::FontRole::{Code, Graph, Terminal, Text, Ui};
        let mut app = app_with_settings();
        for role in [Ui, Text, Code, Graph, Terminal] {
            let _ = app.update(Message::FontChosen { role, name: format!("{role:?} choice") });
        }
        let fonts = |app: &GitApp| {
            let settings = &app.settings;
            [&settings.ui_font, &settings.text_font, &settings.code_font, &settings.graph_font, &settings.terminal_font].map(String::clone)
        };
        let kept = ["Ui choice", "Text choice", "Code choice", "Graph choice", "Terminal choice"];
        assert_eq!(fonts(&app), kept, "kept though not installed here");
        for role in [Ui, Text, Code, Graph, Terminal] {
            let _ = app.update(Message::OpenFontPicker(role));
            let _ = app.update(Message::PaletteQueryChanged(String::new()));
            let _ = app.update(Message::PaletteActivate(0));
        }
        assert_eq!(fonts(&app), [AppSettings::DEFAULT_UI_FONT, "", "", "", ""], "the first row is the default");
    }

    #[test]
    fn the_lookup_opens_on_the_font_in_use() {
        use crate::appearance::{installed, FontRole};
        let mut app = app_with_settings();
        let wanted = installed().fonts().last().expect("a font").name;
        let _ = app.update(Message::FontChosen { role: FontRole::Ui, name: wanted.to_string() });
        let _ = app.update(Message::OpenFontPicker(FontRole::Ui));
        let (items, ranked) = app.palette_results();
        let selected = &items[ranked[app.palette.as_ref().expect("open").selected]];
        assert_eq!((selected.label.as_str(), selected.detail.as_str()), (wanted, "current"));
    }

    #[test]
    fn a_size_can_be_typed() {
        use crate::settings_panel::SettingId::{CodeFont, UiFont};
        let mut app = app_with_settings();
        let typed = |app: &mut GitApp, id, text: &str| drop(app.update(Message::SettingsSizeTyped(id, text.into())));
        typed(&mut app, UiFont, "1");
        assert_eq!(app.settings.ui_size, 14, "not yet a size that is allowed");
        assert_eq!(app.settings_panel.size_shown(UiFont, 14), "1", "what is typed stays in the box");
        typed(&mut app, UiFont, "10px");
        assert_eq!(app.settings.ui_size, 10);
        assert_eq!(app.settings_panel.size_shown(UiFont, 10), "10");
        assert_eq!(app.settings_panel.size_shown(CodeFont, 12), "12", "the other box is its own");

        typed(&mut app, UiFont, "99");
        assert_eq!(app.settings.ui_size, 10);
        let _ = app.update(Message::SettingsSizeSubmitted);
        assert_eq!(app.settings.ui_size, AppSettings::MAX_UI_SIZE, "Enter takes the nearest allowed");
        assert_eq!(app.settings_panel.size_shown(UiFont, 18), "18");

        typed(&mut app, CodeFont, "3");
        let _ = app.press_at(app.settings_rect().center());
        assert_eq!(app.settings_panel.size_shown(CodeFont, 12), "3", "a press may be to move the caret");
        let _ = app.press_at(iced::Point::new(100.0, 400.0));
        assert_eq!(app.settings.code_size, None, "half typed is not chosen");
        assert_eq!(app.settings_panel.size_shown(CodeFont, 12), "12");
    }

    #[test]
    fn escape_drops_a_half_typed_size() {
        use crate::settings_panel::SettingId::UiFont;
        let mut app = app_with_settings();
        let _ = app.update(Message::SettingsSizeTyped(UiFont, "1".into()));
        let _ = app.update(Message::EscapeWhileTyping);
        assert_eq!((app.settings.ui_size, app.settings_panel.open), (14, true));
        assert_eq!(app.settings_panel.size_shown(UiFont, 14), "14");
        let _ = app.update(Message::SettingsSizeTyped(UiFont, "1".into()));
        let _ = app.update(Message::CloseSettings);
        assert_eq!(app.settings.ui_size, 14, "nor does closing choose it");
    }

    #[test]
    fn typing_in_the_lookup_shows_its_best_match() {
        use crate::appearance::FontRole;
        let mut app = app_with_settings();
        let _ = app.update(Message::OpenFontPicker(FontRole::Ui));
        for _ in 0..40 {
            let _ = app.update(Message::PaletteMove(1));
        }
        assert!(app.palette.as_ref().is_some_and(|palette| palette.scroll > 0.0));
        let _ = app.update(Message::PaletteQueryChanged("c".into()));
        assert!(app.palette.as_ref().is_some_and(|palette| palette.selected == 0 && palette.scroll == 0.0));
    }

    #[test]
    fn the_slider_drops_what_was_typed() {
        use crate::settings_panel::SettingId::UiFont;
        let mut app = app_with_settings();
        let _ = app.update(Message::SettingsSizeTyped(UiFont, "99".into()));
        let _ = app.update(Message::FontSizeChosen { role: crate::appearance::FontRole::Ui, size: Some(8) });
        let _ = app.press_at(app.settings_rect().center());
        assert_eq!(app.settings.ui_size, 8);
    }

    #[test]
    fn the_terminal_is_drawn_in_its_font_at_a_size_that_shrinks_with_the_rest() {
        use crate::appearance::{installed, FontRole};
        let mut app = app_with_settings();
        assert_eq!((app.terminal_font().font_type, app.terminal_font().size), (iced::Font::MONOSPACE, 13.0));
        let wanted = installed().fonts().last().expect("a font").name;
        let _ = app.update(Message::FontChosen { role: FontRole::Terminal, name: wanted.to_string() });
        let _ = app.update(Message::FontSizeChosen { role: crate::appearance::FontRole::Ui, size: Some(6) });
        assert_eq!(app.terminal_font().font_type.family, iced::font::Family::Name(wanted));
        assert_eq!(app.terminal_font().size, 6.0);
    }

    #[test]
    fn each_font_keeps_its_own_size_and_can_follow_the_ui_size_again() {
        use crate::appearance::FontRole::{Code, Graph, Terminal, Text, Ui};
        let mut app = app_with_settings();
        for (role, size) in [(Ui, 9), (Text, 10), (Code, 11), (Graph, 12), (Terminal, 13)] {
            let _ = app.update(Message::FontSizeChosen { role, size: Some(size) });
        }
        let sizes = |app: &GitApp| [Ui, Text, Code, Graph, Terminal].map(|role| role.size(&app.settings));
        assert_eq!(sizes(&app), [9.0, 10.0, 11.0, 12.0, 13.0]);
        assert_eq!(app.session().state.settings.code_size, Some(11), "every tab is told");
        assert_eq!(app.terminal_font().size, 13.0);
        let _ = app.update(Message::FontSizeChosen { role: Code, size: None });
        let _ = app.update(Message::FontSizeChosen { role: Graph, size: Some(99) });
        assert_eq!(sizes(&app), [9.0, 10.0, 9.0, 18.0, 13.0], "one too big is the biggest allowed");
    }

    #[test]
    fn a_fonts_size_can_be_typed_beside_it() {
        use crate::settings_panel::SettingId::{CodeFont, GraphFont};
        let mut app = app_with_settings();
        let _ = app.update(Message::SettingsSizeTyped(CodeFont, "11".into()));
        assert_eq!((app.settings.code_size, app.settings.graph_size, app.settings.ui_size), (Some(11), None, 14));
        let _ = app.update(Message::SettingsSizeTyped(GraphFont, "99".into()));
        assert_eq!(app.settings.graph_size, None, "not a size that is allowed");
        let _ = app.update(Message::SettingsSizeSubmitted);
        assert_eq!(app.settings.graph_size, Some(18), "Enter takes the nearest allowed");
    }

    #[test]
    fn a_choice_outside_the_panel_is_still_settings() {
        use crate::settings_panel::SettingId;
        let mut app = app_with_settings();
        let rect = app.settings_rect();
        let below = iced::Point::new(rect.center_x(), rect.y + rect.height + 20.0);
        let _ = app.update(Message::SettingsMenuOpened(SettingId::UiFont));
        let _ = app.update(Message::SettingsChosen(Box::new(Message::HeaderMarkChosen(core_domain::HeaderMark::Prompt))));
        assert_eq!(app.settings.header_mark, core_domain::HeaderMark::Prompt);
        assert_eq!(app.settings_panel.menu, None);
        let _ = app.press_at(below);
        assert!(app.settings_panel.has_keys, "the press that chose hung below the panel");
        let _ = app.press_at(below);
        assert!(!app.settings_panel.has_keys);
    }

    #[test]
    fn closing_one_drop_down_does_not_forget_the_one_that_opened() {
        use crate::settings_panel::SettingId;
        let mut app = app_with_settings();
        let _ = app.update(Message::SettingsMenuOpened(SettingId::HeaderMark));
        // One press on Font, above it: iced tells the upper one first.
        let _ = app.update(Message::SettingsMenuOpened(SettingId::UiFont));
        let _ = app.update(Message::SettingsMenuClosed(SettingId::HeaderMark));
        assert_eq!(app.settings_panel.menu, Some(SettingId::UiFont));
        let _ = app.update(Message::SettingsMenuClosed(SettingId::UiFont));
        assert_eq!(app.settings_panel.menu, None);
    }

    #[test]
    fn a_choice_made_without_a_list_claims_no_press() {
        let mut app = app_with_settings();
        let _ = app.update(Message::SettingsChosen(Box::new(Message::HeaderMarkChosen(core_domain::HeaderMark::Prompt))));
        let _ = app.press_at(iced::Point::new(100.0, 400.0));
        assert!(!app.settings_panel.has_keys, "that press was on the app");
    }

    #[test]
    fn a_press_on_an_open_lists_scroll_bar_is_still_settings() {
        use crate::settings_panel::SettingId;
        let mut app = app_with_settings();
        let rect = app.settings_rect();
        let _ = app.update(Message::SettingsMenuOpened(SettingId::KiloModel));
        let _ = app.press_at(iced::Point::new(rect.center_x(), rect.y + rect.height + 20.0));
        assert!(app.settings_panel.has_keys);
    }

    #[test]
    fn a_press_on_the_panel_takes_the_diffs_caret_too() {
        let mut app = app_with_settings();
        app.diff_focus = Some(crate::diff_select::Surface::Pane);
        let _ = app.press_at(iced::Point::new(100.0, 400.0));
        assert!(app.diff_focus.is_some());
        let _ = app.press_at(app.settings_rect().center());
        assert!(app.diff_focus.is_none(), "Up and Down in a field must not move it");
    }

    #[test]
    fn closing_settings_leaves_no_tip_behind() {
        let mut app = app_with_settings();
        let _ = app.update(Message::IconTipEnter { key: "Close (Esc)".into(), title: "Close (Esc)".into() });
        let _ = app.update(Message::CloseSettings);
        assert!(app.tip_hover.is_none(), "the button under the pointer is gone, and cannot say it was left");
    }

    #[test]
    fn the_model_list_opens_on_the_one_in_use() {
        use crate::settings_panel::SettingId;
        let mut app = app_with_settings();
        app.agent_models = ["a", "b", "c", "d"].map(String::from).to_vec();
        app.settings.agent_model = "c".into();
        let _ = app.update(Message::SettingsMenuOpened(SettingId::KiloModel));
        assert_eq!(app.model_options(), ["c", "a", "b", "d"], "iced marks the place it had when the list was one long");
    }

    #[test]
    fn escape_under_the_loading_cover_leaves_settings() {
        let mut app = app_with_settings();
        app.session_mut().state.loading = true;
        app.held_since = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(5));
        assert!(app.loading_card().is_some());
        let _ = app.update(Message::Escape);
        assert!(app.settings_panel.open, "the cover is in front and stays");
    }

    #[test]
    fn escape_during_a_clone_leaves_settings() {
        let mut app = app_with_settings();
        let _ = app.update(Message::OpenClone);
        app.clone_dialog.as_mut().expect("open").running =
            Some(CloneRun { started: std::time::Instant::now(), stage: "Receiving".into(), percent: None });
        let _ = app.update(Message::Escape);
        assert!(app.settings_panel.open && app.clone_dialog.is_some(), "a clone is stopped with its own button");
    }

    #[test]
    fn a_press_on_a_dialog_over_settings_is_not_settings() {
        let mut app = app_with_settings();
        app.branch_prompt = Some(a_branch_prompt());
        let _ = app.press_at(app.settings_rect().center());
        assert!(!app.settings_panel.has_keys);
    }

    #[test]
    fn escape_closes_an_open_drop_down_first() {
        use crate::settings_panel::SettingId;
        let mut app = app_with_settings();
        let _ = app.update(Message::SettingsMenuOpened(SettingId::PullMode));
        let epoch = app.settings_panel.menu_epoch;
        let _ = app.update(Message::Escape);
        assert_eq!(app.settings_panel.menu, None);
        assert_ne!(app.settings_panel.menu_epoch, epoch, "the widget starts afresh, closed");
        assert!(app.settings_panel.open);
        let _ = app.update(Message::Escape);
        assert!(!app.settings_panel.open);
    }

    #[test]
    fn anything_above_settings_closes_its_drop_down() {
        use crate::settings_panel::SettingId;
        for above in [Message::TogglePalette(String::new()), Message::ToggleBranchList, Message::ToggleShortcuts, Message::CloseSettings] {
            let mut app = app_with_settings();
            let _ = app.update(Message::SettingsMenuOpened(SettingId::PullMode));
            let epoch = app.settings_panel.menu_epoch;
            let _ = app.update(above);
            assert_eq!(app.settings_panel.menu, None);
            assert_ne!(app.settings_panel.menu_epoch, epoch);
        }
    }

    #[test]
    fn settings_reopen_at_the_section_in_front() {
        use crate::settings_panel::SettingsSection;
        let mut app = app_with_settings();
        assert_eq!(app.settings_panel.section, SettingsSection::Appearance);
        let _ = app.update(Message::SettingsSectionChosen(SettingsSection::Changes));
        let _ = app.update(Message::CloseSettings);
        let _ = app.update(Message::OpenSettings);
        assert_eq!(app.settings_panel.section, SettingsSection::Changes);
        assert_eq!(app.settings_panel.chosen, Some(SettingsSection::Changes), "the page goes there");
    }

    #[test]
    fn escape_clears_the_search_then_closes() {
        let mut app = app_with_settings();
        let _ = app.update(Message::SettingsSearchChanged("prune".into()));
        let _ = app.update(Message::EscapeWhileTyping);
        assert_eq!((app.settings_panel.query.as_str(), app.settings_panel.open), ("", true));

        let _ = app.update(Message::SettingsSearchChanged("  ".into()));
        let _ = app.update(Message::EscapeWhileTyping);
        assert!(!app.settings_panel.open, "spaces are no search");
        assert_eq!(app.settings_panel.query, "", "closing clears it");
    }

    #[test]
    fn a_dimmed_section_clears_the_search() {
        use crate::settings_panel::SettingsSection;
        let mut app = app_with_settings();
        let _ = app.update(Message::SettingsSearchChanged("prune".into()));
        assert_eq!(app.settings_panel.section, SettingsSection::Git, "the first that is left");
        let _ = app.update(Message::SettingsSectionChosen(SettingsSection::Git));
        assert_eq!(app.settings_panel.query, "prune");
        let _ = app.update(Message::SettingsSectionChosen(SettingsSection::Appearance));
        assert_eq!(app.settings_panel.query, "");
        assert_eq!(app.settings_panel.section, SettingsSection::Appearance);
    }

    #[test]
    fn scrolling_moves_the_highlight() {
        use crate::settings_panel::SettingsSection::*;
        let mut app = app_with_settings();
        let tops = vec![(Appearance, 0.0), (Git, 300.0), (Changes, 900.0), (WorktreeTabs, 1000.0), (Agents, 1100.0)];
        let _ = app.update(Message::SettingsMeasured { tops, offset: 500.0, reach: 800.0 });
        assert_eq!(app.settings_panel.section, Git);
        let _ = app.update(Message::SettingsMeasured { tops: vec![], offset: 0.0, reach: 0.0 });
        assert_eq!(app.settings_panel.section, Git, "nothing on the page: nothing moves");
    }

    #[test]
    fn the_whole_model_list_is_given_only_while_open() {
        use crate::settings_panel::SettingId;
        let mut app = app_with_settings();
        app.settings.agent_model = "vendor/model-7".into();
        app.agent_models = (0..400).map(|n| format!("vendor/model-{n}")).collect();
        assert_eq!(app.model_options(), ["vendor/model-7"]);
        let _ = app.update(Message::SettingsMenuOpened(SettingId::KiloModel));
        assert_eq!(app.model_options().len(), 400);
        let _ = app.update(Message::SettingsMenuOpened(SettingId::PullMode));
        assert_eq!(app.model_options().len(), 1);
    }

    fn app_with_folders() -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status =
            Some(status_with(&["src/staged.rs"], &["src/ui/a.rs", "src/ui/b.rs", "src/c.md", "top.rs"], &[], &[]));
        app
    }

    #[test]
    fn a_folders_box_marks_its_files_then_unmarks_them() {
        let place = FileDisposition::Unstaged;
        let mut app = app_with_folders();
        let _ = app.update(Message::ToggleFileMark { path: "src/ui/a.rs".into(), place });
        let _ = app.update(Message::ToggleFileMark { path: "top.rs".into(), place });

        let _ = app.update(Message::ToggleFolderMark { prefix: "src".into(), place });
        assert_eq!(marked(&app), ["src/ui/a.rs", "top.rs", "src/ui/b.rs", "src/c.md"], "the rest join; none is doubled");
        assert!(!marked(&app).contains(&"src/staged.rs"), "another section's files are not under this row");

        let _ = app.update(Message::ToggleFolderMark { prefix: "src".into(), place });
        assert_eq!(marked(&app), ["top.rs"]);
    }

    #[test]
    fn a_folders_box_reaches_only_the_files_the_filter_shows() {
        let mut app = app_with_folders();
        let _ = app.update(Message::ChangeFilterChanged(".rs".into()));
        let _ = app.update(Message::ToggleFolderMark { prefix: "src".into(), place: FileDisposition::Unstaged });
        assert_eq!(marked(&app), ["src/ui/a.rs", "src/ui/b.rs"]);
    }

    #[test]
    fn clicking_the_only_selected_file_again_clears_it_but_a_double_click_does_not() {
        let place = FileDisposition::Unstaged;
        let click = |app: &mut GitApp, path: &str| {
            let _ = app.update(Message::FileRowClicked { path: path.into(), place });
        };
        let mut app = app_with_folders();
        click(&mut app, "top.rs");
        assert_eq!(marked(&app), ["top.rs"]);
        click(&mut app, "top.rs");
        assert_eq!(marked(&app), ["top.rs"], "the second half of a double-click");

        let earlier = std::time::Instant::now() - std::time::Duration::from_secs(1);
        app.last_file_click.as_mut().expect("clicked").1 = earlier;
        click(&mut app, "top.rs");
        assert!(marked(&app).is_empty());
        assert!(!matches!(app.session().selection, Some(Selection::File { .. })), "its diff closes too");

        // One of several is not cleared by a click: the click picks it alone.
        let _ = app.update(Message::SelectAllFiles);
        click(&mut app, "top.rs");
        assert_eq!(marked(&app), ["top.rs"]);
    }

    #[test]
    fn escape_lets_go_of_the_chosen_files_unless_something_is_open_or_a_field_has_it() {
        let mut app = app_with_folders();
        let _ = app.update(Message::SelectAllFiles);
        let all = app.session().marked_files.len();

        let _ = app.update(Message::EscapeWhileTyping);
        assert_eq!(app.session().marked_files.len(), all, "leaving the commit summary keeps the selection");
        let _ = app.update(Message::OpenSettings);
        let _ = app.update(Message::Escape);
        assert!(!app.settings_panel.open);
        assert_eq!(app.session().marked_files.len(), all, "that Escape closed Settings");

        let _ = app.update(Message::Escape);
        assert!(app.session().marked_files.is_empty());
        assert!(!matches!(app.session().selection, Some(Selection::File { .. })));
    }

    fn reopened_with(settings: AppSettings) -> GitApp {
        GitApp::with_repo_opener(
            Arc::new(FakeGitRepository::ok()),
            None,
            unavailable_opener(),
            unavailable_opener(),
            unavailable_initialiser(),
            unavailable_cloner(),
            settings,
            ignore_settings(),
        )
    }

    /// Drag the splitter that writes `slot` to `ratio` and let go.
    fn drag_split(app: &mut GitApp, slot: RatioSlot, ratio: f32) {
        let split = mapped_slot(app, slot);
        let _ = app.update(Message::PaneResized(pane_grid::ResizeEvent { split, ratio }));
        let _ = app.update(Message::PointerReleased);
    }

    #[test]
    fn pane_sizes_come_back_at_the_next_launch() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::WindowResized(iced::Size::new(1_600.0, 900.0)));
        drag_split(&mut app, RatioSlot::Middle, 0.5);
        drag_split(&mut app, RatioSlot::Graph, 0.75);
        drag_split(&mut app, RatioSlot::Files, 0.25);
        let explorer = app.files_px.round();
        let _ = app.update(Message::TerminalDragStart);
        app.terminal_height = 400.0;
        let _ = app.update(Message::PointerReleased);

        let mut again = reopened_with(app.settings.clone());
        // At another window size: the Explorer keeps its width, the rest their shares.
        let _ = again.update(Message::WindowResized(iced::Size::new(2_000.0, 900.0)));
        let log = again.ratios[LayoutPreset::Log.index()];
        assert_eq!((log.middle, log.graph), (0.5, 0.75));
        assert_eq!(again.files_px, explorer);
        assert!((log.files * again.grid_width() - explorer).abs() < 0.5, "drawn at that width");
        assert_eq!(again.terminal_height, 400.0);
        let saved = again.settings.clone();
        let _ = again.update(Message::PointerReleased);
        assert_eq!(again.settings, saved, "opening and clicking changes nothing");
    }

    #[test]
    fn loading_models_is_not_writing_a_commit_message() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::RefreshAgentModels);
        assert!(app.agent_models_loading);
        assert!(!app.agent_busy, "the suggest button stays available");
        assert_eq!(app.busy_label().as_deref(), Some("Loading models…"));
        let _ = app.update(Message::AgentModelsLoaded(crate::ModelList {
            ids: Ok(vec!["kilo-auto/free".to_string()]),
            exchange: crate::ProviderExchange::kilo("models"),
        }));
        assert!(!app.agent_models_loading);
    }

    #[test]
    fn what_was_typed_in_settings_just_before_quitting_is_saved() {
        for typed in [Message::AgentTokenChanged("kilo-token".into()), Message::EditorCommandChanged("zed".into())] {
            let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
            assert!(!app.must_save_on_close(None));
            let _ = app.update(typed);
            assert!(app.must_save_on_close(None), "the window's place is unknown");
            assert!(app.must_save_on_close(app.settings.window_placement), "nor has it moved");
            let _ = app.update(Message::CloseSettings);
            assert!(!app.must_save_on_close(None), "closing Settings saved it");
        }
    }

    #[test]
    fn closing_saves_where_the_window_is_and_asking_twice_never_waits() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let placed = core_domain::WindowPlacement { x: 10, y: 20, width: 1_500, height: 900, maximised: true };

        let _ = app.update(Message::WindowPlacementRead(Some(placed)));
        assert_eq!(app.settings.window_placement, Some(placed));
        let _ = app.update(Message::WindowPlacementRead(None));
        assert_eq!(app.settings.window_placement, Some(placed), "what was saved is kept");

        let id = iced::window::Id::unique();
        assert!(!app.closing);
        let _ = app.update(Message::WindowCloseRequested(id));
        assert!(app.closing, "the next request exits at once");
    }

    #[test]
    fn a_terminal_sized_on_a_big_window_never_buries_a_small_one() {
        let mut settings = AppSettings::default();
        settings.window_layout.terminal_px = Some(900);
        let mut app = reopened_with(settings);

        let _ = app.update(Message::WindowResized(iced::Size::new(1_280.0, 800.0)));
        assert_eq!(app.shown_terminal_height(), 800.0 - ROOM_ABOVE_TERMINAL);
        let _ = app.update(Message::PointerReleased);
        assert_eq!(app.settings.window_layout.terminal_px, Some(900), "the choice is kept");
        let _ = app.update(Message::WindowResized(iced::Size::new(1_280.0, 1_400.0)));
        assert_eq!(app.shown_terminal_height(), 900.0);

        // A drag starts from what is on screen, so the edge does not jump.
        let _ = app.update(Message::WindowResized(iced::Size::new(1_280.0, 800.0)));
        let _ = app.update(Message::TerminalDragStart);
        assert_eq!(app.terminal_drag.expect("dragging").1, 440.0);
        let _ = app.update(Message::WindowResized(iced::Size::new(1_280.0, 200.0)));
        assert_eq!(app.shown_terminal_height(), TERMINAL_MIN_HEIGHT);
    }

    #[test]
    fn the_layout_and_a_folded_explorer_come_back_and_focus_does_not_count() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::SetLayout(LayoutPreset::Columns));
        let _ = app.update(Message::SetHunkMode(HunkMode::Focus));
        let _ = app.update(Message::PointerReleased);
        assert!(app.settings.window_layout.explorer_open, "Focus hides it for now, not for good");
        let _ = app.update(Message::Escape);

        let _ = app.update(Message::ToggleFilesRail);
        let again = reopened_with(app.settings.clone());
        assert_eq!(again.layout, LayoutPreset::Columns);
        assert!(!again.files_rail_open);
        assert!(again.panes.iter().all(|(_, pane)| *pane != WorkspacePane::Files));
    }

    #[test]
    fn opening_another_repository_keeps_the_panes_as_they_are() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::WindowResized(iced::Size::new(1_600.0, 900.0)));
        drag_split(&mut app, RatioSlot::Graph, 0.8);
        drag_split(&mut app, RatioSlot::Files, 0.3);
        let before = app.ratios[app.layout.index()];

        let _ = app.update(Message::RepositoryOpened(r"D:\Repos\B".into(), Ok(opened(Arc::new(populated_repo())))));

        let after = app.ratios[app.layout.index()];
        assert_eq!(after.graph, before.graph);
        assert!((after.files - before.files).abs() < 0.001, "the Explorer keeps its width without a resize");
        assert_eq!(app.window_size(), iced::Size::new(1_600.0, 900.0));
    }

    #[test]
    fn folding_the_inspector_is_remembered_and_focus_mode_does_not_change_it() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let has = |app: &GitApp| app.panes.iter().any(|(_, pane)| *pane == WorkspacePane::Inspector);
        assert!(has(&app));

        app.apply_hunk_mode(HunkMode::Focus);
        assert!(app.settings.inspector_open, "Focus hides it for now, not for good");
        let _ = app.restore_focus_mode();

        let _ = app.update(Message::ToggleInspector);
        assert!(!has(&app) && !app.settings.inspector_open);
        let reopened = reopened_with(app.settings.clone());
        assert!(!has(&reopened), "the next launch opens as it was left");

        let _ = app.update(Message::ToggleInspector);
        assert!(has(&app) && app.settings.inspector_open);
    }

    #[test]
    fn select_all_marks_only_the_files_the_filter_shows() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(filter_status());
        let _ = app.update(Message::ChangeFilterChanged("rs".to_string()));
        let _ = app.update(Message::SelectAllFiles);
        let paths: Vec<_> = app.session().marked_files.iter().map(|mark| mark.path.as_str()).collect();
        assert_eq!(paths, ["a.rs", "c.rs"]);
    }

    #[test]
    fn narrowing_the_filter_drops_the_marks_and_anchor_it_hides() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(filter_status());
        for path in ["a.rs", "b.md"] {
            let _ = app.update(Message::ToggleFileMark { path: path.into(), place: FileDisposition::Unstaged });
        }
        app.session_mut().selection_anchor = Some(MarkedFile { path: "b.md".into(), place: FileDisposition::Unstaged });
        let _ = app.update(Message::ChangeFilterChanged("rs".to_string()));
        let paths: Vec<_> = app.session().marked_files.iter().map(|mark| mark.path.as_str()).collect();
        assert_eq!(paths, ["a.rs"]);
        assert_eq!(app.session().selection_anchor, None);

        // The multi-select menu lists only what is still marked.
        let _ = app.update(Message::ToggleFileMark { path: "c.rs".into(), place: FileDisposition::Unstaged });
        let _ = app.update(Message::ChangeContextMenu { path: "a.rs".into(), place: FileDisposition::Unstaged });
        match app.context_menu.as_ref().map(|menu| &menu.target) {
            Some(crate::context_menu::ContextTarget::Changes { files }) => {
                let paths: Vec<_> = files.iter().map(|file| file.path.as_str()).collect();
                assert_eq!(paths, ["a.rs", "c.rs"]);
            }
            other => panic!("expected the multi-select menu, got {other:?}"),
        }
    }

    #[test]
    fn picking_a_hidden_file_clears_the_filter_and_marks_only_that_file() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(filter_status());
        let _ = app.update(Message::ChangeFilterChanged("rs".to_string()));
        let _ = app.update(Message::FocusFile { path: "b.md".into(), place: FileDisposition::Unstaged });
        assert_eq!(app.session().change_filter, crate::changes::ChangeFilter::default());
        let paths: Vec<_> = app.session().marked_files.iter().map(|mark| mark.path.as_str()).collect();
        assert_eq!(paths, ["b.md"]);
    }

    #[test]
    fn picking_a_visible_file_keeps_the_filter() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(filter_status());
        let _ = app.update(Message::ChangeFilterChanged("rs".to_string()));
        let _ = app.update(Message::FocusFile { path: "a.rs".into(), place: FileDisposition::Unstaged });
        assert_eq!(app.session().change_filter.text, "rs");
    }

    fn folder_status() -> core_domain::RepoStatus {
        core_domain::RepoStatus {
            unstaged_files: vec!["src/a.rs".to_string(), "src/b.md".to_string()],
            ..filter_status_empty()
        }
    }

    fn filter_status_empty() -> core_domain::RepoStatus {
        core_domain::RepoStatus { unstaged_files: vec![], ..filter_status() }
    }

    #[test]
    fn folder_discard_asks_about_only_the_files_the_filter_shows() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(folder_status());
        let target = crate::context_menu::ContextTarget::ChangePath {
            path: "src".into(),
            place: FileDisposition::Unstaged,
            is_dir: true,
        };
        let discard = crate::context_menu::ContextActionKind::DiscardChange {
            path: "src".into(),
            place: FileDisposition::Unstaged,
            is_dir: true,
        };
        let _ = app.update(Message::ChangeFilterChanged("rs".to_string()));
        app.context_menu = Some(crate::context_menu::ContextMenuState { target: target.clone(), x: 0.0, y: 0.0, page: PageLink::default(), tidy: Default::default() });
        let _ = app.update(Message::ContextMenuAction(discard.clone()));
        let asked: Vec<_> = app.confirm_discard.as_ref().expect("a prompt").iter().map(|f| f.path.as_str()).collect();
        assert_eq!(asked, ["src/a.rs"]);

        // No filter: the whole folder, as before.
        app.confirm_discard = None;
        let _ = app.update(Message::ChangeFilterChanged(String::new()));
        app.context_menu = Some(crate::context_menu::ContextMenuState { target, x: 0.0, y: 0.0, page: PageLink::default(), tidy: Default::default() });
        let _ = app.update(Message::ContextMenuAction(discard));
        assert_eq!(app.confirm_discard.as_ref().map(Vec::len), Some(2));
    }

    #[test]
    fn stage_marked_skips_marks_the_filter_hides() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(core_domain::RepoStatus {
            staged_files: vec![],
            unstaged_files: vec!["a.rs".to_string(), "b.md".to_string()],
            untracked_files: vec![],
            tracking: None,
            head_commit_id: None,
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        });
        let _ = app.update(Message::SelectAllFiles);
        // Set directly: the update path already drops hidden marks, this is the backstop.
        app.session_mut().change_filter.text = "rs".to_string();
        assert_eq!(crate::changes::filtered_marked_paths(app.session(), true), vec!["a.rs".to_string()]);

        app.session_mut().change_filter.text.clear();
        assert_eq!(
            crate::changes::filtered_marked_paths(app.session(), true),
            vec!["a.rs".to_string(), "b.md".to_string()]
        );
        let _ = app.update(Message::ToggleChangeChip(crate::changes::ChangeChip::Staged));
        assert!(crate::changes::filtered_marked_paths(app.session(), true).is_empty());
    }

    #[test]
    fn repository_open_failure_shows_an_error_on_the_welcome_screen() {
        let mut app = GitApp::welcome();
        app.opening = true;

        let _ = app.update(Message::RepositoryOpened(
            r"D:\repo".to_string(),
            Err(open_failure("D:/repo", "cannot open that folder")),
        ));

        assert!(app.sessions.is_empty());
        assert!(!app.opening);
        assert!(app.open_progress.is_none());
        let failure = app.open_failure.as_ref().expect("banner");
        assert!(failure.summary().contains("cannot open that folder"));
    }

    #[test]
    fn blank_repository_path_does_not_call_the_opener() {
        let open: RepositoryOpener =
            Arc::new(|_| Err(DomainError::Unknown("opener was called".into())));
        let mut app = GitApp::welcome_with(
            open,
            unavailable_opener(),
            unavailable_initialiser(),
            unavailable_cloner(),
            AppSettings::default(),
            ignore_settings(),
        );

        let _ = app.update(Message::OpenRepository("  ".to_string()));

        assert!(app.sessions.is_empty());
        assert_eq!(app.error.as_deref(), Some("Choose a repository folder."));
    }

    #[test]
    fn cancelled_folder_dialog_leaves_the_welcome_screen() {
        let open: RepositoryOpener =
            Arc::new(|_| Err(DomainError::Unknown("opener was called".into())));
        let mut app = GitApp::welcome_with(
            open,
            unavailable_opener(),
            unavailable_initialiser(),
            unavailable_cloner(),
            AppSettings::default(),
            ignore_settings(),
        );

        let _ = app.update(Message::RepositoryFolderChosen(None));

        assert!(app.sessions.is_empty());
        assert_eq!(app.error, None);
    }

    #[test]
    fn open_repository_is_ignored_while_another_operation_runs() {
        let open: RepositoryOpener =
            Arc::new(|_| Err(DomainError::Unknown("opener was called".into())));
        let mut app = GitApp::welcome_with(
            open,
            unavailable_opener(),
            unavailable_initialiser(),
            unavailable_cloner(),
            AppSettings::default(),
            ignore_settings(),
        );
        app.opening = true;
        app.error = Some("still showing".to_string());

        let _ = app.update(Message::OpenRepository(r"D:\repo".to_string()));

        assert!(app.sessions.is_empty());
        assert_eq!(app.error.as_deref(), Some("still showing"));
    }

    #[test]
    fn refresh_marks_state_as_loading() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::RefreshRepository);
        assert!(app.session_mut().state.loading);
    }

    #[test]
    fn refresh_on_the_welcome_screen_does_nothing() {
        let mut app = GitApp::welcome();
        let _ = app.update(Message::RefreshRepository);
        assert!(app.sessions.is_empty());
    }

    #[test]
    fn refresh_errors_are_shown() {
        let missing = FakeGitRepository {
            status_result: Err(DomainError::RepositoryNotFound),
            ..FakeGitRepository::ok()
        };
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::RepositoryLoaded(app.active_key(), load_repository(&missing)));
        assert_eq!(app.error.as_deref(), Some("Not a Git repository."));
    }

    #[test]
    fn checkout_on_the_welcome_screen_does_nothing() {
        let mut app = GitApp::welcome();
        let _ = app.update(Message::CheckoutBranch("main".to_string()));
        assert!(app.sessions.is_empty());
    }

    #[test]
    fn checkout_starts_loading_and_clears_the_last_error() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.error = Some("previous failure".to_string());
        let _ = app.update(Message::CheckoutBranch("feature".to_string()));
        assert!(app.session_mut().state.loading);
        assert_eq!(app.error, None);
    }

    fn status_with(
        staged: &[&str],
        unstaged: &[&str],
        untracked: &[&str],
        conflicted: &[&str],
    ) -> core_domain::RepoStatus {
        let list = |paths: &[&str]| paths.iter().map(|path| path.to_string()).collect();
        core_domain::RepoStatus {
            staged_files: list(staged),
            unstaged_files: list(unstaged),
            untracked_files: list(untracked),
            tracking: None,
            head_commit_id: None,
            kinds: Default::default(),
            operation: None,
            conflicted_files: list(conflicted),
            rebase: None,
        }
    }

    /// An app on `main` with `feature` beside it and the given working tree.
    fn app_on_main_with(status: core_domain::RepoStatus) -> GitApp {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.branches = vec![branch("main", true), branch("feature", false)];
        app.session_mut().state.current_status = Some(status);
        app
    }

    #[test]
    fn a_dirty_tree_asks_before_switching_and_a_clean_one_does_not() {
        for dirty in [status_with(&["a.rs"], &[], &[], &[]), status_with(&[], &["a.rs"], &[], &[])] {
            let mut app = app_on_main_with(dirty);
            let _ = app.update(Message::CheckoutBranch("feature".to_string()));
            assert_eq!(app.branch_prompt, Some(BranchPrompt::Switch { name: "feature".to_string() }));
            assert!(!app.session().state.loading, "nothing runs until the user chooses");
            assert!(app.modal_open(), "the prompt owns the arrow keys");
        }
        // Clean, or untracked files only: git carries those across, so there is nothing to ask.
        for calm in [status_with(&[], &[], &[], &[]), status_with(&[], &[], &["new.txt"], &[])] {
            let mut app = app_on_main_with(calm);
            let _ = app.update(Message::CheckoutBranch("feature".to_string()));
            assert_eq!(app.branch_prompt, None);
            assert!(app.session().state.loading, "the checkout started at once");
        }
    }

    #[test]
    fn switching_to_the_branch_you_are_on_never_asks() {
        let mut app = app_on_main_with(status_with(&[], &["a.rs"], &[], &[]));
        let _ = app.update(Message::CheckoutBranch("main".to_string()));
        assert_eq!(app.branch_prompt, None);
    }

    #[test]
    fn conflicted_files_alone_do_not_ask_and_git_gives_its_own_refusal() {
        let mut app = app_on_main_with(status_with(&[], &[], &[], &["a.rs"]));
        let _ = app.update(Message::CheckoutBranch("feature".to_string()));
        assert_eq!(app.branch_prompt, None, "a stash cannot hold unmerged files");
        assert!(app.session().state.loading);
    }

    #[test]
    fn bringing_the_changes_checks_out_without_stashing() {
        let mut app = app_on_main_with(status_with(&[], &["a.rs"], &[], &[]));
        let _ = app.update(Message::CheckoutBranch("feature".to_string()));
        let _ = app.update(Message::SwitchBringingChanges);
        assert_eq!(app.branch_prompt, None);
        assert!(app.session().state.loading);
        let record = &app.activity.running().expect("logged").record;
        assert_eq!(record.command, "git checkout feature");
    }

    #[test]
    fn stashing_the_changes_runs_one_logged_job_and_closes_the_prompt() {
        let mut app = app_on_main_with(status_with(&[], &["a.rs"], &[], &[]));
        let _ = app.update(Message::CheckoutBranch("feature".to_string()));
        let _ = app.update(Message::SwitchStashingChanges);
        assert_eq!(app.branch_prompt, None);
        assert!(app.session().state.loading);
        let record = &app.activity.running().expect("logged").record;
        assert_eq!((record.title.as_str(), record.detail.as_str()), ("Stash and switch", "feature"));
        assert_eq!(
            record.command,
            "git stash push --include-untracked -m \"Switching to feature\" && git checkout feature",
            "the changes stay in the stash"
        );
    }

    #[test]
    fn switching_stashes_without_asking_when_settings_says_so() {
        let mut app = app_on_main_with(status_with(&[], &["a.rs"], &[], &[]));
        app.settings.git.stash_on_switch = true;
        let _ = app.update(Message::CheckoutBranch("feature".to_string()));
        assert_eq!(app.branch_prompt, None);
        assert_eq!(app.activity.running().expect("logged").record.title, "Stash and switch");

        let mut app = app_on_main_with(status_with(&[], &[], &[], &[]));
        app.settings.git.stash_on_switch = true;
        let _ = app.update(Message::CheckoutBranch("feature".to_string()));
        assert_eq!(app.activity.running().expect("logged").record.title, "Checkout", "nothing to stash");
    }

    #[test]
    fn cancelling_the_switch_prompt_changes_nothing() {
        let mut app = app_on_main_with(status_with(&[], &["a.rs"], &[], &[]));
        let _ = app.update(Message::CheckoutBranch("feature".to_string()));
        let _ = app.update(Message::CancelBranch);
        assert_eq!(app.branch_prompt, None);
        assert!(!app.session().state.loading);
    }

    #[test]
    fn checkout_is_ignored_while_another_operation_runs() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;
        app.error = Some("still showing".to_string());
        let _ = app.update(Message::CheckoutBranch("feature".to_string()));
        assert_eq!(app.error.as_deref(), Some("still showing"));
    }

    #[test]
    fn successful_checkout_stops_loading_without_an_error() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;
        let _ = app.update(Message::CheckoutFinished(app.active_key(), Ok(())));
        assert!(!app.session_mut().state.loading);
        assert_eq!(app.error, None);
    }

    #[test]
    fn failed_checkout_shows_why() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;
        let reason = "error: Your local changes would be overwritten by checkout".to_string();
        let _ = app.update(Message::CheckoutFinished(app.active_key(), Err(DomainError::Unknown(
            reason.clone(),
        ))));
        assert!(!app.session_mut().state.loading);
        assert_eq!(app.error, Some(reason));
    }

    #[test]
    fn fetch_on_the_welcome_screen_does_nothing() {
        let mut app = GitApp::welcome();
        let _ = app.update(Message::Fetch);
        assert!(app.sessions.is_empty());
    }

    #[test]
    fn fetch_starts_loading_and_clears_the_last_error() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.error = Some("previous failure".to_string());
        let _ = app.update(Message::Fetch);
        assert!(app.session_mut().state.loading);
        assert_eq!(app.error, None);
    }

    #[test]
    fn fetch_is_ignored_while_another_operation_runs() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;
        app.error = Some("still showing".to_string());
        let _ = app.update(Message::Fetch);
        assert_eq!(app.error.as_deref(), Some("still showing"));
    }

    #[test]
    fn successful_fetch_stops_loading_without_an_error() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;
        let _ = app.update(Message::FetchFinished(app.active_key(), Ok(())));
        assert!(!app.session_mut().state.loading);
        assert_eq!(app.error, None);
    }

    #[test]
    fn failed_fetch_shows_git_message() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;
        let reason = "fatal: No remote repository specified.".to_string();
        let _ = app.update(Message::FetchFinished(app.active_key(), Err(DomainError::Unknown(
            reason.clone(),
        ))));
        assert!(!app.session_mut().state.loading);
        assert_eq!(app.error, Some(reason));
    }

    #[test]
    fn push_on_the_welcome_screen_does_nothing() {
        let mut app = GitApp::welcome();
        let _ = app.update(Message::Push);
        assert!(app.sessions.is_empty());
    }

    #[test]
    fn push_starts_loading_and_clears_the_last_error() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.error = Some("previous failure".to_string());
        let _ = app.update(Message::Push);
        assert!(app.session_mut().state.loading);
        assert_eq!(app.error, None);
    }

    #[test]
    fn push_is_ignored_while_another_operation_runs() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;
        app.error = Some("still showing".to_string());
        let _ = app.update(Message::Push);
        assert_eq!(app.error.as_deref(), Some("still showing"));
    }

    #[test]
    fn successful_push_stops_loading_without_an_error() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;
        let _ = app.update(Message::PushFinished(app.active_key(), Ok(())));
        assert!(!app.session_mut().state.loading);
        assert_eq!(app.error, None);
    }

    #[test]
    fn failed_push_shows_git_message() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;
        let reason = "fatal: The current branch main has no upstream branch.".to_string();
        let _ = app.update(Message::PushFinished(app.active_key(), Err(DomainError::Unknown(
            reason.clone(),
        ))));
        assert!(!app.session_mut().state.loading);
        assert_eq!(app.error, Some(reason));
    }

    #[test]
    fn pull_on_the_welcome_screen_does_nothing() {
        let mut app = GitApp::welcome();
        let _ = app.update(Message::Pull);
        assert!(app.sessions.is_empty());
    }

    #[test]
    fn pull_starts_loading_and_clears_the_last_error() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.error = Some("previous failure".to_string());
        let _ = app.update(Message::Pull);
        assert!(app.session_mut().state.loading);
        assert_eq!(app.error, None);
    }

    #[test]
    fn pull_is_ignored_while_another_operation_runs() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;
        app.error = Some("still showing".to_string());
        let _ = app.update(Message::Pull);
        assert_eq!(app.error.as_deref(), Some("still showing"));
    }

    #[test]
    fn successful_pull_stops_loading_without_an_error() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;
        let _ = app.update(Message::PullFinished(app.active_key(), Ok(())));
        assert!(!app.session_mut().state.loading);
        assert_eq!(app.error, None);
    }

    #[test]
    fn failed_pull_shows_git_message() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;
        let reason = "fatal: Not possible to fast-forward, aborting.".to_string();
        let _ = app.update(Message::PullFinished(app.active_key(), Err(DomainError::Unknown(
            reason.clone(),
        ))));
        assert!(!app.session_mut().state.loading);
        assert_eq!(app.error, Some(reason));
    }

    #[test]
    fn edit_on_the_welcome_screen_does_nothing() {
        let mut app = GitApp::welcome();
        let _ = app.update(Message::EditWorktree(WorktreeEdit::Stage(vec![
            "a.txt".to_string()
        ])));
        assert!(app.sessions.is_empty());
    }

    #[test]
    fn edit_starts_loading_and_clears_the_last_error() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.error = Some("previous failure".to_string());
        let _ = app.update(Message::EditWorktree(WorktreeEdit::Stage(vec![
            "a.txt".to_string()
        ])));
        assert!(app.session_mut().state.loading);
        assert_eq!(app.error, None);
    }

    #[test]
    fn edit_is_ignored_while_another_operation_runs() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;
        app.error = Some("still showing".to_string());
        let _ = app.update(Message::EditWorktree(WorktreeEdit::Unstage(vec![
            "a.txt".to_string()
        ])));
        assert_eq!(app.error.as_deref(), Some("still showing"));
    }

    #[test]
    fn whitespace_commit_message_does_not_start_an_edit() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.error = Some("previous failure".to_string());
        let _ = app.update(Message::EditWorktree(WorktreeEdit::Commit(
            "  \t".to_string(),
        )));
        assert!(!app.session_mut().state.loading);
        assert_eq!(app.error.as_deref(), Some("previous failure"));
    }

    #[test]
    fn successful_commit_clears_the_message_and_stops_loading() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;
        app.session_mut().commit_message = "record the change".to_string();
        let _ = app.update(Message::WorktreeEditFinished(
            app.active_key(),
            WorktreeEdit::Commit("record the change".to_string()),
            Ok(()),
        ));
        assert!(!app.session_mut().state.loading);
        assert_eq!(app.error, None);
        assert_eq!(app.session_mut().commit_message, "");
    }

    #[test]
    fn committing_clears_summary_and_body() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;
        app.session_mut().commit_message = "record the change".to_string();
        app.session_mut().commit_body = text_editor::Content::with_text("why it matters");
        let _ = app.update(Message::WorktreeEditFinished(
            app.active_key(),
            WorktreeEdit::Commit("record the change".to_string()),
            Ok(()),
        ));
        assert_eq!(app.session_mut().commit_message, "");
        assert!(app.session_mut().commit_body.text().trim().is_empty());
    }

    #[test]
    fn body_edits_reach_the_active_session_body() {
        use text_editor::{Action, Edit};
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        for ch in "why".chars() {
            let _ = app.update(Message::CommitBodyEdited(Action::Edit(Edit::Insert(ch))));
        }
        assert_eq!(app.session_mut().commit_body.text().trim_end(), "why");
    }

    #[test]
    fn ctrl_enter_commits_the_summary_and_body_the_button_would() {
        use crate::actions::ActionId;
        let mut app = app_ready_to_commit();
        app.sessions[0].commit_body = text_editor::Content::with_text("why it matters\n");
        let Message::EditWorktree(WorktreeEdit::Commit(message)) = app.message_for(ActionId::Commit)
        else {
            panic!("Ctrl+Enter commits");
        };
        assert_eq!(message, "record the change\n\nwhy it matters");
    }

    #[test]
    fn ctrl_enter_with_a_body_but_no_summary_does_not_commit() {
        use crate::actions::ActionId;
        let mut app = app_ready_to_commit();
        app.error = None;
        app.sessions[0].commit_message = "  ".to_string();
        app.sessions[0].commit_body = text_editor::Content::with_text("why");
        let _ = app.update(Message::RunAction(ActionId::Commit));
        assert!(!app.sessions[0].state.loading, "no commit started");
        assert_eq!(app.error.as_deref(), Some("Write a commit summary first"));
    }

    #[test]
    fn ctrl_enter_behind_an_open_dialog_does_nothing() {
        use crate::actions::ActionId;
        let force_push = HistoryPrompt::ForcePush { upstream: "origin/main".into(), ahead: 1, behind: 2 };
        let mut app = app_ready_to_commit();
        app.error = None;
        app.history_prompt = Some(force_push.clone());
        let _ = app.update(Message::RunAction(ActionId::Commit));
        assert!(!app.sessions[0].state.loading, "no commit started behind the dialog");
        assert_eq!(app.history_prompt, Some(force_push), "the dialog is still open");
        assert_eq!(app.error, None, "the user is in a dialog: no banner");

        let discard = vec![MarkedFile { path: "x.rs".into(), place: FileDisposition::Unstaged }];
        let mut app = app_ready_to_commit();
        app.error = None;
        app.confirm_discard = Some(discard.clone());
        let _ = app.update(Message::RunAction(ActionId::Commit));
        assert!(!app.sessions[0].state.loading, "no commit started behind the discard confirm");
        assert_eq!(app.confirm_discard, Some(discard));
        assert_eq!(app.error, None);
    }

    #[test]
    fn a_cut_off_suggestion_fills_the_subject_and_says_why_the_body_is_empty() {
        let mut app = two_session_app();
        app.agent_busy = true;
        let note = "Kilo's reply was cut off: kept the subject, dropped the unfinished body.".to_string();
        let _ = app.update(Message::CommitSuggested(
            app.key_of(SECOND),
            crate::CommitSuggestion {
                message: Ok("add the thing".to_string()),
                note: Some(note.clone()),
                exchange: crate::ProviderExchange::kilo("add the thing"),
            },
        ));
        assert_eq!(app.sessions[1].commit_message, "add the thing");
        assert_eq!(app.sessions[1].commit_body.text().trim(), "");
        assert_eq!(app.error, Some(note));
    }

    #[test]
    fn a_multi_line_suggestion_fills_summary_and_body() {
        let mut app = two_session_app();
        app.agent_busy = true;
        let _ = app.update(Message::CommitSuggested(
            app.key_of(SECOND),
            crate::CommitSuggestion {
                message: Ok("add the thing\n\nbecause it was missing\n".to_string()),
                note: None,
                exchange: crate::ProviderExchange::kilo("add the thing"),
            },
        ));
        assert_eq!(app.sessions[1].commit_message, "add the thing");
        assert_eq!(app.sessions[1].commit_body.text().trim_end(), "because it was missing");
    }

    #[test]
    fn successful_stage_keeps_the_commit_message() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;
        app.session_mut().commit_message = "still drafting".to_string();
        let _ = app.update(Message::WorktreeEditFinished(
            app.active_key(),
            WorktreeEdit::Stage(vec!["a.txt".to_string()]),
            Ok(()),
        ));
        assert!(!app.session_mut().state.loading);
        assert_eq!(app.session_mut().commit_message, "still drafting");
    }

    #[test]
    fn failed_edit_shows_why() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;
        let reason = "error: hook declined to update".to_string();
        let _ = app.update(Message::WorktreeEditFinished(
            app.active_key(),
            WorktreeEdit::Commit("record the change".to_string()),
            Err(DomainError::Unknown(reason.clone())),
        ));
        assert!(!app.session_mut().state.loading);
        assert_eq!(app.error, Some(reason));
    }

    #[test]
    fn commit_message_changes_are_kept() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::CommitMessageChanged(
            "record the change".to_string(),
        ));
        assert_eq!(app.session_mut().commit_message, "record the change");
        assert!(!app.session_mut().state.loading);
    }

    #[test]
    fn a_blank_init_path_does_not_start() {
        let mut app = GitApp::welcome();
        let _ = app.update(Message::InitRepository("  ".to_string()));
        assert!(!app.opening);
        assert!(app.sessions.is_empty());
        assert!(app.error.is_some());
    }

    #[test]
    fn init_failure_stays_on_the_welcome_screen() {
        let mut app = GitApp::welcome();
        let _ = app.update(Message::InitRepository(r"D:\fresh".to_string()));
        assert!(app.opening);
        let _ = app.update(Message::InitFinished(
            r"D:\fresh".to_string(),
            Err(DomainError::Unknown(
                "Already a Git repository.".to_string(),
            )),
        ));
        assert!(app.sessions.is_empty());
        assert!(!app.opening);
        assert_eq!(app.error.as_deref(), Some("Already a Git repository."));
    }

    #[test]
    fn init_then_opens_the_repository() {
        let mut app = GitApp::welcome();
        let _ = app.update(Message::InitFinished(r"D:\fresh".to_string(), Ok(())));
        assert!(app.opening);
        assert!(app.sessions.is_empty());
        let _ = app.update(Message::RepositoryOpened(
            r"D:\fresh".to_string(),
            Ok(opened(Arc::new(FakeGitRepository::ok()))),
        ));
        assert!(!app.sessions.is_empty());
        assert_eq!(app.error, None);
    }

    /// The Clone window over a real folder to clone into.
    fn clone_window(parent: &std::path::Path) -> GitApp {
        let mut app = GitApp::welcome();
        let _ = app.update(Message::OpenClone);
        let _ = app.update(Message::CloneParentChanged(parent.to_string_lossy().into_owned()));
        app
    }

    #[test]
    fn the_clone_window_starts_in_the_folder_from_settings_else_where_the_last_clone_went() {
        let mut app = GitApp::welcome();
        app.last_clone_parent = Some("last".to_string());
        let mut starts_in = |folder: &str| {
            let _ = app.update(Message::CloneFolderChanged(folder.to_string()));
            let _ = app.update(Message::OpenClone);
            app.clone_dialog.take().expect("open").parent
        };
        assert_eq!(starts_in(""), "last");
        assert_eq!(starts_in("  "), "last");
        assert_eq!(starts_in(r"D:\Clones "), r"D:\Clones");
    }

    #[test]
    fn the_clone_window_reads_the_address_and_starts_only_when_it_can() {
        let parent = tempfile::tempdir().expect("parent");
        let mut app = clone_window(parent.path());
        assert!(!app.clone_dialog.as_ref().expect("open").can_start(), "no address yet");

        let _ = app.update(Message::CloneInputChanged("https://github.com/gmifsud/GitCthulhu/tree/feature/x".into()));
        let dialog = app.clone_dialog.clone().expect("open");
        assert_eq!(dialog.name, "GitCthulhu");
        assert_eq!(dialog.branch, "feature/x");
        let request = dialog.request().expect("ready");
        assert_eq!(request.url, "https://github.com/gmifsud/GitCthulhu.git");
        assert_eq!(request.branch.as_deref(), Some("feature/x"));

        // A typed name is kept when the address changes; a folder already there stops it.
        let _ = app.update(Message::CloneNameChanged("taken".into()));
        std::fs::create_dir(parent.path().join("taken")).expect("make it taken");
        let _ = app.update(Message::CloneInputChanged("https://dev.azure.com/contoso/Platform/_git/Backend".into()));
        let dialog = app.clone_dialog.clone().expect("open");
        assert_eq!((dialog.name.as_str(), dialog.exists), ("taken", true));
        assert!(!dialog.can_start());
        assert_eq!(dialog.branch, "", "the new address names no branch");
    }

    #[test]
    fn a_running_clone_shows_its_progress_then_opens_the_new_folder() {
        let parent = tempfile::tempdir().expect("parent");
        let mut app = clone_window(parent.path());
        let _ = app.update(Message::CloneInputChanged("https://github.com/gmifsud/GitCthulhu".into()));
        let _ = app.update(Message::StartClone);
        assert!(app.clone_dialog.as_ref().is_some_and(|dialog| dialog.running.is_some()));

        let _ = app.update(Message::CloneEvent(crate::jobs::CloneEvent::Line("Receiving objects:  45% (450/1000)".into())));
        let run = app.clone_dialog.as_ref().and_then(|dialog| dialog.running.clone()).expect("running");
        assert_eq!((run.stage.as_str(), run.percent), ("Receiving objects", Some(45)));
        assert_eq!(app.busy_label().as_deref(), Some("Cloning GitCthulhu: Receiving objects 45%…"));

        let _ = app.update(Message::Escape);
        assert!(app.clone_dialog.is_some(), "Escape never abandons a running clone");

        let created = parent.path().join("GitCthulhu").to_string_lossy().into_owned();
        let _ = app.update(Message::CloneEvent(crate::jobs::CloneEvent::Done(Ok(created.clone()))));
        assert!(app.clone_dialog.is_none());
        assert!(app.opening, "the new folder opens");
        assert_eq!(app.last_clone_parent.as_deref(), Some(parent.path().to_string_lossy().as_ref()));
    }

    #[test]
    fn a_failed_clone_keeps_the_window_with_the_reason_and_cancel_closes_it() {
        let parent = tempfile::tempdir().expect("parent");
        let mut app = clone_window(parent.path());
        let _ = app.update(Message::CloneInputChanged("https://github.com/gmifsud/Private".into()));
        let _ = app.update(Message::StartClone);
        let failed = DomainError::Unknown("fatal: Authentication failed for 'https://github.com/gmifsud/Private.git/'".into());
        let _ = app.update(Message::CloneEvent(crate::jobs::CloneEvent::Done(Err(failed))));
        let dialog = app.clone_dialog.clone().expect("still open");
        assert!(dialog.error.as_deref().is_some_and(|error| error.contains("Authentication failed")));
        assert!(dialog.can_start(), "it can be tried again");

        let _ = app.update(Message::StartClone);
        let _ = app.update(Message::CancelClone);
        assert!(app.clone_dialog.as_ref().is_some_and(CloneDialog::cancelling), "git is told to stop");
        let _ = app.update(Message::CloneEvent(crate::jobs::CloneEvent::Done(Err(DomainError::Unknown("Clone cancelled.".into())))));
        assert!(app.clone_dialog.is_none(), "a cancelled clone just closes");
    }

    #[test]
    fn clone_then_opens_the_created_directory() {
        let parent = tempfile::tempdir().expect("parent");
        let mut app = clone_window(parent.path());
        let _ = app.update(Message::CloneEvent(crate::jobs::CloneEvent::Done(Ok(r"D:\parent\repo".to_string()))));
        assert!(app.opening);
        let _ = app.update(Message::RepositoryOpened(
            r"D:\parent\repo".to_string(),
            Ok(opened(Arc::new(FakeGitRepository::ok()))),
        ));
        assert!(!app.sessions.is_empty());
        assert_eq!(app.session().path, r"D:\parent\repo");
    }

    #[test]
    fn stash_push_starts_loading_and_is_ignored_while_busy() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::StashPush);
        assert!(app.stash_prompt.is_some(), "asks for a message first");
        let _ = app.update(Message::ConfirmStash);
        assert!(app.session_mut().state.loading);
        app.error = Some("still showing".to_string());
        let _ = app.update(Message::StashApply(listed_stash(0, "WIP", "5ta5h0")));
        assert_eq!(app.error.as_deref(), Some("still showing"));
    }

    fn listed_stash(index: usize, message: &str, commit_id: &str) -> Stash {
        Stash { index, message: message.to_string(), commit_id: commit_id.to_string() }
    }

    #[test]
    fn dropping_a_stash_waits_for_confirm() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.stashes = vec![Stash {
            index: 0,
            message: "WIP on dev".to_string(),
            commit_id: "5ta5h0".to_string(),
        }];
        app.session_mut().selection = Some(Selection::stash(&listed_stash(0, "WIP on dev", "5ta5h0")));

        let _ = app.update(Message::AskDropStash);
        assert_eq!(app.confirm_drop.as_ref().map(|stash| stash.index), Some(0));
        assert!(!app.session_mut().state.loading);

        let _ = app.update(Message::ConfirmDropStash);
        assert!(app.confirm_drop.is_none());
        assert!(app.session_mut().state.loading);
    }

    #[test]
    fn hunk_edits_refuse_anything_but_a_working_tree_file() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().patches = vec![core_domain::Patch {
            path: "a.txt".to_string(),
            hunks: vec![core_domain::Hunk {
                header: "@@ -1 +1 @@".to_string(),
                lines: Vec::new(),
            }],
            binary: false,
            kind: core_domain::ChangeKind::Modified,
            old_path: None,
        }];
        app.session_mut().selection = Some(Selection::Commit {
            id: "aaaaaaa1".to_string(),
        });
        let _ = app.update(Message::DiscardHunk {
            path: "a.txt".to_string(),
            index: 0,
            lines: None,
        });
        assert!(!app.session().state.loading, "a commit's hunk reached the working tree");
        let _ = app.update(Message::StageHunk {
            path: "a.txt".to_string(),
            index: 0,
            lines: None,
        });
        assert!(!app.session().state.loading, "a commit's hunk reached the index");

        app.session_mut().selection = Some(Selection::File {
            path: "a.txt".to_string(),
            place: FileDisposition::Unstaged,
        });
        let _ = app.update(Message::DiscardHunk {
            path: "a.txt".to_string(),
            index: 0,
            lines: None,
        });
        assert!(app.session().state.loading, "a working-tree hunk is still discardable");
    }

    #[test]
    fn git_is_given_only_the_chosen_lines() {
        let repo = Arc::new(FakeGitRepository::ok());
        let mut app = app_with_a_diff();
        app.session_mut().adapter = repo.clone();
        app.session_mut().selection = Some(Selection::File { path: "a.rs".into(), place: FileDisposition::Unstaged });
        let lines = Some(core_domain::LineChoice { old: [2].into(), ..Default::default() });
        for (message, texts) in [
            (Message::StageHunk { path: "a.rs".into(), index: 0, lines: lines.clone() }, ["fn main() {", "    old_call();", "}"].as_slice()),
            (Message::DiscardHunk { path: "a.rs".into(), index: 0, lines }, &["fn main() {", "    old_call();", "    new_call(1);", "}"]),
        ] {
            app.session_mut().state.loading = false;
            let _ = messages_from(&mut app, message);
            let edit = repo.hunk_edits.lock().expect("hunk edits").pop().expect("given to git");
            assert_eq!(edit.lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>(), texts);
            assert_eq!(edit.lines.iter().filter(|line| line.kind != core_domain::DiffLineKind::Context).count(), 1);
        }
    }

    #[test]
    fn lines_a_hunk_does_not_have_never_become_the_whole_hunk() {
        let mut app = app_with_a_diff();
        app.session_mut().selection = Some(Selection::File { path: "a.rs".into(), place: FileDisposition::Unstaged });
        let edit = |old: &[u32]| Message::DiscardHunk {
            path: "a.rs".into(),
            index: 0,
            lines: Some(core_domain::LineChoice { old: old.iter().copied().collect(), ..Default::default() }),
        };
        let _ = app.update(edit(&[1, 99]));
        assert!(!app.session().state.loading, "an unchanged line and one of another hunk");
        let _ = app.update(edit(&[2]));
        assert!(app.session().state.loading);
    }

    #[test]
    fn selecting_a_stash_loads_its_commit_patch() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.stashes = vec![Stash {
            index: 0,
            message: "On dev: wip".to_string(),
            commit_id: "abc123".to_string(),
        }];
        app.session_mut().selection = Some(Selection::stash(&listed_stash(0, "On dev: wip", "abc123")));
        assert!(matches!(
            app.session().patch_query(),
            Some(crate::jobs::PatchQuery::Commit(id)) if id == "abc123"
        ));
    }

    #[test]
    fn drop_follows_a_stash_whose_position_moved() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.confirm_drop = Some(listed_stash(0, "WIP on dev", "5ta5h0"));
        app.session_mut().state.stashes =
            vec![listed_stash(0, "WIP on dev", "newer"), listed_stash(1, "WIP on dev", "5ta5h0")];
        let _ = app.update(Message::ConfirmDropStash);
        assert!(app.session().state.loading, "the drop runs");
        assert_eq!(app.error, None);
    }

    #[test]
    fn a_selected_stash_stays_selected_when_its_position_moves() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().selection = Some(Selection::stash(&listed_stash(0, "WIP on dev", "5ta5h0")));
        app.session_mut().state.stashes =
            vec![listed_stash(0, "WIP on dev", "newer"), listed_stash(1, "WIP on dev", "5ta5h0")];
        assert_eq!(app.session().shown_selection(), Selection::stash(&listed_stash(1, "WIP on dev", "5ta5h0")));
    }

    #[test]
    fn drop_refuses_a_stash_that_is_gone() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.confirm_drop = Some(listed_stash(0, "WIP on dev", "5ta5h0"));
        app.session_mut().state.stashes = vec![listed_stash(0, "WIP on dev", "newer")];

        let _ = app.update(Message::ConfirmDropStash);
        assert!(!app.session_mut().state.loading);
        assert!(app.confirm_drop.is_none());
        assert_eq!(app.error.as_deref(), Some("That stash is no longer there."));
    }

    fn on_branch(name: &str, current: bool) -> GitApp {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.branches = vec![branch(name, current)];
        app.session_mut().selection = Some(Selection::Branch {
            name: name.to_string(),
            current,
        });
        app
    }

    #[test]
    fn creating_a_branch_waits_for_a_name() {
        let mut app = on_branch("main", true);
        let _ = app.update(Message::AskCreateBranch);
        assert_eq!(
            app.branch_prompt,
            Some(BranchPrompt::Create {
                start: "main".to_string(),
                name: String::new(),
                checkout: true,
                publish: false,
            })
        );
        assert!(!app.session_mut().state.loading);

        let _ = app.update(Message::ConfirmBranch);
        assert!(!app.session_mut().state.loading);

        let _ = app.update(Message::BranchNameChanged(" topic ".to_string()));
        let _ = app.update(Message::ConfirmBranch);
        assert!(app.branch_prompt.is_none());
        assert!(app.session_mut().state.loading);
    }

    #[test]
    fn renaming_keeps_the_old_name_until_it_changes() {
        let mut app = on_branch("feature", false);
        let _ = app.update(Message::AskRenameBranch);
        assert_eq!(
            app.branch_prompt,
            Some(BranchPrompt::Rename {
                from: "feature".to_string(),
                to: "feature".to_string(),
            })
        );
        let _ = app.update(Message::ConfirmBranch);
        assert!(!app.session_mut().state.loading);

        let _ = app.update(Message::BranchNameChanged("feature-2".to_string()));
        let _ = app.update(Message::ConfirmBranch);
        assert!(app.session_mut().state.loading);
        assert!(app.branch_prompt.is_none());
    }

    #[test]
    fn create_refuses_a_start_point_that_disappeared() {
        let mut app = on_branch("main", true);
        app.branch_prompt = Some(BranchPrompt::Create {
            start: "feature".to_string(),
            name: "topic".to_string(),
            checkout: true,
            publish: false,
        });
        let _ = app.update(Message::ConfirmBranch);
        assert!(!app.session_mut().state.loading);
        assert_eq!(
            app.error.as_deref(),
            Some("That branch is no longer there.")
        );
    }

    #[test]
    fn selecting_a_tag_loads_the_commit_it_points_at() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::Select(Selection::Tag {
            name: "v1".to_string(),
            commit_id: "abc1234".to_string(),
        }));
        assert!(app.session_mut().patch_pending);
        assert!(app.session_mut().patches.is_empty());
    }

    #[test]
    fn a_missing_tag_is_cleared_when_the_repository_reloads() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().selection = Some(Selection::Tag {
            name: "gone".to_string(),
            commit_id: "abc1234".to_string(),
        });
        let _ = app.update(Message::RepositoryLoaded(app.active_key(), load_repository(
            &FakeGitRepository::ok(),
        )));
        assert!(app.session_mut().selection.is_none());
    }

    #[test]
    fn cherry_pick_waits_for_confirm_and_a_missing_commit_is_refused() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.commits = vec![commit("abc1234")];
        app.session_mut().selection = Some(Selection::Commit {
            id: "abc1234".to_string(),
        });
        let _ = app.update(Message::AskCherryPick);
        assert_eq!(
            app.history_prompt,
            Some(HistoryPrompt::CherryPick {
                id: "abc1234".to_string(),
            })
        );
        app.session_mut().state.commits.clear();
        let _ = app.update(Message::ConfirmCherryPick);
        assert!(!app.session_mut().state.loading);
        assert!(app.history_prompt.is_none());
        assert_eq!(
            app.error.as_deref(),
            Some("That commit is no longer there.")
        );
    }

    #[test]
    fn revert_waits_for_confirm_then_runs_and_a_missing_commit_is_refused() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.commits = vec![commit("abc1234")];
        app.session_mut().selection = Some(Selection::Commit { id: "abc1234".to_string() });
        let _ = app.update(Message::AskRevert);
        assert_eq!(app.history_prompt, Some(HistoryPrompt::Revert { id: "abc1234".to_string() }));
        let _ = app.update(Message::ConfirmRevert);
        assert!(app.session_mut().state.loading, "the revert is running");
        assert!(app.history_prompt.is_none());

        let mut gone = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        gone.session_mut().state.commits = vec![commit("abc1234")];
        gone.session_mut().selection = Some(Selection::Commit { id: "abc1234".to_string() });
        let _ = gone.update(Message::AskRevert);
        gone.session_mut().state.commits.clear();
        let _ = gone.update(Message::ConfirmRevert);
        assert!(!gone.session_mut().state.loading);
        assert_eq!(gone.error.as_deref(), Some("That commit is no longer there."));
    }

    #[test]
    fn revert_is_refused_with_the_reason_while_an_operation_is_in_progress() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.commits = vec![commit("abc1234")];
        app.session_mut().selection = Some(Selection::Commit { id: "abc1234".to_string() });
        let mut rebasing = staged_nothing_status();
        rebasing.operation = Some(core_domain::RepoOperation::Rebase);
        app.session_mut().state.apply_event(ViewEvent::StatusUpdated(rebasing));

        let _ = app.update(Message::AskRevert);

        assert!(app.history_prompt.is_none());
        assert_eq!(app.error.as_deref(), Some("Finish or abort the rebase first."));
    }

    #[test]
    fn reset_hard_starts_after_confirm() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.commits = vec![commit("abc1234")];
        app.session_mut().selection = Some(Selection::Commit {
            id: "abc1234".to_string(),
        });
        let _ = app.update(Message::AskReset);
        assert!(matches!(
            app.history_prompt,
            Some(HistoryPrompt::Reset { .. })
        ));
        let _ = app.update(Message::ConfirmReset(ResetMode::Hard));
        assert!(app.session_mut().state.loading);
        assert!(app.history_prompt.is_none());
    }

    #[test]
    fn merge_and_rebase_wait_on_another_branch_and_skip_the_current_one() {
        // Rebase needs another branch selected. Merge opens and lets the user pick one.
        let mut current = on_branch("main", true);
        let _ = current.update(Message::AskRebase);
        assert!(current.history_prompt.is_none());
        let _ = current.update(Message::AskMerge);
        assert_eq!(current.history_prompt, Some(HistoryPrompt::Merge { name: String::new(), no_ff: false }));

        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.branches = vec![branch("main", true), branch("feature", false)];
        app.session_mut().selection = Some(Selection::Branch {
            name: "feature".to_string(),
            current: false,
        });
        let _ = app.update(Message::AskMerge);
        assert_eq!(
            app.history_prompt,
            Some(HistoryPrompt::Merge {
                name: "feature".to_string(),
                no_ff: false,
            })
        );
        let _ = app.update(Message::ConfirmMerge);
        assert!(app.session_mut().state.loading);

        let mut rebase = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        rebase.session_mut().state.branches = vec![branch("main", true), branch("feature", false)];
        rebase.session_mut().selection = Some(Selection::Branch {
            name: "feature".to_string(),
            current: false,
        });
        let _ = rebase.update(Message::AskRebase);
        let _ = rebase.update(Message::ConfirmRebase);
        assert!(rebase.session_mut().state.loading);
        assert!(rebase.history_prompt.is_none());
    }

    #[test]
    fn a_failed_history_command_keeps_git_message_and_reloads() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;
        let _ = app.update(Message::HistoryFinished(app.active_key(), Err(DomainError::Unknown(
            "conflict in a.txt".to_string(),
        ))));
        assert_eq!(app.error.as_deref(), Some("conflict in a.txt"));
        assert!(app.session_mut().state.loading);
    }

    #[test]
    fn a_conflict_stop_keeps_gits_text_after_the_canned_line() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;
        let git = "Auto-merging a.txt\nCONFLICT (content): Merge conflict in a.txt\nAutomatic merge failed; fix conflicts and then commit the result.";
        let _ = app.update(Message::HistoryFinished(app.active_key(), Err(DomainError::Unknown(git.to_string()))));
        assert_eq!(app.error, Some(format!("{STOPPED_ON_CONFLICTS}\n\n{git}")));
        let report = crate::git_error::present(app.error.as_deref().unwrap_or_default());
        assert_eq!(report.summary, STOPPED_ON_CONFLICTS, "the strip still reads as a stop");
    }

    #[test]
    fn a_finish_for_an_unknown_path_is_dropped() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;

        // A finish routed to a closed or foreign tab must not touch the active session.
        let _ = app.update(Message::CheckoutFinished(app.key_of(r"D:\other"), Ok(())));

        assert!(app.session().state.loading);
        assert_eq!(app.sessions.len(), 1);
    }

    pub(crate) const FIRST: &str = r"D:\first";
    pub(crate) const SECOND: &str = r"D:\second";

    /// Two sessions with the first active, so finishes for `SECOND` are background finishes.
    pub(crate) fn two_session_app() -> GitApp {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.sessions[0].path = FIRST.to_string();
        app.sessions.push(WorktreeSession::new(
            SECOND.to_string(),
            std::sync::Arc::new(populated_repo()),
            AppSettings::default(),
        ));
        assert_eq!(app.active, 0);
        app
    }

    /// A window opened on the repository at `path`, with its own tab as the only one.
    pub(crate) fn app_opened_from(path: &str) -> GitApp {
        app_opened_with(path, AppSettings::default())
    }

    /// [`app_opened_from`] with the settings the window starts from.
    pub(crate) fn app_opened_with(path: &str, settings: AppSettings) -> GitApp {
        GitApp::with_repo_opener(
            std::sync::Arc::new(FakeGitRepository::ok()),
            Some(path.to_string()),
            unavailable_opener(),
            unavailable_opener(),
            unavailable_initialiser(),
            unavailable_cloner(),
            settings,
            ignore_settings(),
        )
    }

    #[test]
    fn the_repository_is_its_folder_not_the_first_tab() {
        let mut app = app_opened_from(FIRST);
        push_session(&mut app, SECOND);
        app.sessions.swap(0, 1);
        assert_eq!(app.sessions[0].path, SECOND, "the repository's own tab is no longer first");

        assert_eq!(app.repository_root().as_deref(), Some(FIRST));
        assert_eq!(app.root_index(), Some(1));
        assert!(app.is_current_repository(FIRST));
        assert!(app.is_current_repository("d:/first/"), "one folder, spelt another way");
        assert!(!app.is_current_repository(SECOND));
    }

    #[test]
    fn a_parked_repository_comes_back_with_each_tab_on_its_own_adapter() {
        const A: &str = r"D:\Repos\A";
        const A_LINKED: &str = r"D:\Repos\A-linked";
        const B: &str = r"D:\Repos\B";
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::RepositoryOpened(A.to_string(), Ok(opened(Arc::new(populated_repo())))));
        // The linked worktree's tab sits before the repository's own.
        let linked_adapter: SharedRepository = Arc::new(populated_repo());
        app.sessions.insert(
            0,
            WorktreeSession::new(A_LINKED.to_string(), Arc::clone(&linked_adapter), AppSettings::default()),
        );
        app.active = 1;
        assert_eq!(app.sessions[1].path, A);

        let _ = app.update(Message::RepositoryOpened(B.to_string(), Ok(opened(Arc::new(populated_repo())))));
        assert_eq!(app.repository_root().as_deref(), Some(B));

        let reopened: SharedRepository = Arc::new(populated_repo());
        let _ = app.update(Message::RepositoryOpened(A.to_string(), Ok(opened(Arc::clone(&reopened)))));

        assert_eq!(app.repository_root().as_deref(), Some(A));
        let own = app.root_index().expect("A's own tab is back");
        assert!(Arc::ptr_eq(&app.sessions[own].adapter, &reopened), "its own tab holds the adapter just opened");
        assert!(!app.sessions[own].load_on_show, "it was loaded from the events just read");
        let linked = app
            .sessions
            .iter()
            .find(|session| session.path == A_LINKED)
            .expect("the linked tab came back too");
        assert!(Arc::ptr_eq(&linked.adapter, &linked_adapter), "the linked tab keeps its own adapter");
        assert!(linked.load_on_show, "and is checked against git when next shown");
    }

    #[test]
    fn a_parked_repository_whose_own_tab_was_closed_gets_it_back() {
        const A: &str = r"D:\Repos\A";
        const A_LINKED: &str = r"D:\Repos\A-linked";
        const B: &str = r"D:\Repos\B";
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::RepositoryOpened(A.to_string(), Ok(opened(Arc::new(populated_repo())))));
        app.sessions.insert(
            0,
            WorktreeSession::new(A_LINKED.to_string(), Arc::new(populated_repo()), AppSettings::default()),
        );
        app.active = 0;
        let _ = app.update(Message::CloseWorktreeTab(1));
        assert_eq!(app.sessions.len(), 1, "A's own tab is closed");
        assert_eq!(app.repository_root().as_deref(), Some(A), "and A is still the repository");

        let _ = app.update(Message::RepositoryOpened(B.to_string(), Ok(opened(Arc::new(populated_repo())))));
        let reopened: SharedRepository = Arc::new(populated_repo());
        let _ = app.update(Message::RepositoryOpened(A.to_string(), Ok(opened(Arc::clone(&reopened)))));

        assert_eq!(app.repository_root().as_deref(), Some(A));
        let own = app.root_index().expect("a session on A's folder exists again");
        assert!(Arc::ptr_eq(&app.sessions[own].adapter, &reopened), "and it holds the new adapter");
        assert!(app.sessions.iter().any(|session| session.path == A_LINKED), "the linked tab is kept");
        assert!(app.active < app.sessions.len());
    }

    // ---- The warm switch: coming back to a repository left this run ----

    const WARM_A: &str = r"D:\Repos\A";
    const WARM_A_LINKED: &str = r"D:\Repos\A-linked";
    const WARM_B: &str = r"D:\Repos\B";

    /// An opener that counts its calls; each works or fails as `works` says.
    fn counting_opener(calls: &Arc<std::sync::atomic::AtomicUsize>, works: bool) -> RepositoryOpener {
        let calls = Arc::clone(calls);
        Arc::new(move |_| {
            calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if works {
                Ok(Arc::new(populated_repo()) as SharedRepository)
            } else {
                Err(DomainError::Unknown("the folder has gone".to_string()))
            }
        })
    }

    /// How many times the opener has run, once it has run `at_least` times or `wait` is up. It
    /// runs on the thread an open starts, which the test never polls.
    fn opener_calls(calls: &std::sync::atomic::AtomicUsize, at_least: usize, wait: std::time::Duration) -> usize {
        let deadline = std::time::Instant::now() + wait;
        while calls.load(std::sync::atomic::Ordering::SeqCst) < at_least && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        calls.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// A opened, with a linked worktree's tab behind its own, then B: A is parked.
    fn a_left_for_b(open_repository: RepositoryOpener) -> GitApp {
        let mut app = GitApp::welcome_with(
            open_repository,
            unavailable_opener(),
            unavailable_initialiser(),
            unavailable_cloner(),
            AppSettings::default(),
            ignore_settings(),
        );
        let _ = app.update(Message::RepositoryOpened(WARM_A.to_string(), Ok(opened(Arc::new(populated_repo())))));
        app.sessions.push(WorktreeSession::new(WARM_A_LINKED.to_string(), Arc::new(populated_repo()), AppSettings::default()));
        let _ = app.update(Message::RepositoryOpened(WARM_B.to_string(), Ok(opened(Arc::new(populated_repo())))));
        assert!(app.is_current_repository(WARM_B));
        app
    }

    /// A repository whose every branch has a page on GitHub, at `name`.
    fn hosted_repo(name: &str) -> Arc<FakeGitRepository> {
        Arc::new(FakeGitRepository {
            remote_branch_result: Ok(Some(core_domain::RemoteBranch {
                name: name.to_string(),
                remote: "origin".to_string(),
                address: "https://me:ghp_secret@github.com/acme/tool.git".to_string(),
            })),
            ..populated_repo()
        })
    }

    fn asked_of(repo: &FakeGitRepository) -> Vec<(String, bool)> {
        repo.remote_branch_asks.lock().expect("unpoisoned").clone()
    }

    /// Open the menu on `target` and let its lookup land.
    fn menu_page(app: &mut GitApp, target: ContextTarget) -> PageLink {
        for message in messages_from(app, Message::OpenContextMenu { target }) {
            let _ = app.update(message);
        }
        app.context_menu.as_ref().expect("an open menu").page.clone()
    }

    fn local_branch_target(name: &str) -> ContextTarget {
        ContextTarget::LocalBranch { name: name.to_string(), tip: "aaaaaaa1".to_string() }
    }

    fn worktree_of(repository: &str, branch: &str) -> ContextTarget {
        ContextTarget::Worktree {
            path: r"D:\Repos\somewhere".to_string(),
            branch: branch.to_string(),
            is_main: false,
            repository: repository.to_string(),
            marks: Default::default(),
        }
    }

    #[test]
    fn a_branchs_menu_looks_up_its_page_when_it_opens() {
        let repo = hosted_repo("feature/x");
        let mut app = a_left_for_b(unavailable_opener());
        app.session_mut().adapter = Arc::clone(&repo) as SharedRepository;

        let found = |other_name: Option<&str>| {
            PageLink::Found(crate::context_menu::BranchPage {
                url: "https://github.com/acme/tool/tree/feature/x".to_string(),
                other_name: other_name.map(str::to_string),
            })
        };
        assert_eq!(menu_page(&mut app, local_branch_target("feature/x")), found(None));
        assert_eq!(menu_page(&mut app, local_branch_target("mine")), found(Some("origin/feature/x")), "the page is another branch's");
        let remote = ContextTarget::RemoteBranch { name: "origin/feature/x".to_string(), tip: "aaaaaaa1".to_string() };
        assert_eq!(menu_page(&mut app, remote), found(None));
        assert_eq!(menu_page(&mut app, worktree_of(WARM_B, "feature/x")), found(None));
        let asked: Vec<(String, bool)> =
            [("feature/x", false), ("mine", false), ("origin/feature/x", true), ("feature/x", false)].map(|(name, is)| (name.to_string(), is)).into();
        assert_eq!(asked_of(&repo), asked);
    }

    #[test]
    fn a_branch_with_no_page_greys_the_row() {
        let mut app = a_left_for_b(unavailable_opener());
        assert_eq!(menu_page(&mut app, local_branch_target("feature/x")), PageLink::Missing, "not on a remote");
        app.session_mut().adapter = Arc::new(FakeGitRepository {
            remote_branch_result: Err(DomainError::Unknown("unreadable".to_string())),
            ..populated_repo()
        });
        assert_eq!(menu_page(&mut app, local_branch_target("feature/x")), PageLink::Missing);
        assert!(app.error.is_none(), "a right click is no place for an error");
    }

    #[test]
    fn a_page_that_comes_late_never_lands_on_another_menu() {
        let mut app = a_left_for_b(unavailable_opener());
        app.session_mut().adapter = hosted_repo("feature/x");
        let late = messages_from(&mut app, Message::OpenContextMenu { target: local_branch_target("feature/x") });
        let _ = app.update(Message::OpenContextMenu { target: local_branch_target("main") });
        for message in late.clone() {
            let _ = app.update(message);
        }
        assert_eq!(app.context_menu.as_ref().map(|menu| menu.page.clone()), Some(PageLink::Reading));
        let _ = app.update(Message::CloseContextMenu);
        for message in late {
            let _ = app.update(message);
        }
        assert!(app.context_menu.is_none(), "nor opens one");
    }

    #[test]
    fn a_parked_repositorys_branches_are_asked_of_it_and_an_unopened_ones_of_nobody() {
        let (front, parked) = (hosted_repo("front"), hosted_repo("parked"));
        let mut app = a_left_for_b(unavailable_opener());
        app.session_mut().adapter = Arc::clone(&front) as SharedRepository;
        for session in app.parked.iter_mut().flat_map(|entry| entry.sessions.iter_mut()) {
            session.adapter = Arc::clone(&parked) as SharedRepository;
            session.state.branches = vec![branch("on-a", true), branch("other", false)];
        }

        assert!(matches!(menu_page(&mut app, worktree_of(WARM_A, "topic")), PageLink::Found(_)));
        let row = ContextTarget::SetRow {
            set: 1,
            set_name: "CIM Wolt".to_string(),
            item: core_domain::WorkingSetItem::new(WARM_A, WARM_A_LINKED),
        };
        assert!(matches!(menu_page(&mut app, row), PageLink::Found(_)));
        assert!(matches!(menu_page(&mut app, ContextTarget::Repository { path: WARM_A.to_string(), current: false }), PageLink::Found(_)));
        let asked: Vec<(String, bool)> = ["topic", "on-a", "on-a"].map(|name| (name.to_string(), false)).into();
        assert_eq!(asked_of(&parked), asked);

        // Never opened this run, or on no branch: not asked, and no row.
        assert_eq!(menu_page(&mut app, worktree_of(r"D:\Repos\Never", "topic")), PageLink::NotAsked);
        assert_eq!(menu_page(&mut app, ContextTarget::Repository { path: r"D:\Repos\Never".to_string(), current: false }), PageLink::NotAsked);
        assert_eq!(menu_page(&mut app, worktree_of(WARM_B, "")), PageLink::NotAsked);
        assert_eq!(menu_page(&mut app, worktree_of(WARM_B, crate::sidebar::DETACHED)), PageLink::NotAsked);
        assert!(asked_of(&front).is_empty());
    }

    /// The status read of `key`'s current load lands with `events`.
    fn status_read(app: &mut GitApp, key: SessionKey, events: Vec<ViewEvent>) {
        let generation = app.session_mut_for(&key).map(|session| session.load_generation).expect("an open tab");
        let _ = app.update(Message::RepositoryDetailsLoaded(key, generation, LoadPart::Changes, events));
    }

    fn the_folder_has_gone() -> Vec<ViewEvent> {
        vec![ViewEvent::ErrorOccurred(DomainError::Unknown("the folder has gone".to_string()))]
    }

    fn status_of(repo: &FakeGitRepository) -> Vec<ViewEvent> {
        crate::jobs::load_part(repo, LoadPart::Changes, crate::jobs::COMMIT_PAGE_SIZE, None, WARM_A)
    }

    fn is_parked(app: &GitApp, path: &str) -> bool {
        app.parked.iter().any(|entry| entry.key == core_domain::repository_key(path))
    }

    #[test]
    fn a_warm_return_runs_no_opener() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut app = GitApp::welcome_with(
            counting_opener(&calls, true),
            unavailable_opener(),
            unavailable_initialiser(),
            unavailable_cloner(),
            AppSettings::default(),
            ignore_settings(),
        );
        for (path, count) in [(WARM_A, 1), (WARM_B, 2)] {
            let _ = app.update(Message::OpenRepository(path.to_string()));
            assert_eq!(opener_calls(&calls, count, std::time::Duration::from_secs(5)), count, "{path} is opened");
            let _ = app.update(Message::RepositoryOpened(path.to_string(), Ok(opened(Arc::new(populated_repo())))));
        }

        let _ = app.update(Message::OpenRepository(WARM_A.to_string()));

        // A full open marks itself opening before it starts the opener's thread: none started.
        assert!(!app.opening && app.open_progress.is_none(), "no open started");
        assert_eq!(
            calls.load(std::sync::atomic::Ordering::SeqCst),
            2,
            "A → B → A runs the opener twice, not three times"
        );
        assert!(app.is_current_repository(WARM_A));
    }

    #[test]
    fn a_warm_return_keeps_the_draft_selection_and_connections() {
        let mut app = GitApp::welcome();
        let _ = app.update(Message::RepositoryOpened(WARM_A.to_string(), Ok(opened(Arc::new(populated_repo())))));
        let _ = app.update(Message::Select(Selection::Commit { id: "bbbbbbb2".into() }));
        let _ = app.update(Message::CommitMessageChanged("half-written message".into()));
        app.sessions.push(WorktreeSession::new(WARM_A_LINKED.to_string(), Arc::new(populated_repo()), AppSettings::default()));
        let kept: Vec<_> = app.sessions.iter().map(|session| (session.id, Arc::clone(&session.adapter))).collect();
        let _ = app.update(Message::RepositoryOpened(WARM_B.to_string(), Ok(opened(Arc::new(populated_repo())))));

        let _ = app.update(Message::OpenRepository(WARM_A.to_string()));

        assert!(app.is_current_repository(WARM_A), "back at once: the welcome window has no opener");
        assert_eq!(app.sessions.len(), kept.len());
        for (id, adapter) in &kept {
            let session = app.sessions.iter().find(|session| session.id == *id).expect("every tab came back");
            assert!(Arc::ptr_eq(&session.adapter, adapter), "{} keeps its own connection", session.path);
        }
        assert_eq!(app.session().commit_message, "half-written message");
        assert_eq!(app.session().selection, Some(Selection::Commit { id: "bbbbbbb2".into() }));
    }

    #[test]
    fn the_front_tab_refreshes_quietly_after_a_warm_return() {
        let mut app = a_left_for_b(unavailable_opener());

        let _ = app.update(Message::OpenRepository(WARM_A.to_string()));

        let front = app.session();
        assert_eq!(front.path, WARM_A);
        assert!(front.state.loading, "checked against git at once, and git actions wait for it");
        assert!(front.quiet_load, "quietly");
        assert_eq!(app.holding_label(), None, "no cover: what was kept stays on screen");
        assert_eq!(app.warm_check, Some((WARM_A.to_string(), front.id)));

        let key = app.active_key();
        let _ = app.update(Message::RepositoryLoaded(key.clone(), load_repository(&populated_repo())));
        assert!(!app.session().state.loading && !app.session().quiet_load);
        status_read(&mut app, key, status_of(&populated_repo()));
        assert!(app.warm_check.is_none(), "the kept connection works: nothing more to check");
        assert!(app.is_current_repository(WARM_A));
    }

    #[test]
    fn other_tabs_reload_quietly_when_shown() {
        let mut app = a_left_for_b(unavailable_opener());
        let _ = app.update(Message::OpenRepository(WARM_A.to_string()));
        let linked = app.sessions.iter().position(|session| session.path == WARM_A_LINKED).expect("kept");
        let behind = &app.sessions[linked];
        assert!(behind.load_on_show && behind.quiet_on_show, "read when shown, quietly");
        assert!(!behind.state.loading, "not before");
        let key = app.active_key();
        let _ = app.update(Message::RepositoryLoaded(key, load_repository(&populated_repo())));

        let _ = app.update(Message::SelectWorktreeTab(linked));

        let shown = app.session();
        assert_eq!(shown.path, WARM_A_LINKED);
        assert!(shown.state.loading && shown.quiet_load);
        assert!(!shown.quiet_on_show, "used once");
        assert_eq!(app.holding_label(), None, "no cover");
    }

    #[test]
    fn a_gone_folder_falls_back_to_the_full_open() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut app = a_left_for_b(counting_opener(&calls, false));
        let _ = app.update(Message::OpenRepository(WARM_A.to_string()));
        assert!(!app.opening && app.open_progress.is_none(), "warm: no open started");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
        let _ = app.update(Message::CommitMessageChanged("half-written message".into()));
        let kept = app.sessions.iter().map(|session| session.id).collect::<Vec<_>>();

        // The quiet refresh's status read fails: the folder has gone.
        let key = app.active_key();
        status_read(&mut app, key, the_folder_has_gone());

        assert!(app.opening, "the full open runs");
        assert_eq!(opener_calls(&calls, 1, std::time::Duration::from_secs(5)), 1);
        assert!(app.warm_check.is_none());
        assert_eq!(app.front_after_open, Some((WARM_A.to_string(), WARM_A.to_string(), false)), "its tab in front");
        assert_eq!(app.sessions.iter().map(|session| session.id).collect::<Vec<_>>(), kept, "the tabs stay meanwhile");

        // The full open fails too: its failure shows over the kept tabs, as for any failed open.
        let _ = app.update(Message::RepositoryOpened(WARM_A.to_string(), Err(open_failure(WARM_A, "the folder has gone"))));
        assert!(app.open_failure.is_some());
        assert!(!app.opening);
        assert_eq!(app.sessions.iter().map(|session| session.id).collect::<Vec<_>>(), kept, "nothing is dropped");
        assert_eq!(app.session().commit_message, "half-written message");
        assert!(is_parked(&app, WARM_B), "the repository left for it is still warm");
    }

    #[test]
    fn a_failed_quiet_refresh_keeps_drafts_when_the_open_works() {
        let mut app = a_left_for_b(unavailable_opener());
        let _ = app.update(Message::OpenSettings);
        let _ = app.update(Message::OpenRepository(WARM_A.to_string()));
        let _ = app.update(Message::Select(Selection::Commit { id: "bbbbbbb2".into() }));
        let _ = app.update(Message::CommitMessageChanged("half-written message".into()));
        let kept = app.sessions.iter().map(|session| session.id).collect::<Vec<_>>();
        let key = app.active_key();

        status_read(&mut app, key, the_folder_has_gone());
        assert!(app.opening && !app.sessions.is_empty());
        assert!(app.settings_panel.open);
        let reopened: SharedRepository = Arc::new(populated_repo());
        let _ = app.update(Message::RepositoryOpened(WARM_A.to_string(), Ok(opened(Arc::clone(&reopened)))));

        assert!(app.is_current_repository(WARM_A));
        assert_eq!(app.sessions.iter().map(|session| session.id).collect::<Vec<_>>(), kept, "the same tabs");
        assert_eq!(app.session().commit_message, "half-written message");
        assert_eq!(app.session().selection, Some(Selection::Commit { id: "bbbbbbb2".into() }));
        let own = app.root_index().expect("A's own tab");
        assert!(Arc::ptr_eq(&app.sessions[own].adapter, &reopened), "its own tab holds the new connection");
        assert!(app.settings_panel.open, "Settings stays open");
    }

    /// The reopen after a failed warm check is the app's doing: the tab it brings back to the front
    /// is not marked as one he opened, so a workspace still hides it when it is not in front.
    #[test]
    fn a_failed_warm_check_brings_its_tab_back_unmarked() {
        let mut app = a_left_for_b(unavailable_opener());
        let _ = app.update(Message::OpenRepository(WARM_A.to_string()));
        let key = app.active_key();
        load_catalogue_list(&mut app, vec![linked(WARM_A, "main", true), linked(WARM_A_LINKED, "topic", false)]);
        let linked_tab = app.sessions.iter().position(|session| session.path == WARM_A_LINKED).expect("A's linked tab");
        let _ = app.update(Message::SelectWorktreeTab(linked_tab));
        assert!(!app.sessions[linked_tab].opened_by_hand, "put back by the app");

        status_read(&mut app, key, the_folder_has_gone());
        assert_eq!(app.front_after_open, Some((WARM_A.to_string(), WARM_A_LINKED.to_string(), false)));
        let _ = app.update(Message::RepositoryOpened(WARM_A.to_string(), Ok(opened(Arc::new(populated_repo())))));

        assert!(app.is_current_repository(WARM_A));
        assert_eq!(app.session().path, WARM_A_LINKED, "the same tab in front");
        assert!(!app.session().opened_by_hand, "and still not his");
    }

    #[test]
    fn an_old_load_landing_after_a_warm_return_leaves_the_check_alone() {
        let mut app = a_left_for_b(unavailable_opener());
        let _ = app.update(Message::OpenRepository(WARM_A.to_string()));
        let key = app.active_key();
        let expected = Some((WARM_A.to_string(), key.id));
        let current = app.session().load_generation;

        // A load started before A was left lands now: its graph, then its status.
        let _ = app.update(Message::RepositoryLoaded(key.clone(), the_folder_has_gone()));
        let _ = app.update(Message::RepositoryDetailsLoaded(key.clone(), current - 1, LoadPart::Changes, the_folder_has_gone()));
        assert_eq!(app.warm_check, expected, "not tripped");
        assert!(!app.opening);
        let _ = app.update(Message::RepositoryDetailsLoaded(key, current - 1, LoadPart::Changes, status_of(&populated_repo())));
        assert_eq!(app.warm_check, expected, "nor cleared");
    }

    #[test]
    fn closing_the_checked_tab_ends_the_warm_check() {
        let mut app = a_left_for_b(unavailable_opener());
        let _ = app.update(Message::OpenRepository(WARM_A.to_string()));
        let key = app.active_key();
        let _ = app.update(Message::RepositoryLoaded(key, load_repository(&populated_repo())));
        assert!(app.warm_check.is_some(), "its status read is still on its way");

        let _ = app.update(Message::CloseWorktreeTab(app.active));

        assert!(app.warm_check.is_none());
    }

    #[test]
    fn a_warm_return_remembers_the_repository_and_a_cold_one_leaves_it_to_the_opener() {
        let remembered = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let mut app = a_left_for_b(unavailable_opener());
        let record = Arc::clone(&remembered);
        app.remember_repository = Arc::new(move |path| record.lock().expect("unpoisoned").push(path.to_string()));
        let _ = app.update(Message::RepositoryOpened(r"D:\Repos\C".to_string(), Ok(opened(Arc::new(populated_repo())))));
        assert!(remembered.lock().expect("unpoisoned").is_empty(), "a full open: the opener remembers it");

        let _ = app.update(Message::OpenRepository(WARM_A.to_string()));

        // It runs on a thread of its own, started with the task.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while remembered.lock().expect("unpoisoned").is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(*remembered.lock().expect("unpoisoned"), vec![WARM_A.to_string()]);
    }

    #[test]
    fn the_picked_workspaces_repositories_are_never_dropped() {
        let mut app = GitApp::welcome();
        let workspace: Vec<String> = (0..9).map(|index| format!(r"D:\Repos\W{index}")).collect();
        let others: Vec<String> = (0..=MAX_PARKED_REPOSITORIES + 1).map(|index| format!(r"D:\Repos\O{index}")).collect();
        app.settings.recent_repositories = workspace.iter().chain(&others).cloned().collect();
        let sidebar = &mut app.settings.sidebar;
        let (colour, icon) = sidebar.unused_look();
        let id = sidebar.create_set("Nine", colour, icon).expect("a free name");
        for path in &workspace {
            assert!(sidebar.add_to_set(id, core_domain::WorkingSetItem::new(path, path)));
        }
        assert!(sidebar.pick_set(Some(id)));

        for path in workspace.iter().chain(&others) {
            let _ = app.update(Message::RepositoryOpened(path.clone(), Ok(opened(Arc::new(populated_repo())))));
        }

        for path in &workspace {
            assert!(is_parked(&app, path), "{path} stays warm while its workspace is picked");
        }
        // The last other is open; of the nine left, the oldest is dropped.
        assert!(!is_parked(&app, &others[0]), "the limit of eight holds for the others");
        assert!(others[1..others.len() - 1].iter().all(|path| is_parked(&app, path)));
        assert_eq!(app.parked.len(), workspace.len() + MAX_PARKED_REPOSITORIES);
    }

    #[test]
    fn forgetting_drops_a_warm_repository() {
        let mut app = a_left_for_b(unavailable_opener());
        assert!(is_parked(&app, WARM_A));

        let _ = app.update(Message::ForgetRepository(WARM_A.to_string()));

        assert!(!app.settings.recent_repositories.iter().any(|path| path == WARM_A));
        assert!(!is_parked(&app, WARM_A), "its kept tabs go with it");
        let _ = app.update(Message::OpenRepository(WARM_A.to_string()));
        assert!(app.opening, "so opening it again is the full open");
    }

    #[test]
    fn nothing_runs_for_a_parked_repository() {
        let mut app = a_left_for_b(unavailable_opener());
        app.settings.git.auto_fetch_minutes = 5;
        let origin = || ViewEvent::RemotesUpdated(vec!["origin".into()]);
        app.session_mut().state.apply_event(origin());
        for session in app.parked.iter_mut().flat_map(|entry| entry.sessions.iter_mut()) {
            session.state.apply_event(origin());
        }

        let _ = app.update(Message::AutoFetchTick);

        assert!(app.session().state.loading, "the open repository fetches");
        assert!(
            app.parked.iter().flat_map(|entry| &entry.sessions).all(|session| !session.state.loading),
            "a parked one starts nothing"
        );
    }

    /// The key of A's own tab, parked while B is open.
    fn parked_key_of(app: &GitApp, path: &str) -> SessionKey {
        app.parked
            .iter()
            .flat_map(|entry| &entry.sessions)
            .find(|session| session.path == path)
            .map(WorktreeSession::key)
            .expect("a parked tab")
    }

    /// The task is `Task::none()`: no stream to run. Asked of `handle`, whose task is the
    /// handler's own: `update` adds the closing of the activity entry and the like.
    fn started_nothing(task: Task<Message>) -> bool {
        iced_runtime::task::into_stream(task).is_none()
    }

    fn parked_tab<'a>(app: &'a GitApp, path: &str) -> &'a WorktreeSession {
        app.parked.iter().flat_map(|entry| &entry.sessions).find(|session| session.path == path).expect("a parked tab")
    }

    #[test]
    fn an_action_left_running_lands_on_its_parked_tab() {
        let mut app = a_left_for_b(unavailable_opener());
        {
            let a = app.parked.iter_mut().flat_map(|entry| entry.sessions.iter_mut()).find(|s| s.path == WARM_A).unwrap();
            a.state.loading = true;
            a.commit_message = "the message".to_string();
        }
        let b_before = (app.session().state.loading, app.session().commit_message.clone(), app.session().load_on_show);
        let key = parked_key_of(&app, WARM_A);

        let task = app.handle(Message::WorktreeEditFinished(key, WorktreeEdit::Commit("the message".into()), Ok(())));

        let a = parked_tab(&app, WARM_A);
        assert!(!a.state.loading, "the spinner stops");
        assert!(a.commit_message.is_empty(), "the draft is cleared, as in front");
        assert!(a.load_on_show && a.quiet_on_show, "it reads again, quietly, when shown");
        assert!(started_nothing(task), "no reload and nothing else is started for it");
        assert_eq!((app.session().state.loading, app.session().commit_message.clone(), app.session().load_on_show), b_before);
        assert!(app.error.is_none(), "nothing lands over the other repository");
    }

    #[test]
    fn a_failure_on_a_parked_repository_names_it() {
        let mut app = a_left_for_b(unavailable_opener());
        let key = parked_key_of(&app, WARM_A);
        let failure = DomainError::Unknown("the remote hung up".to_string());
        let expected = format!("In A: {}", error_message(&failure));

        let task = app.handle(Message::PushFinished(key, Err(failure)));

        assert_eq!(app.error.as_deref(), Some(expected.as_str()));
        assert!(parked_tab(&app, WARM_A).load_on_show);
        assert!(started_nothing(task));
    }

    #[test]
    fn a_chain_stops_on_a_parked_repository() {
        let mut app = a_left_for_b(unavailable_opener());
        {
            let a = app.parked.iter_mut().flat_map(|entry| entry.sessions.iter_mut()).find(|s| s.path == WARM_A).unwrap();
            a.state.loading = true;
            a.pending_checkout = Some("feature".to_string());
            a.pending_publish = Some(crate::session::PendingPublish { remote: "origin".into(), branch: "feature".into() });
        }
        let key = parked_key_of(&app, WARM_A);

        let task = app.handle(Message::BranchFinished(key, Ok(())));

        let a = parked_tab(&app, WARM_A);
        assert!(!a.state.loading, "no checkout was started to hold it");
        assert!(a.pending_checkout.is_none() && a.pending_publish.is_none(), "the rest of the chain is dropped");
        assert!(a.load_on_show);
        assert!(started_nothing(task), "no checkout task");
        assert!(!app.session().state.loading, "B is untouched");
    }

    fn parked_tab_mut<'a>(app: &'a mut GitApp, path: &str) -> &'a mut WorktreeSession {
        app.parked.iter_mut().flat_map(|entry| entry.sessions.iter_mut()).find(|s| s.path == path).expect("a parked tab")
    }

    /// A's parked tabs, by folder, and the folder of the one in front there.
    fn parked_tabs_of_a(app: &GitApp) -> (Vec<String>, String) {
        let entry = app.parked.iter().find(|entry| entry.key == core_domain::repository_key(WARM_A)).expect("A is parked");
        let paths = entry.sessions.iter().map(|session| session.path.clone()).collect();
        (paths, entry.sessions[entry.active].path.clone())
    }

    const WARM_A_OTHER: &str = r"D:\Repos\A-other";

    #[test]
    fn a_worktree_removed_while_parked_takes_its_tabs_and_keeps_the_front() {
        let mut app = a_left_for_b(unavailable_opener());
        {
            let entry = app.parked.iter_mut().find(|entry| entry.key == core_domain::repository_key(WARM_A)).expect("A");
            entry.sessions.push(WorktreeSession::new(WARM_A_OTHER.to_string(), Arc::new(populated_repo()), AppSettings::default()));
            entry.active = 2;
        }
        let key = parked_key_of(&app, WARM_A);

        let task = app.handle(Message::WorktreeRemoved { session: key, path: WARM_A_LINKED.to_string(), result: Ok(RemovalOutcome::Removed) });

        let (paths, front) = parked_tabs_of_a(&app);
        assert_eq!(paths, vec![WARM_A.to_string(), WARM_A_OTHER.to_string()], "only the removed worktree's tab goes");
        assert_eq!(front, WARM_A_OTHER, "the tab in front stays in front, at its new place");
        assert!(started_nothing(task));
        assert!(app.is_current_repository(WARM_B));
    }

    #[test]
    fn a_worktree_removed_while_parked_leaves_the_repository_one_tab() {
        let mut app = a_left_for_b(unavailable_opener());
        {
            // A's own tab was closed before A was left: the linked one is all it has.
            let entry = app.parked.iter_mut().find(|entry| entry.key == core_domain::repository_key(WARM_A)).expect("A");
            entry.sessions.retain(|session| session.path != WARM_A);
            entry.active = 0;
        }
        let key = parked_key_of(&app, WARM_A_LINKED);

        let _ = app.handle(Message::WorktreeRemoved { session: key, path: WARM_A_LINKED.to_string(), result: Ok(RemovalOutcome::Removed) });

        let (paths, front) = parked_tabs_of_a(&app);
        assert_eq!(paths, vec![WARM_A_LINKED.to_string()], "the repository keeps one tab");
        assert_eq!(front, WARM_A_LINKED);
    }

    #[test]
    fn an_undo_landing_on_a_parked_repository_fills_only_an_empty_draft() {
        let mut app = a_left_for_b(unavailable_opener());
        parked_tab_mut(&mut app, WARM_A).state.loading = true;
        let key = parked_key_of(&app, WARM_A);

        let task = app.handle(Message::UndoCommitFinished(key.clone(), Ok("Fix\n\nWhy".into())));

        let a = parked_tab(&app, WARM_A);
        assert_eq!(a.commit_message, "Fix", "the undone message becomes the empty draft");
        assert_eq!(a.commit_body.text().trim_end(), "Why");
        assert!(!a.state.loading && a.load_on_show && a.quiet_on_show);
        assert!(started_nothing(task), "nothing is read for it now");
        assert!(app.session().commit_message.is_empty(), "B's draft is untouched");

        // A draft he typed is kept.
        parked_tab_mut(&mut app, WARM_A).commit_message = "mine".to_string();
        let _ = app.handle(Message::UndoCommitFinished(key, Ok("Other\n\nBody".into())));
        assert_eq!(parked_tab(&app, WARM_A).commit_message, "mine");
    }

    #[test]
    fn a_checkout_landing_on_a_parked_repository_publishes_nothing() {
        let mut app = a_left_for_b(unavailable_opener());
        {
            let a = parked_tab_mut(&mut app, WARM_A);
            a.state.loading = true;
            a.pending_publish = Some(crate::session::PendingPublish { remote: "origin".into(), branch: "feature".into() });
        }
        let key = parked_key_of(&app, WARM_A);

        let task = app.handle(Message::CheckoutFinished(key, Ok(())));

        let a = parked_tab(&app, WARM_A);
        assert!(a.pending_publish.is_none() && !a.chained_publish, "the publish is dropped");
        assert!(!a.state.loading && a.load_on_show);
        assert!(started_nothing(task), "nothing is pushed and nothing read");
        assert!(!app.session().state.loading, "B is untouched");
    }

    #[test]
    fn a_worktree_made_while_parked_opens_no_tab_and_leaves_the_dialog_alone() {
        let mut app = a_left_for_b(unavailable_opener());
        // B has its own create running, in its own dialog.
        let prompt = WorktreePrompt::Create(Box::new(CreatePrompt::new(r"D:\Repos\B".to_string(), None, None)));
        app.worktree_prompt = Some(prompt.clone());
        app.worktree_busy = true;
        let tabs = app.sessions.len();
        let key = parked_key_of(&app, WARM_A);

        let task = app.handle(Message::WorktreeCreated {
            session: key,
            repository: WARM_A.to_string(),
            path: r"D:\Repos\A-new".to_string(),
            set: None,
            open_tab: true,
            result: Ok(None),
        });

        assert!(started_nothing(task), "no tab is opened on another repository's folder");
        assert_eq!(app.sessions.len(), tabs);
        assert_eq!(app.worktree_prompt, Some(prompt), "B's dialog stays as it was");
        assert!(app.worktree_busy, "and still waits for B's own create");
        assert!(parked_tab(&app, WARM_A).load_on_show);
    }

    #[test]
    fn a_parked_failure_waits_for_the_worktree_dialog_to_close() {
        let mut app = a_left_for_b(unavailable_opener());
        app.worktree_prompt = Some(WorktreePrompt::Create(Box::new(CreatePrompt::new(r"D:\Repos\B".to_string(), None, None))));
        let key = parked_key_of(&app, WARM_A);
        let failure = DomainError::Unknown("the remote hung up".to_string());
        let expected = format!("In A: {}", error_message(&failure));

        let _ = app.update(Message::PushFinished(key, Err(failure)));

        assert_eq!(app.error, None, "B's dialog shows the error line as its own: A's failure is not B's");
        let _ = app.update(Message::CancelWorktree);
        assert_eq!(app.error.as_deref(), Some(expected.as_str()), "on the status bar once the dialog is gone");
    }

    #[test]
    fn a_failed_warm_check_during_another_open_leaves_that_open_alone() {
        let mut app = a_left_for_b(unavailable_opener());
        let _ = app.update(Message::OpenRepository(WARM_A.to_string()));
        let key = app.active_key();
        // Another repository starts opening, with one of its tabs asked to come forward.
        let _ = app.update(Message::OpenRepository(r"D:\Repos\C".to_string()));
        assert!(app.opening);
        let wanted = Some((r"D:\Repos\C".to_string(), r"D:\Repos\C-linked".to_string(), true));
        app.front_after_open = wanted.clone();

        status_read(&mut app, key, the_folder_has_gone());

        assert!(app.warm_check.is_none(), "the check is over: the other open replaces A anyway");
        assert_eq!(app.front_after_open, wanted, "the other open still brings its own tab forward");
    }

    #[test]
    fn closing_the_repositorys_own_tab_keeps_the_activity_key() {
        let mut app = app_opened_from(FIRST);
        push_session(&mut app, SECOND);

        let _ = app.update(Message::CloseWorktreeTab(0));

        assert_eq!(app.sessions.len(), 1);
        assert_eq!(app.sessions[0].path, SECOND);
        assert_eq!(app.repository_root().as_deref(), Some(FIRST), "the log still belongs to the repository");
        assert_eq!(app.root_index(), None, "though its own tab is gone");
    }

    #[test]
    fn a_background_checkout_finish_clears_only_its_own_session() {
        let mut app = two_session_app();
        app.sessions[0].state.loading = true;
        app.sessions[1].state.loading = true;

        let _ = app.update(Message::CheckoutFinished(app.key_of(SECOND), Ok(())));

        assert!(app.sessions[0].state.loading);
        assert!(!app.sessions[1].state.loading);
        assert_eq!(app.error, None);
    }

    #[test]
    fn refresh_session_reloads_the_named_session_not_the_active_one() {
        let mut app = two_session_app();

        let _ = app.update(Message::RefreshSession(app.key_of(SECOND)));

        assert!(!app.sessions[0].state.loading);
        assert!(app.sessions[1].state.loading);
    }

    #[test]
    fn refresh_session_for_an_unknown_path_is_dropped() {
        let mut app = two_session_app();

        let _ = app.update(Message::RefreshSession(app.key_of(r"D:\gone")));

        assert!(app.sessions.iter().all(|session| !session.state.loading));
    }

    #[test]
    fn a_background_commit_clears_the_message_on_its_own_session_only() {
        let mut app = two_session_app();
        app.sessions[0].commit_message = "keep me".to_string();
        app.sessions[1].commit_message = "record the change".to_string();
        app.sessions[1].state.loading = true;

        let _ = app.update(Message::WorktreeEditFinished(
            app.key_of(SECOND),
            WorktreeEdit::Commit("record the change".to_string()),
            Ok(()),
        ));

        assert_eq!(app.sessions[0].commit_message, "keep me");
        assert_eq!(app.sessions[1].commit_message, "");
        assert!(!app.sessions[1].state.loading);
    }

    #[test]
    fn repository_loaded_lands_on_the_finishing_session() {
        let mut app = two_session_app();

        let _ = app.update(Message::RepositoryLoaded(
            app.key_of(SECOND),
            load_repository(&populated_repo()),
        ));

        assert!(app.sessions[0].state.commits.is_empty());
        assert_eq!(app.sessions[1].state.commits.len(), 2);
    }

    #[test]
    fn patch_loaded_lands_on_the_finishing_session() {
        let mut app = two_session_app();
        app.sessions[1].patch_pending = true;
        let patch = Patch {
            path: "a.txt".to_string(),
            hunks: vec![],
            binary: false,
            kind: core_domain::ChangeKind::Modified,
            old_path: None,
        };

        let _ = app.update(Message::PatchLoaded {
            session: app.key_of(SECOND),
            generation: app.sessions[1].patch_generation,
            result: Ok(vec![patch]),
        });

        assert!(app.sessions[0].patches.is_empty());
        assert_eq!(app.sessions[1].patches.len(), 1);
        assert!(!app.sessions[1].patch_pending);
    }

    #[test]
    fn a_background_branch_create_checks_out_in_its_own_session() {
        let mut app = two_session_app();
        app.sessions[1].pending_checkout = Some("topic".to_string());
        app.sessions[1].state.loading = true;

        let _ = app.update(Message::BranchFinished(app.key_of(SECOND), Ok(())));

        assert!(app.sessions[0].selection.is_none());
        assert!(!app.sessions[0].state.loading);
        assert!(app.sessions[1].pending_checkout.is_none());
        assert!(app.sessions[1].state.loading);
        assert_eq!(
            app.sessions[1].selection,
            Some(Selection::Branch {
                name: "topic".to_string(),
                current: false,
            })
        );
    }

    #[test]
    fn a_pending_checkout_belongs_to_the_session_that_started_it() {
        let mut app = two_session_app();
        app.sessions[1].pending_checkout = Some("topic".to_string());
        app.sessions[1].state.loading = true;

        // A different session finishing a branch job must not consume session 1's pending.
        let _ = app.update(Message::BranchFinished(app.key_of(FIRST), Ok(())));

        assert_eq!(app.sessions[1].pending_checkout.as_deref(), Some("topic"));
        assert!(app.sessions[1].selection.is_none());
    }

    #[test]
    fn an_unknown_path_branch_finish_does_nothing() {
        for result in [Ok(()), Err(DomainError::Unknown("boom".to_string()))] {
            let mut app = two_session_app();
            app.sessions[0].pending_checkout = Some("topic".to_string());
            app.sessions[0].state.loading = true;

            let _ = app.update(Message::BranchFinished(app.key_of(r"D:\gone"), result));

            assert_eq!(app.sessions[0].pending_checkout.as_deref(), Some("topic"));
            assert!(app.sessions[0].state.loading);
            assert!(app.sessions[0].selection.is_none());
            assert!(!app.sessions[1].state.loading);
            assert_eq!(app.error, None);
        }
    }

    #[test]
    fn a_background_history_finish_reloads_its_own_session() {
        let mut app = two_session_app();
        app.sessions[1].state.loading = true;

        let _ = app.update(Message::HistoryFinished(app.key_of(SECOND), Ok(())));

        assert!(!app.sessions[0].state.loading);
        assert!(app.sessions[1].state.loading);
    }

    #[test]
    fn an_unknown_path_history_finish_does_nothing() {
        for result in [Ok(()), Err(DomainError::Unknown("boom".to_string()))] {
            let mut app = two_session_app();
            app.sessions[0].state.loading = true;

            let _ = app.update(Message::HistoryFinished(app.key_of(r"D:\gone"), result));

            assert!(app.sessions[0].state.loading);
            assert!(!app.sessions[1].state.loading);
            assert_eq!(app.error, None);
        }
    }

    #[test]
    fn a_suggested_subject_lands_on_the_session_that_asked() {
        let mut app = two_session_app();
        app.agent_busy = true;
        app.sessions[0].commit_message = "mine".to_string();

        let _ = app.update(Message::CommitSuggested(
            app.key_of(SECOND),
            crate::CommitSuggestion {
                message: Ok("add the thing".to_string()),
                note: None,
                exchange: crate::ProviderExchange::kilo("add the thing"),
            },
        ));

        assert!(!app.agent_busy);
        assert_eq!(app.sessions[0].commit_message, "mine");
        assert_eq!(app.sessions[1].commit_message, "add the thing");
    }

    #[test]
    fn a_suggested_subject_for_an_unknown_path_is_dropped() {
        let mut app = two_session_app();
        app.agent_busy = true;
        app.sessions[0].commit_message = "mine".to_string();

        let _ = app.update(Message::CommitSuggested(
            app.key_of(r"D:\gone"),
            crate::CommitSuggestion {
                message: Ok("add the thing".to_string()),
                note: None,
                exchange: crate::ProviderExchange::kilo("add the thing"),
            },
        ));

        assert!(!app.agent_busy);
        assert_eq!(app.sessions[0].commit_message, "mine");
        assert_eq!(app.sessions[1].commit_message, "");
    }

    #[test]
    fn activating_another_tab_leaves_the_first_session_untouched() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.commits = vec![commit("aaaaaaa1")];
        app.session_mut().commit_message = "draft".to_string();
        app.session_mut().selection = Some(Selection::Commit {
            id: "aaaaaaa1".to_string(),
        });
        app.sessions.push(WorktreeSession::new(
            r"D:\second".to_string(),
            std::sync::Arc::new(FakeGitRepository::ok()),
            AppSettings::default(),
        ));

        app.activate(1);

        assert_eq!(app.active, 1);
        // The first session keeps its history; activating never reloaded it.
        assert_eq!(app.sessions[0].state.commits.len(), 1);
        assert!(!app.sessions[0].state.loading);
        // Default Full retention keeps message, marks and selection: coming back finds it.
        assert_eq!(app.sessions[0].commit_message, "draft");
        assert_eq!(app.sessions[0].selection, Some(Selection::Commit { id: "aaaaaaa1".to_string() }));
        // The newly active session was not sent a load job.
        assert!(!app.sessions[1].state.loading);
    }

    #[test]
    fn path_only_retention_clears_the_leaving_session_message() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.settings.worktree_tab_retention = WorktreeTabRetention::PathOnly;
        app.session_mut().commit_message = "draft".to_string();
        app.sessions.push(WorktreeSession::new(
            r"D:\second".to_string(),
            std::sync::Arc::new(FakeGitRepository::ok()),
            AppSettings::default(),
        ));

        app.activate(1);

        assert!(app.sessions[0].commit_message.is_empty());
    }

    pub(crate) const THIRD: &str = r"D:\third";

    pub(crate) fn linked(path: &str, branch: &str, is_main: bool) -> Worktree {
        Worktree {
            path: path.to_string(),
            branch: branch.to_string(),
            is_main,
            locked: None,
        }
    }

    /// `two_session_app` plus a catalogue where `FIRST` is main and `THIRD` has no tab.
    pub(crate) fn catalogued_app() -> GitApp {
        let mut app = two_session_app();
        app.worktree_catalogue = vec![
            linked(FIRST, "main", true),
            linked(SECOND, "feature", false),
            linked(THIRD, "other", false),
        ];
        app
    }

    pub(crate) fn push_session(app: &mut GitApp, path: &str) {
        app.sessions.push(WorktreeSession::new(
            path.to_string(),
            std::sync::Arc::new(FakeGitRepository::ok()),
            AppSettings::default(),
        ));
    }

    /// A repository opened from `FIRST` whose settings remember `tabs` with `active` in front.
    pub(crate) fn app_remembering(tabs: &[&str], active: &str) -> GitApp {
        let mut settings = AppSettings::default();
        let tabs: Vec<String> = tabs.iter().map(|tab| tab.to_string()).collect();
        settings.remember_tabs(FIRST, &tabs, active);
        GitApp::with_repo_opener(
            std::sync::Arc::new(FakeGitRepository::ok()),
            Some(FIRST.to_string()),
            unavailable_opener(),
            unavailable_opener(),
            unavailable_initialiser(),
            unavailable_cloner(),
            settings,
            ignore_settings(),
        )
    }

    pub(crate) fn land(app: &mut GitApp, path: &str) {
        let _ = app.update(Message::WorktreeOpened(
            path.to_string(),
            Ok(OpenedRepository(std::sync::Arc::new(populated_repo()))),
        ));
    }

    pub(crate) fn all_three() -> Vec<Worktree> {
        vec![linked(FIRST, "main", true), linked(SECOND, "feature", false), linked(THIRD, "other", false)]
    }

    #[test]
    fn the_tabs_open_at_the_last_launch_are_put_back_with_the_same_one_in_front() {
        let mut app = app_remembering(&[FIRST, SECOND, THIRD], SECOND);

        // Nothing is reopened until git has listed the worktrees.
        assert_eq!(app.tab_restore, TabRestore::Waiting);
        load_catalogue_list(&mut app, all_three());
        assert_eq!(app.worktree_opening.as_deref(), Some(SECOND), "one at a time, in tab order");
        assert_eq!(app.busy_label().as_deref(), Some("Restoring worktree tabs: second (1 more)…"));

        land(&mut app, SECOND);
        assert_eq!(app.active, 0, "a tab being put back loads behind the one on screen");
        assert_eq!(app.worktree_opening.as_deref(), Some(THIRD));
        land(&mut app, THIRD);

        let open: Vec<&str> = app.sessions.iter().map(|session| session.path.as_str()).collect();
        assert_eq!(open, vec![FIRST, SECOND, THIRD]);
        assert_eq!(app.sessions[app.active].path, SECOND, "the remembered tab is in front");
        assert_eq!(app.tab_restore, TabRestore::Done);
    }

    #[test]
    fn a_worktree_removed_since_the_last_launch_is_left_out_without_an_error() {
        let mut app = app_remembering(&[FIRST, SECOND, THIRD], THIRD);

        load_catalogue_list(&mut app, vec![linked(FIRST, "main", true), linked(SECOND, "feature", false)]);
        land(&mut app, SECOND);

        assert_eq!(app.sessions.len(), 2);
        assert_eq!(app.tab_restore, TabRestore::Done);
        assert!(app.error.is_none());
        assert_eq!(app.active, 0, "the remembered front tab is gone: the one on screen stays");
    }

    #[test]
    fn a_half_restored_window_never_overwrites_what_was_remembered() {
        let mut app = app_remembering(&[FIRST, SECOND, THIRD], THIRD);
        let remembered = app.settings.tabs_of(FIRST).cloned();

        // Messages arrive while the tabs are still being put back.
        let _ = app.update(Message::ToggleTabPicker);
        load_catalogue_list(&mut app, all_three());
        land(&mut app, SECOND);
        assert_eq!(app.settings.tabs_of(FIRST).cloned(), remembered);

        // A failed worktree list leaves the restore waiting rather than giving up.
        let mut waiting = app_remembering(&[FIRST, SECOND], SECOND);
        let key = waiting.active_key();
        let _ = waiting.update(Message::WorktreesLoaded(key, Err(DomainError::Unknown("offline".into()))));
        assert_eq!(waiting.tab_restore, TabRestore::Waiting);
        assert_eq!(waiting.settings.tabs_of(FIRST).map(|known| known.tabs.len()), Some(2));
    }

    #[test]
    fn opening_closing_and_switching_tabs_is_remembered() {
        let mut app = app_remembering(&[FIRST], FIRST);
        load_catalogue_list(&mut app, all_three());
        assert_eq!(app.tab_restore, TabRestore::Done);

        let _ = app.update(Message::OpenWorktree(SECOND.to_string()));
        land(&mut app, SECOND);
        let known = app.settings.tabs_of(FIRST).expect("remembered");
        assert_eq!(known.tabs, vec![FIRST, SECOND]);
        assert_eq!(known.active, SECOND);

        let _ = app.update(Message::SelectWorktreeTab(0));
        assert_eq!(app.settings.tabs_of(FIRST).expect("remembered").active, FIRST);

        let _ = app.update(Message::CloseWorktreeTab(1));
        assert_eq!(app.settings.tabs_of(FIRST).expect("remembered").tabs, vec![FIRST]);
    }

    /// `app_remembering` with SECOND and THIRD put back, THIRD in front.
    fn restored_with_third_in_front() -> GitApp {
        let mut app = app_remembering(&[FIRST, SECOND, THIRD], THIRD);
        load_catalogue_list(&mut app, all_three());
        land(&mut app, SECOND);
        land(&mut app, THIRD);
        app
    }

    #[test]
    fn only_the_remembered_front_tab_loads_while_tabs_are_put_back() {
        let app = restored_with_third_in_front();

        assert_eq!(app.sessions[app.active].path, THIRD);
        let second = &app.sessions[1];
        assert!(second.load_on_show, "a tab behind the front one waits to be shown");
        assert!(!second.state.loading, "and reads nothing meanwhile");
        assert!(!app.sessions[2].load_on_show, "the front tab loads at once");
    }

    /// `app_remembering` once the window has asked for its first load.
    fn launched_remembering(tabs: &[&str], active: &str) -> GitApp {
        let mut app = app_remembering(tabs, active);
        let _ = app.update(Message::LaunchLoad);
        app
    }

    #[test]
    fn a_launch_with_a_linked_worktree_in_front_reads_only_that_tab() {
        let mut app = launched_remembering(&[FIRST, SECOND, THIRD], THIRD);
        assert!(!app.sessions[0].state.loading, "the main tab is on screen, but it will not be in front");
        assert_eq!(app.holding_label().as_deref(), Some("Restoring worktree tabs…"), "covered while the list is read");

        load_catalogue_list(&mut app, all_three());
        land(&mut app, SECOND);
        land(&mut app, THIRD);

        assert_eq!(app.sessions[app.active].path, THIRD);
        for behind in &app.sessions[..2] {
            assert!(behind.load_on_show && !behind.state.loading, "{} waits to be shown", behind.path);
        }
        assert!(app.sessions[2].state.loading, "the front tab loads as it lands");
        assert!(app.holding_label().is_some(), "so the cover never lifts before its graph is here");

        let _ = app.update(Message::SelectWorktreeTab(0));
        assert!(app.sessions[0].state.loading, "the main tab loads when it is first shown");
    }

    #[test]
    fn a_launch_with_the_main_tab_in_front_loads_it_at_once() {
        for app in [
            launched_remembering(&[FIRST, SECOND], FIRST),
            launched_remembering(&[FIRST], FIRST),
            // In front of tabs it is not one of: it would never be opened, so nothing waits for it.
            launched_remembering(&[FIRST, SECOND], THIRD),
        ] {
            assert!(app.sessions[0].state.loading);
        }
    }

    #[test]
    fn a_launch_whose_front_worktree_is_gone_loads_the_main_tab() {
        let mut app = launched_remembering(&[FIRST, THIRD], THIRD);

        load_catalogue_list(&mut app, vec![linked(FIRST, "main", true), linked(SECOND, "feature", false)]);

        assert_eq!(app.active, 0);
        assert!(app.sessions[0].state.loading, "it is the tab in front after all");
    }

    #[test]
    fn a_launch_whose_front_worktree_fails_to_open_loads_the_main_tab() {
        let mut app = launched_remembering(&[FIRST, THIRD], THIRD);
        load_catalogue_list(&mut app, all_three());
        assert!(!app.sessions[0].state.loading);

        let _ = app.update(Message::WorktreeOpened(THIRD.to_string(), Err(DomainError::Unknown("locked".into()))));

        assert_eq!(app.active, 0);
        assert!(app.sessions[0].state.loading);
        assert_eq!(app.error.as_deref(), Some("locked"), "and the reason stays on the error line");
    }

    #[test]
    fn a_launch_whose_worktree_list_fails_loads_the_main_tab() {
        let mut app = launched_remembering(&[FIRST, THIRD], THIRD);
        let key = app.active_key();

        let _ = app.update(Message::WorktreesLoaded(key, Err(DomainError::Unknown("offline".into()))));

        assert!(app.sessions[0].state.loading, "nothing else is coming to the front");
        assert_eq!(app.tab_restore, TabRestore::Waiting, "a later list still puts the tabs back");
    }

    #[test]
    fn a_refresh_after_a_launch_reads_the_tab_in_front() {
        let mut app = launched_remembering(&[FIRST, THIRD], THIRD);
        load_catalogue_list(&mut app, all_three());
        land(&mut app, THIRD);
        let key = app.sessions[1].key();
        let _ = app.update(Message::RepositoryLoaded(key, graph_part()));
        assert!(!app.sessions[1].state.loading, "its first load has ended");

        let _ = app.update(Message::RefreshRepository);

        assert!(app.sessions[1].state.loading);
        assert!(!app.sessions[0].state.loading, "and the main tab still waits");
    }

    #[test]
    fn a_tab_put_back_behind_loads_when_first_shown() {
        let mut app = restored_with_third_in_front();

        let _ = app.update(Message::SelectWorktreeTab(1));

        let second = &app.sessions[1];
        assert!(!second.load_on_show);
        assert!(second.state.loading, "showing it starts its load");
        assert!(app.holding_label().is_some(), "and the cover holds until its graph lands");
    }

    #[test]
    fn inspecting_a_tab_not_loaded_yet_loads_it_and_waits_for_its_status() {
        let mut app = restored_with_third_in_front();
        let front = app.active;
        assert!(app.worktree_status_unread(SECOND), "nothing is known about it yet");

        let _ = app.update(Message::InspectWorktree(SECOND.to_string()));
        assert!(app.sessions[1].state.loading, "an inspected tab is shown, so it loads");
        assert_eq!(app.active, front, "inspection never brings it forward");

        let key = app.sessions[1].key();
        let generation = app.sessions[1].load_generation;
        let _ = app.update(Message::RepositoryLoaded(key.clone(), graph_part()));
        assert!(app.worktree_status_unread(SECOND), "its graph is here, its status is not");

        let _ = app.update(Message::RepositoryDetailsLoaded(
            key,
            generation,
            LoadPart::Changes,
            vec![ViewEvent::StatusUpdated(clean_status(Some("cccc")))],
        ));
        assert!(!app.worktree_status_unread(SECOND));
        assert_eq!(app.inspected_path(), Some(SECOND), "still inspected once it is known");
        assert_eq!(
            app.session().selection,
            Some(Selection::Commit { id: "cccc".into() }),
            "a clean tab shows its tip, as a probed worktree does"
        );
    }

    #[test]
    fn the_other_tabs_of_a_repository_taken_back_reload_when_shown() {
        const A: &str = r"D:\Repos\A";
        const B: &str = r"D:\Repos\B";
        let mut app = GitApp::with_repo(Arc::new(populated_repo()));
        let _ = app.update(Message::RepositoryOpened(A.to_string(), Ok(opened(Arc::new(populated_repo())))));
        push_session(&mut app, SECOND);
        let _ = app.update(Message::RepositoryOpened(B.to_string(), Ok(opened(Arc::new(populated_repo())))));

        let _ = app.update(Message::RepositoryOpened(A.to_string(), Ok(opened(Arc::new(populated_repo())))));

        assert_eq!(app.sessions.len(), 2);
        assert!(app.sessions[1].load_on_show, "not read until it is shown");
        assert!(!app.sessions[1].state.loading);
        let _ = app.update(Message::SelectWorktreeTab(1));
        assert!(app.sessions[1].state.loading);
    }

    #[test]
    fn the_busy_label_names_the_work_and_is_absent_when_idle() {
        let mut app = two_session_app();
        assert_eq!(app.busy_label(), None);
        assert_eq!(app.activity_label(), "Ready");

        app.sessions[1].state.loading = true;
        assert_eq!(app.busy_label().as_deref(), Some("Loading second in the background…"));
        app.sessions[0].state.loading = true;
        assert_eq!(app.busy_label().as_deref(), Some("Loading first…"));
        app.sessions[0].state.loading = false;
        app.sessions[1].state.loading = false;

        app.sessions[0].history_more_pending = true;
        assert_eq!(app.busy_label().as_deref(), Some("Reading history: 0 commits so far…"));
        app.sessions[0].history_more_pending = false;

        let _ = app.update(Message::OpenWorktree(THIRD.to_string()));
        assert_eq!(app.busy_label().as_deref(), Some("Opening worktree third…"));
        assert!(app.activity_busy());
    }

    #[test]
    fn dragging_the_history_scrollbar_moves_the_window_that_is_drawn() {
        let mut app = two_session_app();

        let _ = app.update(Message::HistoryScrollTo { offset: 40_000.0, end: false, height: 600.0, content: 90_000.0 });

        assert_eq!(app.history_scroll, 40_000.0);
        assert_eq!(app.history_viewport, 600.0);
        assert_eq!(app.sessions[0].history_offset, 40_000.0);
    }

    #[test]
    fn the_window_is_held_for_the_tab_in_front_and_never_for_a_background_one() {
        let mut app = two_session_app();
        assert_eq!(app.holding_label(), None);

        app.sessions[1].state.loading = true;
        let _ = app.update(Message::ActivityTick);
        assert_eq!(app.holding_label(), None, "a background tab loading leaves the window free");
        assert!(app.held_since.is_none());

        app.sessions[0].history_more_pending = true;
        assert_eq!(app.holding_label(), None, "older history streaming in leaves the window free");

        app.sessions[0].state.loading = true;
        let _ = app.update(Message::ActivityTick);
        assert_eq!(app.holding_label().as_deref(), Some("Loading first…"));
        assert!(app.loading_card().is_none(), "work that has only just begun shows no card");

        app.held_since = Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
        assert_eq!(app.loading_card(), Some(("Loading first…".to_string(), 2)));

        app.sessions[0].state.loading = false;
        let _ = app.update(Message::ActivityTick);
        assert!(app.held_since.is_none() && app.loading_card().is_none());
    }

    fn app_with_a_diff() -> GitApp {
        use core_domain::{DiffLine, DiffLineKind, Hunk, Patch};
        let line = |kind, text: &str| DiffLine::new(kind, text);
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.diff_split = true;
        app.session_mut().patches = vec![Patch {
            path: "a.rs".into(),
            hunks: vec![Hunk {
                header: "@@ -1,3 +1,3 @@".into(),
                lines: vec![
                    line(DiffLineKind::Context, "fn main() {"),
                    line(DiffLineKind::Removed, "    old_call();"),
                    line(DiffLineKind::Added, "    new_call(1);"),
                    line(DiffLineKind::Context, "}"),
                ],
            }],
            binary: false,
            kind: core_domain::ChangeKind::Modified,
            old_path: None,
        }];
        app
    }

    #[test]
    fn the_diff_takes_a_selection_like_a_read_only_editor() {
        use crate::diff_select::{DiffKey, Grain, Motion, Pane, Pos, Surface};
        let mut app = app_with_a_diff();
        let layout = app.diff_layout(Surface::Pane);
        let first = layout
            .lines
            .iter()
            .position(|line| crate::diff_select::line_text(line, Pane::Right).is_some())
            .expect("a text line");

        // Keys do nothing until the diff has been clicked.
        let _ = app.update(Message::DiffKey(DiffKey::SelectAll));
        assert!(app.session().diff_selection.is_none());

        let _ = app.update(Message::DiffPress { surface: Surface::Pane, pane: Pane::Right, pos: Pos { line: first, col: 3 }, grain: Grain::Caret, visible: 40 });
        assert_eq!(app.diff_focus, Some(Surface::Pane));
        let _ = app.update(Message::DiffDrag { surface: Surface::Pane, pos: Pos { line: first + 1, col: 99 }, y: 30.0 });
        let held = app.session().diff_selection.expect("selected");
        assert_eq!(crate::diff_select::selected_text(&layout, &held), "main() {
    new_call(1);");

        let _ = app.update(Message::DiffKey(DiffKey::SelectAll));
        let all = app.session().diff_selection.expect("selected");
        assert_eq!(crate::diff_select::selected_text(&layout, &all), "fn main() {
    new_call(1);
}");

        let _ = app.update(Message::DiffKey(DiffKey::Move(Motion::Top, false)));
        assert!(app.session().diff_selection.expect("caret").is_caret());

        // A press elsewhere gives up the caret; the keys go quiet again.
        let _ = app.update(Message::DiffBlur(Surface::Pane));
        let before = app.session().diff_selection;
        let _ = app.update(Message::DiffKey(DiffKey::Move(Motion::Bottom, true)));
        assert_eq!(app.session().diff_selection, before);
    }

    #[test]
    fn the_compare_window_keeps_its_own_selection_and_takes_the_keys_while_open() {
        use crate::diff_select::{DiffKey, Grain, Pane, Pos, Surface};
        let mut app = app_with_a_diff();
        let _ = app.update(Message::DiffPress { surface: Surface::Pane, pane: Pane::Left, pos: Pos { line: 2, col: 0 }, grain: Grain::Line, visible: 40 });
        let pane_selection = app.session().diff_selection;
        assert!(pane_selection.is_some());

        let _ = app.update(Message::OpenCompare { path: Some("a.rs".into()), against: None });
        assert_eq!(app.diff_focus, None, "the pane underneath no longer takes keys");
        let patch = app.session().patches[0].clone();
        let generation = app.compare.as_ref().expect("open").generation;
        let _ = app.update(Message::CompareLoaded { generation, result: Ok(patch) });

        let layout = app.diff_layout(Surface::Compare);
        let line = layout
            .lines
            .iter()
            .position(|line| crate::diff_select::line_text(line, Pane::Right).is_some())
            .expect("a text line");
        let _ = app.update(Message::DiffPress { surface: Surface::Compare, pane: Pane::Right, pos: Pos { line, col: 0 }, grain: Grain::Caret, visible: 40 });
        let _ = app.update(Message::DiffKey(DiffKey::SelectAll));

        let held = app.compare.as_ref().and_then(|compare| compare.selection).expect("selected");
        assert_eq!(crate::diff_select::selected_text(&layout, &held), "fn main() {\n    new_call(1);\n}");
        assert_eq!(app.session().diff_selection, pane_selection, "the pane keeps its own");

        let _ = app.update(Message::CloseCompare);
        assert_eq!(app.diff_focus, None);
    }

    #[test]
    fn find_selects_each_match_in_turn_and_escape_closes_the_bar() {
        use crate::diff_select::{DiffKey, Grain, Pane, Pos, Surface};
        let mut app = app_with_a_diff();
        let layout = app.diff_layout(Surface::Pane);
        let first = layout
            .lines
            .iter()
            .position(|line| crate::diff_select::line_text(line, Pane::Right).is_some())
            .expect("a text line");
        let _ = app.update(Message::DiffPress { surface: Surface::Pane, pane: Pane::Right, pos: Pos { line: first, col: 0 }, grain: Grain::Caret, visible: 40 });
        let _ = app.update(Message::DiffKey(DiffKey::Find));
        assert!(app.diff_find.is_some());
        assert_eq!(app.diff_focus, None, "typing in the field never moves the diff's caret");

        let _ = app.update(Message::DiffFindChanged("N".into()));
        let shown = |app: &GitApp| {
            let held = app.session().diff_selection.expect("a match is selected");
            crate::diff_select::selected_text(&app.diff_layout(Surface::Pane), &held)
        };
        assert_eq!(shown(&app), "n", "fn main(): the first n after the caret");
        let find = app.diff_find.clone().expect("open");
        assert_eq!((find.at, find.count), (Some(1), 3), "the n of fn, main and new");

        let _ = app.update(Message::DiffFindChanged("new_".into()));
        assert_eq!(shown(&app), "new_");
        let _ = app.update(Message::DiffFindStep(true));
        assert_eq!(app.diff_find.as_ref().and_then(|find| find.at), Some(1), "one match: it wraps to itself");

        let _ = app.update(Message::DiffFindChanged("nothing like it".into()));
        assert_eq!(app.diff_find.as_ref().map(|find| (find.at, find.count)), Some((None, 0)));
        assert_eq!(shown(&app), "new_", "no match: the last one stays selected");

        let _ = app.update(Message::Escape);
        assert!(app.diff_find.is_none());
        assert_eq!(app.diff_focus, Some(Surface::Pane), "back to the diff");
    }

    #[test]
    fn a_drag_held_at_the_bottom_edge_keeps_scrolling_until_the_button_is_released() {
        use crate::diff_select::{Grain, Pane, Pos, Surface};
        let mut app = app_with_a_diff();
        app.diff_viewport = 60.0;
        let layout = app.diff_layout(Surface::Pane);
        let first = layout
            .lines
            .iter()
            .position(|line| crate::diff_select::line_text(line, Pane::Right).is_some())
            .expect("a text line");
        let _ = app.update(Message::DiffPress { surface: Surface::Pane, pane: Pane::Right, pos: Pos { line: first, col: 0 }, grain: Grain::Caret, visible: 40 });

        let _ = app.update(Message::DiffDrag { surface: Surface::Pane, pos: Pos { line: first, col: 2 }, y: 30.0 });
        assert_eq!(app.diff_autoscroll, None, "inside the list: no scrolling");
        let _ = app.update(Message::DiffDrag { surface: Surface::Pane, pos: Pos { line: first, col: 2 }, y: 58.0 });
        assert_eq!(app.diff_autoscroll, Some((Surface::Pane, true)));

        let _ = app.update(Message::DiffAutoscroll);
        let caret = app.session().diff_selection.expect("selected").caret;
        assert_eq!(caret.line, first + 1, "one line further, into the selection");
        let _ = app.update(Message::DiffAutoscroll);
        let _ = app.update(Message::DiffAutoscroll);
        assert_eq!(app.diff_autoscroll, None, "the last line: it stops by itself");

        let _ = app.update(Message::DiffDrag { surface: Surface::Pane, pos: Pos { line: first, col: 2 }, y: -3.0 });
        assert_eq!(app.diff_autoscroll, Some((Surface::Pane, false)));
        let _ = app.update(Message::PointerReleased);
        assert_eq!(app.diff_autoscroll, None);
    }

    #[test]
    fn the_text_scrolls_sideways_to_keep_the_caret_in_view() {
        use crate::diff_select::{DiffKey, Grain, Motion, Pane, Pos, Surface};
        let mut app = app_with_a_diff();
        let layout = app.diff_layout(Surface::Pane);
        let line = layout
            .lines
            .iter()
            .position(|line| crate::diff_select::line_text(line, Pane::Right).as_deref() == Some("    new_call(1);"))
            .expect("the changed line");
        // A column only ten characters wide.
        let _ = app.update(Message::DiffPress { surface: Surface::Pane, pane: Pane::Right, pos: Pos { line, col: 0 }, grain: Grain::Caret, visible: 10 });
        let _ = app.update(Message::DiffKey(DiffKey::Move(Motion::End, false)));
        assert_eq!(app.session().diff_columns.first, 11, "the end of a 16-character line, four short of the edge");
        let _ = app.update(Message::DiffKey(DiffKey::Move(Motion::Home, false)));
        assert_eq!(app.session().diff_columns.first, 0);

        let _ = app.update(Message::DiffScrollX { surface: Surface::Pane, by: 600 });
        assert_eq!(app.session().diff_columns.first, 6, "no further than the longest line's end");

        // The bar under the diff says where to, and how many characters fit, which a diff
        // never clicked does not know yet.
        let _ = app.update(Message::DiffScrollXTo { surface: Surface::Pane, first: 3, visible: 12 });
        assert_eq!(app.session().diff_columns, crate::diff_select::Columns { first: 3, visible: 12 });
        let _ = app.update(Message::DiffScrollXTo { surface: Surface::Pane, first: 900, visible: 12 });
        assert_eq!(app.session().diff_columns.first, 4, "no further than the longest line's end");
    }

    #[test]
    fn zooming_a_diff_is_its_own_and_leaves_the_code_size_of_the_settings() {
        use crate::diff_select::Surface;
        let mut app = app_with_a_diff();
        let settings = app.settings.clone();
        let shared = crate::appearance::FontRole::Code.size(&app.settings);
        let zoom = |app: &mut GitApp, by| {
            let _ = app.update(Message::DiffZoom { surface: Surface::Pane, by });
        };

        zoom(&mut app, 1);
        assert_eq!(app.settings, settings, "the setting is one size for every diff");
        assert!(app.diff_code_size(Surface::Pane) > shared);
        assert_eq!(app.diff_code_size(Surface::Compare), shared, "Compare keeps its own zoom");
        let zoomed = app.diff_code_size(Surface::Pane);

        // Another file on show starts at the shared size; the first keeps its zoom for when it is back.
        let first = app.session().focused_diff_path.clone();
        app.session_mut().focused_diff_path = Some("another/file.rs".to_string());
        assert_eq!(app.diff_code_size(Surface::Pane), shared);
        app.session_mut().focused_diff_path = first;
        assert_eq!(app.diff_code_size(Surface::Pane), zoomed);

        // A new code size in Settings rescales it and keeps its zoom.
        let _ = app.update(Message::FontSizeChosen { role: crate::appearance::FontRole::Code, size: Some(14) });
        assert!(app.diff_code_size(Surface::Pane) > 14.0);
        assert_eq!(app.diff_code_size(Surface::Compare), 14.0);

        zoom(&mut app, -1);
        assert_eq!(app.diff_code_size(Surface::Pane), 14.0, "back at no zoom");
        for _ in 0..60 {
            zoom(&mut app, 1);
        }
        assert_eq!(app.diff_code_size(Surface::Pane), f32::from(AppSettings::MAX_UI_SIZE), "no larger than any text may be");
        for _ in 0..120 {
            zoom(&mut app, -1);
        }
        assert_eq!(app.diff_code_size(Surface::Pane), f32::from(AppSettings::MIN_UI_SIZE));
        assert_eq!(app.settings.code_size, Some(14));
        let smallest = app.diff_zooms.clone();
        zoom(&mut app, -1);
        assert_eq!(app.diff_zooms, smallest, "a step that shows nothing is not kept");
    }

    #[test]
    fn a_new_diff_drops_the_old_selection() {
        use crate::diff_select::{Grain, Pane, Pos, Surface};
        let mut app = app_with_a_diff();
        let _ = app.update(Message::DiffPress { surface: Surface::Pane, pane: Pane::Left, pos: Pos { line: 2, col: 0 }, grain: Grain::Line, visible: 40 });
        assert!(app.session().diff_selection.is_some());

        let key = app.active_key();
        let generation = app.session().patch_generation;
        let _ = app.update(Message::PatchLoaded { session: key, generation, result: Ok(vec![]) });

        assert!(app.session().diff_selection.is_none());
    }

    #[test]
    fn closing_the_last_tab_is_refused() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));

        let _ = app.update(Message::CloseWorktreeTab(0));

        assert_eq!(app.sessions.len(), 1);
    }

    #[test]
    fn closing_a_tab_with_a_job_running_is_refused() {
        let mut app = two_session_app();
        app.sessions[1].state.loading = true;

        let _ = app.update(Message::CloseWorktreeTab(1));

        assert_eq!(app.sessions.len(), 2);
    }

    #[test]
    fn closing_a_background_tab_keeps_the_active_one_focused() {
        let mut app = two_session_app();
        push_session(&mut app, THIRD);
        app.activate(2);

        let _ = app.update(Message::CloseWorktreeTab(0));

        assert_eq!(app.sessions.len(), 2);
        assert_eq!(app.active, 1);
        assert_eq!(app.active_path(), THIRD);
    }

    #[test]
    fn closing_the_active_tab_prefers_the_main_worktrees_tab() {
        let mut app = catalogued_app();
        push_session(&mut app, THIRD);
        app.activate(2);

        let _ = app.update(Message::CloseWorktreeTab(2));

        assert_eq!(app.active_path(), FIRST);
    }

    #[test]
    fn closing_the_active_tab_without_main_open_takes_its_neighbour() {
        let mut app = two_session_app();
        push_session(&mut app, THIRD);
        app.worktree_catalogue = vec![linked(r"D:\elsewhere", "main", true)];
        app.activate(1);

        let _ = app.update(Message::CloseWorktreeTab(1));

        assert_eq!(app.active_path(), THIRD);
    }

    #[test]
    fn closing_a_tab_leaves_the_worktree_in_the_catalogue() {
        let mut app = catalogued_app();

        let _ = app.update(Message::CloseWorktreeTab(1));

        assert_eq!(app.sessions.len(), 1);
        assert_eq!(app.worktree_catalogue.len(), 3);
    }

    #[test]
    fn opening_an_open_worktree_focuses_its_tab_without_a_new_session() {
        let mut app = catalogued_app();

        // Git prints forward slashes; the tab still matches.
        let _ = app.update(Message::OpenWorktree("D:/second/".to_string()));

        assert_eq!(app.sessions.len(), 2);
        assert_eq!(app.active, 1);
        assert!(app.worktree_opening.is_none());
    }

    #[test]
    fn opening_a_second_worktree_adds_a_session_and_leaves_the_first_alone() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.sessions[0].path = FIRST.to_string();
        app.session_mut().state.commits = vec![commit("aaaaaaa1")];

        let _ = app.update(Message::OpenWorktree(SECOND.to_string()));
        assert_eq!(app.worktree_opening.as_deref(), Some(SECOND));
        let _ = app.update(Message::WorktreeOpened(
            SECOND.to_string(),
            Ok(OpenedRepository(std::sync::Arc::new(populated_repo()))),
        ));

        assert_eq!(app.sessions.len(), 2);
        assert_eq!(app.active, 1);
        assert!(app.worktree_opening.is_none());
        // The first tab keeps its history and was sent no load.
        assert_eq!(app.sessions[0].state.commits.len(), 1);
        assert!(!app.sessions[0].state.loading);
    }

    #[test]
    fn a_failed_worktree_open_shows_why_and_adds_no_session() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::OpenWorktree(SECOND.to_string()));

        let _ = app.update(Message::WorktreeOpened(
            SECOND.to_string(),
            Err(DomainError::Unknown("no such folder".to_string())),
        ));

        assert_eq!(app.sessions.len(), 1);
        assert!(app.error.is_some());
        assert!(app.worktree_opening.is_none());
    }

    #[test]
    fn an_open_that_was_never_asked_for_is_dropped() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));

        let _ = app.update(Message::WorktreeOpened(
            SECOND.to_string(),
            Ok(OpenedRepository(std::sync::Arc::new(populated_repo()))),
        ));

        assert_eq!(app.sessions.len(), 1);
    }

    #[test]
    fn an_empty_path_open_failure_releases_the_open_lock() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::OpenWorktree(SECOND.to_string()));
        assert_eq!(app.worktree_opening.as_deref(), Some(SECOND));

        // The interrupted-thread shape: no path echoed back.
        let _ = app.update(Message::WorktreeOpened(
            String::new(),
            Err(DomainError::Unknown(
                "repository open was interrupted".to_string(),
            )),
        ));

        assert!(app.worktree_opening.is_none());
        assert_eq!(app.sessions.len(), 1);
        assert!(app.error.is_some());

        // A later open is accepted rather than silently dropped.
        let _ = app.update(Message::OpenWorktree(THIRD.to_string()));
        assert_eq!(app.worktree_opening.as_deref(), Some(THIRD));
    }

    #[test]
    fn asking_to_create_or_remove_clears_a_stale_error() {
        let mut app = catalogued_app();
        app.error = Some("stale".to_string());
        let _ = app.update(Message::AskCreateWorktree);
        assert!(app.worktree_prompt.is_some());
        assert_eq!(app.error, None);

        app.error = Some("stale".to_string());
        let _ = app.update(Message::AskRemoveWorktree {
            path: THIRD.to_string(),
        });
        assert!(matches!(
            app.worktree_prompt,
            Some(WorktreePrompt::Remove(_))
        ));
        assert_eq!(app.error, None);
    }

    #[test]
    fn a_worktree_opens_through_the_worktree_opener_and_never_remembers() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        fn counting(calls: &Arc<AtomicUsize>) -> RepositoryOpener {
            let calls = Arc::clone(calls);
            Arc::new(move |_| {
                calls.fetch_add(1, Ordering::SeqCst);
                Ok(Arc::new(FakeGitRepository::ok()) as SharedRepository)
            })
        }

        // The repository opener is the one that remembers `last_repo_path`.
        let remembered = Arc::new(AtomicUsize::new(0));
        let worktree_opened = Arc::new(AtomicUsize::new(0));
        let mut app = GitApp::with_repo_opener(
            Arc::new(FakeGitRepository::ok()),
            Some(FIRST.to_string()),
            counting(&remembered),
            counting(&worktree_opened),
            unavailable_initialiser(),
            unavailable_cloner(),
            AppSettings::default(),
            ignore_settings(),
        );

        // The job starts its thread as soon as the handler builds it, so the opener runs
        // even though the test never polls the returned task.
        let _ = app.update(Message::OpenWorktree(SECOND.to_string()));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while worktree_opened.load(Ordering::SeqCst) == 0 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let _ = app.update(Message::WorktreeOpened(
            SECOND.to_string(),
            Ok(OpenedRepository(Arc::new(FakeGitRepository::ok()))),
        ));

        assert_eq!(app.sessions.len(), 2);
        assert_eq!(worktree_opened.load(Ordering::SeqCst), 1);
        assert_eq!(remembered.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn opening_another_repository_keeps_the_worktree_opener() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let before = Arc::clone(&app.open_worktree);

        let _ = app.update(Message::RepositoryOpened(
            SECOND.to_string(),
            Ok(opened(Arc::new(FakeGitRepository::ok()))),
        ));

        assert!(Arc::ptr_eq(&before, &app.open_worktree));
    }

    #[test]
    fn a_loaded_catalogue_lands_for_a_known_session_only() {
        let mut app = two_session_app();
        let list = vec![linked(FIRST, "main", true)];

        let _ = app.update(Message::WorktreesLoaded(
            app.key_of(r"D:\gone"),
            Ok(list.clone()),
        ));
        assert!(app.worktree_catalogue.is_empty());

        let _ = app.update(Message::WorktreesLoaded(
            app.key_of(SECOND),
            Ok(list.clone()),
        ));
        assert_eq!(app.worktree_catalogue, list);
        assert_eq!(app.catalogue_error, None);
    }

    #[test]
    fn a_failed_catalogue_load_keeps_the_list_and_every_session() {
        let mut app = catalogued_app();

        let _ = app.update(Message::WorktreesLoaded(
            app.key_of(FIRST),
            Err(DomainError::Unknown("git is missing".to_string())),
        ));

        assert_eq!(app.worktree_catalogue.len(), 3);
        assert_eq!(app.sessions.len(), 2);
        assert!(app.catalogue_error.is_some());
        assert_eq!(app.error, None);
    }

    #[test]
    fn the_main_worktree_cannot_be_removed() {
        let mut app = catalogued_app();

        let _ = app.update(Message::AskRemoveWorktree {
            path: FIRST.to_string(),
        });

        assert!(app.worktree_prompt.is_none());
        assert!(app.error.is_some());
    }

    #[test]
    fn removing_asks_first_and_lists_what_would_go() {
        let mut app = catalogued_app();

        let _ = app.update(Message::AskRemoveWorktree {
            path: THIRD.to_string(),
        });

        assert_eq!(
            app.worktree_prompt,
            Some(WorktreePrompt::Remove(RemovePrompt::new(THIRD.to_string(), "other".to_string())))
        );
        let _ = app.update(Message::ConfirmRemoveWorktree);
        assert!(!app.worktree_busy, "nothing is removed before the list is read");

        let losses = core_domain::WorktreeLosses { ignored: vec![".env".into()], ..Default::default() };
        let _ = app.update(Message::WorktreeLossesRead { path: SECOND.to_string(), result: Ok(Default::default()) });
        assert!(app.removal().request().is_none(), "another worktree's list is not this one's");
        let _ = app.update(Message::WorktreeLossesRead { path: THIRD.to_string(), result: Ok(losses) });
        let _ = app.update(Message::ConfirmRemoveWorktree);
        assert!(!app.worktree_busy, "an ignored file needs the tick");
        let _ = app.update(Message::WorktreeForceToggled(true));
        let _ = app.update(Message::ConfirmRemoveWorktree);
        assert!(app.worktree_busy);
    }

    #[test]
    fn a_folder_left_behind_drops_the_tab_and_offers_to_finish() {
        let mut app = catalogued_app();
        app.activate(1);
        app.worktree_prompt = Some(WorktreePrompt::Remove(RemovePrompt::new(SECOND.to_string(), "feature".to_string())));
        app.worktree_busy = true;

        let session = app.key_of(FIRST);
        let _ = app.update(Message::WorktreeRemoved { session: session.clone(), path: SECOND.to_string(), result: Ok(RemovalOutcome::FolderLeft) });
        assert_eq!(app.sessions.len(), 1);
        assert_eq!(app.removal().check, RemovalCheck::FolderLeft);

        // Git no longer lists it, and it can still be finished.
        let _ = app.update(Message::WorktreesLoaded(session, Ok(vec![linked(FIRST, "main", true)])));
        let _ = app.update(Message::ConfirmRemoveWorktree);
        assert!(app.worktree_busy);
    }

    #[test]
    fn a_worktree_that_changed_shows_its_new_list_and_asks_again() {
        let mut app = catalogued_app();
        app.worktree_prompt = Some(WorktreePrompt::Remove(RemovePrompt::new(SECOND.to_string(), "feature".to_string())));
        app.worktree_busy = true;
        let losses = core_domain::WorktreeLosses { uncommitted: vec!["a.txt".into()], ..Default::default() };
        let _ = app.update(Message::WorktreeRemoved {
            session: app.key_of(FIRST),
            path: SECOND.to_string(),
            result: Ok(RemovalOutcome::Changed(losses.clone())),
        });
        assert_eq!(app.sessions.len(), 2);
        assert_eq!(app.removal().check, RemovalCheck::Ready(losses));
        assert!(app.removal().request().is_none());
        assert!(app.error.is_some());
    }

    #[test]
    fn the_only_open_tab_cannot_be_removed() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.sessions[0].path = SECOND.to_string();
        app.worktree_catalogue = vec![
            linked(FIRST, "main", true),
            linked(SECOND, "feature", false),
        ];

        let _ = app.update(Message::AskRemoveWorktree {
            path: SECOND.to_string(),
        });

        assert!(app.worktree_prompt.is_none());
        assert!(app.error.is_some());
    }

    #[test]
    fn confirming_a_remove_starts_a_job_once() {
        let mut app = catalogued_app();
        let _ = app.update(Message::AskRemoveWorktree {
            path: SECOND.to_string(),
        });
        let _ = app.update(Message::WorktreeLossesRead { path: SECOND.to_string(), result: Ok(Default::default()) });

        let _ = app.update(Message::ConfirmRemoveWorktree);
        assert!(app.worktree_busy);

        // A second confirm while the job runs is ignored; the prompt is still the same one.
        let _ = app.update(Message::ConfirmRemoveWorktree);
        assert!(app.worktree_busy);
        assert_eq!(app.sessions.len(), 2);
    }

    #[test]
    fn a_removed_worktree_drops_its_session_and_reselects() {
        let mut app = catalogued_app();
        app.activate(1);
        app.worktree_prompt = Some(WorktreePrompt::Remove(RemovePrompt::new(SECOND.to_string(), "feature".to_string())));
        app.worktree_busy = true;

        let _ = app.update(Message::WorktreeRemoved {
            session: app.key_of(FIRST),
            path: "D:/second".to_string(),
            result: Ok(RemovalOutcome::Removed),
        });

        assert_eq!(app.sessions.len(), 1);
        assert_eq!(app.active_path(), FIRST);
        assert!(app.worktree_prompt.is_none());
        assert!(!app.worktree_busy);
    }

    #[test]
    fn a_failed_remove_keeps_the_prompt_open_with_git_s_message() {
        let mut app = catalogued_app();
        app.worktree_prompt = Some(WorktreePrompt::Remove(RemovePrompt::new(SECOND.to_string(), "feature".to_string())));
        app.worktree_busy = true;

        let _ = app.update(Message::WorktreeRemoved {
            session: app.key_of(FIRST),
            path: SECOND.to_string(),
            result: Err(DomainError::Unknown("contains modified files".to_string())),
        });

        assert_eq!(app.sessions.len(), 2);
        assert!(app.worktree_prompt.is_some());
        assert!(app.error.is_some());
        assert!(!app.worktree_busy);
    }

    fn absolute_temp(name: &str) -> String {
        std::env::temp_dir()
            .join(name)
            .to_string_lossy()
            .into_owned()
    }

    const FRONTEND: &str = r"D:\ISL\Frontend";

    /// Every repository asked for opens as `repo`; the paths asked for are kept.
    fn opening_as(app: &mut GitApp, repo: FakeGitRepository) -> (Arc<FakeGitRepository>, Arc<std::sync::Mutex<Vec<String>>>) {
        let repo = Arc::new(repo);
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (shared, paths) = (Arc::clone(&repo), Arc::clone(&asked));
        app.open_worktree = Arc::new(move |path| {
            paths.lock().unwrap().push(path.to_string());
            Ok(Arc::clone(&shared) as SharedRepository)
        });
        (repo, asked)
    }

    fn existing(name: &str) -> core_domain::WorktreeBranch {
        core_domain::WorktreeBranch::Existing(name.to_string())
    }

    fn ask_for(app: &mut GitApp, branch: &str) {
        let _ = app.ask_create_worktree(None, None, Some(existing(branch)));
    }

    /// Answer the dialog's running reads the way the jobs would.
    fn answer_reads(app: &mut GitApp, faults: Vec<core_domain::WorktreeFault>) {
        if let Some(Read::Running(ask)) = app.create_prompt().map(|prompt| prompt.choices.clone()) {
            let _ = app.update(Message::WorktreeChoicesRead { ask, result: Ok(core_domain::WorktreeChoices::default()) });
        }
        if let Some(Read::Running(ask)) = app.create_prompt().map(|prompt| prompt.check.clone()) {
            let _ = app.update(Message::WorktreeChecked { ask, result: Some(Ok(faults)) });
        }
    }

    #[test]
    fn a_worktree_is_made_in_the_chosen_repository_though_another_is_open() {
        let mut app = catalogued_app();
        let (repo, asked) = opening_as(&mut app, FakeGitRepository::ok());
        let _ = app.update(Message::AskCreateWorktree);
        assert_eq!(app.create_prompt().unwrap().repository, FIRST);
        let _ = app.update(Message::WorktreeRepositoryPicked(FRONTEND.to_string()));
        answer_reads(&mut app, Vec::new());
        let _ = app.update(Message::ConfirmCreateWorktree);
        assert!(!app.worktree_busy, "no branch is chosen");
        let _ = app.update(Message::WorktreeBranchPicked(existing("feature/x")));
        let _ = app.update(Message::ConfirmCreateWorktree);
        assert!(!app.worktree_busy, "nothing is checked yet");
        answer_reads(&mut app, Vec::new());
        let prompt = app.create_prompt().unwrap().clone();
        let _ = app.update(Message::ConfirmCreateWorktree);
        assert!(app.worktree_busy);

        let wanted = prompt.wanted().expect("a branch and a folder");
        let open = Arc::clone(&app.open_worktree);
        let made = iced::futures::executor::block_on(add_worktree_in_background(open, prompt.repository, wanted.clone()));
        assert_eq!(made, Ok(None));
        assert_eq!(asked.lock().unwrap().last().map(String::as_str), Some(FRONTEND));
        assert_eq!(repo.worktrees_added.lock().unwrap().last(), Some(&wanted));
    }

    #[test]
    fn a_fault_keeps_create_off_until_it_is_put_right() {
        let mut app = catalogued_app();
        let _ = opening_as(&mut app, FakeGitRepository::ok());
        ask_for(&mut app, "topic");
        answer_reads(&mut app, vec![core_domain::WorktreeFault::NoSuchBranch("topic".into())]);
        let _ = app.update(Message::ConfirmCreateWorktree);
        assert!(!app.worktree_busy);
        let _ = app.update(Message::WorktreeBranchPicked(existing("other")));
        answer_reads(&mut app, Vec::new());
        assert!(app.create_prompt().unwrap().ready());
    }

    #[test]
    fn an_answer_about_an_earlier_choice_is_dropped() {
        let mut app = catalogued_app();
        let _ = opening_as(&mut app, FakeGitRepository::ok());
        ask_for(&mut app, "topic");
        answer_reads(&mut app, Vec::new());
        let _ = app.update(Message::WorktreePathChanged(absolute_temp("one")));
        let Read::Running(first) = app.create_prompt().unwrap().check.clone() else { panic!("a check runs") };
        let _ = app.update(Message::WorktreePathChanged(absolute_temp("two")));
        let _ = app.update(Message::WorktreeChecked { ask: first, result: Some(Ok(Vec::new())) });
        assert!(!app.create_prompt().unwrap().ready());
    }

    #[test]
    fn a_new_worktree_joins_the_workspace_in_use_and_a_removed_one_leaves_it() {
        let mut app = catalogued_app();
        let sidebar = &mut app.settings.sidebar;
        let set = sidebar.create_set("Eyesel", core_domain::SetColour::ALL[0], core_domain::SetIcon::ALL[0]).unwrap();
        sidebar.pick_set(Some(set));
        let _ = app.update(Message::AskCreateWorktree);
        assert_eq!((app.create_prompt().unwrap().set, app.create_prompt().unwrap().add_to_set), (Some(set), true));
        let path = absolute_temp("wt-topic");
        let session = app.active_key();
        let _ = app.update(Message::WorktreeCreated {
            session: session.clone(),
            repository: FIRST.to_string(),
            path: path.clone(),
            set: Some(set),
            open_tab: false,
            result: Ok(None),
        });
        assert!(app.settings.sidebar.set(set).unwrap().item(&path).is_some());
        let _ = app.update(Message::WorktreeRemoved { session, path: path.clone(), result: Ok(RemovalOutcome::Removed) });
        assert!(app.settings.sidebar.set(set).unwrap().item(&path).is_none());
    }

    #[test]
    fn a_hook_that_failed_afterwards_is_told_and_the_dialog_closes() {
        let mut app = catalogued_app();
        let _ = app.update(Message::AskCreateWorktree);
        let _ = app.update(Message::WorktreeCreated {
            session: app.active_key(),
            repository: FIRST.to_string(),
            path: THIRD.to_string(),
            set: None,
            open_tab: false,
            result: Ok(Some("no packages".to_string())),
        });
        assert!(app.worktree_prompt.is_none());
        assert!(app.error.as_deref().is_some_and(|error| error.contains("ready") && error.contains("no packages")));
    }

    #[test]
    fn choosing_from_the_palette_leaves_the_dialog_up() {
        use crate::palette::PalettePurpose;
        let mut app = catalogued_app();
        app.settings.recent_repositories = vec![FIRST.to_string(), FRONTEND.to_string()];
        let _ = opening_as(&mut app, FakeGitRepository::ok());
        let _ = app.update(Message::AskCreateWorktree);
        let _ = app.update(Message::PickForWorktree(PalettePurpose::WorktreeRepository));
        let _ = app.update(Message::Escape);
        assert!(app.palette.is_none() && app.create_prompt().is_some(), "Escape closes the list first");
        let _ = app.update(Message::PickForWorktree(PalettePurpose::WorktreeRepository));
        let _ = app.update(Message::PaletteActivate(1));
        assert_eq!(app.create_prompt().map(|prompt| prompt.repository.as_str()), Some(FRONTEND));

        answer_reads(&mut app, Vec::new());
        let _ = app.update(Message::PickForWorktree(PalettePurpose::WorktreeBranch));
        let _ = app.update(Message::PaletteQueryChanged("topic".to_string()));
        let _ = app.update(Message::PaletteSubmit);
        let new = core_domain::WorktreeBranch::New { name: "topic".to_string(), start: None };
        assert_eq!(app.create_prompt().and_then(|prompt| prompt.branch.clone()), Some(new));
    }

    #[test]
    fn a_refused_clear_is_shown_and_frees_the_window() {
        let mut app = catalogued_app();
        let (path, upkeep) = (absolute_temp("gone"), Upkeep::ClearRecord);
        let _ = app.update(Message::WorktreeUpkeep { repository: FIRST.to_string(), path: path.clone(), upkeep });
        assert!(app.worktree_busy);
        let result = Err(DomainError::Unknown("holds 1 commit".to_string()));
        let _ = app.update(Message::WorktreeUpkept { session: app.active_key(), path, upkeep, result });
        assert!(!app.worktree_busy);
        assert!(app.error.as_deref().is_some_and(|error| error.contains("holds 1 commit")));
    }

    #[test]
    fn missing_worktrees_are_kept_for_the_repository_on_screen_only() {
        let mut app = catalogued_app();
        let gone = core_domain::MissingWorktree { path: "/gone".into(), branch: Some("x".into()), head: String::new(), locked: None };
        let _ = app.update(Message::MissingWorktreesLoaded(app.key_of(r"D:\elsewhere"), vec![gone.clone()]));
        assert!(app.missing_worktrees.is_empty());
        let _ = app.update(Message::MissingWorktreesLoaded(app.active_key(), vec![gone]));
        assert_eq!(app.missing_worktrees.len(), 1);
    }

    #[test]
    fn a_created_worktree_closes_the_prompt_and_is_not_opened_for_a_foreign_session() {
        let mut app = catalogued_app();
        let _ = app.update(Message::AskCreateWorktree);
        app.worktree_busy = true;

        let _ = app.update(Message::WorktreeCreated {
            session: app.key_of(r"D:\gone"),
            repository: FIRST.to_string(),
            path: THIRD.to_string(),
            set: None,
            open_tab: true,
            result: Ok(None),
        });

        assert!(app.worktree_prompt.is_none());
        assert!(!app.worktree_busy);
        assert_eq!(app.sessions.len(), 2);
    }

    #[test]
    fn a_failed_create_keeps_the_prompt_open_with_git_s_message() {
        let mut app = catalogued_app();
        let _ = app.update(Message::AskCreateWorktree);
        app.worktree_busy = true;

        let _ = app.update(Message::WorktreeCreated {
            session: app.key_of(FIRST),
            repository: FIRST.to_string(),
            path: THIRD.to_string(),
            set: None,
            open_tab: true,
            result: Err(DomainError::Unknown("already exists".to_string())),
        });

        assert!(matches!(
            app.worktree_prompt,
            Some(WorktreePrompt::Create(_))
        ));
        assert!(app.error.is_some());
        assert!(!app.worktree_busy);
        assert_eq!(app.worktree_catalogue.len(), 3);
    }

    #[test]
    fn switching_tabs_clears_a_worktree_prompt_and_the_picker() {
        let mut app = catalogued_app();
        let _ = app.update(Message::AskCreateWorktree);
        app.tab_picker_open = true;

        let _ = app.update(Message::SelectWorktreeTab(1));

        assert_eq!(app.active, 1);
        assert!(app.worktree_prompt.is_none());
        assert!(!app.tab_picker_open);
    }

    fn dirty_status(head: Option<&str>) -> core_domain::RepoStatus {
        core_domain::RepoStatus {
            staged_files: vec![],
            unstaged_files: vec!["notes.md".to_string()],
            untracked_files: vec![],
            tracking: None,
            head_commit_id: head.map(str::to_string),
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        }
    }

    /// What the handler's own task for `message` sends back, as the runtime would deliver it.
    pub(crate) fn messages_from(app: &mut GitApp, message: Message) -> Vec<Message> {
        use iced::futures::StreamExt;
        let Some(stream) = iced_runtime::task::into_stream(app.handle(message)) else {
            return Vec::new();
        };
        iced::futures::executor::block_on(stream.collect::<Vec<_>>())
            .into_iter()
            .filter_map(|action| match action {
                iced_runtime::Action::Output(message) => Some(message),
                _ => None,
            })
            .collect()
    }

    /// Hand the app its catalogue as a load would, and return the probe generation per path.
    pub(crate) fn load_catalogue_list(app: &mut GitApp, list: Vec<Worktree>) -> Vec<(String, u64)> {
        let key = app.active_key();
        let _ = app.update(Message::WorktreesLoaded(key, Ok(list)));
        app.worktree_probes
            .iter()
            .map(|probe| (probe.path.clone(), probe.generation))
            .collect()
    }

    #[test]
    fn a_single_click_on_a_wip_row_inspects_without_activating() {
        let mut app = catalogued_app();
        app.sessions[1].state.current_status = Some(dirty_status(None));
        let second = app.sessions[1].id;
        let cwd = app.shell_cwd.clone();

        let _ = app.update(Message::WorktreeClicked(SECOND.to_string()));

        assert_eq!(app.active, 0, "the active tab stays");
        assert_eq!(app.active_path(), FIRST, "the mutation target stays");
        assert_eq!(app.shell_cwd, cwd, "the terminal folder stays");
        assert_eq!(app.inspected_path(), Some(SECOND));
        assert_eq!(app.inspect.as_ref().and_then(|target| target.session), Some(second));
        let rows = app.wip_rows();
        let row = rows.iter().find(|row| row.path == SECOND).expect("a WIP row");
        assert!(row.inspected && !row.active);
    }

    #[test]
    fn staging_is_refused_while_another_worktree_is_inspected() {
        let mut app = catalogued_app();
        app.sessions[1].state.current_status = Some(dirty_status(None));
        app.sessions[0].state.current_status = Some(dirty_status(None));
        app.sessions[0].marked_files = vec![MarkedFile {
            path: "notes.md".into(),
            place: FileDisposition::Unstaged,
        }];
        let _ = app.update(Message::WorktreeClicked(SECOND.to_string()));

        let _ = app.update(Message::StageMarked);

        assert!(!app.sessions[0].state.loading, "no edit started on the active tab");
        assert!(!app.sessions[1].state.loading, "nor on the inspected one");
    }

    #[test]
    fn a_double_click_on_a_wip_row_opens_it() {
        let mut app = catalogued_app();
        app.sessions[1].state.current_status = Some(dirty_status(None));

        let _ = app.update(Message::WorktreeClicked(SECOND.to_string()));
        let _ = app.update(Message::WorktreeClicked(SECOND.to_string()));

        assert_eq!(app.active, 1);
        assert_eq!(app.inspected_path(), None, "activation ends inspection");
    }

    #[test]
    fn clicking_the_active_worktree_shows_its_working_tree() {
        let mut app = catalogued_app();

        let _ = app.update(Message::WorktreeClicked(FIRST.to_string()));

        assert_eq!(app.active, 0);
        assert_eq!(app.inspected_path(), None);
        assert!(matches!(app.session().selection, Some(Selection::Branch { current: true, .. })));
    }

    /// Inspect `path` and return the generation of the read it starts.
    fn inspect(app: &mut GitApp, path: &str) -> u64 {
        let _ = app.update(Message::InspectWorktree(path.to_string()));
        probe_generation(app, path)
    }

    fn probe_generation(app: &GitApp, path: &str) -> u64 {
        app.worktree_probes
            .iter()
            .find(|probe| probe.path == path)
            .map(|probe| probe.generation)
            .expect("probed")
    }

    fn land_probe(app: &mut GitApp, path: &str, generation: u64, result: Result<core_domain::RepoStatus, DomainError>) {
        let _ = app.update(Message::WorktreeProbed(path.to_string(), generation, result));
    }

    fn clean_status(head: Option<&str>) -> core_domain::RepoStatus {
        core_domain::RepoStatus { unstaged_files: vec![], ..dirty_status(head) }
    }

    /// `catalogued_app` whose active tab knows `main` at `aaaa` and `other` (THIRD's) at `cccc`.
    fn app_with_tips() -> GitApp {
        let mut app = catalogued_app();
        app.sessions[0].state.branches = vec![
            core_domain::Branch { name: "main".into(), is_remote: false, is_head: true, tip: "aaaa".into(), ahead: 0, behind: 0 },
            core_domain::Branch { name: "other".into(), is_remote: false, is_head: false, tip: "cccc".into(), ahead: 0, behind: 0 },
        ];
        app
    }

    #[test]
    fn inspecting_a_clean_worktree_selects_its_branch_tip_without_activating() {
        let mut app = app_with_tips();
        let before = app.session().selection.clone();

        let generation = inspect(&mut app, THIRD);
        assert_eq!(app.session().selection, before, "nothing is guessed before its status is read");
        assert!(app.worktree_status_unread(THIRD), "the Inspector says it is reading");
        assert_eq!(app.inspected_path(), Some(THIRD));

        land_probe(&mut app, THIRD, generation, Ok(clean_status(Some("cccc"))));

        assert_eq!(app.active, 0);
        assert_eq!(app.session().selection, Some(Selection::Commit { id: "cccc".into() }));
        assert_eq!(app.inspected_path(), Some(THIRD), "selecting the tip keeps the inspection");
        assert_eq!(app.inspect.as_ref().and_then(|target| target.session), None);
        assert!(!app.worktree_status_unread(THIRD));
    }

    #[test]
    fn choosing_anything_else_ends_inspection_and_filters_stay() {
        let mut app = catalogued_app();
        app.sessions[1].state.current_status = Some(dirty_status(None));
        app.sessions[0].branch_filter = Some("main".into());
        let _ = app.update(Message::WorktreeClicked(SECOND.to_string()));
        assert_eq!(app.session().branch_filter.as_deref(), Some("main"), "inspection keeps filters");

        let _ = app.update(Message::Select(Selection::Commit { id: "aaaaaaa1".into() }));

        assert_eq!(app.inspected_path(), None);
        assert_eq!(app.active, 0);
    }

    #[test]
    fn quick_open_inspects_a_worktree_instead_of_activating_it() {
        let message = palette_message(crate::palette::PaletteTarget::Worktree { path: SECOND.to_string() });
        assert!(matches!(message, Message::InspectWorktree(path) if path == SECOND));

        let mut app = catalogued_app();
        app.sessions[1].state.current_status = Some(dirty_status(None));
        let _ = app.update(message_for(SECOND));
        assert_eq!(app.active, 0);
        assert_eq!(app.inspected_path(), Some(SECOND));

        fn message_for(path: &str) -> Message {
            palette_message(crate::palette::PaletteTarget::Worktree { path: path.to_string() })
        }
    }

    #[test]
    fn a_worktree_without_a_tab_is_read_only_once_inspected() {
        let mut app = catalogued_app();

        let probes = reload_catalogue(&mut app);
        assert!(probes.is_empty(), "a catalogue load reads no worktree: none is shown");
        let _ = app.update(Message::CloseWorktreeTab(1));
        assert!(app.worktree_probes.is_empty(), "nor does closing a tab");

        let _ = inspect(&mut app, SECOND);

        let probe = app.worktree_probes.iter().find(|probe| probe.path == SECOND).expect("read");
        assert!(probe.reading && probe.status.is_none(), "nothing is shown before the read lands");
        assert_eq!(app.worktree_probes.len(), 1, "only the inspected worktree is read");
    }

    #[test]
    fn a_dirty_unopened_worktree_gets_a_row_from_its_own_read() {
        let mut app = app_with_tips();
        let before = app.session().selection.clone();
        let generation = inspect(&mut app, THIRD);

        land_probe(&mut app, THIRD, generation, Ok(dirty_status(Some("cccc"))));

        let rows = app.wip_rows();
        let row = rows.iter().find(|row| row.path == THIRD).expect("a WIP row for the unopened worktree");
        assert_eq!(row.session, None);
        assert!(row.inspected);
        assert_eq!(row.label, "WIP · other · third");
        assert!(row.tooltip.starts_with(THIRD));
        assert!(row.tooltip.contains("HEAD: cccc"));
        assert_eq!(app.active, 0);
        assert_eq!(app.session().selection, before, "a dirty worktree shows its changes, not its tip");
        assert_eq!(app.inspected_path(), Some(THIRD));
    }

    #[test]
    fn a_worktree_that_turns_clean_shows_its_tip() {
        let mut app = app_with_tips();
        let first = inspect(&mut app, THIRD);
        land_probe(&mut app, THIRD, first, Ok(dirty_status(Some("cccc"))));

        app.mark_probes_stale();
        let _ = app.update(Message::ProbeTick);
        let second = probe_generation(&app, THIRD);
        assert!(second > first);
        land_probe(&mut app, THIRD, second, Ok(clean_status(Some("cccc"))));

        assert_eq!(app.session().selection, Some(Selection::Commit { id: "cccc".into() }));
        assert_eq!(app.inspected_path(), Some(THIRD));
    }

    #[test]
    fn an_older_read_landing_late_is_dropped() {
        let mut app = catalogued_app();
        let first = inspect(&mut app, THIRD);
        // A refresh asked for while the first read runs starts a second one.
        app.mark_probes_stale();
        let _ = reload_catalogue(&mut app);
        let second = probe_generation(&app, THIRD);
        assert!(second > first);

        land_probe(&mut app, THIRD, first, Ok(dirty_status(None)));
        assert!(app.all_wip_rows().iter().all(|row| row.path != THIRD), "the stale read is dropped");

        land_probe(&mut app, THIRD, second, Ok(dirty_status(None)));
        assert!(app.all_wip_rows().iter().any(|row| row.path == THIRD));
    }

    #[test]
    fn worktrees_in_folders_of_the_same_name_are_told_apart() {
        let mut app = two_session_app();
        let list = vec![
            linked(FIRST, "main", true),
            linked(SECOND, "feature", false),
            linked(r"D:\a\wt", "one", false),
            linked(r"D:\b\wt", "two", false),
        ];
        let _ = load_catalogue_list(&mut app, list);
        for path in [r"D:\a\wt", r"D:\b\wt"] {
            let generation = inspect(&mut app, path);
            land_probe(&mut app, path, generation, Ok(dirty_status(None)));
        }
        let _ = app.update(Message::ClearInspect);

        let labels: Vec<String> = app
            .all_wip_rows()
            .into_iter()
            .filter(|row| row.session.is_none())
            .map(|row| row.label)
            .collect();

        assert_eq!(labels, vec!["WIP · one · a/wt".to_string(), "WIP · two · b/wt".to_string()]);
        assert_eq!(app.worktree_folder(FIRST), "first");
        assert!(
            app.wip_rows().iter().all(|row| row.session.is_some()),
            "the graph lists unopened worktrees only while one is inspected"
        );
    }

    #[test]
    fn a_worktree_removed_between_launches_is_handled_without_panicking() {
        let gone = r"D:\gone\wt";
        let mut app = catalogued_app();
        let mut list = app.worktree_catalogue.clone();
        list.push(linked(gone, "stale", false));
        let _ = load_catalogue_list(&mut app, list);

        // git still lists it, but its folder is gone: the read fails and there is no row.
        // Inspecting it shows what is known (nothing loaded) and moves nothing.
        let generation = inspect(&mut app, gone);
        land_probe(&mut app, gone, generation, Err(DomainError::RepositoryNotFound));
        assert!(app.wip_rows().iter().all(|row| row.path != gone));
        let probe = app.worktree_probes.iter().find(|probe| probe.path == gone).expect("kept");
        assert!(probe.error.is_some());
        assert!(!app.worktree_status_unread(gone), "a failed read is not still reading");
        assert_eq!(app.active, 0);
        assert_eq!(app.inspected_path(), Some(gone));

        // The next catalogue no longer lists it: its probe and inspection go, a late read is dropped.
        let list = app.worktree_catalogue.iter().filter(|entry| entry.path != gone).cloned().collect();
        let _ = load_catalogue_list(&mut app, list);
        assert!(app.worktree_probes.iter().all(|probe| probe.path != gone));
        assert_eq!(app.inspected_path(), None);
        land_probe(&mut app, gone, u64::MAX, Ok(dirty_status(None)));
        assert!(app.wip_rows().iter().all(|row| row.path != gone));
    }

    #[test]
    fn opening_a_probed_worktree_in_a_tab_drops_its_probe() {
        let mut app = catalogued_app();
        let _ = inspect(&mut app, THIRD);
        assert!(!app.worktree_probes.is_empty());

        let _ = app.update(Message::OpenWorktree(THIRD.to_string()));
        let _ = app.update(Message::WorktreeOpened(
            THIRD.to_string(),
            Ok(OpenedRepository(std::sync::Arc::new(FakeGitRepository::ok()))),
        ));

        assert!(app.worktree_probes.is_empty());
        assert_eq!(app.active, 2, "Open in tab activates");
    }

    /// Hand the app the catalogue it already has, as a checkout's reload would.
    fn reload_catalogue(app: &mut GitApp) -> Vec<(String, u64)> {
        let list = app.worktree_catalogue.clone();
        load_catalogue_list(app, list)
    }

    #[test]
    fn a_catalogue_load_keeps_fresh_probes_and_reads_none_again() {
        let mut app = catalogued_app();
        let generation = inspect(&mut app, THIRD);
        land_probe(&mut app, THIRD, generation, Ok(dirty_status(None)));
        let before = app.worktree_probes.clone();

        let _ = reload_catalogue(&mut app);

        assert_eq!(app.worktree_probes, before, "a checkout or worktree change leaves fresh probes alone");
    }

    #[test]
    fn inspecting_again_reuses_the_read_running_or_landed() {
        let mut app = catalogued_app();
        let first = inspect(&mut app, THIRD);
        let _ = app.update(Message::ClearInspect);

        assert_eq!(inspect(&mut app, THIRD), first, "no second read while one runs");

        land_probe(&mut app, THIRD, first, Ok(dirty_status(None)));
        let _ = app.update(Message::ClearInspect);
        assert_eq!(inspect(&mut app, THIRD), first, "a fresh status is shown from the cache");
    }

    #[test]
    fn an_explicit_refresh_reads_the_inspected_worktree_again_and_keeps_the_old_status_meanwhile() {
        let mut app = catalogued_app();
        let before = inspect(&mut app, THIRD);
        land_probe(&mut app, THIRD, before, Ok(dirty_status(None)));

        let _ = app.update(Message::RefreshRepository);
        // The refresh's own load holds the window; the probe pass waits for it.
        for session in &mut app.sessions {
            session.state.loading = false;
        }
        let _ = reload_catalogue(&mut app);
        let after = probe_generation(&app, THIRD);

        assert!(after > before, "the refresh read the worktree again");
        let probe = app.worktree_probes.iter().find(|probe| probe.path == THIRD).expect("probe");
        assert!(probe.reading && probe.status.is_some(), "the last status stays until the new one lands");
        assert!(!app.worktree_status_unread(THIRD), "a re-read does not blank the Inspector");
    }

    #[test]
    fn an_old_probe_is_read_again_on_the_tick() {
        let mut app = catalogued_app();
        let before = inspect(&mut app, THIRD);
        land_probe(&mut app, THIRD, before, Ok(dirty_status(None)));

        let _ = app.update(Message::ProbeTick);
        assert_eq!(probe_generation(&app, THIRD), before, "a fresh probe waits");

        let long_ago = std::time::Instant::now() - crate::wip::PROBE_MAX_AGE - std::time::Duration::from_secs(1);
        app.worktree_probes[0].read_at = Some(long_ago);
        let _ = app.update(Message::ProbeTick);
        assert!(probe_generation(&app, THIRD) > before, "an old probe is read again");
    }

    #[test]
    fn probes_wait_until_the_window_is_free() {
        let mut app = catalogued_app();
        app.sessions[0].state.loading = true;

        let _ = app.update(Message::InspectWorktree(THIRD.to_string()));
        assert!(app.worktree_probes.is_empty(), "no probe competes with the load on screen");

        app.sessions[0].state.loading = false;
        let _ = app.update(Message::ActivityTick);
        assert!(
            app.worktree_probes.iter().any(|probe| probe.path == THIRD && probe.reading),
            "the read starts once the window is free"
        );
    }

    /// The graph part of a load, as `LoadPart::Graph` reads it.
    fn graph_part() -> Vec<ViewEvent> {
        vec![ViewEvent::LogUpdated(vec![]), ViewEvent::BranchesUpdated(vec![]), ViewEvent::TagsUpdated(vec![])]
    }

    /// Start a refresh of the active tab and return its key and load generation.
    fn start_load(app: &mut GitApp) -> (SessionKey, u64) {
        let key = app.active_key();
        let _ = app.update(Message::RefreshSession(key.clone()));
        let generation = app.session().load_generation;
        (key, generation)
    }

    #[test]
    fn the_graph_lifts_the_cover_and_the_changes_arrive_after_it() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let (key, generation) = start_load(&mut app);
        assert!(app.holding_label().is_some(), "the load holds the window");
        assert!(app.session().extras_after_graph);

        let _ = app.update(Message::RepositoryLoaded(key.clone(), graph_part()));
        assert!(app.holding_label().is_none(), "the graph alone lifts the cover");
        assert!(!app.session().extras_after_graph, "the extras part has started");
        assert!(app.session().state.current_status.is_none(), "status is still on its way");

        let rows_before = app.session().history_generation;
        let _ = app.update(Message::RepositoryDetailsLoaded(
            key,
            generation,
            LoadPart::Changes,
            vec![ViewEvent::StatusUpdated(dirty_status(None)), ViewEvent::LineCountsUpdated(Default::default())],
        ));
        assert!(app.session().state.current_status.is_some());
        assert_eq!(app.session().history_generation, rows_before, "the WIP row is not one of the history rows");
    }

    #[test]
    fn a_part_of_an_older_load_landing_late_is_dropped() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let (key, older) = start_load(&mut app);
        let _ = app.update(Message::RepositoryLoaded(key.clone(), graph_part()));
        let (_, newer) = start_load(&mut app);
        assert!(newer != older);

        let _ = app.update(Message::RepositoryDetailsLoaded(
            key.clone(),
            older,
            LoadPart::Extras,
            vec![ViewEvent::RemotesUpdated(vec!["stale".into()])],
        ));
        assert!(app.session().state.remotes.is_empty(), "the newer load's own parts are on their way");

        let _ = app.update(Message::RepositoryDetailsLoaded(key, newer, LoadPart::Extras, vec![ViewEvent::RemotesUpdated(vec!["origin".into()])]));
        assert_eq!(app.session().state.remotes, vec!["origin".to_string()]);
    }

    #[test]
    fn a_part_landing_during_a_git_action_does_not_end_it() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let (key, generation) = start_load(&mut app);
        let _ = app.update(Message::RepositoryLoaded(key.clone(), graph_part()));
        // A commit, say, started once the cover lifted.
        app.session_mut().state.loading = true;

        let _ = app.update(Message::RepositoryDetailsLoaded(
            key,
            generation,
            LoadPart::Changes,
            vec![ViewEvent::StatusUpdated(dirty_status(None))],
        ));

        assert!(app.session().state.loading, "only the action's finish ends it");
        assert!(app.session().state.current_status.is_some());
    }

    #[test]
    fn a_whole_load_starts_no_extras_part() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let key = app.active_key();

        let _ = app.update(Message::RepositoryLoaded(key, load_repository(&FakeGitRepository::ok())));

        assert!(!app.session().extras_after_graph, "opening reads every part itself");
        assert!(app.session().state.current_status.is_some());
    }

    #[test]
    fn a_stash_gone_from_the_late_list_is_no_longer_selected() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let (key, generation) = start_load(&mut app);
        let _ = app.update(Message::RepositoryLoaded(key.clone(), graph_part()));
        app.session_mut().selection = Some(Selection::stash(&listed_stash(0, "WIP", "5ta5h0")));

        let _ = app.update(Message::RepositoryDetailsLoaded(key, generation, LoadPart::Extras, vec![ViewEvent::StashesUpdated(vec![])]));

        assert!(
            !matches!(app.session().selection, Some(Selection::Stash { .. })),
            "the selection follows the stash list that arrived"
        );
    }

    #[test]
    fn escape_dismisses_the_worktree_prompt_then_the_picker() {
        let mut app = catalogued_app();
        let _ = app.update(Message::AskCreateWorktree);
        app.tab_picker_open = true;

        let _ = app.update(Message::Escape);
        assert!(app.worktree_prompt.is_none());
        assert!(app.tab_picker_open);

        let _ = app.update(Message::Escape);
        assert!(!app.tab_picker_open);
    }

    #[test]
    fn focus_current_toggles_on_the_active_session() {
        let mut app = two_session_app();
        assert!(!app.session().focus_current_branch);

        let _ = app.update(Message::ToggleFocusCurrentBranch);
        assert!(app.session().focus_current_branch);

        let _ = app.update(Message::SelectWorktreeTab(1));
        assert!(!app.session().focus_current_branch);
        assert!(app.sessions[0].focus_current_branch);
    }

    #[test]
    fn dirty_detach_asks_for_confirm() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(core_domain::RepoStatus {
            staged_files: vec![],
            unstaged_files: vec!["a.rs".to_string()],
            untracked_files: vec![],
            tracking: None,
            head_commit_id: Some("abc".into()),
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        });

        let _ = app.update(Message::AskDetachHead {
            commit_id: "deadbeef".to_string(),
        });

        assert_eq!(app.confirm_detach.as_deref(), Some("deadbeef"));
        assert!(!app.session().state.loading);
    }

    #[test]
    fn clean_detach_starts_the_job() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(core_domain::RepoStatus {
            staged_files: vec![],
            unstaged_files: vec![],
            untracked_files: vec![],
            tracking: None,
            head_commit_id: Some("abc".into()),
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        });

        let _ = app.update(Message::AskDetachHead {
            commit_id: "deadbeef".to_string(),
        });

        assert!(app.confirm_detach.is_none());
        assert!(app.session().state.loading);
    }

    fn staged_nothing_status() -> core_domain::RepoStatus {
        core_domain::RepoStatus {
            staged_files: vec![],
            unstaged_files: vec![],
            untracked_files: vec![],
            tracking: None,
            head_commit_id: Some("abc".into()),
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        }
    }

    #[test]
    fn the_command_scope_lists_actions_and_refuses_an_unavailable_one() {
        use crate::actions::ActionId;
        use crate::palette::PaletteTarget;
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        // A status is present with nothing staged, and nothing is loading or running.
        app.session_mut().state.current_status = Some(staged_nothing_status());
        app.session_mut().state.loading = false;
        let _ = app.update(Message::TogglePalette(">commit".into()));
        let (items, ranked) = app.palette_results();
        let first = &items[ranked[0]];
        assert_eq!(first.target, PaletteTarget::Command(ActionId::Commit));
        assert_eq!(first.detail, "Ctrl+Enter · Nothing is staged");
        let _ = app.update(Message::PaletteActivate(0));
        assert!(app.palette.is_some(), "an unavailable command keeps the palette open");
    }

    #[test]
    fn an_available_command_closes_the_palette_and_runs() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(staged_nothing_status());
        app.session_mut().state.loading = false;
        let _ = app.update(Message::TogglePalette(">layout".into()));
        let before = app.layout;
        let _ = app.update(Message::PaletteActivate(0));
        assert!(app.palette.is_none());
        assert_ne!(app.layout, before, "Cycle layout ran");
    }

    #[test]
    fn plain_quick_open_lists_no_commands() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::TogglePalette(String::new()));
        let (items, _) = app.palette_results();
        assert!(items
            .iter()
            .all(|item| item.kind != crate::palette::PaletteKind::Command));
    }

    #[test]
    fn running_an_unavailable_action_shows_the_reason() {
        use crate::actions::ActionId;
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(staged_nothing_status());
        app.session_mut().state.loading = false;
        let _ = app.update(Message::RunAction(ActionId::Pull));
        assert_eq!(
            app.error.as_deref(),
            Some("No upstream: this branch does not track a remote branch")
        );
        assert!(!app.session().state.loading, "Pull did not start");
    }

    #[test]
    fn the_shortcuts_sheet_opens_and_escape_closes_it() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::ToggleShortcuts);
        assert!(app.shortcuts_open);
        let _ = app.update(Message::Escape);
        assert!(!app.shortcuts_open);
    }

    fn lost(commit_id: &str, message: &str) -> core_domain::LostStash {
        core_domain::LostStash { commit_id: commit_id.to_string(), message: message.to_string(), timestamp: 1_700_000_000 }
    }

    #[test]
    fn finding_lost_stashes_opens_the_dialog_searching_and_the_result_fills_it() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::FindLostStashes);
        assert_eq!(app.lost_stashes, Some(LostStashesView::Searching));
        assert!(app.modal_open(), "the dialog owns the arrow keys");

        let found = vec![lost("a".repeat(40).as_str(), "On main: keep me")];
        let _ = app.update(Message::LostStashesFound(app.active_key(), Ok(found.clone())));
        assert_eq!(app.lost_stashes, Some(LostStashesView::Found(found)));

        let _ = app.update(Message::Escape);
        assert_eq!(app.lost_stashes, None);
        assert!(!app.modal_open());
    }

    #[test]
    fn a_failed_search_says_why_inside_the_dialog() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::FindLostStashes);
        let _ = app.update(Message::LostStashesFound(app.active_key(), Err(DomainError::Unknown("fsck failed".into()))));
        assert_eq!(app.lost_stashes, Some(LostStashesView::Failed("fsck failed".into())));
    }

    #[test]
    fn a_search_result_for_another_tab_or_a_closed_dialog_is_dropped() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.sessions.push(WorktreeSession::new(
            r"D:\second".to_string(),
            std::sync::Arc::new(FakeGitRepository::ok()),
            AppSettings::default(),
        ));
        let first = app.active_key();
        let second = app.sessions[1].key();
        let found = vec![lost("b".repeat(40).as_str(), "WIP on main: x")];

        // The dialog was opened on the first tab; the second tab's result is not its result.
        let _ = app.update(Message::FindLostStashes);
        let _ = app.update(Message::LostStashesFound(second.clone(), Ok(found.clone())));
        assert_eq!(app.lost_stashes, Some(LostStashesView::Searching));

        // The user moved to the second tab before the first tab's result came back: the dialog
        // goes rather than cover the wrong tab.
        app.activate(1);
        let _ = app.update(Message::LostStashesFound(first.clone(), Ok(found.clone())));
        assert_eq!(app.lost_stashes, None);

        // A result that arrives after the dialog was closed does not reopen it.
        let _ = app.update(Message::LostStashesFound(second, Ok(found)));
        assert_eq!(app.lost_stashes, None);
    }

    #[test]
    fn applying_a_lost_stash_keeps_the_dialog_marks_the_row_and_refreshes() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let id = "c".repeat(40);
        let _ = app.update(Message::FindLostStashes);
        let key = app.active_key();
        let _ = app.update(Message::LostStashesFound(key.clone(), Ok(vec![lost(&id, "On main: keep me")])));

        let _ = app.update(Message::ApplyLostStash(id.clone()));
        assert!(app.lost_stash_applying);
        assert!(app.session().state.loading, "the tab is busy while git applies");
        // A second Apply waits for the first.
        let _ = app.update(Message::ApplyLostStash(id.clone()));

        let _ = app.update(Message::LostStashApplied(key, id.clone(), Ok(())));
        assert!(!app.lost_stash_applying);
        assert!(!app.session().state.loading);
        assert_eq!(app.lost_stashes_applied, vec![id]);
        assert!(matches!(app.lost_stashes, Some(LostStashesView::Found(_))), "stays open for the next stash");
        assert_eq!(app.error, None);
    }

    #[test]
    fn a_failed_apply_shows_through_the_error_strip_and_marks_nothing() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let id = "d".repeat(40);
        let _ = app.update(Message::FindLostStashes);
        let key = app.active_key();
        let _ = app.update(Message::LostStashesFound(key.clone(), Ok(vec![lost(&id, "On main: x")])));
        let _ = app.update(Message::ApplyLostStash(id.clone()));

        let _ = app.update(Message::LostStashApplied(key, id, Err(DomainError::Unknown("conflict".into()))));
        assert!(app.lost_stashes_applied.is_empty());
        assert!(app.error.as_deref().is_some_and(|error| error.contains("conflict")), "{:?}", app.error);
        assert!(matches!(app.lost_stashes, Some(LostStashesView::Found(_))));
    }

    #[test]
    fn an_apply_finishing_for_another_repository_leaves_this_ones_running() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let id = "e".repeat(40);
        let _ = app.update(Message::FindLostStashes);
        let key = app.active_key();
        let _ = app.update(Message::LostStashesFound(key.clone(), Ok(vec![lost(&id, "On main: x")])));
        let _ = app.update(Message::ApplyLostStash(id.clone()));
        assert!(app.lost_stash_applying);

        // An apply started by a repository left since (its tab is not open here) lands.
        let elsewhere = app.key_of(r"D:\elsewhere");
        let _ = app.update(Message::LostStashApplied(elsewhere, id.clone(), Ok(())));
        assert!(app.lost_stash_applying, "this repository's apply is still running");

        let _ = app.update(Message::LostStashApplied(key, id, Ok(())));
        assert!(!app.lost_stash_applying);
    }

    #[test]
    fn the_palette_action_opens_the_lost_stash_dialog() {
        let app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        assert!(matches!(app.message_for(crate::actions::ActionId::FindLostStashes), Message::FindLostStashes));
    }

    const HEAD: &str = "abc";

    /// A loaded tab whose HEAD is `HEAD`, with `message`, and nothing staged, in a repository
    /// with the remote `origin`. `pushed` leaves HEAD off the unpushed list.
    fn app_at_head(message: &str, pushed: bool) -> GitApp {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let session = app.session_mut();
        session.state.apply_event(ViewEvent::StatusUpdated(staged_nothing_status()));
        session.state.apply_event(ViewEvent::LogUpdated(vec![Commit {
            id: HEAD.into(),
            parent_ids: vec!["parent".into()],
            author: "a".into(),
            message: message.into(),
            timestamp: 0,
        }]));
        session.state.apply_event(ViewEvent::BranchesUpdated(vec![Branch {
            name: "origin/main".into(),
            is_remote: true,
            is_head: false,
            tip: "parent".into(),
            ahead: 0,
            behind: 0,
        }]));
        session.state.apply_event(ViewEvent::RemotesUpdated(vec!["origin".into()]));
        let unpushed = if pushed { vec![] } else { vec![HEAD.to_string()] };
        session.state.apply_event(ViewEvent::UnpushedUpdated(unpushed));
        session.state.loading = false;
        app
    }

    #[test]
    fn ticking_amend_fills_an_empty_draft_from_the_head_commit() {
        let mut app = app_at_head("Fix\n\nWhy", false);
        let _ = app.update(Message::ToggleAmend);
        assert_eq!(app.session().amending.as_deref(), Some(HEAD));
        assert_eq!(app.session().commit_message, "Fix");
        assert_eq!(app.session().commit_body.text().trim_end(), "Why");
        assert!(matches!(
            app.session().commit_edit(),
            WorktreeEdit::Amend { message, expected_head } if message == "Fix\n\nWhy" && expected_head == HEAD
        ));

        // A draft already written is the user's: ticking again keeps it.
        let _ = app.update(Message::ToggleAmend);
        assert_eq!(app.session().amending, None);
        app.session_mut().commit_message = "Mine".into();
        app.session_mut().commit_body = text_editor::Content::new();
        let _ = app.update(Message::ToggleAmend);
        assert_eq!(app.session().amending.as_deref(), Some(HEAD));
        assert_eq!(app.session().commit_message, "Mine");
    }

    #[test]
    fn ticking_amend_fills_the_body_from_the_full_message() {
        // The history lists only the summary; the full message is read when Amend is ticked.
        let mut app = app_at_head("Fix", false);
        let _ = app.update(Message::ToggleAmend);
        assert_eq!(app.session().commit_message, "Fix", "the summary shows at once");
        let _ = app.update(Message::AmendMessageLoaded(
            app.active_key(),
            HEAD.into(),
            Ok("Fix\n\nWhy it broke.\n\nSee #12.".into()),
        ));
        assert_eq!(app.session().commit_message, "Fix");
        assert_eq!(app.session().commit_body.text().trim_end(), "Why it broke.\n\nSee #12.");
    }

    #[test]
    fn the_full_message_never_replaces_typing_and_a_failed_read_says_nothing() {
        let full = || Ok("Fix\n\nWhy".to_string());
        let mut typed = app_at_head("Fix", false);
        let _ = typed.update(Message::ToggleAmend);
        typed.session_mut().commit_message = "Fix the parser".into();
        let _ = typed.update(Message::AmendMessageLoaded(typed.active_key(), HEAD.into(), full()));
        assert_eq!(typed.session().commit_message, "Fix the parser");
        assert!(typed.session().commit_body.text().trim().is_empty());

        let mut unticked = app_at_head("Fix", false);
        let _ = unticked.update(Message::ToggleAmend);
        let _ = unticked.update(Message::ToggleAmend);
        let _ = unticked.update(Message::AmendMessageLoaded(unticked.active_key(), HEAD.into(), full()));
        assert!(unticked.session().commit_body.text().trim().is_empty());

        let mut moved = app_at_head("Fix", false);
        let _ = moved.update(Message::ToggleAmend);
        let _ = moved.update(Message::AmendMessageLoaded(moved.active_key(), "def".into(), full()));
        assert!(moved.session().commit_body.text().trim().is_empty(), "another HEAD's message");

        let mut failed = app_at_head("Fix", false);
        failed.error = None;
        let _ = failed.update(Message::ToggleAmend);
        let _ = failed.update(Message::AmendMessageLoaded(
            failed.active_key(),
            HEAD.into(),
            Err(DomainError::Unknown("no such commit".into())),
        ));
        assert_eq!(failed.session().commit_message, "Fix", "the summary fill stays");
        assert_eq!(failed.error, None);
    }

    #[test]
    fn a_merge_commit_is_not_undone() {
        use crate::actions::ActionId;
        let mut app = app_at_head("Merge branch 'topic'", false);
        app.session_mut().state.apply_event(ViewEvent::LogUpdated(vec![Commit {
            id: HEAD.into(),
            parent_ids: vec!["parent".into(), "topic".into()],
            author: "a".into(),
            message: "Merge branch 'topic'".into(),
            timestamp: 0,
        }]));
        let _ = app.update(Message::RunAction(ActionId::UndoLastCommit));
        assert_eq!(app.error.as_deref(), Some("HEAD is a merge commit: undo it from the terminal"));
        app.error = None;
        let _ = app.update(Message::ContextMenuAction(
            crate::context_menu::ContextActionKind::UndoCommit { id: HEAD.into() },
        ));
        assert_eq!(app.error.as_deref(), Some("HEAD is a merge commit: undo it from the terminal"));
        assert!(!app.session().state.loading);
        assert_eq!(app.history_prompt, None);
    }

    #[test]
    fn amend_runs_with_nothing_staged_and_a_pushed_head_asks_first() {
        use crate::actions::ActionId;
        let mut app = app_at_head("Fix", false);
        let _ = app.update(Message::ToggleAmend);
        let _ = app.update(Message::RunAction(ActionId::Commit));
        assert!(app.session().state.loading, "Ctrl+Enter amends with nothing staged");
        assert_eq!(app.history_prompt, None);

        let mut app = app_at_head("Fix", true);
        let _ = app.update(Message::ToggleAmend);
        let _ = app.update(Message::EditWorktree(app.session().commit_edit()));
        assert_eq!(app.history_prompt, Some(HistoryPrompt::AmendPushed { id: HEAD.into() }));
        assert!(!app.session().state.loading, "nothing runs until the user says yes");
        let _ = app.update(Message::ConfirmAmend);
        assert_eq!(app.history_prompt, None);
        assert!(app.session().state.loading);
    }

    #[test]
    fn a_successful_amend_clears_the_draft_and_unticks_amend() {
        let mut app = app_at_head("Fix", false);
        let _ = app.update(Message::ToggleAmend);
        assert_eq!(app.session().commit_message, "Fix");
        app.session_mut().state.loading = true;
        let _ = app.update(Message::WorktreeEditFinished(
            app.active_key(),
            WorktreeEdit::Amend { message: "Fix".into(), expected_head: HEAD.into() },
            Ok(()),
        ));
        assert_eq!(app.session().amending, None);
        assert_eq!(app.session().commit_message, "");
        assert!(app.session().commit_body.text().trim().is_empty());
    }

    #[test]
    fn undo_of_an_unpushed_commit_runs_at_once_and_a_pushed_one_asks_first() {
        let mut app = app_at_head("Fix", false);
        let _ = app.update(Message::AskUndoCommit);
        assert!(app.session().state.loading);
        assert_eq!(app.history_prompt, None);

        let mut app = app_at_head("Fix", true);
        let _ = app.update(Message::AskUndoCommit);
        assert_eq!(app.history_prompt, Some(HistoryPrompt::UndoPushed { id: HEAD.into() }));
        assert!(!app.session().state.loading, "nothing runs until the user says yes");
        let _ = app.update(Message::ConfirmUndoCommit);
        assert_eq!(app.history_prompt, None);
        assert!(app.session().state.loading);
    }

    #[test]
    fn the_head_row_menu_undoes_that_commit() {
        let mut app = app_at_head("Fix", true);
        let _ = app.update(Message::ContextMenuAction(
            crate::context_menu::ContextActionKind::UndoCommit { id: HEAD.into() },
        ));
        assert_eq!(app.history_prompt, Some(HistoryPrompt::UndoPushed { id: HEAD.into() }));
    }

    #[test]
    fn an_undone_message_returns_to_an_empty_draft() {
        let mut app = app_at_head("Fix", false);
        app.session_mut().state.loading = true;
        let _ = app.update(Message::UndoCommitFinished(app.active_key(), Ok("Fix\n\nWhy".into())));
        assert_eq!(app.session().commit_message, "Fix");
        assert_eq!(app.session().commit_body.text().trim_end(), "Why");
        assert_eq!(app.error, None);
    }

    #[test]
    fn a_typed_draft_survives_an_undo() {
        let mut app = app_at_head("Fix", false);
        app.session_mut().commit_message = "an older draft".into();
        app.session_mut().commit_body = text_editor::Content::with_text("its body");
        app.session_mut().state.loading = true;
        let _ = app.update(Message::UndoCommitFinished(app.active_key(), Ok("Fix\n\nWhy".into())));
        assert_eq!(app.session().commit_message, "an older draft");
        assert_eq!(app.session().commit_body.text().trim_end(), "its body");

        // A body alone is a draft too.
        let mut app = app_at_head("Fix", false);
        app.session_mut().commit_body = text_editor::Content::with_text("only a body");
        app.session_mut().state.loading = true;
        let _ = app.update(Message::UndoCommitFinished(app.active_key(), Ok("Fix\n\nWhy".into())));
        assert_eq!(app.session().commit_message, "");
        assert_eq!(app.session().commit_body.text().trim_end(), "only a body");
    }

    #[test]
    fn the_undo_entry_names_the_undone_subject() {
        let mut app = app_at_head("Fix the parser\n\nWhy", false);
        let _ = app.update(Message::ContextMenuAction(
            crate::context_menu::ContextActionKind::UndoCommit { id: HEAD.into() },
        ));
        let record = &app.activity.running().expect("logged").record;
        assert_eq!(record.title, "Undo commit");
        assert!(record.detail.ends_with("Fix the parser"), "{}", record.detail);
    }

    #[test]
    fn head_moved_is_reported_in_plain_words() {
        let moved = || DomainError::HeadMoved { expected: HEAD.into(), actual: "def".into() };
        let mut app = app_at_head("Fix", false);
        app.session_mut().commit_message = "keep me".into();
        app.session_mut().state.loading = true;
        let _ = app.update(Message::UndoCommitFinished(app.active_key(), Err(moved())));
        assert_eq!(app.error.as_deref(), Some(crate::git_error::HEAD_MOVED));
        assert!(app.session().state.loading, "a reload shows the HEAD that is there now");
        assert_eq!(app.session().commit_message, "keep me", "the draft is untouched");

        let mut app = app_at_head("Fix", false);
        let _ = app.update(Message::ToggleAmend);
        app.session_mut().state.loading = true;
        let _ = app.update(Message::WorktreeEditFinished(
            app.active_key(),
            WorktreeEdit::Amend { message: "Fix".into(), expected_head: HEAD.into() },
            Err(moved()),
        ));
        assert_eq!(app.error.as_deref(), Some(crate::git_error::HEAD_MOVED));
        assert!(app.session().state.loading, "a reload shows the HEAD that is there now");
        assert_eq!(app.session().amending, None, "unticked: the draft was for a HEAD that is gone");
        assert_eq!(app.session().commit_message, "Fix");
    }

    #[test]
    fn an_amend_checks_the_head_its_draft_was_written_for() {
        use crate::actions::ActionId;
        let mut app = app_at_head("Fix", false);
        let _ = app.update(Message::ToggleAmend);
        // A commit made in the terminal; the refresh shows the new HEAD.
        let mut moved = staged_nothing_status();
        moved.head_commit_id = Some("def".into());
        app.session_mut().state.apply_event(ViewEvent::StatusUpdated(moved));
        let Message::EditWorktree(edit) = app.message_for(ActionId::Commit) else {
            panic!("Commit sends an edit");
        };
        assert!(
            matches!(&edit, WorktreeEdit::Amend { expected_head, .. } if expected_head == HEAD),
            "{edit:?}"
        );
        let _ = app.update(Message::EditWorktree(edit.clone()));
        assert!(app.session().state.loading);
        let _ = app.update(Message::WorktreeEditFinished(
            app.active_key(),
            edit,
            Err(DomainError::HeadMoved { expected: HEAD.into(), actual: "def".into() }),
        ));
        assert_eq!(app.session().amending, None);
        assert_eq!(app.session().commit_message, "Fix", "the draft stays");
    }

    #[test]
    fn undo_waits_while_a_merge_is_in_progress() {
        use crate::actions::ActionId;
        let mut app = app_at_head("Fix", false);
        let mut merging = staged_nothing_status();
        merging.operation = Some(core_domain::RepoOperation::Merge);
        app.session_mut().state.apply_event(ViewEvent::StatusUpdated(merging));
        let _ = app.update(Message::RunAction(ActionId::UndoLastCommit));
        assert_eq!(app.error.as_deref(), Some("Finish or abort the merge first."));
        app.error = None;
        let _ = app.update(Message::AskUndoCommit);
        assert_eq!(app.error.as_deref(), Some("Finish or abort the merge first."));
        assert!(!app.session().state.loading);
    }

    #[test]
    fn a_prompt_keeps_the_head_it_was_opened_against() {
        // The user commits in the terminal while the prompt is open; a refresh shows the new
        // HEAD. Confirming still sends the HEAD the prompt was opened against, so the adapter
        // refuses instead of undoing the new commit.
        let mut app = app_at_head("Fix", true);
        let _ = app.update(Message::AskUndoCommit);
        let mut moved = staged_nothing_status();
        moved.head_commit_id = Some("def".into());
        app.session_mut().state.apply_event(ViewEvent::StatusUpdated(moved));
        assert_eq!(app.history_prompt, Some(HistoryPrompt::UndoPushed { id: HEAD.into() }));
    }

    #[test]
    fn before_the_first_commit_undo_and_amend_do_nothing() {
        use crate::actions::ActionId;
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let mut unborn = staged_nothing_status();
        unborn.head_commit_id = None;
        app.session_mut().state.apply_event(ViewEvent::StatusUpdated(unborn));
        app.session_mut().state.loading = false;

        let _ = app.update(Message::AskUndoCommit);
        let _ = app.update(Message::ToggleAmend);
        assert!(!app.session().state.loading);
        assert_eq!(app.session().amending, None);
        assert_eq!(app.history_prompt, None);

        let _ = app.update(Message::RunAction(ActionId::UndoLastCommit));
        assert_eq!(app.error.as_deref(), Some("No commits yet"));
        assert!(!app.session().state.loading);
    }

    /// A loaded tab on `main`, `ahead` and `behind` its upstream `origin/main` after an amend
    /// or rebase here, so Force push is what the branch needs.
    fn app_diverged(ahead: usize, behind: usize) -> GitApp {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let mut status = staged_nothing_status();
        status.tracking = Some(core_domain::TrackingStatus {
            upstream: "origin/main".into(),
            ahead,
            behind,
            rewritten_locally: true,
        });
        let session = app.session_mut();
        session.state.apply_event(ViewEvent::StatusUpdated(status));
        session.state.apply_event(ViewEvent::RemotesUpdated(vec!["origin".into()]));
        session.state.loading = false;
        app
    }

    #[test]
    fn force_push_always_asks_and_names_what_will_be_overwritten() {
        use crate::actions::{ActionId, ACTIONS};
        let mut app = app_diverged(1, 2);
        let asked = Some(HistoryPrompt::ForcePush { upstream: "origin/main".into(), ahead: 1, behind: 2 });

        let _ = app.update(Message::RunAction(ActionId::ForcePush));
        assert_eq!(app.history_prompt, asked);
        assert!(!app.session().state.loading, "nothing runs until the user says yes");
        assert!(app.activity.running().is_none());
        let _ = app.update(Message::CancelHistory);
        assert_eq!(app.history_prompt, None);
        assert!(!app.session().state.loading);

        // The top bar's "Force push ↑1" sends the same ask.
        let _ = app.update(Message::AskForcePush);
        assert_eq!(app.history_prompt, asked);
        let _ = app.update(Message::ConfirmForcePush);
        assert_eq!(app.history_prompt, None);
        assert!(app.session().state.loading);
        let running = app.activity.running().expect("running");
        assert_eq!(running.record.title, "Force push");
        assert_eq!(running.record.detail, "origin/main");
        assert_eq!(running.record.command, "git push --force-with-lease -- origin HEAD:refs/heads/main");

        // No key force-pushes past the dialog.
        let spec = ACTIONS.iter().find(|spec| spec.id == ActionId::ForcePush).expect("listed");
        assert_eq!(spec.chord, None);
        assert!(matches!(app.message_for(ActionId::ForcePush), Message::AskForcePush));
    }

    #[test]
    fn force_push_is_not_offered_unless_the_branch_has_diverged() {
        use crate::actions::ActionId;
        let mut app = app_diverged(2, 0);
        let _ = app.update(Message::AskForcePush);
        assert_eq!(app.history_prompt, None);
        let _ = app.update(Message::RunAction(ActionId::ForcePush));
        assert_eq!(app.history_prompt, None);
        assert!(app.error.is_some(), "the palette says why");
    }

    #[test]
    fn a_lease_only_force_push_says_so() {
        let mut app = app_diverged(1, 2);
        let repository = app.repository_root().expect("open");
        let _ = app.update(Message::AskForcePush);
        let _ = app.update(Message::ConfirmForcePush);
        let _ = app.update(Message::ForcePushFinished(app.active_key(), Ok(core_domain::ForceGuard::LeaseOnly)));
        let entries = app.activity.for_repository(&repository);
        let record = &entries[0].record;
        assert_eq!(record.outcome, core_domain::ActivityOutcome::Succeeded);
        assert!(record.detail.contains("lease only"), "{}", record.detail);
        assert_eq!(record.command, "git push --force-with-lease -- origin HEAD:refs/heads/main");

        let _ = app.update(Message::AskForcePush);
        let _ = app.update(Message::ConfirmForcePush);
        let _ = app.update(Message::ForcePushFinished(
            app.active_key(),
            Ok(core_domain::ForceGuard::LeaseAndIncludes),
        ));
        let entries = app.activity.for_repository(&repository);
        assert_eq!(
            entries[0].record.command,
            "git push --force-with-lease --force-if-includes -- origin HEAD:refs/heads/main"
        );
        assert!(!entries[0].record.detail.contains("lease only"));
    }

    #[test]
    fn a_branch_diverged_by_a_colleagues_push_is_never_force_pushed() {
        use crate::actions::ActionId;
        let mut app = app_diverged(1, 2);
        if let Some(tracking) = app.session_mut().state.current_status.as_mut().and_then(|s| s.tracking.as_mut()) {
            tracking.rewritten_locally = false;
        }
        let _ = app.update(Message::AskForcePush);
        assert_eq!(app.history_prompt, None, "no force push dialog");
        let _ = app.update(Message::RunAction(ActionId::ForcePush));
        assert_eq!(app.history_prompt, None);
        assert_eq!(app.error.as_deref(), Some(crate::tracking::DIVERGED_PULL_REASON));
        assert!(!app.session().state.loading, "nothing pushed");
    }

    #[test]
    fn force_push_runs_against_the_upstream_the_dialog_named() {
        let mut app = app_diverged(1, 2);
        let _ = app.update(Message::AskForcePush);
        // A refresh while the dialog is open shows another upstream.
        let mut moved = staged_nothing_status();
        moved.tracking = Some(core_domain::TrackingStatus {
            upstream: "fork/topic".into(),
            ahead: 1,
            behind: 2,
            rewritten_locally: true,
        });
        app.session_mut().state.apply_event(ViewEvent::StatusUpdated(moved));
        app.session_mut().state.apply_event(ViewEvent::RemotesUpdated(vec!["fork".into(), "origin".into()]));
        let _ = app.update(Message::ConfirmForcePush);
        let running = app.activity.running().expect("running");
        assert_eq!(running.record.detail, "origin/main");
        assert_eq!(running.record.command, "git push --force-with-lease -- origin HEAD:refs/heads/main");
    }

    #[test]
    fn with_the_git_setting_on_a_branch_rewritten_here_is_force_pushed_without_the_dialog() {
        let mut app = app_diverged(1, 2);
        app.settings.git.push_rewritten_without_asking = true;

        let _ = app.update(Message::AskForcePush);

        assert_eq!(app.history_prompt, None, "no question");
        assert!(app.session().state.loading, "the push runs");
        let running = app.activity.running().expect("logged");
        assert_eq!(running.record.title, "Force push");
        assert_eq!(running.record.command, "git push --force-with-lease -- origin HEAD:refs/heads/main", "still with lease");
    }

    #[test]
    fn the_git_setting_never_force_pushes_over_someone_elses_commits_or_a_branch_that_is_only_ahead() {
        let mut app = app_diverged(1, 2);
        app.settings.git.push_rewritten_without_asking = true;
        if let Some(tracking) = app.session_mut().state.current_status.as_mut().and_then(|s| s.tracking.as_mut()) {
            tracking.rewritten_locally = false;
        }
        let _ = app.update(Message::AskForcePush);
        assert!(!app.session().state.loading, "a colleague's push is never overwritten");
        assert!(app.activity.running().is_none());

        let mut ahead = app_diverged(2, 0);
        ahead.settings.git.push_rewritten_without_asking = true;
        let _ = ahead.update(Message::AskForcePush);
        assert!(!ahead.session().state.loading, "nothing to overwrite, nothing forced");
    }

    #[test]
    fn fetch_and_pull_run_the_commands_settings_chose() {
        let mut app = app_diverged(0, 1);
        let _ = app.update(Message::Fetch);
        assert_eq!(app.activity.running().expect("logged").record.command, "git fetch", "the default is as before");
        let _ = app.update(Message::FetchFinished(app.active_key(), Ok(())));

        app.settings.git.fetch_prune = true;
        let _ = app.update(Message::Fetch);
        assert_eq!(app.activity.running().expect("logged").record.command, "git fetch --prune");
        let _ = app.update(Message::FetchFinished(app.active_key(), Ok(())));

        for (mode, command) in [
            (core_domain::PullMode::FastForwardOnly, "git pull --no-rebase --ff-only"),
            (core_domain::PullMode::Merge, "git pull --no-rebase --ff --no-edit"),
            (core_domain::PullMode::Rebase, "git pull --rebase"),
        ] {
            app.settings.git.pull_mode = mode;
            let _ = app.update(Message::Pull);
            assert_eq!(app.activity.running().expect("logged").record.command, command);
            let _ = app.update(Message::PullFinished(app.active_key(), Ok(())));
        }
    }

    #[test]
    fn the_merge_dialog_starts_from_the_no_ff_setting() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.settings.git.merge_no_ff = true;
        let id = "aaaaaaa1".to_string();
        let _ = app.update(Message::ContextMenuAction(crate::context_menu::ContextActionKind::MergeCommit { id: id.clone() }));
        assert_eq!(app.history_prompt, Some(HistoryPrompt::Merge { name: id, no_ff: true }));
        // The dialog's own box still changes it for this merge.
        let _ = app.update(Message::MergeNoFfToggled(false));
        assert!(matches!(app.history_prompt, Some(HistoryPrompt::Merge { no_ff: false, .. })));
        assert!(app.settings.git.merge_no_ff, "and leaves the setting alone");
    }

    #[test]
    fn a_git_settings_change_is_kept_and_reaches_every_tab() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let chosen = core_domain::GitBehaviour { pull_mode: core_domain::PullMode::Merge, auto_fetch_minutes: 15, ..Default::default() };
        let _ = app.update(Message::GitBehaviourChanged(chosen));
        assert_eq!(app.settings.git, chosen);
        assert_eq!(app.session().state.settings.git, chosen);
    }

    #[test]
    fn a_date_choice_reaches_every_tab_and_names_utc_over_the_column() {
        use core_domain::{DateChoices, ZoneChoice};
        let mut app = app_diverged(0, 0);
        assert_eq!(HistoryColumn::Date.title(app.settings.dates.zone), "Date", "this computer's own time needs no name");
        let utc = DateChoices { zone: ZoneChoice::Utc, ..DateChoices::default() };
        let _ = app.update(Message::DatesChosen(utc));
        assert_eq!((app.settings.dates, app.session().state.settings.dates), (utc, utc));
        assert_eq!(HistoryColumn::Date.title(app.settings.dates.zone), "Date (UTC)");
    }

    #[test]
    fn a_diff_that_leaves_line_ends_out_has_nothing_to_stage() {
        use core_domain::{DiffChoices, LineEnds};
        let repo = Arc::new(FakeGitRepository::ok());
        let mut app = app_diverged(0, 0);
        app.session_mut().adapter = repo.clone();
        let place = FileDisposition::Unstaged;
        app.session_mut().selection = Some(Selection::File { path: "a.txt".into(), place });
        assert_eq!(app.session().hunk_place(), Some(place));

        let task = app.update(Message::DiffsChosen(DiffChoices { line_ends: LineEnds::Ignore, ..DiffChoices::default() }));
        assert!(app.session().patch_pending, "the diff on show is read again");
        if let Some(stream) = iced_runtime::task::into_stream(task) {
            use iced::futures::StreamExt;
            drop(iced::futures::executor::block_on(stream.collect::<Vec<_>>()));
        }
        assert_eq!(*repo.line_ends_asked.lock().expect("unpoisoned"), [LineEnds::Ignore]);
        assert_eq!(app.session().hunk_place(), None);

        app.session_mut().selection = Some(Selection::File { path: "a.txt".into(), place: FileDisposition::Untracked });
        assert_eq!(app.session().hunk_place(), Some(FileDisposition::Untracked), "a new file has no line ends to leave out");
    }

    #[test]
    fn auto_fetch_is_off_by_default_and_waits_for_a_remote_and_a_quiet_moment() {
        let mut app = app_diverged(0, 0);
        let _ = app.update(Message::AutoFetchTick);
        assert!(!app.session().state.loading, "off by default");

        app.settings.git.auto_fetch_minutes = 5;
        app.branch_prompt = Some(a_branch_prompt());
        let _ = app.update(Message::AutoFetchTick);
        assert!(!app.session().state.loading, "not under a dialog");
        app.branch_prompt = None;

        app.session_mut().state.apply_event(ViewEvent::RemotesUpdated(vec![]));
        let _ = app.update(Message::AutoFetchTick);
        assert!(!app.session().state.loading, "no remote, nothing to fetch");
    }

    #[test]
    fn an_auto_fetch_holds_git_actions_but_never_covers_the_window() {
        let mut app = app_diverged(0, 0);
        app.settings.git.auto_fetch_minutes = 5;
        app.settings.git.fetch_prune = true;

        let _ = app.update(Message::AutoFetchTick);

        assert!(app.session().state.loading, "other git actions wait for it");
        assert!(app.session().quiet_load);
        assert_eq!(app.holding_label(), None, "no loading cover");
        let running = app.activity.running().expect("shown while it runs");
        assert_eq!(running.record.title, AUTO_FETCH_TITLE);
        assert_eq!(running.record.command, "git fetch --prune");
    }

    #[test]
    fn an_auto_fetch_that_found_nothing_leaves_no_trace_and_no_reload() {
        let mut app = app_diverged(0, 0);
        let repository = app.repository_root().expect("open");
        app.settings.git.auto_fetch_minutes = 5;
        let _ = app.update(Message::AutoFetchTick);
        let _ = app.update(Message::AutoFetchFinished(app.active_key(), Ok(false)));
        assert!(!app.session().state.loading, "no reload");
        assert!(!app.session().quiet_load);
        assert!(app.activity.for_repository(&repository).is_empty(), "nothing in Activity");
    }

    #[test]
    fn an_auto_fetch_that_brought_something_is_logged_and_reloads_quietly() {
        let mut app = app_diverged(0, 0);
        let repository = app.repository_root().expect("open");
        app.settings.git.auto_fetch_minutes = 5;
        let _ = app.update(Message::AutoFetchTick);
        let _ = app.update(Message::AutoFetchFinished(app.active_key(), Ok(true)));
        let entries = app.activity.for_repository(&repository);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].record.title, AUTO_FETCH_TITLE);
        assert_eq!(entries[0].record.outcome, core_domain::ActivityOutcome::Succeeded);
        assert!(app.session().state.loading, "the reload runs");
        assert_eq!(app.holding_label(), None, "and is not covered either");

        // Once that load ends, the next one the user starts is covered as usual.
        app.session_mut().state.loading = false;
        let _ = app.update(Message::ActivityTick);
        assert!(!app.session().quiet_load);
        let _ = app.update(Message::Fetch);
        assert!(app.holding_label().is_some());
    }

    #[test]
    fn a_failed_auto_fetch_is_logged_but_keeps_out_of_the_status_bar() {
        let mut app = app_diverged(0, 0);
        let repository = app.repository_root().expect("open");
        app.settings.git.auto_fetch_minutes = 5;
        let _ = app.update(Message::AutoFetchTick);
        let failure = "fatal: unable to access 'https://example.invalid/': Could not resolve host".to_string();
        let _ = app.update(Message::AutoFetchFinished(app.active_key(), Err(DomainError::Unknown(failure.clone()))));
        assert_eq!(app.error, None, "the user did not ask for it");
        assert!(!app.session().state.loading);
        let entries = app.activity.for_repository(&repository);
        assert_eq!(entries[0].record.outcome, core_domain::ActivityOutcome::Failed(failure));
    }

    #[test]
    fn the_force_push_command_reads_the_remote_from_the_loaded_remotes() {
        use crate::activity::force_push_action;
        let remotes = |names: &[&str]| names.iter().map(|name| name.to_string()).collect::<Vec<_>>();
        assert_eq!(
            force_push_action("team/a/feature/x", &remotes(&["team", "team/a"])).command,
            "git push --force-with-lease -- team/a HEAD:refs/heads/feature/x"
        );
        assert_eq!(
            force_push_action("origin/feature/x", &[]).command,
            "git push --force-with-lease -- origin HEAD:refs/heads/feature/x",
            "before the remotes load, the first segment is the remote"
        );
    }

    /// git 2.56's refusal when the remote moved since the last fetch, from
    /// `git_adapter`'s `force_push_refuses_when_the_remote_moved_since_the_last_fetch`
    /// (gui_app cannot depend on the adapter, so the text is captured here).
    const STALE_LEASE_REFUSAL: &str = "To C:\\Users\\me\\AppData\\Local\\Temp\\.tmpTpmURp\n ! [rejected]        main -> main (stale info)\nerror: failed to push some refs to 'C:\\Users\\me\\AppData\\Local\\Temp\\.tmpTpmURp'";

    #[test]
    fn a_refused_lease_reads_as_push_rejected() {
        let error = DomainError::Unknown(STALE_LEASE_REFUSAL.into());
        assert_eq!(
            crate::git_error::present(&error_message(&error)).kind,
            crate::git_error::ErrorKind::Rejected
        );
        let mut app = app_diverged(1, 2);
        let repository = app.repository_root().expect("open");
        let _ = app.update(Message::AskForcePush);
        let _ = app.update(Message::ConfirmForcePush);
        let _ = app.update(Message::ForcePushFinished(app.active_key(), Err(error)));
        assert!(!app.session().state.loading);
        assert_eq!(
            crate::git_error::present(app.error.as_deref().expect("git's refusal")).kind,
            crate::git_error::ErrorKind::Rejected
        );
        let entries = app.activity.for_repository(&repository);
        assert!(matches!(&entries[0].record.outcome, core_domain::ActivityOutcome::Failed(message) if message.contains("stale info")));
    }

    #[test]
    fn publish_sends_the_branch_to_the_remote_the_button_names() {
        use crate::actions::ActionId;
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let session = app.session_mut();
        session.state.apply_event(ViewEvent::StatusUpdated(staged_nothing_status()));
        session.state.apply_event(ViewEvent::RemotesUpdated(vec!["fork".into(), "origin".into()]));
        session.state.loading = false;
        assert!(matches!(app.message_for(ActionId::Publish), Message::Publish(remote) if remote == "origin"));

        let _ = app.update(Message::RunAction(ActionId::Publish));
        assert!(app.session().state.loading);
        let running = app.activity.running().expect("running");
        assert_eq!(running.record.title, "Publish");
        assert_eq!(running.record.command, "git push --set-upstream origin HEAD");
        let _ = app.update(Message::PushFinished(app.active_key(), Ok(())));
        assert!(app.activity.running().is_none());
    }

    fn app_ready_to_commit() -> GitApp {
        let mut app = catalogued_app();
        let mut status = staged_nothing_status();
        status.staged_files = vec!["a.txt".to_string()];
        app.sessions[0].state.current_status = Some(status);
        app.sessions[0].state.loading = false;
        app.sessions[0].commit_message = "record the change".to_string();
        app
    }

    #[test]
    fn ctrl_enter_does_not_commit_while_the_inspector_shows_another_worktree() {
        use crate::actions::ActionId;
        let mut app = app_ready_to_commit();
        let _ = app.update(Message::WorktreeClicked(THIRD.to_string()));
        assert!(app.inspected_path().is_some());
        let _ = app.update(Message::RunAction(ActionId::Commit));
        assert!(!app.sessions[0].state.loading, "no commit started");
        assert_eq!(app.sessions[0].commit_message, "record the change");
        assert_eq!(
            app.error.as_deref(),
            Some("Showing another worktree: open its tab to commit")
        );
    }

    #[test]
    fn ctrl_enter_in_the_palette_does_not_commit_and_shows_no_error() {
        use crate::actions::ActionId;
        let mut app = app_ready_to_commit();
        app.error = None;
        let _ = app.update(Message::TogglePalette(String::new()));
        let _ = app.update(Message::RunAction(ActionId::Commit));
        assert!(!app.sessions[0].state.loading, "no commit started");
        assert_eq!(app.sessions[0].commit_message, "record the change");
        assert!(app.error.is_none(), "silent: Ctrl+Enter is how a palette row is activated");
    }

    #[test]
    fn ctrl_enter_commits_even_while_a_field_has_focus() {
        use crate::actions::ActionId;
        use iced::keyboard::{key::Named, Key, Modifiers};
        assert!(matches!(
            typing_shortcut(&Key::Named(Named::Enter), Modifiers::CTRL),
            Some(Message::RunAction(ActionId::Commit))
        ));
        assert!(typing_shortcut(&Key::Named(Named::Enter), Modifiers::empty()).is_none());
        assert!(
            typing_shortcut(&Key::Character("s".into()), Modifiers::CTRL).is_none(),
            "Ctrl+S stays out of text fields"
        );
    }

    #[test]
    fn ctrl_p_and_ctrl_k_work_while_typing() {
        use iced::keyboard::{Key, Modifiers};
        assert!(matches!(
            typing_shortcut(&Key::Character("p".into()), Modifiers::CTRL),
            Some(Message::RunAction(crate::actions::ActionId::QuickOpen))
        ));
        assert!(matches!(
            typing_shortcut(&Key::Character("K".into()), Modifiers::CTRL),
            Some(Message::RunAction(crate::actions::ActionId::FocusHistorySearch))
        ));
        assert!(typing_shortcut(&Key::Character("p".into()), Modifiers::empty()).is_none());
    }

    #[test]
    fn the_palette_toggles_and_escape_closes_it_first() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.error = Some("kept".to_string());
        let _ = app.update(Message::TogglePalette("b: ".to_string()));
        assert_eq!(app.palette.as_ref().map(|p| p.query.as_str()), Some("b: "));
        let _ = app.update(Message::Escape);
        assert!(app.palette.is_none());
        assert_eq!(app.error.as_deref(), Some("kept"), "Escape only closed the palette");
        let _ = app.update(Message::TogglePalette(String::new()));
        let _ = app.update(Message::TogglePalette(String::new()));
        assert!(app.palette.is_none());
    }

    #[test]
    fn palette_rows_wrap_around() {
        assert_eq!(step_selection(0, -1, 3), 2);
        assert_eq!(step_selection(2, 1, 3), 0);
        assert_eq!(step_selection(0, 1, 0), 0);
    }

    #[test]
    fn activating_a_commit_row_selects_it_and_closes_the_palette() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.commits = vec![commit("aaaaaaa1")];
        let _ = app.update(Message::TogglePalette("c:".to_string()));
        let _ = app.update(Message::PaletteSubmit);
        assert!(app.palette.is_none());
        assert_eq!(
            app.session().selection,
            Some(Selection::Commit {
                id: "aaaaaaa1".to_string()
            })
        );
    }

    #[test]
    fn typing_resets_the_highlighted_row() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.commits = vec![commit("aaaaaaa1"), commit("bbbbbbb2")];
        let _ = app.update(Message::TogglePalette(String::new()));
        let _ = app.update(Message::PaletteMove(1));
        assert_eq!(app.palette.as_ref().map(|p| p.selected), Some(1));
        let _ = app.update(Message::PaletteQueryChanged("b".to_string()));
        assert_eq!(app.palette.as_ref().map(|p| p.selected), Some(0));
    }

    #[test]
    fn opening_a_repository_keeps_the_list_in_the_users_order() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.settings.recent_repositories = vec![r"D:\a".to_string(), r"D:\b".to_string()];
        // A listed one stays where it is.
        let _ = app.update(Message::RepositoryOpened(
            r"D:\b".to_string(),
            Ok(opened(std::sync::Arc::new(FakeGitRepository::ok()))),
        ));
        assert_eq!(app.settings.recent_repositories, vec![r"D:\a".to_string(), r"D:\b".to_string()]);
        // A new one joins at the end.
        let _ = app.update(Message::RepositoryOpened(
            r"D:\new".to_string(),
            Ok(opened(std::sync::Arc::new(FakeGitRepository::ok()))),
        ));
        assert_eq!(
            app.settings.recent_repositories,
            vec![r"D:\a".to_string(), r"D:\b".to_string(), r"D:\new".to_string()]
        );
    }

    #[test]
    fn the_history_query_is_kept_as_typed() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::HistoryQueryChanged("fork ".to_string()));
        assert_eq!(app.history_query, "fork ");
    }

    #[test]
    fn one_click_on_a_branch_filters_the_log_and_never_checks_out() {
        let mut app = on_branch("main", true);
        app.session_mut().state.branches.push(branch("feature", false));
        let _ = app.update(Message::RefClicked {
            name: "feature".to_string(),
            remote: false,
        });
        assert_eq!(app.session().branch_filter.as_deref(), Some("feature"));
        assert!(!app.session().state.loading, "a single click must not start a checkout");
        assert_eq!(
            app.session().selection,
            Some(Selection::Branch {
                name: "feature".to_string(),
                current: false,
            })
        );
    }

    #[test]
    fn a_double_click_on_a_local_branch_checks_it_out() {
        let mut app = on_branch("main", true);
        app.session_mut().state.branches.push(branch("feature", false));
        for _ in 0..2 {
            let _ = app.update(Message::RefClicked {
                name: "feature".to_string(),
                remote: false,
            });
        }
        assert!(app.session().state.loading, "the second click checks out");
    }

    #[test]
    fn a_double_click_on_a_remote_only_filters() {
        let mut app = on_branch("main", true);
        for _ in 0..2 {
            let _ = app.update(Message::RefClicked {
                name: "origin/feature".to_string(),
                remote: true,
            });
        }
        assert!(!app.session().state.loading);
        assert_eq!(app.session().branch_filter.as_deref(), Some("origin/feature"));
    }

    #[test]
    fn the_explorer_keeps_its_width_when_the_window_narrows() {
        // Ratios are of the pane grid, which is the window less the Repositories column.
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::WindowResized(iced::Size::new(1600.0, 900.0)));
        let wide = app.ratios[app.layout.index()].files;
        let wide_grid = app.grid_width();
        let _ = app.update(Message::WindowResized(iced::Size::new(1100.0, 900.0)));
        let narrow = app.ratios[app.layout.index()].files;
        let narrow_grid = app.grid_width();
        assert!((wide * wide_grid - layout::FILES_PX).abs() < 1.0);
        assert!((narrow * narrow_grid - layout::FILES_PX).abs() < 1.0);
        let files = mapped_slot(&app, RatioSlot::Files);
        let _ = app.update(Message::PaneResized(pane_grid::ResizeEvent { split: files, ratio: 0.30 }));
        let dragged = 0.30 * narrow_grid;
        let _ = app.update(Message::WindowResized(iced::Size::new(1000.0, 900.0)));
        let grid = app.grid_width();
        assert!((app.ratios[app.layout.index()].files * grid - dragged).abs() < 1.0, "keeps the dragged width");
    }

    #[test]
    fn pinning_the_repositories_column_keeps_the_explorer_width() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        assert!(app.settings.repositories_pinned, "pinned by default");
        let _ = app.update(Message::WindowResized(iced::Size::new(1400.0, 900.0)));
        let pinned_grid = app.grid_width();
        let _ = app.update(Message::ToggleRepositoriesPinned);
        let rail_grid = app.grid_width();
        assert!(rail_grid > pinned_grid, "the rail is narrower than the column");
        assert!((app.ratios[app.layout.index()].files * rail_grid - layout::FILES_PX).abs() < 1.0);
    }

    #[test]
    fn forgetting_a_repository_drops_it_from_the_list() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.settings.recent_repositories = vec![r"D:\a".to_string(), r"D:\b".to_string()];
        let _ = app.update(Message::ForgetRepository(r"D:\a\".to_string()));
        assert_eq!(app.settings.recent_repositories, vec![r"D:\b".to_string()]);
    }

    #[test]
    fn a_conflicted_file_opens_compare_on_yours_against_theirs() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(core_domain::RepoStatus {
            staged_files: vec![],
            unstaged_files: vec!["plain.rs".into()],
            untracked_files: vec![],
            tracking: None,
            head_commit_id: None,
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec!["clash.rs".into()],
            rebase: None,
        });
        let _ = app.update(Message::OpenCompare { path: None, against: None });
        let compare = app.compare.as_ref().expect("open");
        assert_eq!(compare.path, "clash.rs", "conflicts come first");
        assert_eq!(compare.left, CompareSide::Revision(crate::compare::STAGE_YOURS.into()));
        assert!(compare.loading);

        let _ = app.update(Message::ComparePathPicked("plain.rs".into()));
        let compare = app.compare.as_ref().expect("still open");
        assert_eq!(compare.left, CompareSide::Revision(crate::compare::HEAD.into()));
        assert_eq!(compare.right, CompareSide::WorkingTree);

        let _ = app.update(Message::Escape);
        assert!(app.compare.is_none(), "Escape closes it");
    }

    fn conflicted_status() -> core_domain::RepoStatus {
        core_domain::RepoStatus {
            staged_files: vec![],
            unstaged_files: vec![],
            untracked_files: vec![],
            tracking: None,
            head_commit_id: None,
            kinds: Default::default(),
            operation: Some(core_domain::RepoOperation::Merge),
            conflicted_files: vec!["clash.rs".into()],
            rebase: None,
        }
    }

    fn stopped_at(operation: core_domain::RepoOperation, conflicted: &[&str]) -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(core_domain::RepoStatus {
            operation: Some(operation),
            conflicted_files: conflicted.iter().map(|name| name.to_string()).collect(),
            ..conflicted_status()
        });
        app
    }

    fn running_command(app: &GitApp) -> &str {
        &app.activity.running().expect("something runs").record.command
    }

    #[test]
    fn abort_asks_first() {
        let mut app = stopped_at(core_domain::RepoOperation::Merge, &[]);
        let _ = app.update(Message::AbortOperation);
        assert_eq!(app.history_prompt, Some(HistoryPrompt::Abort(core_domain::RepoOperation::Merge)));
        assert!(!app.session().state.loading, "nothing runs yet");
        let _ = app.update(Message::Escape);
        assert!(app.history_prompt.is_none() && !app.session().state.loading);

        let _ = app.update(Message::ConfirmAbort);
        assert!(!app.session().state.loading, "nothing was asked");
        let _ = app.update(Message::AbortOperation);
        let _ = app.update(Message::ConfirmAbort);
        assert_eq!(running_command(&app), "git merge --abort");
    }

    #[test]
    fn skip_asks_only_when_there_is_something_to_lose() {
        use core_domain::RepoOperation::{CherryPick, Merge, Rebase};
        let mut app = stopped_at(Rebase, &["clash.rs"]);
        let _ = app.update(Message::SkipOperation);
        assert_eq!(app.history_prompt, Some(HistoryPrompt::Skip(Rebase)));
        let _ = app.update(Message::ConfirmSkip);
        assert_eq!(running_command(&app), "git rebase --skip");

        let mut empty = stopped_at(CherryPick, &[]);
        let _ = empty.update(Message::SkipOperation);
        assert_eq!(running_command(&empty), "git cherry-pick --skip");

        let mut merge = stopped_at(Merge, &[]);
        let _ = merge.update(Message::SkipOperation);
        assert!(merge.history_prompt.is_none() && !merge.session().state.loading);
    }

    fn refused_push() -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.branches = vec![branch("fix", true)];
        let _ = app.update(Message::Push);
        let refusal = DomainError::UpstreamHasAnotherName {
            branch: "fix".into(),
            remote: "origin".into(),
            upstream: "origin/main".into(),
        };
        let _ = app.update(Message::PushFinished(app.active_key(), Err(refusal)));
        app
    }

    #[test]
    fn a_push_to_a_branch_of_another_name_asks_where_it_goes() {
        let mut own = refused_push();
        assert!(!own.session().state.loading);
        assert!(matches!(&own.history_prompt, Some(HistoryPrompt::PushElsewhere { upstream, .. }) if upstream == "origin/main"));
        let _ = own.update(Message::ConfirmPushOwnName);
        assert_eq!(running_command(&own), "git push --set-upstream origin HEAD");

        let mut followed = refused_push();
        let _ = followed.update(Message::ConfirmPushUpstream);
        assert_eq!(running_command(&followed), "git push origin HEAD:main");
        assert!(followed.history_prompt.is_none());

        let mut moved = refused_push();
        moved.session_mut().state.branches = vec![branch("other", true)];
        let _ = moved.update(Message::ConfirmPushOwnName);
        assert!(moved.activity.running().is_none(), "another branch is checked out now");
    }

    #[test]
    fn what_waits_on_a_server_can_be_cancelled_and_nothing_else() {
        let repo = Arc::new(FakeGitRepository::ok());
        let mut app = GitApp::with_repo(repo.clone());
        let cancels = || repo.remote_cancels.load(std::sync::atomic::Ordering::SeqCst);
        let _ = app.update(Message::CancelRemote);
        assert_eq!((app.cancellable(), cancels()), (None, 0));
        let _ = app.update(Message::Fetch);
        assert_eq!(app.cancellable(), Some("Fetch"));
        let _ = app.update(Message::CancelRemote);
        assert_eq!(cancels(), 1);

        let mut other = stopped_at(core_domain::RepoOperation::Rebase, &[]);
        let _ = other.update(Message::ContinueOperation);
        assert!(other.session().state.loading);
        assert_eq!(other.cancellable(), None);
    }

    #[test]
    fn a_switch_whose_hook_failed_is_read_again_and_keeps_its_message() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.loading = true;
        let failed = Err(DomainError::SwitchedWithWarning("hook says no".into()));
        let _ = app.update(Message::CheckoutFinished(app.active_key(), failed));
        assert!(app.session().state.loading, "the new branch is being read");
        let error = app.error.as_deref().expect("still says why");
        assert!(error.contains("was switched") && error.contains("hook says no"), "{error}");
    }

    #[test]
    fn a_conflicted_file_opens_in_the_merge_tool_git_would_run() {
        use crate::compare::MergeTool;
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(conflicted_status());
        let _ = app.update(Message::OpenCompare { path: Some("clash.rs".into()), against: None });
        assert_eq!(app.compare.as_ref().expect("open").merge_tool, MergeTool::Looking);

        // An answer for another tab is not this window's.
        let _ = app.update(Message::MergeToolFound { session_path: "elsewhere".into(), result: Ok(Some("x".into())) });
        assert_eq!(app.compare.as_ref().expect("open").merge_tool, MergeTool::Looking);

        let session_path = app.session().path.clone();
        let _ = app.update(Message::MergeToolFound { session_path, result: Ok(Some("p4merge".into())) });
        assert_eq!(app.compare.as_ref().expect("open").merge_tool, MergeTool::Named("p4merge".into()));

        let _ = app.update(Message::OpenMergeTool("clash.rs".into()));
        assert!(app.compare.is_none(), "the tool owns the file now");
        assert!(app.session().state.loading, "busy until the tool closes");
        let running = app.activity.running().expect("logged");
        assert_eq!(running.record.command, "git mergetool --no-prompt --tool p4merge -- clash.rs");
    }

    #[test]
    fn merging_a_commit_from_the_graph_asks_first_and_previews_without_merging() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let id = "aaaaaaa1".to_string();

        let _ = app.update(Message::ContextMenuAction(crate::context_menu::ContextActionKind::MergeCommit { id: id.clone() }));

        assert_eq!(app.history_prompt, Some(HistoryPrompt::Merge { name: id.clone(), no_ff: false }));
        assert_eq!(app.merge_preview, Some((id.clone(), MergePreviewState::Looking)));
        assert!(!app.session().state.loading, "nothing runs until Merge is pressed");

        // An answer for another name is dropped; the one asked about lands.
        let other = core_domain::MergePreview { commits: 9, ..Default::default() };
        let _ = app.update(Message::MergePreviewLoaded { name: "elsewhere".into(), result: Ok(other) });
        assert_eq!(app.merge_preview, Some((id.clone(), MergePreviewState::Looking)));
        let preview = core_domain::MergePreview {
            commits: 2,
            fast_forward: false,
            files: vec!["a.rs".into(), "b.rs".into()],
            conflicts: vec!["a.rs".into()],
        };
        let _ = app.update(Message::MergePreviewLoaded { name: id.clone(), result: Ok(preview.clone()) });
        assert_eq!(app.merge_preview, Some((id, MergePreviewState::Ready(preview))));

        let _ = app.update(Message::CancelHistory);
        assert!(app.merge_preview.is_none(), "closing the dialog drops the preview");
    }

    #[test]
    fn merging_a_commit_with_no_branch_at_its_tip_runs_git() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.branches = vec![branch("main", true)];
        app.session_mut().state.commits = vec![commit("aaaaaaa1")];
        let id = "aaaaaaa1".to_string();

        let _ = app.update(Message::ContextMenuAction(crate::context_menu::ContextActionKind::MergeCommit { id: id.clone() }));
        let _ = app.update(Message::ConfirmMerge);

        assert_eq!(app.error, None, "not refused as a branch that is gone");
        assert!(app.session().state.loading, "git merge runs");
        assert!(app.activity.running().is_some(), "and is logged");
        assert!(app.history_prompt.is_none());
    }

    #[test]
    fn merging_a_commit_that_is_one_branchs_tip_names_the_branch() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let id = "aaaaaaa1".to_string();
        let mut feature = branch("feature", false);
        feature.tip = id.clone();
        app.session_mut().state.branches = vec![branch("main", true), feature];
        app.session_mut().state.commits = vec![commit("aaaaaaa1")];

        let _ = app.update(Message::ContextMenuAction(crate::context_menu::ContextActionKind::MergeCommit { id: id.clone() }));

        assert_eq!(app.history_prompt, Some(HistoryPrompt::Merge { name: "feature".into(), no_ff: false }));

        // Two branches there: neither is the obvious name, so the hash stays.
        let mut other = branch("other", false);
        other.tip = id.clone();
        app.session_mut().state.branches.push(other);
        let _ = app.update(Message::CancelHistory);
        let _ = app.update(Message::ContextMenuAction(crate::context_menu::ContextActionKind::MergeCommit { id: id.clone() }));
        assert_eq!(app.history_prompt, Some(HistoryPrompt::Merge { name: id, no_ff: false }));
    }

    #[test]
    fn the_conflict_bar_opens_the_first_conflicted_file_in_the_merge_tool() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::ResolveNextConflict);
        assert!(app.activity.running().is_none(), "no conflict: nothing to open");

        app.session_mut().state.current_status = Some(conflicted_status());
        let _ = app.update(Message::ResolveNextConflict);

        assert!(app.session().state.loading, "busy until the tool closes");
        let running = app.activity.running().expect("logged");
        assert_eq!(running.record.detail, "clash.rs");
    }

    #[test]
    fn without_a_merge_tool_nothing_is_launched() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(conflicted_status());
        let _ = app.update(Message::OpenCompare { path: Some("clash.rs".into()), against: None });
        let session_path = app.session().path.clone();
        let _ = app.update(Message::MergeToolFound { session_path, result: Ok(None) });
        let _ = app.update(Message::OpenMergeTool("clash.rs".into()));
        assert!(app.compare.is_some(), "the window stays: there was nothing to open");
        assert!(!app.session().state.loading);
    }

    /// A tab with two branches, one loaded commit, a changed and a conflicted file, and
    /// Compare open on the changed one.
    fn app_comparing_plain() -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let branch = |name: &str| core_domain::Branch {
            name: name.into(),
            is_remote: false,
            is_head: false,
            tip: String::new(),
            ahead: 0,
            behind: 0,
        };
        app.session_mut().state.branches = vec![branch("main"), branch("feature/tenant-db-isolation")];
        app.session_mut().state.commits = vec![core_domain::Commit {
            id: "c0ffee1234567890c0ffee1234567890c0ffee12".into(),
            parent_ids: vec![],
            author: "Ada".into(),
            message: "Isolate tenant databases\n\nbody".into(),
            timestamp: 0,
        }];
        app.session_mut().state.current_status = Some(core_domain::RepoStatus {
            staged_files: vec![],
            unstaged_files: vec!["plain.rs".into()],
            untracked_files: vec![],
            tracking: None,
            head_commit_id: None,
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec!["clash.rs".into()],
            rebase: None,
        });
        let _ = app.update(Message::OpenCompare { path: Some("plain.rs".into()), against: None });
        app
    }

    fn palette_labels(app: &GitApp) -> Vec<String> {
        let (items, ranked) = app.palette_results();
        ranked.into_iter().map(|index| items[index].label.clone()).collect()
    }

    #[test]
    fn a_compare_side_is_picked_from_the_palette_with_ranking_and_commits() {
        use crate::palette::PalettePurpose;
        let mut app = app_comparing_plain();

        let _ = app.update(Message::OpenComparePicker(PalettePurpose::CompareSide { left: true }));
        assert_eq!(app.palette.as_ref().map(|palette| palette.purpose), Some(PalettePurpose::CompareSide { left: true }));
        assert_eq!(
            palette_labels(&app),
            ["Working tree", "HEAD", "main", "feature/tenant-db-isolation", "Isolate tenant databases"],
            "the sides, then branches, then loaded commits"
        );

        // Ranked as Ctrl+P ranks: word starts win, so "tdb" finds the branch first.
        let _ = app.update(Message::PaletteQueryChanged("tdb".into()));
        assert_eq!(palette_labels(&app)[0], "feature/tenant-db-isolation");
        let _ = app.update(Message::PaletteSubmit);
        assert!(app.palette.is_none(), "picking closes it");
        let compare = app.compare.as_ref().expect("still open");
        assert_eq!(compare.left, CompareSide::Revision("feature/tenant-db-isolation".into()));
        assert!(compare.loading, "and compares at once");

        // A commit is a side too, by its full id.
        let _ = app.update(Message::OpenComparePicker(PalettePurpose::CompareSide { left: false }));
        let _ = app.update(Message::PaletteQueryChanged("c: isolate".into()));
        let _ = app.update(Message::PaletteSubmit);
        assert_eq!(
            app.compare.as_ref().expect("open").right,
            CompareSide::Revision("c0ffee1234567890c0ffee1234567890c0ffee12".into())
        );
    }

    #[test]
    fn a_conflicted_file_adds_the_stages_to_the_side_picker() {
        use crate::palette::PalettePurpose;
        let mut app = app_comparing_plain();
        let _ = app.update(Message::ComparePathPicked("clash.rs".into()));
        let _ = app.update(Message::OpenComparePicker(PalettePurpose::CompareSide { left: false }));
        assert!(palette_labels(&app).contains(&"Theirs (incoming)".to_string()));
    }

    #[test]
    fn ctrl_p_over_compare_picks_the_file_and_closes_with_it() {
        use crate::palette::PalettePurpose;
        let mut app = app_comparing_plain();

        let _ = app.update(Message::TogglePalette(String::new()));
        assert_eq!(app.palette.as_ref().map(|palette| palette.purpose), Some(PalettePurpose::CompareFile));
        assert_eq!(palette_labels(&app), ["clash.rs", "plain.rs"], "conflicts first");

        // The same button again closes it; Escape closes the palette before Compare.
        let _ = app.update(Message::OpenComparePicker(PalettePurpose::CompareFile));
        assert!(app.palette.is_none());
        let _ = app.update(Message::OpenComparePicker(PalettePurpose::CompareFile));
        let _ = app.update(Message::Escape);
        assert!(app.palette.is_none() && app.compare.is_some());

        let _ = app.update(Message::OpenComparePicker(PalettePurpose::CompareFile));
        let _ = app.update(Message::PaletteQueryChanged("clash".into()));
        let _ = app.update(Message::PaletteSubmit);
        let compare = app.compare.as_ref().expect("open");
        assert_eq!(compare.path, "clash.rs");
        assert_eq!(compare.left, CompareSide::Revision(crate::compare::STAGE_YOURS.into()), "a conflict opens on yours");

        // Closing Compare takes a picker with it; with no Compare there is nothing to pick for.
        let _ = app.update(Message::OpenComparePicker(PalettePurpose::CompareFile));
        let _ = app.update(Message::CloseCompare);
        assert!(app.palette.is_none());
        let _ = app.update(Message::OpenComparePicker(PalettePurpose::CompareFile));
        assert!(app.palette.is_none());
        let _ = app.update(Message::TogglePalette(String::new()));
        assert_eq!(app.palette.as_ref().map(|palette| palette.purpose), Some(PalettePurpose::Go), "plain Ctrl+P again");
    }

    #[test]
    fn a_stale_compare_answer_is_dropped() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::OpenCompare { path: Some("a.rs".into()), against: Some("main".into()) });
        let first = app.compare.as_ref().expect("open").generation;
        let _ = app.update(Message::CompareSwap);
        let patch = core_domain::Patch { path: "a.rs".into(), hunks: vec![], binary: false, kind: core_domain::ChangeKind::Modified, old_path: None };
        let _ = app.update(Message::CompareLoaded { generation: first, result: Ok(patch) });
        let compare = app.compare.as_ref().expect("open");
        assert!(compare.loading && compare.result.is_none(), "the older answer must not land");
    }

    #[test]
    fn output_of_a_stopped_command_cannot_land_in_the_next() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.shell_run = 2;
        app.shell_busy = true;
        let _ = app.update(Message::Shell(1, ShellEvent::Line { error: false, text: "old".into() }));
        assert!(!app.console.text().contains("old"));
        let _ = app.update(Message::Shell(2, ShellEvent::Line { error: true, text: "fatal".into() }));
        let _ = app.update(Message::Shell(2, ShellEvent::Finished { cwd: Some(r"D:\elsewhere".into()), code: Some(1) }));
        assert!(app.console.text().contains("fatal"));
        assert!(!app.shell_busy);
        assert_eq!(app.shell_folder().as_deref(), Some(r"D:\elsewhere"), "cd carries over");
    }

    #[test]
    fn a_push_is_logged_while_it_runs_and_with_its_result() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let repository = app.repository_root().expect("open");
        let _ = app.update(Message::Push);
        let running = app.activity.running().expect("running");
        assert_eq!(running.record.title, "Push");
        assert_eq!(running.record.command, "git push");

        let _ = app.update(Message::PushFinished(
            app.active_key(),
            Err(DomainError::Unknown("! [rejected] development -> development (fetch first)".into())),
        ));
        assert!(app.activity.running().is_none());
        let entries = app.activity.for_repository(&repository);
        assert_eq!(entries.len(), 1);
        assert!(matches!(&entries[0].record.outcome, core_domain::ActivityOutcome::Failed(message) if message.contains("rejected")));
        assert_eq!(app.activity.fresh_failures(&repository), 1);

        let _ = app.update(Message::Fetch);
        let _ = app.update(Message::FetchFinished(app.active_key(), Ok(())));
        let entries = app.activity.for_repository(&repository);
        assert_eq!(entries[0].record.title, "Fetch", "newest first");
        assert_eq!(entries[0].record.outcome, core_domain::ActivityOutcome::Succeeded);
    }

    #[test]
    fn stash_and_branch_actions_are_named_after_what_they_did() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let repository = app.repository_root().expect("open");
        let _ = app.update(Message::StashPop(listed_stash(1, "On main: wip", "5ta5h1")));
        let _ = app.update(Message::StashFinished(app.active_key(), Ok(())));
        let _ = app.update(Message::EditWorktree(WorktreeEdit::Untrack { paths: vec!["bin".into()], ignore: vec!["bin/".into()] }));
        let _ = app.update(Message::WorktreeEditFinished(
            app.active_key(),
            WorktreeEdit::Untrack { paths: vec!["bin".into()], ignore: vec!["bin/".into()] },
            Ok(()),
        ));
        let titles: Vec<String> = app.activity.for_repository(&repository).iter().map(|e| e.record.title.clone()).collect();
        assert_eq!(titles, vec!["Untrack and ignore", "Stash pop"]);
    }

    #[test]
    fn terminal_commands_are_logged_with_their_last_error() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let repository = app.repository_root().expect("open");
        let _ = app.update(Message::ShellInputChanged("git pul".into()));
        let _ = app.update(Message::ShellSubmit);
        let run = app.shell_run;
        assert_eq!(app.activity.running().map(|e| e.record.command.clone()).as_deref(), Some("git pul"));
        let _ = app.update(Message::Shell(run, ShellEvent::Line { error: true, text: "git: 'pul' is not a git command.".into() }));
        let _ = app.update(Message::Shell(run, ShellEvent::Finished { cwd: None, code: Some(1) }));
        let entry = app.activity.for_repository(&repository)[0].clone();
        assert_eq!(entry.record.title, "Terminal");
        assert_eq!(entry.record.outcome, core_domain::ActivityOutcome::Failed("git: 'pul' is not a git command.".into()));
    }

    #[test]
    fn the_saved_log_comes_back_and_survives_opening_another_repository() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let first = app.repository_root().expect("open");
        let saved = core_domain::ActivityRecord {
            started: 1,
            duration_ms: 900,
            title: "Pull".into(),
            detail: "development".into(),
            command: "git pull".into(),
            worktree: String::new(),
            outcome: core_domain::ActivityOutcome::Succeeded,
            output: String::new(),
        };
        let _ = app.update(Message::ActivityLoaded(first.clone(), vec![saved]));
        assert_eq!(app.activity.for_repository(&first).len(), 1);

        let _ = app.update(Message::RepositoryOpened(
            r"D:\other".to_string(),
            Ok(opened(Arc::new(FakeGitRepository::ok()))),
        ));
        assert_eq!(app.repository_root().as_deref(), Some(r"D:\other"));
        assert!(app.activity.for_repository(r"D:\other").is_empty(), "a fresh repository has its own log");
        assert_eq!(app.activity.for_repository(&first).len(), 1, "the first repository's log is kept");

        let _ = app.update(Message::ShowActivity);
        assert!(app.terminal_open && app.bottom_tab == BottomTab::Activity);
    }

    #[test]
    fn clearing_the_log_forgets_only_this_repository() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let repository = app.repository_root().expect("open");
        let _ = app.update(Message::Fetch);
        let _ = app.update(Message::FetchFinished(app.active_key(), Ok(())));
        let _ = app.update(Message::ClearActivity);
        assert!(app.activity.for_repository(&repository).is_empty());
    }

    fn commits(count: usize) -> Vec<core_domain::Commit> {
        (0..count)
            .map(|index| core_domain::Commit {
                id: format!("{index:040x}"),
                parent_ids: vec![],
                author: "a".into(),
                message: "m".into(),
                timestamp: 0,
            })
            .collect()
    }

    #[test]
    fn history_streams_in_behind_the_first_page_until_it_runs_out() {
        use crate::jobs::{COMMIT_PAGE_SIZE, STREAM_CHUNK};
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let key = app.active_key();
        // A full first page: older history may exist, so the next chunk is asked for at once.
        let _ = app.update(Message::RepositoryLoaded(key.clone(), vec![ViewEvent::LogUpdated(commits(COMMIT_PAGE_SIZE))]));
        assert!(app.session().history_more_pending, "streaming starts without a scroll");
        assert_eq!(app.session().history_limit, COMMIT_PAGE_SIZE + STREAM_CHUNK);

        // A chunk lands while a git action runs: the action stays busy, the next chunk follows.
        app.session_mut().state.loading = true;
        let generation = app.session().history_generation;
        let _ = app.update(Message::HistoryPageLoaded(key.clone(), Ok(commits(COMMIT_PAGE_SIZE + STREAM_CHUNK))));
        assert!(app.session().state.loading, "a history chunk never clears the busy state");
        assert!(app.session().history_generation > generation, "the row index will rebuild");
        assert_eq!(app.session().history_limit, COMMIT_PAGE_SIZE + STREAM_CHUNK * 2);

        // A short chunk means the start of history was reached: streaming stops.
        let _ = app.update(Message::HistoryPageLoaded(key, Ok(commits(COMMIT_PAGE_SIZE + STREAM_CHUNK + 7))));
        assert!(!app.session().history_more_pending);
        assert_eq!(app.session().history_limit, COMMIT_PAGE_SIZE + STREAM_CHUNK * 2);
    }

    #[test]
    fn a_refresh_that_finds_no_branch_moved_leaves_the_history_alone() {
        use crate::jobs::COMMIT_PAGE_SIZE;
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let key = app.active_key();
        let roots = core_domain::HistoryRoots { tips: vec!["a".into()], head: Some("a".into()), shallow: vec![] };
        let refs = || vec![ViewEvent::BranchesUpdated(vec![]), ViewEvent::TagsUpdated(vec![])];
        let mut first = vec![ViewEvent::LogUpdated(commits(COMMIT_PAGE_SIZE)), ViewEvent::HistoryRootsRead(roots.clone())];
        first.extend(refs());
        let _ = app.update(Message::RepositoryLoaded(key.clone(), first));
        let _ = app.update(Message::HistoryPageLoaded(key.clone(), Ok(commits(COMMIT_PAGE_SIZE + 5))));
        assert_eq!(app.session().state.history_roots, Some(roots.clone()), "older commits do not change what it was read from");

        let (walk, rows) = (Arc::clone(&app.session().history_cursor), app.session().history_generation);
        // What a stage, a commit or any other finished action sends.
        let _ = app.update(Message::RefreshSession(key.clone()));
        assert_eq!(app.session().state.history_roots, Some(roots), "the load is told what is known");
        let _ = app.update(Message::RepositoryLoaded(key.clone(), refs()));
        assert!(!app.session().state.loading);
        assert_eq!(app.session().state.commits.len(), COMMIT_PAGE_SIZE + 5);
        assert!(Arc::ptr_eq(&walk, &app.session().history_cursor), "the walk goes on");
        assert_eq!(app.session().history_generation, rows, "no row is made again");

        // A page that failed leaves the history short: the next refresh reads it again.
        let _ = app.update(Message::HistoryPageLoaded(key, Err(DomainError::RepositoryNotFound)));
        assert_eq!(app.session().state.history_roots, None);
    }

    #[test]
    fn a_refresh_asked_for_reads_the_history_again() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.history_roots = Some(core_domain::HistoryRoots::default());
        let _ = app.update(Message::RefreshRepository);
        assert_eq!(app.session().state.history_roots, None);
    }

    #[test]
    fn a_history_page_is_appended_once_and_a_reload_restarts_the_walk() {
        use crate::jobs::COMMIT_PAGE_SIZE;
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let key = app.active_key();
        let _ = app.update(Message::RepositoryLoaded(key.clone(), vec![ViewEvent::LogUpdated(commits(COMMIT_PAGE_SIZE))]));
        let walk = Arc::clone(&app.session().history_cursor);

        // A page overlapping what is loaded adds only its new commits, after the loaded ones.
        let mut page = commits(COMMIT_PAGE_SIZE + 5);
        page.drain(..COMMIT_PAGE_SIZE - 2);
        let generation = app.session().history_generation;
        let _ = app.update(Message::HistoryPageLoaded(key.clone(), Ok(page)));
        let loaded = &app.session().state.commits;
        assert_eq!(loaded.len(), COMMIT_PAGE_SIZE + 5);
        assert_eq!(loaded.last().map(|commit| commit.id.as_str()), Some(format!("{:040x}", COMMIT_PAGE_SIZE + 4).as_str()));
        assert!(app.session().history_generation > generation);
        assert!(Arc::ptr_eq(&walk, &app.session().history_cursor), "the same walk goes on");

        // A page with nothing new changes nothing.
        let generation = app.session().history_generation;
        let _ = app.update(Message::HistoryPageLoaded(key.clone(), Ok(commits(3))));
        assert_eq!(app.session().history_generation, generation);

        // Reloading the log from the top forgets the walk: the next page starts a new one.
        let _ = app.update(Message::RepositoryLoaded(key, vec![ViewEvent::LogUpdated(commits(COMMIT_PAGE_SIZE))]));
        assert!(!Arc::ptr_eq(&walk, &app.session().history_cursor));
    }

    /// A walk that has been used: it holds a repository open until it is let go.
    fn walking(session: &mut WorktreeSession) -> std::sync::Weak<std::sync::Mutex<Option<Box<dyn core_domain::LogCursor>>>> {
        *session.history_cursor.lock().expect("unpoisoned") = Some(session.adapter.log_cursor(Vec::new()).expect("a walk"));
        Arc::downgrade(&session.history_cursor)
    }

    #[test]
    fn only_the_tab_in_front_keeps_a_history_walk() {
        let mut app = a_left_for_b(unavailable_opener());
        app.sessions.push(WorktreeSession::new(r"D:\Repos\B-linked".to_string(), Arc::new(populated_repo()), AppSettings::default()));
        let front = walking(&mut app.sessions[0]);

        // Left for another tab with nothing being read: the walk goes.
        let _ = app.update(Message::SelectWorktreeTab(1));
        assert!(front.upgrade().is_none(), "the tab left behind lets go of its walk");

        // Left while a page is on its way: kept until the tab has what it streams by itself.
        let reading = walking(&mut app.sessions[1]);
        app.sessions[1].history_more_pending = true;
        let _ = app.update(Message::SelectWorktreeTab(0));
        assert!(reading.upgrade().is_some(), "the page under way is not cut off");
        let key = app.sessions[1].key();
        let _ = app.update(Message::HistoryPageLoaded(key, Ok(Vec::new())));
        assert!(reading.upgrade().is_none(), "the last page has landed");

        // The tab in front keeps its walk when a page lands: a scroll to the end goes on from there.
        let front = walking(&mut app.sessions[0]);
        let key = app.sessions[0].key();
        let _ = app.update(Message::HistoryPageLoaded(key, Ok(Vec::new())));
        assert!(front.upgrade().is_some());

        // Another repository opens: the one parked holds no walk at all.
        let _ = app.update(Message::RepositoryOpened(WARM_A.to_string(), Ok(opened(Arc::new(populated_repo())))));
        assert!(front.upgrade().is_none(), "parked");
    }

    #[test]
    fn outrunning_the_stream_asks_for_bigger_chunks() {
        use crate::jobs::{COMMIT_PAGE_SIZE, STREAM_CHUNK, STREAM_CHUNK_URGENT};
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let key = app.active_key();
        let _ = app.update(Message::RepositoryLoaded(key.clone(), vec![ViewEvent::LogUpdated(commits(COMMIT_PAGE_SIZE))]));
        // The user reaches the end while a chunk is still on its way.
        let _ = app.update(Message::HistoryScrolled { x: 0.0, offset: 4_500.0, height: 500.0, content: 5_200.0 });
        assert!(app.session().history_urgent);
        let limit = app.session().history_limit;
        let _ = app.update(Message::HistoryPageLoaded(key, Ok(commits(limit))));
        assert_eq!(app.session().history_limit, limit + STREAM_CHUNK_URGENT, "the next chunk is the big one");
        assert!(!app.session().history_urgent, "urgency is per wait");
        const { assert!(STREAM_CHUNK_URGENT > STREAM_CHUNK) };
    }

    #[test]
    fn streaming_stops_at_its_cap_but_scrolling_to_the_end_reads_on() {
        use crate::jobs::{STREAM_CAP, STREAM_CHUNK_URGENT};
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let key = app.active_key();
        app.session_mut().history_limit = STREAM_CAP;
        let _ = app.update(Message::HistoryPageLoaded(key, Ok(commits(STREAM_CAP))));
        assert!(!app.session().history_more_pending, "no more on its own past the cap");
        let _ = app.update(Message::HistoryScrolled { x: 0.0, offset: 4_500.0, height: 500.0, content: 5_200.0 });
        assert!(app.session().history_more_pending, "the user asked by scrolling to the end");
        assert_eq!(app.session().history_limit, STREAM_CAP + STREAM_CHUNK_URGENT);
    }

    #[test]
    fn a_context_menu_opens_where_the_pointer_was_last_recorded() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        crate::pointer::record(iced::Point::new(321.0, 45.5));
        let _ = app.update(Message::OpenContextMenu {
            target: crate::context_menu::ContextTarget::Stash(listed_stash(0, "m", "5ta5h0")),
        });
        let menu = app.context_menu.as_ref().expect("open");
        assert_eq!((menu.x, menu.y), (321.0, 45.5));
    }

    #[test]
    fn a_folder_is_inside_its_root_and_not_a_sibling() {
        assert!(folder_is_inside(r"D:\Repos\x\src", r"D:\Repos\x"));
        assert!(folder_is_inside("D:/Repos/x/", r"D:\Repos\x"));
        assert!(!folder_is_inside(r"D:\Repos\xy", r"D:\Repos\x"));
    }

    fn dirty_app() -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.files_as_tree = false;
        app.session_mut().state.current_status = Some(core_domain::RepoStatus {
            staged_files: vec!["s.rs".into()],
            unstaged_files: vec!["a.rs".into(), "b.rs".into(), "c.rs".into()],
            untracked_files: vec!["n.rs".into()],
            tracking: None,
            head_commit_id: None,
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        });
        app
    }

    fn click(app: &mut GitApp, path: &str, modifiers: iced::keyboard::Modifiers) {
        let _ = app.update(Message::ModifiersChanged(modifiers));
        let _ = app.update(Message::FocusFile { path: path.into(), place: FileDisposition::Unstaged });
    }

    fn marked(app: &GitApp) -> Vec<&str> {
        app.session().marked_files.iter().map(|mark| mark.path.as_str()).collect()
    }

    #[test]
    fn click_ctrl_click_and_shift_click_build_the_selection() {
        use iced::keyboard::Modifiers;
        let mut app = dirty_app();
        click(&mut app, "a.rs", Modifiers::default());
        assert_eq!(marked(&app), ["a.rs"]);
        click(&mut app, "c.rs", Modifiers::CTRL);
        assert_eq!(marked(&app), ["a.rs", "c.rs"]);
        click(&mut app, "a.rs", Modifiers::SHIFT);
        assert_eq!(marked(&app), ["a.rs", "b.rs", "c.rs"], "range from the Ctrl-click anchor");
        click(&mut app, "b.rs", Modifiers::default());
        assert_eq!(marked(&app), ["b.rs"]);
    }

    #[test]
    fn right_click_on_a_selection_offers_actions_for_all_of_it() {
        use iced::keyboard::Modifiers;
        let mut app = dirty_app();
        click(&mut app, "a.rs", Modifiers::default());
        click(&mut app, "b.rs", Modifiers::CTRL);
        let _ = app.update(Message::ChangeContextMenu { path: "b.rs".into(), place: FileDisposition::Unstaged });
        assert!(matches!(
            app.context_menu.as_ref().map(|menu| &menu.target),
            Some(crate::context_menu::ContextTarget::Changes { files }) if files.len() == 2
        ));
        // Outside the selection: that row alone.
        let _ = app.update(Message::ChangeContextMenu { path: "c.rs".into(), place: FileDisposition::Unstaged });
        assert_eq!(marked(&app), ["c.rs"]);
    }

    #[test]
    fn discarding_a_selection_asks_once_for_every_file() {
        use iced::keyboard::Modifiers;
        let mut app = dirty_app();
        click(&mut app, "a.rs", Modifiers::default());
        click(&mut app, "c.rs", Modifiers::SHIFT);
        let _ = app.update(Message::AskDiscard);
        assert_eq!(app.confirm_discard.as_ref().map(Vec::len), Some(3));
    }

    #[test]
    fn stash_opens_a_dialog_and_keeps_the_options() {
        let mut app = dirty_app();
        let _ = app.update(Message::StashPush);
        let _ = app.update(Message::StashMessageChanged("wip: half done".into()));
        let _ = app.update(Message::StashUntrackedToggled(true));
        assert_eq!(
            app.stash_prompt,
            Some(StashPrompt { message: "wip: half done".into(), include_untracked: true, paths: vec![] })
        );
        let _ = app.update(Message::ConfirmStash);
        assert!(app.stash_prompt.is_none());
        assert!(app.session().state.loading);
    }

    #[test]
    fn merge_opens_without_a_selection_and_waits_for_a_branch() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.branches = vec![branch("main", true), branch("feature", false)];
        let _ = app.update(Message::AskMerge);
        assert_eq!(app.history_prompt, Some(HistoryPrompt::Merge { name: String::new(), no_ff: false }));
        let _ = app.update(Message::ConfirmMerge);
        assert!(!app.session().state.loading, "no branch picked yet");
        let _ = app.update(Message::MergeTargetPicked("feature".into()));
        let _ = app.update(Message::MergeNoFfToggled(true));
        let _ = app.update(Message::ConfirmMerge);
        assert!(app.session().state.loading);
    }

    #[test]
    fn scrolling_or_an_unclaimed_right_press_closes_the_context_menu() {
        use iced::event::Status;
        use iced::mouse::{Button, Event as Mouse, ScrollDelta};
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let target = crate::context_menu::ContextTarget::Commit { id: "aaaaaaa1".into(), subject: "x".into(), parents: 1 };
        let _ = app.update(Message::OpenContextMenu { target: target.clone() });
        assert!(app.context_menu.is_some());
        // The backdrop sends this for a wheel turn, so the list never scrolls under the menu.
        let _ = app.update(Message::CloseContextMenu);
        assert!(app.context_menu.is_none());

        let right = iced::Event::Mouse(Mouse::ButtonPressed(Button::Right));
        assert!(matches!(close_on_unclaimed_right_press(right.clone(), Status::Ignored), Some(Message::CloseContextMenu)));
        assert!(close_on_unclaimed_right_press(right, Status::Captured).is_none(), "a row opened its own menu");
        let left = iced::Event::Mouse(Mouse::ButtonPressed(Button::Left));
        assert!(close_on_unclaimed_right_press(left, Status::Ignored).is_none());
        let wheel = iced::Event::Mouse(Mouse::WheelScrolled { delta: ScrollDelta::Lines { x: 0.0, y: 1.0 } });
        assert!(close_on_unclaimed_right_press(wheel, Status::Ignored).is_none());
    }

    #[test]
    fn the_window_size_keeps_its_height() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        assert_eq!(app.window_size(), iced::Size::ZERO, "unknown until the first resize");
        let _ = app.update(Message::WindowResized(iced::Size::new(1300.0, 700.0)));
        assert_eq!(app.window_size(), iced::Size::new(1300.0, 700.0));
    }

    #[test]
    fn a_history_action_while_busy_says_to_wait_and_keeps_the_dialog() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.branches = vec![branch("main", true), branch("feature", false)];
        let _ = app.update(Message::AskMerge);
        let _ = app.update(Message::MergeTargetPicked("feature".into()));
        app.session_mut().state.loading = true;

        let _ = app.update(Message::ConfirmMerge);

        assert_eq!(app.error.as_deref(), Some(WAIT_FOR_GIT));
        assert!(app.history_prompt.is_some(), "kept open to try again");
        assert!(app.activity.running().is_none(), "nothing started");

        let _ = app.update(Message::CancelHistory);
        app.error = None;
        let _ = app.update(Message::AskMerge);
        assert_eq!(app.error.as_deref(), Some(WAIT_FOR_GIT), "asking says so too");
    }

    #[test]
    fn a_merge_with_nothing_to_bring_in_is_refused_and_says_why() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.branches = vec![branch("main", true), branch("feature", false)];
        let _ = app.update(Message::AskMerge);
        let _ = app.update(Message::MergeTargetPicked("feature".into()));
        let empty = core_domain::MergePreview::default();
        let _ = app.update(Message::MergePreviewLoaded { name: "feature".into(), result: Ok(empty.clone()) });

        let _ = app.update(Message::ConfirmMerge);

        assert!(!app.session().state.loading, "nothing to merge: git does not run");
        assert!(app.history_prompt.is_some(), "the dialog stays to say so");

        let ready = MergePreviewState::Ready(empty);
        assert_eq!(merge_button_state("feature", Some(&ready)), (false, Some(NOTHING_TO_MERGE)));
        let some = MergePreviewState::Ready(core_domain::MergePreview { commits: 1, ..Default::default() });
        assert_eq!(merge_button_state("feature", Some(&some)), (true, None));
        assert_eq!(merge_button_state("feature", Some(&MergePreviewState::Looking)), (true, None));
        assert_eq!(merge_button_state("", None), (false, None), "no branch picked yet");
    }

    #[test]
    fn a_conflict_reads_as_a_stop_not_as_gits_first_line() {
        let git = "Auto-merging Config.cs\nCONFLICT (content): Merge conflict in Config.cs\nAutomatic merge failed; fix conflicts and then commit the result.";
        assert_eq!(stopped_on_conflicts(git), Some(STOPPED_ON_CONFLICTS));
        assert_eq!(stopped_on_conflicts("fatal: not something we can merge"), None);
    }

    #[test]
    fn stepping_through_differences_stops_at_the_last() {
        use core_domain::{DiffLine, DiffLineKind, Hunk, Patch};
        let line = |kind, text: &str| DiffLine::new(kind, text);
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().patches = vec![Patch {
            path: "a.rs".into(),
            binary: false,
            hunks: vec![Hunk {
                header: "@@ -1,3 +1,3 @@".into(),
                lines: vec![
                    line(DiffLineKind::Removed, "a"),
                    line(DiffLineKind::Added, "A"),
                    line(DiffLineKind::Context, "b"),
                    line(DiffLineKind::Added, "c"),
                ],
            }],
            kind: core_domain::ChangeKind::Modified,
            old_path: None,
        }];
        let _ = app.update(Message::StepDiffChange(true));
        assert_eq!(app.session().diff_change, Some(0));
        let _ = app.update(Message::StepDiffChange(true));
        assert_eq!(app.session().diff_change, Some(1));
        let _ = app.update(Message::StepDiffChange(true));
        assert_eq!(app.session().diff_change, Some(1), "stays on the last difference");
        let _ = app.update(Message::ToggleDiffSplit);
        assert!(!app.diff_split);
        assert_eq!(app.session().diff_change, None);
    }

    #[test]
    fn the_branch_picker_sets_focus_or_a_branch_filter() {
        use crate::log_filter::LogChoice;
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::BranchChoicePicked(LogChoice::Named("dev".into())));
        assert_eq!(app.session().branch_filter.as_deref(), Some("dev"));
        assert!(!app.session().focus_current_branch);
        let _ = app.update(Message::BranchChoicePicked(LogChoice::Head));
        assert!(app.session().focus_current_branch);
        assert!(app.session().branch_filter.is_none());
        let _ = app.update(Message::BranchChoicePicked(LogChoice::All));
        assert!(!app.session().focus_current_branch);
    }

    #[test]
    fn the_user_picker_sets_and_clears_the_author_filter() {
        use crate::log_filter::LogChoice;
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let _ = app.update(Message::AuthorChoicePicked(LogChoice::Named("Ada".into())));
        assert_eq!(app.session().author_filter.as_deref(), Some("Ada"));
        let _ = app.update(Message::AuthorChoicePicked(LogChoice::All));
        assert!(app.session().author_filter.is_none());
    }

    #[test]
    fn focus_and_show_all_clear_the_branch_filter() {
        let mut app = on_branch("main", true);
        app.session_mut().branch_filter = Some("feature".to_string());
        let _ = app.update(Message::ToggleFocusCurrentBranch);
        assert!(app.session().branch_filter.is_none());
        app.session_mut().branch_filter = Some("feature".to_string());
        let _ = app.update(Message::ClearBranchFilter);
        assert!(app.session().branch_filter.is_none());
        assert!(!app.session().focus_current_branch);
    }

    #[test]
    fn a_new_branch_can_start_from_a_remote_and_skip_checkout() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.branches = vec![
            branch("main", true),
            Branch {
                name: "origin/feature".to_string(),
                is_remote: true,
                is_head: false,
                tip: "abc".to_string(),
                ahead: 0,
                behind: 0,
            },
        ];
        let _ = app.update(Message::AskCreateBranchFrom("origin/feature".to_string()));
        let _ = app.update(Message::BranchNameChanged("feature".to_string()));
        let _ = app.update(Message::BranchCheckoutToggled(false));
        let _ = app.update(Message::ConfirmBranch);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert!(app.session().state.loading, "the create started");
        assert!(app.session().pending_checkout.is_none(), "checkout was unticked");
    }

    /// On `main`, with `origin/main` and `origin/feature/login` on the remote.
    fn with_remote_branches() -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let remote = |name: &str| Branch { is_remote: true, ..branch(name, false) };
        app.session_mut().state.branches = vec![branch("main", true), remote("origin/main"), remote("origin/feature/login")];
        app
    }

    fn offered_name(app: &GitApp) -> &str {
        match &app.branch_prompt {
            Some(BranchPrompt::Create { name, .. }) => name,
            other => panic!("not asking for a name: {other:?}"),
        }
    }

    fn command_of_create(app: &mut GitApp) -> String {
        let _ = app.update(Message::ConfirmBranch);
        app.activity.running().expect("the create started").record.command.clone()
    }

    #[test]
    fn a_branch_from_a_remote_one_takes_its_name_and_follows_it() {
        let start = "origin/feature/login".to_string();
        let mut app = with_remote_branches();
        let _ = app.update(Message::AskCreateBranchFrom(start.clone()));
        assert_eq!(offered_name(&app), "feature/login");
        assert_eq!(app.new_branch_note().as_deref(), Some("Follows origin/feature/login: Pull and Push use it."));
        assert_eq!(command_of_create(&mut app), "git branch --track feature/login origin/feature/login");

        let mut toolbar = with_remote_branches();
        toolbar.session_mut().selection = Some(Selection::Remote { name: start.clone() });
        let _ = toolbar.update(Message::AskCreateBranch);
        assert_eq!(offered_name(&toolbar), "feature/login", "the toolbar's Create too");

        let mut renamed = with_remote_branches();
        let _ = renamed.update(Message::AskCreateBranchFrom(start));
        let _ = renamed.update(Message::BranchNameChanged("fix".to_string()));
        assert_eq!(
            renamed.new_branch_note().as_deref(),
            Some("Under another name it does not follow origin/feature/login. Push publishes it under its own.")
        );
        assert_eq!(command_of_create(&mut renamed), "git branch fix origin/feature/login");
    }

    #[test]
    fn a_name_that_is_taken_here_is_not_offered() {
        let mut app = with_remote_branches();
        let _ = app.update(Message::AskCreateBranchFrom("origin/main".to_string()));
        assert_eq!(offered_name(&app), "");
        assert_eq!(app.new_branch_note().as_deref(), Some("You already have a branch named main, so give this one another name."));

        let _ = app.update(Message::AskCreateBranchFrom("main".to_string()));
        assert_eq!((offered_name(&app), app.new_branch_note()), ("", None), "a local start has no upstream to take");
    }

    #[test]
    fn with_the_setting_off_a_branch_from_a_remote_one_starts_blank_and_follows_nothing() {
        let mut app = with_remote_branches();
        app.settings.git.branch_from_remote_follows = false;
        let _ = app.update(Message::AskCreateBranchFrom("origin/feature/login".to_string()));
        assert_eq!((offered_name(&app), app.new_branch_note()), ("", None));
        let _ = app.update(Message::BranchNameChanged("feature/login".to_string()));
        assert_eq!(command_of_create(&mut app), "git branch feature/login origin/feature/login");
    }

    /// A worktree on a detached HEAD: no local branch, `origin/main` only, and `remotes`.
    fn detached_app(remotes: &[&str]) -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let session = app.session_mut();
        session.state.branches = vec![Branch {
            name: "origin/main".to_string(),
            is_remote: true,
            is_head: false,
            tip: "abc".to_string(),
            ahead: 0,
            behind: 0,
        }];
        session.state.apply_event(ViewEvent::RemotesUpdated(remotes.iter().map(|name| name.to_string()).collect()));
        session.state.loading = false;
        app
    }

    fn pending_remote(app: &GitApp) -> Option<&str> {
        app.session().pending_publish.as_ref().map(|pending| pending.remote.as_str())
    }

    /// Create from HEAD as "topic" with Publish ticked, then let the create and the checkout finish.
    fn create_and_publish(app: &mut GitApp) -> SessionKey {
        let key = app.active_key();
        let _ = app.update(Message::AskCreateBranchFrom("HEAD".to_string()));
        let _ = app.update(Message::BranchNameChanged("topic".to_string()));
        let _ = app.update(Message::BranchPublishToggled(true));
        let _ = app.update(Message::ConfirmBranch);
        assert_eq!(pending_remote(app), Some("origin"));
        let _ = app.update(Message::BranchFinished(key.clone(), Ok(())));
        let _ = app.update(Message::CheckoutFinished(key.clone(), Ok(())));
        key
    }

    #[test]
    fn creating_with_publish_ticked_publishes_after_the_checkout() {
        let mut app = detached_app(&["origin"]);
        let _ = create_and_publish(&mut app);
        assert_eq!(pending_remote(&app), None);
        assert!(app.session().state.loading, "the publish is running");
        let running = app.activity.running().expect("running");
        assert_eq!(running.record.title, "Publish");
        assert_eq!(running.record.detail, "topic to origin");
    }

    #[test]
    fn the_publish_box_needs_the_checkout() {
        let mut app = detached_app(&["origin"]);
        let _ = app.update(Message::AskCreateBranchFrom("HEAD".to_string()));
        let _ = app.update(Message::BranchNameChanged("topic".to_string()));
        let _ = app.update(Message::BranchPublishToggled(true));
        let _ = app.update(Message::BranchCheckoutToggled(false));
        assert!(
            matches!(app.branch_prompt, Some(BranchPrompt::Create { publish: false, .. })),
            "unticking Checkout unticks Publish: {:?}",
            app.branch_prompt
        );
        let _ = app.update(Message::ConfirmBranch);
        assert!(app.session().state.loading, "the create started");
        assert_eq!(pending_remote(&app), None);
    }

    #[test]
    fn a_failed_publish_keeps_the_new_branch_and_says_why() {
        let mut app = detached_app(&["origin"]);
        let key = create_and_publish(&mut app);
        let _ = app.update(Message::PushFinished(key, Err(DomainError::Unknown("rejected".to_string()))));
        assert!(app.error.as_deref().is_some_and(|error| error.contains("rejected")), "{:?}", app.error);
        assert!(app.activity.running().is_none(), "nothing was rolled back");
        // The new branch exists and is checked out: re-read, or the screen still says detached.
        assert!(app.session().state.loading, "a failed push re-reads the repository");
    }

    #[test]
    fn the_palette_does_not_publish_a_detached_head() {
        use crate::actions::{availability, ActionId};
        let mut app = detached_app(&["origin"]);
        app.session_mut().state.apply_event(ViewEvent::StatusUpdated(core_domain::RepoStatus {
            staged_files: vec![],
            unstaged_files: vec![],
            untracked_files: vec![],
            tracking: None,
            head_commit_id: Some("abc".to_string()),
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        }));
        assert_eq!(
            availability(ActionId::Publish, &app.action_context()),
            Err(crate::tracking::DETACHED_LINE)
        );
    }

    #[test]
    fn no_remote_no_publish_box() {
        let mut app = detached_app(&[]);
        let _ = app.update(Message::AskCreateBranchFrom("HEAD".to_string()));
        let _ = app.update(Message::BranchPublishToggled(true));
        assert!(matches!(app.branch_prompt, Some(BranchPrompt::Create { publish: false, .. })));
        assert_eq!(app.publish_box_remote(), None);
    }

    #[test]
    fn checking_out_a_remote_creates_the_tracking_branch_first() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.branches = vec![branch("main", true)];
        let _ = app.update(Message::ContextMenuAction(
            crate::context_menu::ContextActionKind::CheckoutRemote {
                remote: "origin/feature/x".to_string(),
                local: "feature/x".to_string(),
            },
        ));
        assert!(app.session().state.loading);
        assert_eq!(app.session().pending_checkout.as_deref(), Some("feature/x"));
    }

    fn selected_path(app: &GitApp) -> Option<String> {
        match &app.session().selection {
            Some(Selection::File { path, .. }) => Some(path.clone()),
            _ => None,
        }
    }

    fn marked_paths_of(app: &GitApp) -> Vec<String> {
        app.session().marked_files.iter().map(|mark| mark.path.clone()).collect()
    }

    fn key(key: ListKeyName, shift: bool) -> Message {
        Message::ListKey { key, shift }
    }

    #[test]
    fn down_selects_the_next_drawn_commit_without_rebuilding_the_index() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        *app.session().history_index.borrow_mut() = Some(crate::history_index::index_of(&["a", "b", "c"]));
        let _ = app.update(Message::Select(Selection::Commit { id: "a".into() }));
        assert_eq!(app.key_list, KeyList::Graph);
        let generation = app.session().history_generation;
        let _ = app.update(key(ListKeyName::Down, false));
        assert_eq!(app.session().selection, Some(Selection::Commit { id: "b".into() }));
        let _ = app.update(key(ListKeyName::Down, false));
        let _ = app.update(key(ListKeyName::Down, false));
        assert_eq!(app.session().selection, Some(Selection::Commit { id: "c".into() }), "stops at the end");
        let _ = app.update(key(ListKeyName::Up, false));
        assert_eq!(app.session().selection, Some(Selection::Commit { id: "b".into() }));
        assert_eq!(app.session().history_generation, generation, "a held arrow never rebuilds the index");
    }

    #[test]
    fn the_history_scrolls_only_when_the_row_leaves_the_view() {
        let row = crate::commit_graph::ROW_HEIGHT;
        assert_eq!(reveal_offset(5.0 * row, 0.0, 10.0 * row), None, "inside the view");
        assert_eq!(reveal_offset(0.0, row, 10.0 * row), Some(0.0), "above the top: the row becomes the top");
        assert_eq!(reveal_offset(10.0 * row, 0.0, 10.0 * row), Some(row), "below: the row becomes the last drawn");
        assert_eq!(reveal_offset(500.0 * row, 0.0, 0.0), None, "no height known: only upward scrolls");
        assert_eq!(reveal_offset(0.0, 500.0 * row, 0.0), Some(0.0));
    }

    #[test]
    fn arrows_walk_visible_changes_and_shift_extends_from_the_anchor() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(filter_status());
        let _ = app.update(Message::FocusFile { path: "a.rs".into(), place: FileDisposition::Unstaged });
        assert_eq!(app.key_list, KeyList::Changes);
        let _ = app.update(key(ListKeyName::Down, false));
        assert_eq!(selected_path(&app).as_deref(), Some("b.md"));
        assert_eq!(marked_paths_of(&app), ["b.md"]);
        let _ = app.update(key(ListKeyName::Down, true));
        assert_eq!(selected_path(&app).as_deref(), Some("c.rs"));
        assert_eq!(marked_paths_of(&app), ["b.md", "c.rs"], "extends from the anchor");
        let _ = app.update(key(ListKeyName::Down, false));
        assert_eq!(selected_path(&app).as_deref(), Some("c.rs"), "stops at the end");
        let _ = app.update(key(ListKeyName::Up, true));
        assert_eq!(marked_paths_of(&app), ["c.rs", "b.md"].iter().rev().cloned().collect::<Vec<_>>().as_slice());
    }

    #[test]
    fn arrows_never_reach_a_file_the_filter_hides() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(filter_status());
        let _ = app.update(Message::ChangeFilterChanged("rs".to_string()));
        let _ = app.update(Message::FocusFile { path: "a.rs".into(), place: FileDisposition::Unstaged });
        let _ = app.update(key(ListKeyName::Down, true));
        assert_eq!(selected_path(&app).as_deref(), Some("c.rs"));
        assert_eq!(marked_paths_of(&app), ["a.rs", "c.rs"], "b.md is hidden, so never marked");
    }

    #[test]
    fn left_folds_the_selected_files_folder_and_right_unfolds_its_chain() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(core_domain::RepoStatus {
            unstaged_files: vec!["src/ui/a.rs".to_string(), "src/ui/b.rs".to_string(), "top.rs".to_string()],
            ..filter_status_empty()
        });
        let _ = app.update(Message::SetFileTree(true));
        let place = FileDisposition::Unstaged;
        let _ = app.update(Message::FocusFile { path: "src/ui/a.rs".into(), place });
        let _ = app.update(key(ListKeyName::Left, false));
        assert!(app.session().collapsed_dirs.contains(&(place, "src/ui".to_string())));
        app.session_mut().collapsed_dirs.insert((place, "src".to_string()));
        let _ = app.update(key(ListKeyName::Right, false));
        assert!(app.session().collapsed_dirs.is_empty(), "every prefix of the folder is unfolded");

        // A file at the top has no folder, and List mode has no folders at all.
        let _ = app.update(Message::FocusFile { path: "top.rs".into(), place });
        let _ = app.update(key(ListKeyName::Left, false));
        assert!(app.session().collapsed_dirs.is_empty());
        let _ = app.update(Message::SetFileTree(false));
        let _ = app.update(Message::FocusFile { path: "src/ui/a.rs".into(), place });
        let _ = app.update(key(ListKeyName::Left, false));
        assert!(app.session().collapsed_dirs.is_empty());
    }

    #[test]
    fn arrows_still_drive_an_open_palette() {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.commits = vec![commit("aaaaaaa1"), commit("bbbbbbb2")];
        *app.session().history_index.borrow_mut() = Some(crate::history_index::index_of(&["aaaaaaa1", "bbbbbbb2"]));
        let _ = app.update(Message::Select(Selection::Commit { id: "aaaaaaa1".into() }));
        let _ = app.update(Message::TogglePalette(String::new()));
        let _ = app.update(Message::PaletteMove(1));
        assert_eq!(app.palette.as_ref().map(|palette| palette.selected), Some(1));
        assert_eq!(app.session().selection, Some(Selection::Commit { id: "aaaaaaa1".into() }));
        let _ = app.update(key(ListKeyName::Down, false));
        assert_eq!(app.session().selection, Some(Selection::Commit { id: "aaaaaaa1".into() }), "the palette owns the arrows");
    }

    fn app_on_a_graph(ids: &[&str]) -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        *app.session().history_index.borrow_mut() = Some(crate::history_index::index_of(ids));
        let _ = app.update(Message::Select(Selection::Commit { id: ids[0].into() }));
        app
    }

    fn selected_commit(app: &GitApp) -> Option<&str> {
        match &app.session().selection {
            Some(Selection::Commit { id }) => Some(id.as_str()),
            _ => None,
        }
    }

    #[test]
    fn up_and_down_reach_the_list_only_when_nothing_has_focus() {
        let mut app = app_on_a_graph(&["a", "b"]);
        let _ = app.update(Message::ShellHistory { step: 1, focus: KeyFocus::Shell });
        assert_eq!(selected_commit(&app), Some("a"), "recall owns the key");
        let _ = app.update(Message::ShellHistory { step: 1, focus: KeyFocus::Field });
        assert_eq!(selected_commit(&app), Some("a"), "a focused text input keeps its arrows");
        let _ = app.update(Message::ShellHistory { step: 1, focus: KeyFocus::Nothing });
        assert_eq!(selected_commit(&app), Some("b"));
    }

    /// A focusable widget for driving `FindFocus` the way iced's tree walk does.
    struct FakeFocusable(bool);
    impl iced::advanced::widget::operation::Focusable for FakeFocusable {
        fn is_focused(&self) -> bool {
            self.0
        }
        fn focus(&mut self) {
            self.0 = true;
        }
        fn unfocus(&mut self) {
            self.0 = false;
        }
    }

    fn focus_found(widgets: &mut [(FakeFocusable, Option<iced::advanced::widget::Id>)]) -> KeyFocus {
        use iced::advanced::widget::operation::Outcome;
        use iced::advanced::widget::Operation;
        let mut find = FindFocus::new();
        for (state, id) in widgets.iter_mut() {
            find.focusable(state, id.as_ref());
        }
        match find.finish() {
            Outcome::Some(focus) => focus,
            _ => panic!("FindFocus always answers"),
        }
    }

    #[test]
    fn a_focused_input_without_an_id_keeps_its_arrows() {
        use iced::advanced::widget::Id;
        let shell = || Some(Id::from(iced::widget::text_input::Id::new(SHELL_INPUT_ID)));
        // The Summary and the changes filter have no id.
        assert_eq!(focus_found(&mut [(FakeFocusable(true), None)]), KeyFocus::Field);
        assert_eq!(focus_found(&mut [(FakeFocusable(false), shell()), (FakeFocusable(true), None)]), KeyFocus::Field);
        assert_eq!(focus_found(&mut [(FakeFocusable(true), shell()), (FakeFocusable(false), None)]), KeyFocus::Shell);
        assert_eq!(focus_found(&mut [(FakeFocusable(false), shell()), (FakeFocusable(false), None)]), KeyFocus::Nothing);
    }

    #[test]
    fn a_confirm_prompt_keeps_the_arrows_and_the_selection() {
        let mut app = app_on_a_graph(&["a", "b"]);
        app.confirm_discard = Some(vec![MarkedFile { path: "x.rs".into(), place: FileDisposition::Unstaged }]);
        let _ = app.update(key(ListKeyName::Down, false));
        let _ = app.update(Message::PaletteMove(1));
        let _ = app.update(Message::ShellHistory { step: 1, focus: KeyFocus::Nothing });
        assert!(app.confirm_discard.is_some(), "the prompt stays");
        assert_eq!(selected_commit(&app), Some("a"));
    }

    #[test]
    fn a_branch_name_prompt_keeps_its_text_when_arrows_are_pressed() {
        let mut app = app_on_a_graph(&["a", "b"]);
        app.branch_prompt = Some(BranchPrompt::Create { start: "a".into(), name: "feature/typed".into(), checkout: true, publish: false });
        let _ = app.update(key(ListKeyName::Down, false));
        let _ = app.update(Message::ShellHistory { step: 1, focus: KeyFocus::Nothing });
        match &app.branch_prompt {
            Some(BranchPrompt::Create { name, .. }) => assert_eq!(name, "feature/typed"),
            other => panic!("the prompt must stay, got {other:?}"),
        }
        assert_eq!(selected_commit(&app), Some("a"));
    }

    #[test]
    fn walking_down_past_the_bottom_scrolls_the_history_without_a_new_index() {
        let ids: Vec<String> = (0..40).map(|at| format!("c{at}")).collect();
        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        let mut app = app_on_a_graph(&refs);
        let row = crate::commit_graph::ROW_HEIGHT;
        // The view's layout holds each row's top in scroll px; rows are one ROW_HEIGHT apart.
        *app.session().history_layout.borrow_mut() = crate::session::HistoryLayout {
            rows: refs.iter().enumerate().map(|(at, id)| ((*id).to_string(), at as f32 * row)).collect(),
        };
        app.history_viewport = 3.0 * row;
        app.history_scroll = 0.0;
        let generation = app.session().history_generation;
        for _ in 0..4 {
            let _ = app.update(key(ListKeyName::Down, false));
        }
        assert_eq!(selected_commit(&app), Some("c4"));
        assert_eq!(app.history_scroll, 2.0 * row, "row 4 ends the view of three rows");
        assert_eq!(app.session().history_generation, generation);
        let _ = app.update(key(ListKeyName::Up, false));
        assert_eq!(app.history_scroll, 2.0 * row, "a row still in view does not scroll");
    }
}

#[cfg(test)]
mod diff_window_tests {
    use super::*;
    use crate::diff_window::{DiffWindowState, DIFF_IN_ITS_OWN_WINDOW, NOT_BUILT};
    use core_domain::ToWindow;
    use test_support::{FakeDiffWindow, FakeGitRepository};

    fn app_with(window: &Arc<FakeDiffWindow>) -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.set_diff_window_launcher(Arc::clone(window) as crate::DiffWindowKeeper);
        app
    }

    fn shows_the_diff_pane(app: &GitApp) -> bool {
        app.panes.iter().any(|(_, pane)| *pane == WorkspacePane::Diff)
    }

    /// Runs the launch the toggle asked for, here rather than on a thread, and reports it.
    fn finish_launch(app: &mut GitApp) {
        let launched = crate::diff_window::launch_into(app.diff_window_launcher.as_ref(), &app.diff_window_handoff);
        let _ = app.update(Message::DiffWindowStarted(launched));
    }

    /// What the fake window has been sent, once `wanted` is among it (the writer is a thread).
    fn sent_once(window: &FakeDiffWindow, wanted: &ToWindow) -> Vec<ToWindow> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let sent = window.sent.lock().expect("unpoisoned").clone();
            if sent.contains(wanted) || std::time::Instant::now() > deadline {
                return sent;
            }
            std::thread::yield_now();
        }
    }

    #[test]
    fn the_toggle_is_disabled_when_resolve_is_not_built() {
        let window = Arc::new(FakeDiffWindow::new(false));
        let mut app = app_with(&window);
        let toggle = app.diff_window_toggle();
        assert!(!toggle.enabled);
        assert!(!toggle.on);
        assert_eq!(toggle.label, "Diff window");
        assert_eq!(toggle.reason, Some("Cthulhu Resolve is not built: dotnet build resolver/src/Resolve.App -c Release"));
        assert_eq!(toggle.reason, Some(NOT_BUILT));

        let _ = app.update(Message::ToggleDiffWindow);
        assert!(matches!(app.diff_window, DiffWindowState::Off));
        assert!(shows_the_diff_pane(&app));
    }

    #[test]
    fn turning_it_on_hides_the_diff_pane_and_saves_it() {
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut app = app_with(&window);
        assert!(shows_the_diff_pane(&app));
        assert!(!app.window_layout().diff_window);

        let _ = app.update(Message::ToggleDiffWindow);
        assert!(matches!(app.diff_window, DiffWindowState::Starting));
        let toggle = app.diff_window_toggle();
        assert!(!toggle.enabled, "it cannot be pressed again while it starts");
        assert_ne!(toggle.label, "Diff window", "it says it is starting");
        assert!(!shows_the_diff_pane(&app));
        assert!(app.window_layout().diff_window);
        assert!(app.settings.window_layout.diff_window, "the choice is saved");

        finish_launch(&mut app);
        // It shows the selection at once: nothing is selected, so the placeholder.
        assert!(matches!(app.diff_window, DiffWindowState::On { seq: 1, last: Some(ToWindow::Placeholder { .. }), .. }));
        assert!(app.diff_window_toggle().on);
        assert!(app.diff_window_toggle().enabled);
        assert!(!shows_the_diff_pane(&app));

        let _ = app.update(Message::ToggleDiffWindow);
        assert!(matches!(app.diff_window, DiffWindowState::Off));
        assert!(shows_the_diff_pane(&app));
        assert!(!app.settings.window_layout.diff_window);
        assert_eq!(sent_once(&window, &ToWindow::Close).last(), Some(&ToWindow::Close), "turning it off closes the window");
    }

    #[test]
    fn turning_it_on_leaves_focus_mode() {
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut app = app_with(&window);
        let _ = app.update(Message::SetHunkMode(HunkMode::Focus));
        assert!(!app.files_rail_open);

        let _ = app.update(Message::ToggleDiffWindow);
        assert_eq!(app.hunk_mode, HunkMode::Beside);
        assert!(app.files_rail_open);
        assert!(app.inspector_open);
        assert!(!shows_the_diff_pane(&app));
    }

    #[test]
    fn diff_actions_say_where_the_diff_is() {
        use crate::actions::{availability, ActionId};
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut app = app_with(&window);
        assert!(!app.action_context().diff_window_on);
        assert_eq!(availability(ActionId::ToggleDiffSplit, &app.action_context()), Ok(()));

        let _ = app.update(Message::ToggleDiffWindow);
        assert!(app.action_context().diff_window_on);
        assert_eq!(availability(ActionId::ToggleDiffSplit, &app.action_context()), Err("The diff is in its own window"));
        assert_eq!(availability(ActionId::CycleHunkMode, &app.action_context()), Err(DIFF_IN_ITS_OWN_WINDOW));
        let split = app.diff_split;
        let _ = app.update(Message::RunAction(ActionId::ToggleDiffSplit));
        assert_eq!(app.diff_split, split);
        assert_eq!(app.error.as_deref(), Some(DIFF_IN_ITS_OWN_WINDOW));
    }

    #[test]
    fn a_saved_window_starts_at_launch() {
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut settings = AppSettings::default();
        settings.window_layout.diff_window = true;
        let mut app = GitApp::with_repo_opener(
            Arc::new(FakeGitRepository::ok()),
            None,
            unavailable_opener(),
            unavailable_opener(),
            unavailable_initialiser(),
            unavailable_cloner(),
            settings,
            ignore_settings(),
        );
        app.set_diff_window_launcher(Arc::clone(&window) as crate::DiffWindowKeeper);
        let _ = app.start_saved_diff_window();
        assert!(matches!(app.diff_window, DiffWindowState::Starting));
        assert!(!shows_the_diff_pane(&app));

        // Not saved: nothing starts.
        let mut plain = app_with(&window);
        let _ = plain.start_saved_diff_window();
        assert!(matches!(plain.diff_window, DiffWindowState::Off));
    }

    #[test]
    fn a_window_that_stops_says_why_and_gives_the_diff_back() {
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut app = app_with(&window);
        let _ = app.update(Message::ToggleDiffWindow);
        finish_launch(&mut app);

        let _ = app.update(Message::DiffWindowEvent(None));
        assert!(matches!(app.diff_window, DiffWindowState::Off));
        assert_eq!(app.error.as_deref(), Some("The diff window stopped: it closed"));
        assert!(shows_the_diff_pane(&app));

        // Closed by the user in the window itself: off, and nothing went wrong.
        app.error = None;
        let _ = app.update(Message::ToggleDiffWindow);
        finish_launch(&mut app);
        let _ = app.update(Message::DiffWindowEvent(Some(Ok(core_domain::FromWindow::Closed))));
        assert!(matches!(app.diff_window, DiffWindowState::Off));
        assert_eq!(app.error, None);

        // An event once it is off changes nothing.
        let _ = app.update(Message::DiffWindowEvent(Some(Err(DomainError::Unknown("late".into())))));
        assert_eq!(app.error, None);
    }

    #[test]
    fn a_launch_that_fails_says_why_and_gives_the_diff_back() {
        let mut window = FakeDiffWindow::new(true);
        window.launch_result = Err(DomainError::Unknown("Cthulhu Resolve is out of date: rebuild it".into()));
        let window = Arc::new(window);
        let mut app = app_with(&window);
        let _ = app.update(Message::ToggleDiffWindow);
        finish_launch(&mut app);
        assert!(matches!(app.diff_window, DiffWindowState::Off));
        assert_eq!(app.error.as_deref(), Some("Cthulhu Resolve is out of date: rebuild it"));
        assert!(shows_the_diff_pane(&app));
        assert!(!app.settings.window_layout.diff_window);
    }

    /// Counts `found`, which is a look at the disk in the real launcher.
    struct CountingLauncher {
        window: FakeDiffWindow,
        found_calls: std::sync::atomic::AtomicUsize,
    }

    impl core_domain::DiffWindowLauncher for CountingLauncher {
        fn found(&self) -> bool {
            self.found_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.window.found()
        }

        fn launch(&self) -> Result<crate::diff_window::Launched, DomainError> {
            self.window.launch()
        }
    }

    #[test]
    fn the_view_does_not_ask_the_disk_whether_the_window_is_built() {
        let launcher = Arc::new(CountingLauncher { window: FakeDiffWindow::new(true), found_calls: Default::default() });
        let calls = || launcher.found_calls.load(std::sync::atomic::Ordering::SeqCst);
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let key = app.session().key();
        let events = crate::jobs::load_repository(&FakeGitRepository::ok());
        let _ = app.update(Message::RepositoryLoaded(key, events));
        app.set_diff_window_launcher(Arc::clone(&launcher) as crate::DiffWindowKeeper);
        let asked = calls();
        assert!(asked <= 1, "{asked}");
        for _ in 0..5 {
            let _ = app.view();
            let _ = app.diff_window_toggle();
        }
        let _ = app.start_saved_diff_window();
        let _ = app.update(Message::ToggleDiffWindow);
        assert!(matches!(app.diff_window, DiffWindowState::Starting));
        let _ = app.view();
        assert_eq!(calls(), asked, "view and update read the answer kept when the launcher came");
    }

    #[test]
    fn a_launch_that_finds_the_window_gone_disables_the_toggle() {
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut app = app_with(&window);
        assert!(app.diff_window_toggle().enabled);
        let _ = app.update(Message::ToggleDiffWindow);
        // Removed between the press and the launch.
        let mut gone = FakeDiffWindow::new(false);
        gone.launch_result = Err(DomainError::Unknown("Cthulhu Resolve is not built".into()));
        app.diff_window_launcher = Arc::new(gone);
        finish_launch(&mut app);
        assert!(matches!(app.diff_window, DiffWindowState::Off));
        let toggle = app.diff_window_toggle();
        assert!(!toggle.enabled);
        assert_eq!(toggle.reason, Some(NOT_BUILT));
    }

    /// The ratio of the split with the Graph alone on its left: History against the Inspector.
    fn graph_split_ratio(app: &GitApp) -> f32 {
        fn find(node: &pane_grid::Node, wanted: pane_grid::Split) -> Option<f32> {
            match node {
                pane_grid::Node::Split { id, ratio, .. } if *id == wanted => Some(*ratio),
                pane_grid::Node::Split { a, b, .. } => find(a, wanted).or_else(|| find(b, wanted)),
                pane_grid::Node::Pane(_) => None,
            }
        }
        let (split, _) = app.split_slots.iter().find(|(_, slot)| *slot == RatioSlot::Graph).expect("a Graph split");
        find(app.panes.layout(), *split).expect("the split is in the grid")
    }

    #[test]
    fn wide_does_not_squeeze_the_inspector_while_the_diff_is_away() {
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut app = app_with(&window);
        let base = app.ratios[app.layout.index()].graph;
        let _ = app.update(Message::SetHunkMode(HunkMode::Wide));
        let wide = graph_split_ratio(&app);
        assert_ne!(wide, base, "Wide widens the history");

        let _ = app.update(Message::ToggleDiffWindow);
        finish_launch(&mut app);
        assert_eq!(graph_split_ratio(&app), base, "no Diff pane, no Wide: the saved ratio");

        let _ = app.update(Message::ToggleDiffWindow);
        assert_eq!(app.hunk_mode, HunkMode::Wide);
        assert_eq!(graph_split_ratio(&app), wide, "Wide is back with the Diff pane");
    }

    #[test]
    fn a_saved_window_waits_for_a_repository() {
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut settings = AppSettings::default();
        settings.window_layout.diff_window = true;
        let mut app = GitApp::welcome_with(
            unavailable_opener(),
            unavailable_opener(),
            unavailable_initialiser(),
            unavailable_cloner(),
            settings,
            ignore_settings(),
        );
        app.set_diff_window_launcher(Arc::clone(&window) as crate::DiffWindowKeeper);
        let _ = app.start_saved_diff_window();
        assert!(matches!(app.diff_window, DiffWindowState::Off), "no repository, no top bar to turn it off");

        let opened = crate::opening::OpenedWorkspace { repo: Arc::new(FakeGitRepository::ok()), events: Vec::new() };
        let _ = app.update(Message::RepositoryOpened(r"D:\Repos\First".into(), Ok(opened)));
        assert!(matches!(app.diff_window, DiffWindowState::Starting));
        assert!(!shows_the_diff_pane(&app));
    }

    #[test]
    fn a_welcome_click_keeps_the_saved_window() {
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut settings = AppSettings::default();
        settings.window_layout.diff_window = true;
        let mut app = GitApp::welcome_with(
            unavailable_opener(),
            unavailable_opener(),
            unavailable_initialiser(),
            unavailable_cloner(),
            settings,
            ignore_settings(),
        );
        app.set_diff_window_launcher(Arc::clone(&window) as crate::DiffWindowKeeper);
        // Any left click on the welcome screen (Open Repository, a recent tile) ends in this.
        let _ = app.update(Message::PointerReleased);
        assert!(app.window_layout().diff_window, "waiting for a repository is not off");
        assert!(app.settings.window_layout.diff_window, "the saved choice survives the click");

        let opened = crate::opening::OpenedWorkspace { repo: Arc::new(FakeGitRepository::ok()), events: Vec::new() };
        let _ = app.update(Message::RepositoryOpened(r"D:\Repos\First".into(), Ok(opened)));
        assert!(matches!(app.diff_window, DiffWindowState::Starting));
    }

    #[test]
    fn with_a_repository_off_is_saved_as_off() {
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut app = app_with(&window);
        app.settings.window_layout.diff_window = true;
        let _ = app.update(Message::PointerReleased);
        assert!(!app.window_layout().diff_window);
    }

    #[test]
    fn opening_another_repository_keeps_the_window() {
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut app = app_with(&window);
        let _ = app.update(Message::ToggleDiffWindow);
        finish_launch(&mut app);
        let opened = crate::opening::OpenedWorkspace { repo: Arc::new(FakeGitRepository::ok()), events: Vec::new() };
        let _ = app.update(Message::RepositoryOpened(r"D:\Repos\Other".into(), Ok(opened)));
        assert!(matches!(app.diff_window, DiffWindowState::On { .. }));
        assert!(app.diff_window_toggle().on);
        assert!(!shows_the_diff_pane(&app));
    }

    // ---- The window's sizes and choices ----

    /// What a window is told with nothing chosen, but for `change`.
    fn told(change: impl FnOnce(&mut core_domain::WindowSettings)) -> ToWindow {
        let mut settings = core_domain::WindowSettings::default();
        change(&mut settings);
        ToWindow::Settings(settings)
    }

    fn settings_sent(sent: &[ToWindow]) -> Vec<ToWindow> {
        sent.iter().filter(|line| matches!(line, ToWindow::Settings(_))).cloned().collect()
    }

    #[test]
    fn settings_are_sent_after_launch() {
        use crate::appearance::FontRole;
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut app = app_with(&window);
        FontRole::Ui.choose_size(&mut app.settings, Some(16));
        FontRole::Code.choose_size(&mut app.settings, Some(11));
        let _ = app.update(Message::ToggleDiffWindow);
        finish_launch(&mut app);

        let placeholder = ToWindow::Placeholder { seq: 1, text: crate::diff_window::PLACEHOLDER.into() };
        let sent = sent_once(&window, &placeholder);
        let sizes = told(|settings| (settings.font_size, settings.ui_size) = (11, 16));
        assert_eq!(sent, vec![sizes, placeholder], "the sizes come first: the code's, and the UI's for the rest");
        assert!(matches!(app.diff_window, DiffWindowState::On { seq: 1, .. }), "settings take no number");
    }

    #[test]
    fn the_windows_code_is_the_size_of_the_code_in_settings() {
        use crate::appearance::FontRole;
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut app = app_with(&window);
        // Off: it is only saved.
        let _ = app.update(Message::FontSizeChosen { role: FontRole::Code, size: Some(10) });
        assert_eq!(app.settings.code_size, Some(10));

        let _ = app.update(Message::ToggleDiffWindow);
        finish_launch(&mut app);
        let _ = app.update(Message::FontSizeChosen { role: FontRole::Code, size: Some(16) });
        let sixteen = told(|settings| settings.font_size = 16);
        let sent = sent_once(&window, &sixteen);
        assert_eq!(sent.last(), Some(&sixteen));
        assert_eq!(sent.first(), Some(&told(|settings| settings.font_size = 10)), "the saved size went at launch");
        assert!(matches!(app.diff_window, DiffWindowState::On { seq: 1, .. }), "settings take no number");

        // Code with no size of its own follows the UI size, in the windows as in the pane.
        let _ = app.update(Message::FontSizeChosen { role: FontRole::Code, size: None });
        let _ = app.update(Message::FontSizeChosen { role: FontRole::Ui, size: Some(9) });
        let nine = told(|settings| (settings.font_size, settings.ui_size) = (9, 9));
        assert_eq!(sent_once(&window, &nine).last(), Some(&nine));
        assert_eq!(
            app.settings.diff_window_font_size,
            AppSettings::DEFAULT_DIFF_WINDOW_FONT_SIZE,
            "the size the windows had of their own is left as it was"
        );
    }

    #[test]
    fn the_windows_toolbars_and_lists_are_the_ui_size() {
        use crate::appearance::FontRole;
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut app = app_with(&window);
        FontRole::Code.choose_size(&mut app.settings, Some(12));
        let _ = app.update(Message::ToggleDiffWindow);
        finish_launch(&mut app);
        let _ = app.update(Message::FontSizeChosen { role: FontRole::Ui, size: Some(17) });
        let seventeen = told(|settings| (settings.font_size, settings.ui_size) = (12, 17));
        assert_eq!(sent_once(&window, &seventeen).last(), Some(&seventeen), "the code keeps its own size");
    }

    #[test]
    fn zooming_in_a_window_of_before_changes_no_setting() {
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut app = app_with(&window);
        let _ = app.update(Message::ToggleDiffWindow);
        finish_launch(&mut app);
        let before = app.settings.clone();
        let _ = app.update(Message::DiffWindowEvent(Some(Ok(core_domain::FromWindow::SetFontSize { size: 30 }))));
        assert_eq!(app.settings, before);
        let _ = app.update(Message::ToggleDiffWindow);
        let sent = sent_once(&window, &ToWindow::Close);
        assert_eq!(settings_sent(&sent).len(), 1, "told once, at launch: {sent:?}");
    }

    #[test]
    fn wrap_is_one_choice_for_settings_and_the_windows() {
        use core_domain::LookChoices;
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut app = app_with(&window);
        let _ = app.update(Message::ToggleDiffWindow);
        finish_launch(&mut app);

        // Ticked in Settings: the window is told.
        let _ = app.update(Message::LookChosen(LookChoices { wrap_code: true, ..Default::default() }));
        let wrapping = told(|settings| settings.wrap = true);
        assert_eq!(sent_once(&window, &wrapping).last(), Some(&wrapping));
        assert!(app.session().state.settings.look.wrap_code, "kept with the settings");

        // Flipped in the window, which shows it already: kept, and not said back.
        let _ = app.update(Message::DiffWindowEvent(Some(Ok(core_domain::FromWindow::SetWrap { wrap: false }))));
        assert!(!app.settings.look.wrap_code);
        assert!(!app.session().state.settings.look.wrap_code);
        let _ = app.update(Message::ToggleDiffWindow);
        let sent = sent_once(&window, &ToWindow::Close);
        assert_eq!(settings_sent(&sent), [told(|_| {}), wrapping], "{sent:?}");
    }

    #[test]
    fn the_merge_window_is_started_with_the_sizes_the_font_and_wrap() {
        use crate::appearance::{installed, FontRole};
        let font = installed().fonts().last().expect("a font").name;
        let repo = Arc::new(FakeGitRepository::ok());
        let mut app = GitApp::with_repo(repo.clone());
        FontRole::Ui.choose_size(&mut app.settings, Some(16));
        FontRole::Code.choose_size(&mut app.settings, Some(11));
        FontRole::Code.choose(&mut app.settings, font);
        app.settings.look.wrap_code = true;
        let look = core_domain::MergeToolLook { ui_size: 16, code_size: 11, code_font: font.to_string(), wrap: true };
        assert_eq!(app.merge_tool_look(), look);

        let action = crate::jobs::HistoryAction::MergeTool { path: "a.txt".into(), tool: "cthulhu-resolve".into() };
        iced::futures::executor::block_on(crate::jobs::history_in_background(repo.clone(), action, app.merge_tool_look())).expect("ran");
        assert_eq!(*repo.merge_tool_looks.lock().expect("unpoisoned"), [look]);
    }

    #[test]
    fn the_diff_window_is_told_when_its_scroll_bars_may_hide() {
        use core_domain::LookChoices;
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut app = app_with(&window);
        let _ = app.update(Message::ToggleDiffWindow);
        finish_launch(&mut app);
        let hiding = told(|settings| settings.static_scroll_bars = false);

        let _ = app.update(Message::LookChosen(LookChoices { static_scroll_bars: false, ..Default::default() }));
        assert_eq!(sent_once(&window, &hiding).last(), Some(&hiding));
        assert!(!app.session().state.settings.look.static_scroll_bars, "kept with the settings");

        let _ = app.update(Message::LookChosen(LookChoices::default()));
        let staying = told(|_| {});
        assert_eq!(sent_once(&window, &staying).last(), Some(&staying), "on again, as it is from the start");
    }

    #[test]
    fn a_theme_goes_to_the_diff_window_and_dark_leaves_it_its_own() {
        use core_domain::{LookChoices, ThemeChoice};
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut app = app_with(&window);
        let _ = app.update(Message::ToggleDiffWindow);
        finish_launch(&mut app);
        let chosen = |theme: ThemeChoice| Message::LookChosen(LookChoices { theme, ..Default::default() });

        let _ = app.update(chosen(ThemeChoice::Slate));
        let colours = app.tokens.window_colours();
        let slate = told(|settings| settings.colours = colours);
        assert_eq!(sent_once(&window, &slate).last(), Some(&slate));

        let _ = app.update(chosen(ThemeChoice::Dark));
        let dark = told(|_| {});
        assert_eq!(sent_once(&window, &dark).last(), Some(&dark));
    }

    #[test]
    fn the_diff_window_is_drawn_in_the_code_font_once_there_is_one() {
        use crate::appearance::{installed, FontRole};
        let fonts = installed().fonts();
        let (text, code) = (fonts.first().expect("a font").name, fonts.last().expect("a font").name);
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut app = app_with(&window);
        let _ = app.update(Message::ToggleDiffWindow);
        finish_launch(&mut app);
        let in_font = |font_family: &str| told(|settings| settings.font_family = font_family.to_string());
        let _ = app.update(Message::FontChosen { role: FontRole::Text, name: text.to_string() });
        let _ = app.update(Message::FontChosen { role: FontRole::Code, name: code.to_string() });
        let sent = sent_once(&window, &in_font(code));
        assert_eq!(settings_sent(&sent), [in_font(""), in_font(text), in_font(code)]);
    }

    #[test]
    fn the_diff_window_is_drawn_in_the_text_font() {
        use crate::appearance::{installed, FontRole};
        let wanted = installed().fonts().last().expect("a font").name.to_string();
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut app = app_with(&window);
        let _ = app.update(Message::ToggleDiffWindow);
        finish_launch(&mut app);
        let in_font = |font_family: &str| told(|settings| settings.font_family = font_family.to_string());

        let _ = app.update(Message::FontChosen { role: FontRole::Text, name: wanted.clone() });
        let sent = sent_once(&window, &in_font(&wanted));
        assert_eq!(sent.first(), Some(&in_font("")), "until a font is chosen it draws in its own");
        let _ = app.update(Message::FontChosen { role: FontRole::Text, name: "Not installed here".into() });
        // The next message, to wait for: the lines before it have all been written by then.
        let _ = app.update(Message::FontSizeChosen { role: FontRole::Code, size: Some(13) });
        let sent = sent_once(&window, &told(|settings| settings.font_size = 13));
        let named = sent.iter().position(|line| *line == in_font(&wanted)).expect("told before");
        assert_eq!(sent[named + 1], in_font(""), "never a font it cannot draw");
    }

    // ---- Following the selection, and the window's requests ----

    use core_domain::{ChangeKind, DiffTexts, FileStatus, FromWindow, HunkAction, WindowFile, WindowHunk};

    const PLACEHOLDER: &str = "Select a changed file or a commit to see its diff.";

    /// A window that is on, over `repo`. With nothing selected it was sent the placeholder.
    fn on_with(repo: FakeGitRepository) -> (GitApp, Arc<FakeDiffWindow>) {
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut app = GitApp::with_repo(Arc::new(repo));
        app.set_diff_window_launcher(Arc::clone(&window) as crate::DiffWindowKeeper);
        let _ = app.update(Message::ToggleDiffWindow);
        finish_launch(&mut app);
        (app, window)
    }

    fn text(left: &str, right: &str) -> DiffTexts {
        DiffTexts::Text { left: Some(left.into()), right: Some(right.into()) }
    }

    /// A file in the window's list, not renamed.
    fn listed(path: &str, status: FileStatus) -> WindowFile {
        WindowFile { path: path.into(), status, old_path: None }
    }

    /// The working tree as `git status` sees it: only the kinds matter here.
    fn kinds(staged: &[(&str, ChangeKind)], unstaged: &[(&str, ChangeKind)]) -> core_domain::RepoStatus {
        let map = |entries: &[(&str, ChangeKind)]| entries.iter().map(|(path, kind)| ((*path).to_string(), *kind)).collect();
        core_domain::RepoStatus {
            staged_files: staged.iter().map(|(path, _)| (*path).to_string()).collect(),
            unstaged_files: unstaged.iter().map(|(path, _)| (*path).to_string()).collect(),
            untracked_files: vec![],
            tracking: None,
            head_commit_id: None,
            kinds: core_domain::ChangeKinds { staged: map(staged), unstaged: map(unstaged) },
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        }
    }

    /// What the window was last sent, which must be a `Show`: (status, old path, left absent, right absent, files).
    fn shown_file(app: &GitApp) -> (FileStatus, Option<String>, bool, bool, Vec<WindowFile>) {
        let Some(ToWindow::Show { status, old_path, left_absent, right_absent, files, .. }) = shown(app).1 else {
            panic!("a show")
        };
        (status, old_path, left_absent, right_absent, files)
    }

    fn patch(path: &str, headers: &[&str]) -> core_domain::Patch {
        core_domain::Patch {
            path: path.into(),
            hunks: headers.iter().map(|header| core_domain::Hunk { header: (*header).into(), lines: Vec::new() }).collect(),
            binary: false,
            kind: core_domain::ChangeKind::Modified,
            old_path: None,
        }
    }

    /// Runs the texts read the app asked for, here rather than on a thread, and reports it.
    fn finish_texts(app: &mut GitApp) {
        let source = crate::diff_window::diff_source(app.session()).expect("a diff to read");
        let result = crate::diff_window::read_diff(app.session().adapter.as_ref(), &source, &app.session().path);
        let _ = app.update(Message::DiffTextsLoaded {
            session: app.session().key(),
            generation: app.diff_texts_generation,
            result,
        });
    }

    /// The patch load a selection started lands with `patches`.
    fn land_patches(app: &mut GitApp, patches: Vec<core_domain::Patch>) {
        let session = app.session().key();
        let generation = app.session().patch_generation;
        let _ = app.update(Message::PatchLoaded { session, generation, result: Ok(patches) });
    }

    fn select(app: &mut GitApp, selection: Selection, patches: Vec<core_domain::Patch>) {
        let _ = app.update(Message::Select(selection));
        land_patches(app, patches);
        finish_texts(app);
    }

    /// What was last sent, and its number.
    fn shown(app: &GitApp) -> (u64, Option<ToWindow>) {
        match &app.diff_window {
            DiffWindowState::On { seq, last, .. } => (*seq, last.clone()),
            _ => panic!("the window is not on"),
        }
    }

    fn repository(app: &GitApp) -> String {
        crate::session::basename(&app.session().path).to_string()
    }

    fn file(path: &str, place: FileDisposition) -> Selection {
        Selection::File { path: path.into(), place }
    }

    fn request(seq: u64, hunk: usize, action: HunkAction) -> Message {
        Message::DiffWindowEvent(Some(Ok(FromWindow::Request { seq, hunk, action, lines: None })))
    }

    #[test]
    fn the_windows_colours_follow_its_show_and_those_of_an_older_diff_are_dropped() {
        let mut repo = FakeGitRepository::ok();
        repo.diff_texts_result = Ok(text("fn a() {}\n", "fn b() {}\n"));
        let (mut app, window) = on_with(repo);
        select(&mut app, file("a.rs", FileDisposition::Unstaged), vec![patch("a.rs", &["@@ -1 +1 @@"])]);
        assert_eq!(shown(&app).0, 2);

        // What the background job the show started comes back with.
        let colours = crate::code_colours::window_colours("a.rs", "fn a() {}\n", "fn b() {}\n");
        let colours = colours.expect("rust has a grammar");
        assert_eq!(colours.left, [[0, 3, 0, 3, 1, 5]], "fn is a keyword and a is a call");
        let _ = app.update(Message::WindowColoursRead { seq: 2, colours: Some(colours.clone()) });
        let wanted = ToWindow::Colours { seq: 2, colours: colours.clone() };
        let sent = sent_once(&window, &wanted);
        let show = sent.iter().position(|message| matches!(message, ToWindow::Show { seq: 2, .. })).expect("the show");
        assert!(sent.iter().position(|message| *message == wanted).is_some_and(|at| at > show), "after its show");

        // Colours of the diff before, or of a kind of file left to the window: nothing is sent.
        let _ = app.update(Message::WindowColoursRead { seq: 1, colours: Some(colours) });
        let _ = app.update(Message::WindowColoursRead { seq: 2, colours: None });
        app.diff_window.say("done");
        let sent = sent_once(&window, &ToWindow::Status { seq: 2, text: "done".into() });
        assert_eq!(sent.iter().filter(|message| matches!(message, ToWindow::Colours { .. })).count(), 1);
    }

    #[test]
    fn a_selected_file_sends_its_show() {
        let mut repo = FakeGitRepository::ok();
        repo.diff_texts_result = Ok(text("one\n", "one\ntwo\n"));
        let (mut app, window) = on_with(repo);
        assert_eq!(shown(&app), (1, Some(ToWindow::Placeholder { seq: 1, text: PLACEHOLDER.into() })), "nothing selected yet");

        select(&mut app, file("a.txt", FileDisposition::Unstaged), vec![patch("a.txt", &["@@ -1 +1,2 @@"])]);
        let expected = ToWindow::Show {
            seq: 2,
            repository: repository(&app),
            path: "a.txt".into(),
            status: FileStatus::Modified,
            old_path: None,
            left_branch: None,
            right_branch: None,
            left_revision: "Index".into(),
            right_revision: "Working tree".into(),
            can_open: false,
            cannot_open_reason: Some("The file is not in the working tree".into()),
            left_text: "one\n".into(),
            right_text: "one\ntwo\n".into(),
            left_absent: false,
            right_absent: false,
            hunks: vec![WindowHunk {
                old_start: 1,
                old_lines: 1,
                new_start: 1,
                new_lines: 2,
                actions: vec![HunkAction::Stage, HunkAction::Discard],
            }],
            files: vec![listed("a.txt", FileStatus::Modified)],
        };
        assert_eq!(shown(&app), (2, Some(expected.clone())));
        assert!(sent_once(&window, &expected).contains(&expected));

        // Untracked: nothing on the left.
        select(&mut app, file("new.txt", FileDisposition::Untracked), vec![patch("new.txt", &["@@ -0,0 +1,2 @@"])]);
        let Some(ToWindow::Show { left_revision, right_revision, hunks, .. }) = shown(&app).1 else { panic!("a show") };
        assert_eq!((left_revision.as_str(), right_revision.as_str()), ("(none)", "Working tree"));
        assert_eq!(hunks[0].actions, vec![HunkAction::Stage, HunkAction::Discard]);
    }

    #[test]
    fn turning_it_on_shows_what_is_selected() {
        let window = Arc::new(FakeDiffWindow::new(true));
        let mut app = app_with(&window);
        let _ = app.update(Message::Select(file("a.txt", FileDisposition::Unstaged)));
        land_patches(&mut app, vec![patch("a.txt", &["@@ -1 +1 @@"])]);
        let _ = app.update(Message::ToggleDiffWindow);
        finish_launch(&mut app);
        finish_texts(&mut app);
        assert!(matches!(shown(&app), (1, Some(ToWindow::Show { path, .. })) if path == "a.txt"));
    }

    #[test]
    fn a_staged_file_offers_unstage_only() {
        let mut repo = FakeGitRepository::ok();
        repo.diff_texts_result = Ok(text("one\ntwo\n", "one\n"));
        let (mut app, _window) = on_with(repo);
        select(&mut app, file("a.txt", FileDisposition::Staged), vec![patch("a.txt", &["@@ -1,2 +1 @@"])]);
        let Some(ToWindow::Show { seq, left_revision, right_revision, hunks, .. }) = shown(&app).1 else { panic!("a show") };
        assert_eq!((left_revision.as_str(), right_revision.as_str()), ("HEAD", "Index"));
        assert_eq!(hunks[0].actions, vec![HunkAction::Unstage]);

        let _ = app.update(request(seq, 0, HunkAction::Unstage));
        assert!(app.session().state.loading, "the unstage runs");
        assert_eq!(app.activity.running().expect("logged").record.title, "Unstage hunk");
    }

    #[test]
    fn a_commit_sends_its_files_and_the_focused_one() {
        let mut repo = FakeGitRepository::ok();
        repo.diff_texts_result = Ok(text("old\n", "new\n"));
        let (mut app, window) = on_with(repo);
        let id = "abcdef0123456789";
        select(
            &mut app,
            Selection::Commit { id: id.into() },
            vec![patch("a.txt", &["@@ -1 +1 @@"]), patch("b.txt", &["@@ -3 +3 @@"])],
        );
        let Some(ToWindow::Show { seq, path, left_revision, right_revision, hunks, files, .. }) = shown(&app).1 else {
            panic!("a show")
        };
        assert_eq!(seq, 2);
        assert_eq!(path, "a.txt", "nothing focused: the first file");
        assert_eq!((left_revision.as_str(), right_revision.as_str()), ("abcdef0^", "abcdef0"));
        assert_eq!(hunks[0].actions, Vec::<HunkAction>::new(), "a commit's hunks have no actions");
        assert_eq!(files, vec![listed("a.txt", FileStatus::Modified), listed("b.txt", FileStatus::Modified)]);

        let _ = app.update(Message::FocusDiffPath("b.txt".into()));
        finish_texts(&mut app);
        let (seq, last) = shown(&app);
        let Some(ToWindow::Show { path, files, .. }) = last.clone() else { panic!("a show") };
        assert_eq!((seq, path.as_str()), (3, "b.txt"));
        assert_eq!(files.len(), 2);
        let last = last.expect("sent");
        assert!(sent_once(&window, &last).contains(&last));

        // The window's own list picks a file the same way.
        let _ = app.update(Message::DiffWindowEvent(Some(Ok(FromWindow::PickFile { seq, path: "a.txt".into() }))));
        assert_eq!(app.session().focused_diff_path.as_deref(), Some("a.txt"));
        finish_texts(&mut app);
        let Some(ToWindow::Show { path, .. }) = shown(&app).1 else { panic!("a show") };
        assert_eq!(path, "a.txt");
    }

    #[test]
    fn an_untracked_file_is_left_absent() {
        let mut repo = FakeGitRepository::ok();
        repo.diff_texts_result = Ok(DiffTexts::Text { left: None, right: Some("new\n".into()) });
        let (mut app, _window) = on_with(repo);
        select(&mut app, file("new.txt", FileDisposition::Untracked), vec![patch("new.txt", &["@@ -0,0 +1 @@"])]);
        assert_eq!(
            shown_file(&app),
            (FileStatus::Untracked, None, true, false, vec![listed("new.txt", FileStatus::Untracked)])
        );
        let Some(ToWindow::Show { left_text, right_text, .. }) = shown(&app).1 else { panic!("a show") };
        assert_eq!((left_text.as_str(), right_text.as_str()), ("", "new\n"), "an absent side is sent empty");
    }

    #[test]
    fn a_deleted_file_is_right_absent() {
        let mut repo = FakeGitRepository::ok();
        repo.diff_texts_result = Ok(DiffTexts::Text { left: Some("gone\n".into()), right: None });
        let (mut app, _window) = on_with(repo);
        app.session_mut().state.current_status = Some(kinds(&[], &[("gone.txt", ChangeKind::Deleted)]));
        select(&mut app, file("gone.txt", FileDisposition::Unstaged), vec![patch("gone.txt", &["@@ -1 +0,0 @@"])]);
        assert_eq!(
            shown_file(&app),
            (FileStatus::Deleted, None, false, true, vec![listed("gone.txt", FileStatus::Deleted)])
        );
    }

    #[test]
    fn a_staged_rename_is_sent_as_added() {
        let mut repo = FakeGitRepository::ok();
        repo.diff_texts_result = Ok(DiffTexts::Text { left: None, right: Some("moved\n".into()) });
        let (mut app, _window) = on_with(repo);
        app.session_mut().state.current_status = Some(kinds(&[("b.txt", ChangeKind::Renamed)], &[]));
        select(&mut app, file("b.txt", FileDisposition::Staged), vec![patch("b.txt", &["@@ -0,0 +1 @@"])]);
        // Its diff is read against an empty `HEAD:b.txt`, so it is shown as the new file it is there.
        assert_eq!(shown_file(&app), (FileStatus::Added, None, true, false, vec![listed("b.txt", FileStatus::Added)]));
    }

    #[test]
    fn a_commit_rename_carries_its_old_path() {
        let mut repo = FakeGitRepository::ok();
        repo.diff_texts_result = Ok(text("one\n", "ONE\n"));
        let (mut app, _window) = on_with(repo);
        let renamed = core_domain::Patch { kind: ChangeKind::Renamed, old_path: Some("a.txt".into()), ..patch("b.txt", &["@@ -1 +1 @@"]) };
        let added = core_domain::Patch { kind: ChangeKind::Added, ..patch("n.txt", &["@@ -0,0 +1 @@"]) };
        select(&mut app, Selection::Commit { id: "abcdef0123".into() }, vec![renamed, added]);
        let renamed_file = WindowFile { path: "b.txt".into(), status: FileStatus::Renamed, old_path: Some("a.txt".into()) };
        assert_eq!(
            shown_file(&app),
            (FileStatus::Renamed, Some("a.txt".into()), false, false, vec![renamed_file, listed("n.txt", FileStatus::Added)])
        );
    }

    #[test]
    fn a_conflicted_file_is_sent_as_conflicted() {
        let mut repo = FakeGitRepository::ok();
        repo.diff_texts_result = Ok(text("ours\n", "theirs\n"));
        let (mut app, _window) = on_with(repo);
        let mut status = kinds(&[], &[("c.txt", ChangeKind::Modified), ("m.txt", ChangeKind::Modified)]);
        status.conflicted_files = vec!["c.txt".into()];
        app.session_mut().state.current_status = Some(status);
        select(
            &mut app,
            file("c.txt", FileDisposition::Unstaged),
            vec![patch("c.txt", &["@@ -1 +1 @@"]), patch("m.txt", &["@@ -1 +1 @@"])],
        );
        let (status, _, _, _, files) = shown_file(&app);
        assert_eq!(status, FileStatus::Conflicted);
        assert_eq!(files, vec![listed("c.txt", FileStatus::Conflicted), listed("m.txt", FileStatus::Modified)]);
    }

    #[test]
    fn an_empty_tracked_file_is_not_absent() {
        let mut repo = FakeGitRepository::ok();
        repo.diff_texts_result = Ok(text("", "one\n"));
        let (mut app, _window) = on_with(repo);
        app.session_mut().state.current_status = Some(kinds(&[], &[("e.txt", ChangeKind::Modified)]));
        select(&mut app, file("e.txt", FileDisposition::Unstaged), vec![patch("e.txt", &["@@ -0,0 +1 @@"])]);
        assert_eq!(shown_file(&app), (FileStatus::Modified, None, false, false, vec![listed("e.txt", FileStatus::Modified)]));
    }

    #[test]
    fn a_binary_file_in_a_commit_keeps_the_file_list() {
        let mut repo = FakeGitRepository::ok();
        repo.diff_texts_result = Ok(DiffTexts::Binary);
        let (mut app, window) = on_with(repo);
        select(
            &mut app,
            Selection::Commit { id: "abcdef0123".into() },
            vec![patch("img.png", &[]), patch("b.txt", &["@@ -3 +3 @@"])],
        );
        let (seq, last) = shown(&app);
        let Some(ToWindow::Show { left_text, right_text, hunks, files, .. }) = last else { panic!("a show, for its list") };
        assert!(left_text.is_empty() && right_text.is_empty() && hunks.is_empty());
        assert_eq!(files.len(), 2);
        let status = ToWindow::Status { seq, text: "Binary file: no text diff.".into() };
        assert!(sent_once(&window, &status).contains(&status));

        // A lone file has no list to keep: the placeholder says it.
        select(&mut app, file("big.bin", FileDisposition::Unstaged), vec![patch("big.bin", &[])]);
        assert_eq!(shown(&app).1, Some(ToWindow::Placeholder { seq: seq + 1, text: "Binary file: no text diff.".into() }));
    }

    #[test]
    fn a_branch_sends_the_placeholder() {
        let (mut app, window) = on_with(FakeGitRepository::ok());
        select(&mut app, file("a.txt", FileDisposition::Unstaged), vec![patch("a.txt", &["@@ -1 +1 @@"])]);
        assert_eq!(shown(&app).0, 2);

        let _ = app.update(Message::Select(Selection::Branch { name: "main".into(), current: false }));
        let placeholder = ToWindow::Placeholder { seq: 3, text: PLACEHOLDER.into() };
        assert_eq!(shown(&app), (3, Some(placeholder.clone())));
        assert!(sent_once(&window, &placeholder).contains(&placeholder));
    }

    #[test]
    fn the_same_diff_is_not_sent_twice() {
        let mut repo = FakeGitRepository::ok();
        repo.diff_texts_result = Ok(text("a\n", "b\n"));
        let (mut app, window) = on_with(repo);
        let patches = vec![patch("a.txt", &["@@ -1 +1 @@"])];
        select(&mut app, file("a.txt", FileDisposition::Unstaged), patches.clone());
        let first = shown(&app);
        assert_eq!(first.0, 2);

        // A refresh that changed nothing: no new number, nothing sent.
        land_patches(&mut app, patches.clone());
        finish_texts(&mut app);
        assert_eq!(shown(&app), first);
        let show = first.1.clone().expect("sent");
        let sent = sent_once(&window, &show);
        assert_eq!(sent.iter().filter(|message| matches!(message, ToWindow::Show { .. })).count(), 1, "{sent:?}");

        // A request made on that show is still current.
        let _ = app.update(request(2, 0, HunkAction::Stage));
        assert!(app.session().state.loading);
    }

    #[test]
    fn a_refresh_that_changes_the_branch_sends_the_diff_again() {
        let mut repo = FakeGitRepository::ok();
        repo.diff_texts_result = Ok(text("a\n", "b\n"));
        let (mut app, _window) = on_with(repo);
        let patches = vec![patch("a.txt", &["@@ -1 +1 @@"])];
        // Reads the branches again, then the diff, as a refresh does.
        let refresh = |app: &mut GitApp, branches: &[(&str, &str)]| {
            let branches = branches
                .iter()
                .map(|(name, tip)| core_domain::Branch {
                    name: (*name).into(),
                    is_remote: false,
                    is_head: false,
                    tip: (*tip).into(),
                    ahead: 0,
                    behind: 0,
                })
                .collect();
            let key = app.session().key();
            let _ = app.update(Message::RepositoryLoaded(key, vec![ViewEvent::BranchesUpdated(branches)]));
            land_patches(app, patches.clone());
            finish_texts(app);
        };
        let branch = |app: &GitApp| match shown(app) {
            (seq, Some(ToWindow::Show { left_branch, right_branch, .. })) => {
                assert_eq!(left_branch, right_branch);
                (seq, right_branch)
            }
            other => panic!("a show, not {other:?}"),
        };
        let id = "abcdef0123456789";
        app.session_mut().state.commits = vec![core_domain::Commit {
            id: id.into(),
            parent_ids: Vec::new(),
            author: "a".into(),
            message: "m".into(),
            timestamp: 0,
        }];
        select(&mut app, Selection::Commit { id: id.into() }, patches.clone());
        assert_eq!(branch(&app), (2, None));
        refresh(&mut app, &[("feature", id)]);
        assert_eq!(branch(&app), (3, Some("feature".into())), "the branch is part of what is shown");
        refresh(&mut app, &[("feature", id), ("other", "fedcba")]);
        assert_eq!(branch(&app), (3, Some("feature".into())), "a label elsewhere is not");
    }

    #[test]
    fn a_file_follows_the_branches_that_land_after_its_status() {
        let mut repo = FakeGitRepository::ok();
        repo.diff_texts_result = Ok(text("a\n", "b\n"));
        let (mut app, _window) = on_with(repo);
        let patches = vec![patch("a.txt", &["@@ -1 +1 @@"])];
        let status = kinds(&[], &[("a.txt", ChangeKind::Modified)]);
        app.session_mut().state.current_status = Some(status.clone());
        select(&mut app, file("a.txt", FileDisposition::Unstaged), patches.clone());
        // A refresh whose status, patch and texts are all in before the graph part lands.
        let refresh = |app: &mut GitApp, head: &str| {
            let key = app.session().key();
            let _ = app.begin_refresh_for(&key, false);
            let generation = app.session().load_generation;
            let changes = vec![ViewEvent::StatusUpdated(status.clone())];
            let _ = app.update(Message::RepositoryDetailsLoaded(key.clone(), generation, LoadPart::Changes, changes));
            land_patches(app, patches.clone());
            finish_texts(app);
            let read = app.diff_texts_generation;
            let head = core_domain::Branch {
                name: head.into(),
                is_remote: false,
                is_head: true,
                tip: "abcdef".into(),
                ahead: 0,
                behind: 0,
            };
            let graph = vec![ViewEvent::LogUpdated(Vec::new()), ViewEvent::BranchesUpdated(vec![head])];
            let _ = app.update(Message::RepositoryLoaded(key, graph));
            assert_ne!(app.diff_texts_generation, read, "the window follows the new branches");
            finish_texts(app);
        };
        let branch = |app: &GitApp| match shown(app) {
            (seq, Some(ToWindow::Show { right_branch, .. })) => (seq, right_branch),
            other => panic!("a show, not {other:?}"),
        };
        assert_eq!(branch(&app), (2, None));
        refresh(&mut app, "main");
        assert_eq!(branch(&app), (3, Some("main".into())));
        refresh(&mut app, "feature");
        assert_eq!(branch(&app), (4, Some("feature".into())));
        refresh(&mut app, "feature");
        assert_eq!(branch(&app), (4, Some("feature".into())), "nothing changed, nothing sent");
    }

    #[test]
    fn a_stale_stage_is_dropped_and_said() {
        let (mut app, window) = on_with(FakeGitRepository::ok());
        select(&mut app, file("a.txt", FileDisposition::Unstaged), vec![patch("a.txt", &["@@ -1 +1 @@"])]);
        let _ = app.update(request(1, 0, HunkAction::Stage));
        assert!(!app.session().state.loading, "a stale request runs nothing");
        let status = ToWindow::Status { seq: 2, text: "The diff changed: try again".into() };
        assert!(sent_once(&window, &status).contains(&status));
        assert_eq!(shown(&app).0, 2, "a status takes no number of its own");
    }

    #[test]
    fn a_request_for_lines_runs_on_those_and_is_told_when_git_has_none_there() {
        use core_domain::{DiffLine, DiffLineKind, LineChoice};
        let (mut app, window) = on_with(FakeGitRepository::ok());
        let mut changed = patch("a.txt", &["@@ -1,2 +1,2 @@"]);
        changed.hunks[0].lines = [(DiffLineKind::Context, "a"), (DiffLineKind::Removed, "b"), (DiffLineKind::Added, "B")]
            .map(|(kind, text)| DiffLine::new(kind, text))
            .to_vec();
        select(&mut app, file("a.txt", FileDisposition::Unstaged), vec![changed]);
        let stage = |old: u32| {
            let lines = Some(LineChoice { old: [old].into(), ..Default::default() });
            Message::DiffWindowEvent(Some(Ok(FromWindow::Request { seq: 2, hunk: 0, action: HunkAction::Stage, lines })))
        };
        let _ = app.update(stage(1));
        assert!(!app.session().state.loading, "an unchanged line stages nothing, least of all the hunk");
        let status = ToWindow::Status { seq: 2, text: crate::diff_window::NOT_LINES.into() };
        assert!(sent_once(&window, &status).contains(&status));
        let _ = app.update(stage(2));
        assert_eq!(app.activity.running().map(|entry| entry.record.title.as_str()), Some("Stage lines"));
    }

    #[test]
    fn a_request_while_busy_is_refused_aloud() {
        let (mut app, window) = on_with(FakeGitRepository::ok());
        select(&mut app, file("a.txt", FileDisposition::Unstaged), vec![patch("a.txt", &["@@ -1 +1 @@"])]);
        app.session_mut().state.loading = true;
        let _ = app.update(request(2, 0, HunkAction::Discard));
        let status = ToWindow::Status { seq: 2, text: crate::tracking::BUSY_REASON.into() };
        assert!(sent_once(&window, &status).contains(&status));
        assert!(app.activity.running().is_none(), "nothing ran");
    }

    #[test]
    fn a_second_request_after_the_hunk_ran_is_stale() {
        let (mut app, window) = on_with(FakeGitRepository::ok());
        let repository = app.repository_root().expect("open");
        // Changed on disk, so the reload's graph keeps the file selected.
        app.session_mut().state.current_status = Some(core_domain::RepoStatus {
            staged_files: vec![],
            unstaged_files: vec!["a.txt".into()],
            untracked_files: vec![],
            tracking: None,
            head_commit_id: None,
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        });
        select(&mut app, file("a.txt", FileDisposition::Unstaged), vec![patch("a.txt", &["@@ -1 +1 @@"])]);
        let _ = app.update(request(2, 0, HunkAction::Stage));
        assert!(app.session().state.loading, "the stage runs");
        let key = app.session().key();
        let _ = app.update(Message::HunkFinished(key.clone(), Ok(())));
        // The reload it starts: the graph lands first and ends `loading`; the changes, and so the
        // patches the window's hunks came from, are still on their way.
        let _ = app.update(Message::RefreshSession(key.clone()));
        let graph = crate::jobs::load_part(&FakeGitRepository::ok(), crate::jobs::LoadPart::Graph, 100, None, "");
        let _ = app.update(Message::RepositoryLoaded(key, graph));
        assert!(!app.session().state.loading, "the graph ended the load");
        assert_eq!(app.session().selection, Some(file("a.txt", FileDisposition::Unstaged)), "still on the file");
        assert_eq!(shown(&app).0, 2, "no new show yet");

        let _ = app.update(request(2, 0, HunkAction::Stage));
        assert!(!app.session().state.loading, "the hunk already staged was sent again");
        assert_eq!(app.activity.for_repository(&repository).len(), 1, "one Stage hunk in Activity");
        let status = ToWindow::Status { seq: 2, text: "The diff changed: try again".into() };
        assert!(sent_once(&window, &status).contains(&status));
    }

    #[test]
    fn a_hunk_edit_that_failed_can_be_tried_again() {
        let (mut app, _window) = on_with(FakeGitRepository::ok());
        select(&mut app, file("a.txt", FileDisposition::Unstaged), vec![patch("a.txt", &["@@ -1 +1 @@"])]);
        let _ = app.update(request(2, 0, HunkAction::Stage));
        let key = app.session().key();
        // Nothing changed, so no reload: the window's diff is read again to act on.
        let generation = app.diff_texts_generation;
        let _ = app.update(Message::HunkFinished(key, Err(DomainError::Unknown("patch does not apply".into()))));
        assert_ne!(app.diff_texts_generation, generation, "the texts are read again");
        finish_texts(&mut app);
        assert_eq!(shown(&app).0, 2, "the same diff, not sent again");
        let _ = app.update(request(2, 0, HunkAction::Stage));
        assert!(app.session().state.loading, "the second try runs");
    }

    #[test]
    fn a_request_while_the_changes_are_read_is_refused_aloud() {
        let (mut app, window) = on_with(FakeGitRepository::ok());
        select(&mut app, file("a.txt", FileDisposition::Unstaged), vec![patch("a.txt", &["@@ -1 +1 @@"])]);
        let busy = ToWindow::Status { seq: 2, text: crate::tracking::BUSY_REASON.into() };
        for pending in [|session: &mut WorktreeSession| session.changes_pending = true, |session: &mut WorktreeSession| {
            session.patch_pending = true
        }] {
            pending(app.session_mut());
            let _ = app.update(request(2, 0, HunkAction::Stage));
            assert!(!app.session().state.loading, "nothing runs while what is shown is being read again");
            assert!(app.activity.running().is_none());
            assert!(sent_once(&window, &busy).contains(&busy));
            window.sent.lock().expect("unpoisoned").clear();
            app.session_mut().changes_pending = false;
            app.session_mut().patch_pending = false;
        }
    }

    #[test]
    fn a_window_discard_runs_the_hunk_discard() {
        let (mut app, _window) = on_with(FakeGitRepository::ok());
        select(&mut app, file("a.txt", FileDisposition::Unstaged), vec![patch("a.txt", &["@@ -1 +1 @@"])]);
        let _ = app.update(request(2, 0, HunkAction::Discard));
        assert!(app.session().state.loading);
        assert_eq!(app.activity.running().expect("logged").record.title, "Discard hunk");
    }

    // ---- Jump to Source ----

    use test_support::FakeEditor;

    const COMMAND: &str = r#"rider --line {line} "{file}""#;

    /// A window that is on, showing `a.txt` (at seq 2) of a real folder that holds it, with an
    /// editor that only takes notes.
    fn on_a_folder(editor: &Arc<FakeEditor>) -> (GitApp, Arc<FakeDiffWindow>, tempfile::TempDir) {
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::write(folder.path().join("a.txt"), "one\n").expect("a file");
        let (mut app, window) = on_with(FakeGitRepository::ok());
        app.editor = Arc::clone(editor) as crate::EditorKeeper;
        app.settings.editor_command = COMMAND.into();
        app.session_mut().path = folder.path().to_string_lossy().into_owned();
        select(&mut app, file("a.txt", FileDisposition::Unstaged), vec![patch("a.txt", &["@@ -1 +1 @@"])]);
        assert_eq!(shown(&app).0, 2);
        (app, window, folder)
    }

    fn open_file(seq: u64, path: &str, line: u32) -> Message {
        Message::DiffWindowEvent(Some(Ok(FromWindow::OpenFile { seq, path: path.into(), line })))
    }

    /// What the editor was asked to open, once there are `count` of them (the job is a thread).
    fn opened(editor: &FakeEditor, count: usize) -> Vec<(String, std::path::PathBuf, u32)> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let opened = editor.opened.lock().expect("unpoisoned").clone();
            if opened.len() >= count || std::time::Instant::now() > deadline {
                return opened;
            }
            std::thread::yield_now();
        }
    }

    #[test]
    fn open_file_runs_the_configured_command() {
        let editor = Arc::new(FakeEditor::new(Ok(())));
        let (mut app, _window, folder) = on_a_folder(&editor);
        let _ = app.update(open_file(2, "a.txt", 12));
        let wanted = std::path::absolute(folder.path().join("a.txt")).expect("absolute");
        assert_eq!(opened(&editor, 1), vec![(COMMAND.to_string(), wanted.clone(), 12)]);

        // A line is never below 1.
        let _ = app.update(open_file(2, "a.txt", 0));
        assert_eq!(opened(&editor, 2).last(), Some(&(COMMAND.to_string(), wanted, 1)));

        // It started: nothing to say.
        let _ = app.update(Message::EditorOpened(Ok(())));
        assert_eq!(app.error, None);
        assert_eq!(shown(&app).0, 2, "the diff on show is as it was");
    }

    #[test]
    fn a_stale_open_file_is_dropped() {
        let editor = Arc::new(FakeEditor::new(Ok(())));
        let (mut app, window, folder) = on_a_folder(&editor);
        // `b.txt` exists, so only "is this the file on show" can refuse it.
        std::fs::write(folder.path().join("b.txt"), "other\n").expect("a file");
        // An older diff, and a file that is not the one on show.
        let _ = app.update(open_file(1, "a.txt", 3));
        let status = ToWindow::Status { seq: 2, text: "The diff changed: try again".into() };
        assert!(sent_once(&window, &status).contains(&status));
        window.sent.lock().expect("unpoisoned").clear();
        let _ = app.update(open_file(2, "b.txt", 4));
        assert!(sent_once(&window, &status).contains(&status), "the other file is refused with the same status");

        let _ = app.update(open_file(2, "a.txt", 5));
        let lines: Vec<u32> = opened(&editor, 1).iter().map(|(_, _, line)| *line).collect();
        assert_eq!(lines, vec![5], "only the request on the diff on show ran");
    }

    #[test]
    fn the_file_opened_is_the_one_shown_whatever_tab_is_in_front() {
        let editor = Arc::new(FakeEditor::new(Ok(())));
        let (mut app, _window, folder) = on_a_folder(&editor);
        let elsewhere = tempfile::tempdir().expect("a folder");
        std::fs::write(elsewhere.path().join("a.txt"), "another\n").expect("a file");
        let mut other = WorktreeSession::new(
            elsewhere.path().to_string_lossy().into_owned(),
            Arc::new(FakeGitRepository::ok()),
            AppSettings::default(),
        );
        other.selection = Some(file("a.txt", FileDisposition::Unstaged));
        other.patches = vec![patch("a.txt", &["@@ -1 +1 @@"])];
        app.sessions.push(other);
        let _ = app.update(Message::SelectWorktreeTab(1));
        // The other tab's texts have not arrived: the window still shows the first tab's file.
        let _ = app.update(open_file(2, "a.txt", 1));
        let wanted = std::path::absolute(folder.path().join("a.txt")).expect("absolute");
        assert_eq!(opened(&editor, 1)[0].1, wanted);
    }

    #[test]
    fn a_path_outside_the_working_tree_is_refused() {
        let editor = Arc::new(FakeEditor::new(Ok(())));
        let (mut app, window, _folder) = on_a_folder(&editor);
        // The shown file went since the diff was read.
        std::fs::remove_file(std::path::Path::new(&app.session().path).join("a.txt")).expect("removed");
        let root = app.session().path.clone();
        let refused = crate::diff_window::open_file(editor.as_ref(), COMMAND, &root, "a.txt", 1);
        assert_eq!(refused, Err("The file is not in the working tree".into()));
        assert_eq!(crate::diff_window::open_file(editor.as_ref(), COMMAND, &root, "../a.txt", 1), refused);
        assert!(editor.opened.lock().expect("unpoisoned").is_empty());

        let _ = app.update(Message::EditorOpened(refused));
        assert_eq!(app.error.as_deref(), Some("The file is not in the working tree"));
        let status = ToWindow::Status { seq: 2, text: "The file is not in the working tree".into() };
        assert!(sent_once(&window, &status).contains(&status));
    }

    #[test]
    fn a_missing_editor_reports_and_carries_on() {
        let editor = Arc::new(FakeEditor::new(Err(DomainError::Unknown("nope is not on PATH".into()))));
        let (mut app, window, _folder) = on_a_folder(&editor);
        let _ = app.update(open_file(2, "a.txt", 1));
        assert_eq!(opened(&editor, 1).len(), 1);
        let result = crate::diff_window::open_file(editor.as_ref(), COMMAND, &app.session().path, "a.txt", 1);
        let _ = app.update(Message::EditorOpened(result));

        let text = "Could not start the editor: nope is not on PATH";
        assert_eq!(app.error.as_deref(), Some(text));
        let status = ToWindow::Status { seq: 2, text: text.into() };
        assert!(sent_once(&window, &status).contains(&status));
        // The window is on and the next request runs.
        assert!(matches!(app.diff_window, DiffWindowState::On { .. }));
        let _ = app.update(open_file(2, "a.txt", 9));
        assert_eq!(opened(&editor, 3).last().map(|(_, _, line)| *line), Some(9));
    }

    #[test]
    fn can_open_follows_the_working_tree() {
        let editor = Arc::new(FakeEditor::new(Ok(())));
        let (mut app, _window, folder) = on_a_folder(&editor);
        let can_open = |app: &GitApp| match shown(app).1 {
            Some(ToWindow::Show { can_open, cannot_open_reason, .. }) => (can_open, cannot_open_reason),
            other => panic!("a show, not {other:?}"),
        };
        assert_eq!(can_open(&app), (true, None));

        // Gone at the next refresh, though the two texts are the same.
        std::fs::remove_file(folder.path().join("a.txt")).expect("removed");
        land_patches(&mut app, vec![patch("a.txt", &["@@ -1 +1 @@"])]);
        finish_texts(&mut app);
        assert_eq!(can_open(&app), (false, Some("The file is not in the working tree".into())));
        assert_eq!(shown(&app).0, 3);

        // A commit's file opens if today's working tree has it.
        std::fs::write(folder.path().join("b.txt"), "b\n").expect("a file");
        select(&mut app, Selection::Commit { id: "abcdef0123".into() }, vec![patch("a.txt", &[]), patch("b.txt", &[])]);
        assert!(!can_open(&app).0);
        let _ = app.update(Message::FocusDiffPath("b.txt".into()));
        finish_texts(&mut app);
        assert_eq!(can_open(&app), (true, None));
    }

    #[test]
    fn opening_another_repository_keeps_the_editor() {
        let editor = Arc::new(FakeEditor::new(Ok(())));
        let (mut app, _window, _folder) = on_a_folder(&editor);
        let opened = crate::opening::OpenedWorkspace { repo: Arc::new(FakeGitRepository::ok()), events: Vec::new() };
        let _ = app.update(Message::RepositoryOpened(r"D:\Repos\Other".into(), Ok(opened)));
        let _ = app.editor.open("ed", std::path::Path::new("f"), 1);
        assert_eq!(editor.opened.lock().expect("unpoisoned").len(), 1);
        assert_eq!(app.settings.editor_command, COMMAND);
    }

    #[test]
    fn the_editor_command_is_kept_as_typed_and_saved_when_chosen_or_on_closing_settings() {
        let saves: Arc<std::sync::Mutex<Vec<String>>> = Default::default();
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let record = Arc::clone(&saves);
        app.save_settings = Arc::new(move |settings: AppSettings| {
            record.lock().expect("unpoisoned").push(settings.editor_command);
        });
        let saved = |count: usize| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while saves.lock().expect("unpoisoned").len() < count && std::time::Instant::now() < deadline {
                std::thread::yield_now();
            }
            saves.lock().expect("unpoisoned").clone()
        };
        let _ = app.update(Message::EditorCommandChanged("ze".into()));
        let _ = app.update(Message::EditorCommandChanged("zed ".into()));
        assert_eq!(app.settings.editor_command, "zed ", "what is typed stays as typed");
        let _ = app.update(Message::CloseSettings);
        assert_eq!(saved(1), vec!["zed "]);

        let _ = app.update(Message::EditorCommandChosen(COMMAND.into()));
        assert_eq!(app.settings.editor_command, COMMAND);
        assert_eq!(saved(2), vec!["zed ", COMMAND]);
    }

    #[test]
    fn a_request_after_a_tab_switch_is_stale() {
        let (mut app, window) = on_with(FakeGitRepository::ok());
        let patches = vec![patch("a.txt", &["@@ -1 +1 @@"])];
        select(&mut app, file("a.txt", FileDisposition::Unstaged), patches.clone());
        assert_eq!(shown(&app).0, 2);
        // Another worktree of the same repository, the same file changed at the same lines.
        let mut other =
            WorktreeSession::new(r"D:\repo-other".into(), Arc::new(FakeGitRepository::ok()), AppSettings::default());
        other.selection = Some(file("a.txt", FileDisposition::Unstaged));
        other.patches = patches;
        app.sessions.push(other);

        let generation = app.diff_texts_generation;
        let _ = app.update(Message::SelectWorktreeTab(1));
        assert_ne!(app.diff_texts_generation, generation, "the window follows the tab in front");
        // Its texts have not arrived: the window still shows the first tab's diff at seq 2.
        assert_eq!(shown(&app).0, 2);
        let _ = app.update(request(2, 0, HunkAction::Stage));
        assert!(!app.session().state.loading, "the other tab's hunk was staged");
        let status = ToWindow::Status { seq: 2, text: "The diff changed: try again".into() };
        assert!(sent_once(&window, &status).contains(&status));

        // However the tab in front changes, the window follows it.
        let generation = app.diff_texts_generation;
        let _ = app.update(Message::CloseWorktreeTab(1));
        assert_eq!(app.active, 0);
        assert_ne!(app.diff_texts_generation, generation, "closing the tab in front follows the next one");
    }

    #[test]
    fn a_request_on_lines_that_changed_under_the_same_ranges_is_stale() {
        let line = |text: &str| core_domain::DiffLine::new(core_domain::DiffLineKind::Added, text);
        let with_line = |text: &str| core_domain::Patch {
            path: "a.txt".into(),
            hunks: vec![core_domain::Hunk { header: "@@ -1 +1,2 @@".into(), lines: vec![line(text)] }],
            binary: false,
            kind: core_domain::ChangeKind::Modified,
            old_path: None,
        };
        let (mut app, window) = on_with(FakeGitRepository::ok());
        select(&mut app, file("a.txt", FileDisposition::Unstaged), vec![with_line("shown")]);
        assert_eq!(shown(&app).0, 2);
        // A refresh: the hunk kept its ranges but not its lines, and the new texts are on their way.
        land_patches(&mut app, vec![with_line("never seen")]);
        let _ = app.update(request(2, 0, HunkAction::Stage));
        assert!(!app.session().state.loading, "a hunk the user never saw was staged");
        let status = ToWindow::Status { seq: 2, text: "The diff changed: try again".into() };
        assert!(sent_once(&window, &status).contains(&status));
    }

    #[test]
    fn a_dead_window_brings_the_pane_back() {
        let (mut app, _window) = on_with(FakeGitRepository::ok());
        let _ = app.update(Message::DiffWindowEvent(Some(Err(DomainError::Unknown("the pipe broke".into())))));
        assert!(matches!(app.diff_window, DiffWindowState::Off));
        assert_eq!(app.error.as_deref(), Some("The diff window stopped: the pipe broke"));
        assert!(shows_the_diff_pane(&app));
        assert!(!app.diff_window_toggle().on);

        // A load that lands after it stopped goes nowhere.
        let _ = app.update(Message::DiffTextsLoaded {
            session: app.session().key(),
            generation: app.diff_texts_generation,
            result: Ok(crate::diff_window::DiffRead { texts: text("a", "b"), can_open: false }),
        });
        assert!(matches!(app.diff_window, DiffWindowState::Off));
    }
}

/// The read of repositories that are not open: when it starts, that it never holds the window,
/// and what survives a repository switch.
#[cfg(test)]
mod glance_tests {
    use super::*;
    use core_domain::{GlanceHead, RepositoryGlance, RepositoryGlancer};
    use std::sync::Mutex;
    use test_support::FakeGitRepository;

    const OPEN: &str = r"D:\open";
    const CLOSED_ONE: &str = r"D:\closed\one";
    const CLOSED_TWO: &str = r"D:\closed\two";

    /// Answers every repository with a branch named for it, after `delay`, and notes each ask.
    struct FakeGlancer {
        delay: std::time::Duration,
        asked: Mutex<Vec<String>>,
    }

    impl FakeGlancer {
        fn new(delay_ms: u64) -> Arc<Self> {
            Arc::new(Self { delay: std::time::Duration::from_millis(delay_ms), asked: Mutex::new(Vec::new()) })
        }

        fn asked(&self) -> Vec<String> {
            self.asked.lock().expect("unpoisoned").clone()
        }

        /// What was asked once there are `count` asks (the read is a thread).
        fn asked_after(&self, count: usize) -> Vec<String> {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                let asked = self.asked();
                if asked.len() >= count || std::time::Instant::now() > deadline {
                    return asked;
                }
                std::thread::yield_now();
            }
        }
    }

    impl RepositoryGlancer for FakeGlancer {
        fn glance(&self, repository: &str) -> Option<RepositoryGlance> {
            std::thread::sleep(self.delay);
            self.asked.lock().expect("unpoisoned").push(repository.to_string());
            Some(RepositoryGlance {
                head: GlanceHead::Branch(format!("on-{repository}")),
                linked: Vec::new(),
                top_names: Vec::new(),
            })
        }
    }

    fn listing(glancer: &Arc<FakeGlancer>) -> GitApp {
        let mut settings = AppSettings::default();
        for path in [OPEN, CLOSED_ONE, CLOSED_TWO] {
            settings.remember_recent(path);
        }
        let mut app = tests::app_opened_with(OPEN, settings);
        app.glancer = Arc::clone(glancer) as crate::GlanceKeeper;
        app
    }

    fn sorted(mut paths: Vec<String>) -> Vec<String> {
        paths.sort();
        paths
    }

    #[test]
    fn the_sidebar_read_runs_at_start_and_after_the_worktrees_load() {
        let glancer = FakeGlancer::new(0);
        let mut app = listing(&glancer);
        let wanted = vec![CLOSED_ONE.to_string(), CLOSED_TWO.to_string(), OPEN.to_string()];

        // At the start: the first task of both run functions sends this message.
        let _ = app.update(Message::GlanceSidebar);
        assert_eq!(sorted(glancer.asked_after(3)), wanted, "every listed repository, the open one too");

        // After the worktrees load (once the first read has answered).
        let _ = app.update(Message::SidebarGlanced(Vec::new()));
        let key = app.active_key();
        let _ = app.update(Message::WorktreesLoaded(key, Ok(Vec::new())));
        assert_eq!(sorted(glancer.asked_after(6)).len(), 6);
    }

    #[test]
    fn the_open_repository_is_read_for_its_names() {
        let glancer = FakeGlancer::new(0);
        let mut app = listing(&glancer);
        let _ = app.update(Message::GlanceSidebar);
        assert!(glancer.asked_after(3).iter().any(|asked| asked == OPEN), "{:?}", glancer.asked());
    }

    #[test]
    fn a_glance_never_blocks_the_window() {
        let glancer = FakeGlancer::new(200);
        let mut app = listing(&glancer);
        let started = std::time::Instant::now();
        let _ = app.update(Message::GlanceSidebar);
        assert!(started.elapsed() < std::time::Duration::from_millis(150), "update waited {:?}", started.elapsed());
        assert!(glancer.asked().is_empty(), "the read is still going on its own thread");
    }

    #[test]
    fn an_answer_replaces_the_one_before_and_none_is_kept() {
        let glancer = FakeGlancer::new(0);
        let mut app = listing(&glancer);
        let key = core_domain::repository_key(CLOSED_ONE);
        let first = RepositoryGlance { head: GlanceHead::Detached, ..RepositoryGlance::default() };
        let _ = app.update(Message::SidebarGlanced(vec![(key.clone(), Some(first.clone()))]));
        assert_eq!(crate::sidebar::glance_in(&app.glances, CLOSED_ONE), Some(&first));

        let _ = app.update(Message::SidebarGlanced(vec![(key.clone(), None)]));
        assert_eq!(crate::sidebar::glance_in(&app.glances, CLOSED_ONE), None);
        assert_eq!(app.glances.iter().filter(|(kept, _)| *kept == key).count(), 1);
    }

    #[test]
    fn only_one_sidebar_read_runs_at_a_time() {
        let glancer = FakeGlancer::new(0);
        let mut app = listing(&glancer);
        for _ in 0..3 {
            let _ = app.update(Message::GlanceSidebar);
        }
        assert_eq!(sorted(glancer.asked_after(3)).len(), 3, "one batch: the three listed repositories");
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(glancer.asked().len(), 3, "no second batch while one is in flight");

        // The answer lands: exactly one more read starts, for what was asked meanwhile.
        let _ = app.update(Message::SidebarGlanced(Vec::new()));
        assert_eq!(glancer.asked_after(6).len(), 6);
        std::thread::sleep(std::time::Duration::from_millis(100));

        // And its answer starts none.
        let _ = app.update(Message::SidebarGlanced(Vec::new()));
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(glancer.asked().len(), 6);
        assert!(!app.glance_in_flight && !app.glance_again);
    }

    #[test]
    fn glances_survive_a_repository_switch() {
        let glancer = FakeGlancer::new(0);
        let mut app = listing(&glancer);
        let key = core_domain::repository_key(CLOSED_ONE);
        let answer = RepositoryGlance { head: GlanceHead::Branch("main".into()), ..RepositoryGlance::default() };
        let _ = app.update(Message::SidebarGlanced(vec![(key, Some(answer.clone()))]));

        let repo: crate::jobs::SharedRepository = Arc::new(FakeGitRepository::ok());
        let events = crate::jobs::load_repository(repo.as_ref());
        let _ = app.update(Message::RepositoryOpened(
            CLOSED_TWO.to_string(),
            Ok(crate::opening::OpenedWorkspace { repo, events }),
        ));

        assert_eq!(app.repository_root().as_deref(), Some(CLOSED_TWO));
        assert_eq!(crate::sidebar::glance_in(&app.glances, CLOSED_ONE), Some(&answer));
        assert!(Arc::ptr_eq(&(Arc::clone(&glancer) as crate::GlanceKeeper), &app.glancer));
        // And the switch asked again, for every listed repository: the one now open among them.
        let asked = glancer.asked_after(3);
        assert!(asked.iter().any(|path| core_domain::same_repository_path(path, CLOSED_TWO)), "{asked:?}");
    }

    /// `D:\open` says no kind by its name or its parent's: its top-level names decide, from its
    /// glance, while it is the open repository.
    #[test]
    fn the_open_repositorys_kind_comes_from_its_glance() {
        let glancer = FakeGlancer::new(0);
        let mut app = listing(&glancer);
        let glance = RepositoryGlance { top_names: vec!["Cargo.toml".to_string()], ..RepositoryGlance::default() };

        let _ = app.update(Message::SidebarGlanced(vec![(core_domain::repository_key(OPEN), Some(glance))]));

        assert_eq!(app.repository_root().as_deref(), Some(OPEN));
        let row = app.sidebar.repositories.iter().find(|row| row.path == OPEN).expect("listed");
        assert_eq!(row.kind, core_domain::RepoKind::Tools);
        let tools = app.sidebar.kind_groups.iter().find(|group| group.kind == core_domain::RepoKind::Tools).expect("a Tools group");
        assert!(app.sidebar.repositories[tools.rows.clone()].iter().any(|row| row.path == OPEN), "under Tools");
    }
}
