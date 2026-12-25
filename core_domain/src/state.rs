use super::{build_dag, AppSettings, Branch, Commit, DagNode, DomainError, LineCounts, RepoStatus, Stash, Tag};

/// Events applied to [`AppState`].
#[derive(Debug, Clone)]
#[expect(
    clippy::large_enum_variant,
    reason = "SettingsUpdated carries the whole AppSettings; boxing it changes every place an event is built, in three crates"
)]
pub enum ViewEvent {
    StatusUpdated(RepoStatus),
    LogUpdated(Vec<Commit>),
    BranchesUpdated(Vec<Branch>),
    StashesUpdated(Vec<Stash>),
    TagsUpdated(Vec<Tag>),
    UnpushedUpdated(Vec<String>),
    SettingsUpdated(AppSettings),
    ErrorOccurred(DomainError),
    LineCountsUpdated(LineCounts),
    RemotesUpdated(Vec<String>),
    /// When the repository was last fetched: see `GitRepository::last_fetch`.
    FetchedAt(Option<i64>),
}

/// Repository view state. `apply_event` is the only writer.
pub struct AppState {
    pub current_status: Option<RepoStatus>,
    pub commits: Vec<Commit>,
    pub dag_nodes: Vec<DagNode>,
    pub branches: Vec<Branch>,
    pub stashes: Vec<Stash>,
    pub tags: Vec<Tag>,
    /// Ids of commits on no remote yet (see `GitRepository::unpushed_commits`).
    pub unpushed: std::collections::HashSet<String>,
    /// Added and removed lines beside each changed file.
    pub line_counts: LineCounts,
    /// The remotes' names (see `GitRepository::remotes`).
    pub remotes: Vec<String>,
    /// When the repository was last fetched, in seconds since 1970. `None` when never, or not read yet.
    pub last_fetch: Option<i64>,
    pub loading: bool,
    pub settings: AppSettings,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            current_status: None,
            commits: vec![],
            dag_nodes: vec![],
            branches: vec![],
            stashes: vec![],
            tags: vec![],
            unpushed: Default::default(),
            line_counts: LineCounts::default(),
            remotes: vec![],
            last_fetch: None,
            loading: false,
            settings: AppSettings::default(),
        }
    }

    pub fn apply_event(&mut self, event: ViewEvent) {
        match event {
            ViewEvent::StatusUpdated(status) => {
                self.current_status = Some(status);
                sync_head_tracking_from_status(self);
                self.loading = false;
            }
            ViewEvent::LogUpdated(commits) => {
                self.dag_nodes = build_dag(&commits);
                self.commits = commits;
                self.loading = false;
            }
            ViewEvent::BranchesUpdated(branches) => {
                self.branches = branches;
                sync_head_tracking_from_status(self);
                self.loading = false;
            }
            ViewEvent::StashesUpdated(stashes) => {
                self.stashes = stashes;
                self.loading = false;
            }
            ViewEvent::TagsUpdated(tags) => {
                self.tags = tags;
                self.loading = false;
            }
            ViewEvent::UnpushedUpdated(ids) => {
                self.unpushed = ids.into_iter().collect();
                self.loading = false;
            }
            ViewEvent::SettingsUpdated(settings) => {
                self.settings = settings;
            }
            ViewEvent::ErrorOccurred(_) => {
                self.loading = false;
            }
            ViewEvent::LineCountsUpdated(counts) => {
                self.line_counts = counts;
                self.loading = false;
            }
            ViewEvent::RemotesUpdated(remotes) => {
                self.remotes = remotes;
                self.loading = false;
            }
            // Read beside the remotes, which end the loading: this only records.
            ViewEvent::FetchedAt(at) => self.last_fetch = at,
        }
    }

    /// Apply events that arrive after the load that ended `loading`: the status, stashes and
    /// the like, read behind the graph. They leave `loading` as it is, since a git action may
    /// have started meanwhile, and its finish is what ends it.
    pub fn apply_details(&mut self, events: impl IntoIterator<Item = ViewEvent>) {
        let loading = self.loading;
        for event in events {
            self.apply_event(event);
        }
        self.loading = loading;
    }
}

/// Prefer `git status` ahead/behind on HEAD when the branch list left it at zero.
fn sync_head_tracking_from_status(state: &mut AppState) {
    let Some(tracking) = state
        .current_status
        .as_ref()
        .and_then(|status| status.tracking.as_ref())
    else {
        return;
    };
    let ahead = tracking.ahead;
    let behind = tracking.behind;
    if let Some(branch) = state
        .branches
        .iter_mut()
        .find(|branch| branch.is_head && !branch.is_remote)
    {
        if branch.ahead == 0 && branch.behind == 0 {
            branch.ahead = ahead;
            branch.behind = behind;
        }
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn details_never_end_a_running_action() {
        let mut state = AppState::new();
        state.loading = true;

        state.apply_details([ViewEvent::StashesUpdated(vec![]), ViewEvent::RemotesUpdated(vec!["origin".into()])]);

        assert!(state.loading, "the action still runs");
        assert_eq!(state.remotes, vec!["origin".to_string()]);
    }

    #[test]
    fn details_never_start_one_either() {
        let mut state = AppState::new();

        state.apply_details([ViewEvent::RemotesUpdated(vec![])]);

        assert!(!state.loading);
    }

    #[test]
    fn the_last_fetch_is_kept_as_it_is_read() {
        let mut state = AppState::new();
        state.apply_event(ViewEvent::FetchedAt(Some(1_800_000_000)));
        assert_eq!(state.last_fetch, Some(1_800_000_000));
        state.apply_event(ViewEvent::FetchedAt(None));
        assert_eq!(state.last_fetch, None);
    }
}
