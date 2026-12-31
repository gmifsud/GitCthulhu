use super::{build_dag, AppSettings, Branch, Commit, DagNode, DomainError, HistoryRoots, LineCounts, RepoStatus, Stash, Tag};

/// Events applied to [`AppState`].
#[derive(Debug, Clone)]
#[expect(
    clippy::large_enum_variant,
    reason = "SettingsUpdated carries the whole AppSettings; boxing it changes every place an event is built, in three crates"
)]
pub enum ViewEvent {
    StatusUpdated(RepoStatus),
    LogUpdated(Vec<Commit>),
    /// What the log just read was read from. Follows its `LogUpdated`.
    HistoryRootsRead(HistoryRoots),
    BranchesUpdated(Vec<Branch>),
    StashesUpdated(Vec<Stash>),
    TagsUpdated(Vec<Tag>),
    UnpushedUpdated(Vec<String>),
    /// The commits that were fetched and are on no local branch, and where each local
    /// branch's upstream is: see `GitRepository::incoming_commits`.
    IncomingUpdated(crate::FetchedAhead),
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
    /// What `commits` were read from. `None` when not known: the next refresh reads them again.
    pub history_roots: Option<HistoryRoots>,
    pub branches: Vec<Branch>,
    pub stashes: Vec<Stash>,
    pub tags: Vec<Tag>,
    /// Ids of commits on no remote yet (see `GitRepository::unpushed_commits`).
    pub unpushed: std::collections::HashSet<String>,
    /// Ids of commits fetched and on no local branch (see `GitRepository::incoming_commits`).
    pub incoming: std::collections::HashSet<String>,
    /// The tip of each local branch's upstream, by the branch's short name: what a filter to
    /// that branch shows besides the branch itself. Empty while the history leaves upstreams out.
    pub upstream_tips: std::collections::HashMap<String, String>,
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
            history_roots: None,
            branches: vec![],
            stashes: vec![],
            tags: vec![],
            unpushed: Default::default(),
            incoming: Default::default(),
            upstream_tips: Default::default(),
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
                self.history_roots = None;
                self.loading = false;
            }
            ViewEvent::HistoryRootsRead(roots) => self.history_roots = Some(roots),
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
            // Read beside the unpushed ids, which end the loading: this only records.
            ViewEvent::IncomingUpdated(fetched) => {
                self.incoming = fetched.commits.into_iter().collect();
                self.upstream_tips = fetched.upstream_tips.into_iter().collect();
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

    /// Whether `event`, not applied yet, changes something the history rows are made of: the
    /// commits, where refs point, what is on no remote, and which commit is checked out.
    pub fn changes_history(&self, event: &ViewEvent) -> bool {
        match event {
            ViewEvent::LogUpdated(commits) => self.commits != *commits,
            ViewEvent::BranchesUpdated(branches) => {
                self.branches.len() != branches.len()
                    || self.branches.iter().zip(branches).any(|(old, new)| !same_on_a_row(old, new))
            }
            ViewEvent::TagsUpdated(tags) => self.tags != *tags,
            ViewEvent::UnpushedUpdated(ids) => {
                self.unpushed != ids.iter().cloned().collect::<std::collections::HashSet<_>>()
            }
            ViewEvent::IncomingUpdated(fetched) => {
                self.incoming != fetched.commits.iter().cloned().collect::<std::collections::HashSet<_>>()
                    || self.upstream_tips != fetched.upstream_tips.iter().cloned().collect::<std::collections::HashMap<_, _>>()
            }
            ViewEvent::StatusUpdated(status) => {
                self.current_status.as_ref().and_then(|status| status.head_commit_id.as_ref()) != status.head_commit_id.as_ref()
            }
            ViewEvent::HistoryRootsRead(_)
            | ViewEvent::StashesUpdated(_)
            | ViewEvent::SettingsUpdated(_)
            | ViewEvent::ErrorOccurred(_)
            | ViewEvent::LineCountsUpdated(_)
            | ViewEvent::RemotesUpdated(_)
            | ViewEvent::FetchedAt(_) => false,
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

/// Whether a branch looks the same on its history row. The checked-out branch's counts do not
/// count: they are drawn from the status, which also fills them in here after they are read.
fn same_on_a_row(old: &Branch, new: &Branch) -> bool {
    let checked_out = new.is_head && !new.is_remote;
    (&old.name, old.is_remote, old.is_head, &old.tip) == (&new.name, new.is_remote, new.is_head, &new.tip)
        && (checked_out || (old.ahead, old.behind) == (new.ahead, new.behind))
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

    fn commit(id: &str) -> Commit {
        Commit { id: id.into(), parent_ids: vec![], author: "a".into(), message: "m".into(), timestamp: 0 }
    }

    fn branch(name: &str, tip: &str, is_head: bool, ahead: usize) -> Branch {
        Branch { name: name.into(), is_head, is_remote: false, tip: tip.into(), ahead, behind: 0 }
    }

    fn status(head: &str, unstaged: &[&str]) -> RepoStatus {
        RepoStatus {
            staged_files: vec![],
            unstaged_files: unstaged.iter().map(|path| path.to_string()).collect(),
            untracked_files: vec![],
            tracking: None,
            head_commit_id: Some(head.into()),
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        }
    }

    #[test]
    fn what_the_log_was_read_from_is_known_until_another_log_arrives() {
        let mut state = AppState::new();
        let roots = HistoryRoots { tips: vec!["a".into()], head: Some("a".into()), shallow: vec![] };
        state.apply_event(ViewEvent::LogUpdated(vec![commit("a")]));
        state.apply_event(ViewEvent::HistoryRootsRead(roots.clone()));
        assert_eq!(state.history_roots, Some(roots));

        state.apply_event(ViewEvent::LogUpdated(vec![commit("b")]));
        assert_eq!(state.history_roots, None);
    }

    #[test]
    fn only_what_the_history_rows_show_changes_them() {
        let mut state = AppState::new();
        let tag = |name: &str| Tag { name: name.into(), commit_id: "a".into() };
        let known = [
            ViewEvent::LogUpdated(vec![commit("a")]),
            ViewEvent::BranchesUpdated(vec![branch("main", "a", true, 0), branch("topic", "a", false, 1)]),
            ViewEvent::TagsUpdated(vec![tag("v1")]),
            ViewEvent::UnpushedUpdated(vec!["a".into()]),
            ViewEvent::IncomingUpdated(crate::FetchedAhead { commits: vec!["a".into()], upstream_tips: vec![("main".into(), "a".into())] }),
            ViewEvent::StatusUpdated(status("a", &[])),
        ];
        for event in known.clone() {
            assert!(state.changes_history(&event), "{event:?}");
            state.apply_event(event);
        }
        for same in known {
            assert!(!state.changes_history(&same), "{same:?}");
        }
        // The rows take the checked-out branch's counts from elsewhere, and say nothing of files.
        for elsewhere in [
            ViewEvent::BranchesUpdated(vec![branch("main", "a", true, 3), branch("topic", "a", false, 1)]),
            ViewEvent::StatusUpdated(status("a", &["edited.rs"])),
            ViewEvent::LineCountsUpdated(LineCounts::default()),
            ViewEvent::RemotesUpdated(vec!["origin".into()]),
            ViewEvent::FetchedAt(Some(1)),
        ] {
            assert!(!state.changes_history(&elsewhere), "{elsewhere:?}");
        }
        for new in [
            ViewEvent::LogUpdated(vec![commit("b"), commit("a")]),
            ViewEvent::BranchesUpdated(vec![branch("main", "a", true, 0)]),
            ViewEvent::BranchesUpdated(vec![branch("main", "a", true, 0), branch("topic", "a", false, 2)]),
            ViewEvent::BranchesUpdated(vec![branch("main", "a", false, 0), branch("topic", "a", true, 1)]),
            ViewEvent::TagsUpdated(vec![tag("v2")]),
            ViewEvent::UnpushedUpdated(vec![]),
            ViewEvent::IncomingUpdated(crate::FetchedAhead::default()),
            ViewEvent::IncomingUpdated(crate::FetchedAhead { commits: vec!["a".into()], upstream_tips: vec![] }),
            ViewEvent::StatusUpdated(status("b", &[])),
        ] {
            assert!(state.changes_history(&new), "{new:?}");
        }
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
