use core_domain::{Branch, RepoStatus, TrackingStatus};

/// One line for the current branch. Counts are already computed by git.
///
/// `reading` is whether a read is in flight: with no status and nothing running, the last
/// read failed, and saying "Loading…" for ever would be a lie. `on_branch` is whether a local
/// branch is checked out; without one, on a HEAD with commits, the line says how to get one.
pub(crate) fn tracking_summary(status: Option<&RepoStatus>, reading: bool, on_branch: bool) -> String {
    match status {
        None if reading => "Loading…".to_string(),
        None => "Not read: press Refresh".to_string(),
        Some(status) if detached(status, on_branch) => DETACHED_LINE.to_string(),
        Some(RepoStatus { tracking: None, .. }) => "No upstream".to_string(),
        Some(RepoStatus {
            tracking: Some(tracking),
            ..
        }) => describe(tracking),
    }
}

/// The branch line on a detached HEAD, and the label Push takes there.
pub(crate) const DETACHED_LINE: &str = "Detached HEAD: create a branch to push";
pub(crate) const CREATE_BRANCH_LABEL: &str = "Create branch…";

/// Whether a local branch is checked out, as far as `branches` can tell. An empty list is
/// not read yet (status can land first on a tab's first load), so it is not called detached.
pub(crate) fn on_branch(branches: &[Branch]) -> bool {
    branches.is_empty() || branches.iter().any(|branch| branch.is_head && !branch.is_remote)
}

/// A HEAD with commits and no local branch checked out. An unborn branch has no commits and
/// is not detached: it keeps "No commits yet".
pub(crate) fn detached(status: &RepoStatus, on_branch: bool) -> bool {
    !on_branch && status.head_commit_id.is_some()
}

fn describe(tracking: &TrackingStatus) -> String {
    let upstream = &tracking.upstream;
    // The same ↓ incoming / ↑ outgoing words and order as every badge and button.
    match (tracking.ahead, tracking.behind) {
        (0, 0) => format!("Up to date with {upstream}"),
        (ahead, 0) => format!("↑{ahead} outgoing to {upstream}"),
        (0, behind) => format!("↓{behind} incoming from {upstream}"),
        (ahead, behind) => format!("↓{behind} incoming · ↑{ahead} outgoing · {upstream}"),
    }
}

/// Which way commits wait to go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flow {
    Incoming,
    Outgoing,
}

/// `text` in pieces: each count with its arrow (↓3, ↑1) apart from the words round it, so
/// every place that writes a count can colour it the same way.
pub(crate) fn count_runs(text: &str) -> Vec<(Option<Flow>, &str)> {
    let mut runs = Vec::new();
    let mut plain = 0;
    let mut at = 0;
    while let Some(arrow) = text[at..].chars().next() {
        let flow = match arrow {
            '↓' => Some(Flow::Incoming),
            '↑' => Some(Flow::Outgoing),
            _ => None,
        };
        let after = at + arrow.len_utf8();
        let digits = text[after..].bytes().take_while(u8::is_ascii_digit).count();
        if flow.is_some() && digits > 0 {
            if plain < at {
                runs.push((None, &text[plain..at]));
            }
            runs.push((flow, &text[at..after + digits]));
            plain = after + digits;
            at = plain;
        } else {
            at = after;
        }
    }
    if plain < text.len() {
        runs.push((None, &text[plain..]));
    }
    runs
}

/// Why a git action cannot start. The top bar's disabled buttons and the command palette
/// say the same words.
pub(crate) const BUSY_REASON: &str = "Another git action is running";
pub(crate) const LOADING_REASON: &str = "Waiting for the repository to load";
pub(crate) const NO_UPSTREAM_REASON: &str =
    "No upstream: this branch does not track a remote branch";
pub(crate) const NO_COMMITS_REASON: &str = "No commits yet";
pub(crate) const NO_REMOTE_REASON: &str = "No remote: add one with the + beside Remote in the Explorer";
pub(crate) const SEVERAL_REMOTES_REASON: &str =
    "Several remotes and none is origin: publish from the terminal";
/// Plain push on a diverged branch: git would refuse it.
pub(crate) const DIVERGED_REASON: &str =
    "The branch and its upstream have diverged: use Force push";
/// A diverged branch the user did not rewrite: the upstream has commits (a colleague's) the
/// branch never held, so a force push would drop them.
pub(crate) const DIVERGED_PULL_REASON: &str = "Diverged: pull or rebase first";
/// Push in a repository without a remote.
pub(crate) const PUBLISH_NEW_LABEL: &str = "Publish…";
pub(crate) const HAS_UPSTREAM_REASON: &str = "This branch already has an upstream";
pub(crate) const NOT_DIVERGED_REASON: &str =
    "Nothing to overwrite: the branch has not diverged from its upstream";

/// What pressing a sync button does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SyncAction {
    Fetch,
    Pull,
    Push,
    /// Push the current branch to this remote and track it.
    Publish(String),
    /// No remote yet: open the Publish dialog.
    PublishNew,
    /// Ask first, then force push with a lease.
    ForcePush,
    /// On a detached HEAD: open the Create dialog at `HEAD`.
    CreateBranch,
    Stash,
}

/// One button of the header's sync group: its label, whether it can be pressed, why not,
/// and what it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SyncButton {
    pub(crate) label: String,
    pub(crate) enabled: bool,
    /// Shown as a tooltip when the button is disabled.
    pub(crate) reason: Option<&'static str>,
    pub(crate) action: SyncAction,
}

/// What the Fetch button says under the pointer: how old the remote's branches are here.
/// `None` without a remote, where there is nothing to fetch.
pub(crate) fn fetch_tip(last_fetch: Option<i64>, now: i64, remotes: &[String], dates: &crate::dates::Dates) -> Option<String> {
    if remotes.is_empty() {
        return None;
    }
    Some(match last_fetch {
        Some(then) => format!("Last fetched {}", dates.ago(now, then)),
        None => NOT_FETCHED_YET.to_string(),
    })
}

const NOT_FETCHED_YET: &str = "Not fetched yet";

/// Which of the three pushes the branch is ready for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PushKind {
    Push,
    Publish,
    ForcePush,
}

/// The remote a branch without an upstream is published to: `origin`, otherwise the only one.
pub(crate) fn publish_remote(remotes: &[String]) -> Option<&str> {
    match remotes {
        [only] => Some(only.as_str()),
        _ => remotes.iter().map(String::as_str).find(|name| *name == "origin"),
    }
}

/// The one decision behind the Push button and the palette's Push, Publish and Force push:
/// which push fits the branch, or why none does. Busy and loading are the caller's.
/// A diverged branch is force pushed only when the remote was rewritten under you, that is
/// when you rewrote commits it holds (`rewritten_locally`); otherwise it must pull first.
pub(crate) fn push_kind(status: Option<&RepoStatus>, remotes: &[String]) -> Result<PushKind, &'static str> {
    let status = status.ok_or(LOADING_REASON)?;
    match &status.tracking {
        Some(tracking) if tracking.ahead > 0 && tracking.behind > 0 => {
            if tracking.rewritten_locally {
                Ok(PushKind::ForcePush)
            } else {
                Err(DIVERGED_PULL_REASON)
            }
        }
        Some(_) => Ok(PushKind::Push),
        None if status.head_commit_id.is_none() => Err(NO_COMMITS_REASON),
        None if remotes.is_empty() => Err(NO_REMOTE_REASON),
        None if publish_remote(remotes).is_some() => Ok(PushKind::Publish),
        None => Err(SEVERAL_REMOTES_REASON),
    }
}

/// Fetch, Pull and Push labels from the one tracking state the branch line also reads.
///
/// Counts are arrows plus numbers, never colour alone. A missing status reads as loading
/// ("…"), never as 0; a branch without an upstream says so instead of showing 0. Push turns
/// into "Publish to <remote>" without an upstream and "Force push" once a branch you
/// rewrote has diverged. Its count of commits ahead is not in its label: it is a button of its
/// own beside it, [`review_outgoing_label`]. `running` is the title of the git action in progress, which every button waits for.
/// With no local branch checked out (`on_branch` false), Push becomes "Create branch…": git
/// cannot push a detached HEAD, and a new branch is the way out.
pub(crate) fn sync_buttons(
    status: Option<&RepoStatus>,
    remotes: &[String],
    running: Option<&str>,
    on_branch: bool,
) -> [SyncButton; 3] {
    let busy = running.is_some();
    let progress = |title: &str, doing: &str, idle: String| match running {
        Some(now) if now == title => format!("{doing}…"),
        _ => idle,
    };
    let (pull, upstream_reason) = match status {
        None => ("Pull ↓…".to_string(), Some(LOADING_REASON)),
        Some(RepoStatus { tracking: None, .. }) => ("Pull".to_string(), Some(NO_UPSTREAM_REASON)),
        // The count of commits behind is a button of its own beside this one,
        // [`review_incoming_label`], as the count ahead is beside Push.
        Some(RepoStatus { tracking: Some(_), .. }) => ("Pull".to_string(), None),
    };
    let plan = push_kind(status, remotes);
    // No remote yet: the button opens the Publish dialog, which adds one.
    let first_publish = plan == Err(NO_REMOTE_REASON);
    let (push_label, push_action) = match (plan, publish_remote(remotes)) {
        _ if first_publish => (PUBLISH_NEW_LABEL.to_string(), SyncAction::PublishNew),
        (Ok(PushKind::Publish), Some(remote)) => (format!("Publish to {remote}"), SyncAction::Publish(remote.to_string())),
        (Ok(PushKind::ForcePush), _) => ("Force push".to_string(), SyncAction::ForcePush),
        _ if status.is_none() => ("Push ↑…".to_string(), SyncAction::Push),
        _ => ("Push".to_string(), SyncAction::Push),
    };
    let push_label = match running {
        Some("Push") => "Pushing…".to_string(),
        Some("Publish") => "Publishing…".to_string(),
        Some("Force push") => "Force pushing…".to_string(),
        _ => push_label,
    };
    let busy_reason = busy.then_some(BUSY_REASON);
    let push = if status.is_some_and(|status| detached(status, on_branch)) {
        SyncButton {
            label: CREATE_BRANCH_LABEL.to_string(),
            enabled: !busy,
            reason: busy_reason,
            action: SyncAction::CreateBranch,
        }
    } else {
        SyncButton {
            label: push_label,
            enabled: !busy && (plan.is_ok() || first_publish),
            reason: busy_reason.or(plan.err().filter(|_| !first_publish)),
            action: push_action,
        }
    };
    [
        SyncButton {
            label: progress("Fetch", "Fetching", "Fetch".to_string()),
            enabled: !busy && status.is_some(),
            reason: busy_reason.or(status.is_none().then_some(LOADING_REASON)),
            action: SyncAction::Fetch,
        },
        SyncButton {
            label: progress("Pull", "Pulling", pull),
            enabled: !busy && upstream_reason.is_none(),
            reason: busy_reason.or(upstream_reason),
            action: SyncAction::Pull,
        },
        push,
    ]
}

/// The small button beside Push that opens the Outgoing window: "↑3" when the branch is that
/// many commits ahead of its upstream, a bare "↑" when it has no upstream (what would go is not
/// counted until the window reads it). `None`, and no button, when there is nothing to review:
/// the status is not read yet, there are no commits at all, or the branch is not ahead.
pub(crate) fn review_outgoing_label(status: Option<&RepoStatus>) -> Option<String> {
    let status = status?;
    match &status.tracking {
        Some(tracking) if tracking.ahead > 0 => Some(format!("↑{}", tracking.ahead)),
        Some(_) => None,
        None => status.head_commit_id.is_some().then(|| "↑".to_string()),
    }
}

/// The small button beside Pull that opens the Incoming window: "↓3" when the branch is that
/// many commits behind its upstream, as of the last fetch. `None`, and no button, when nothing
/// is known to be coming: the status is not read yet, the branch follows no remote branch, or
/// it has everything its upstream had.
pub(crate) fn review_incoming_label(status: Option<&RepoStatus>) -> Option<String> {
    let behind = status?.tracking.as_ref()?.behind;
    (behind > 0).then(|| format!("↓{behind}"))
}

/// "Stash (3 files)", or plain "Stash" with a reason when there is nothing to stash.
pub(crate) fn stash_button(status: Option<&RepoStatus>, running: Option<&str>) -> SyncButton {
    let files = status.map_or(0, |status| {
        let mut paths: Vec<&String> = status.staged_files.iter().chain(&status.unstaged_files).collect();
        paths.sort();
        paths.dedup();
        paths.len()
    });
    let busy = running.is_some();
    SyncButton {
        label: match files {
            0 => "Stash".to_string(),
            1 => "Stash (1 file)".to_string(),
            n => format!("Stash ({n} files)"),
        },
        enabled: !busy && files > 0,
        reason: if busy {
            Some(BUSY_REASON)
        } else if files == 0 {
            Some("No tracked changes to stash")
        } else {
            None
        },
        action: SyncAction::Stash,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fetch_button_says_how_long_ago_the_repository_was_fetched() {
        const NOW: i64 = 1_800_000_000;
        let dates = crate::dates::Dates::of(Default::default());
        let origin = ["origin".to_string()];
        let tip = |last: Option<i64>, remotes: &[String]| fetch_tip(last, NOW, remotes, &dates);
        assert_eq!(tip(Some(NOW - 12 * 60), &origin).as_deref(), Some("Last fetched 12 minutes ago"));
        assert_eq!(tip(Some(NOW - 5), &origin).as_deref(), Some("Last fetched just now"));
        assert_eq!(tip(None, &origin).as_deref(), Some("Not fetched yet"));
        assert_eq!(tip(Some(NOW - 60), &[]), None, "nothing to fetch from");
    }

    #[test]
    fn counts_are_cut_out_of_a_line_with_their_arrows() {
        use Flow::{Incoming, Outgoing};
        assert_eq!(
            count_runs("↓3 incoming · ↑1 outgoing · origin/main"),
            [(Some(Incoming), "↓3"), (None, " incoming · "), (Some(Outgoing), "↑1"), (None, " outgoing · origin/main")]
        );
        assert_eq!(count_runs("Push ↑12"), [(None, "Push "), (Some(Outgoing), "↑12")]);
        assert_eq!(count_runs("Fetch"), [(None, "Fetch")]);
        assert_eq!(count_runs(""), []);
    }

    fn status(tracking: Option<TrackingStatus>) -> RepoStatus {
        RepoStatus {
            staged_files: vec![],
            unstaged_files: vec![],
            untracked_files: vec![],
            tracking,
            head_commit_id: None,
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        }
    }

    fn tracked(ahead: usize, behind: usize) -> TrackingStatus {
        TrackingStatus {
            upstream: "origin/main".to_string(),
            ahead,
            behind,
            rewritten_locally: false,
        }
    }

    /// Diverged because the branch was amended or rebased here after it was pushed.
    fn rewritten(ahead: usize, behind: usize) -> TrackingStatus {
        TrackingStatus { rewritten_locally: true, ..tracked(ahead, behind) }
    }

    #[test]
    fn phrases_match_the_counts() {
        assert_eq!(tracking_summary(None, true, true), "Loading…");
        assert_eq!(tracking_summary(None, false, true), "Not read: press Refresh", "a failed read is not loading");
        assert_eq!(tracking_summary(Some(&status(None)), false, true), "No upstream");
        assert_eq!(
            tracking_summary(Some(&status(Some(tracked(0, 0)))), false, true),
            "Up to date with origin/main"
        );
        assert_eq!(
            tracking_summary(Some(&status(Some(tracked(2, 0)))), false, true),
            "↑2 outgoing to origin/main"
        );
        assert_eq!(
            tracking_summary(Some(&status(Some(tracked(0, 1)))), false, true),
            "↓1 incoming from origin/main"
        );
        assert_eq!(
            tracking_summary(Some(&status(Some(tracked(1, 3)))), false, true),
            "↓3 incoming · ↑1 outgoing · origin/main"
        );
    }

    fn origin() -> Vec<String> {
        vec!["origin".to_string()]
    }

    fn born(tracking: Option<TrackingStatus>) -> RepoStatus {
        RepoStatus {
            head_commit_id: Some("abc".to_string()),
            ..status(tracking)
        }
    }

    fn names(remotes: &[&str]) -> Vec<String> {
        remotes.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn sync_labels_show_counts_with_arrows_and_tell_loading_from_zero() {
        let [_, pull, push] = sync_buttons(Some(&born(Some(tracked(2, 0)))), &origin(), None, true);
        assert_eq!((pull.label.as_str(), push.label.as_str()), ("Pull", "Push"));
        assert_eq!(review_outgoing_label(Some(&born(Some(tracked(2, 0))))).as_deref(), Some("↑2"), "the count is its own button");
        assert!(pull.enabled && push.enabled);
        let [_, pull, _] = sync_buttons(Some(&born(Some(tracked(0, 5)))), &origin(), None, true);
        assert_eq!(pull.label, "Pull");
        assert_eq!(review_incoming_label(Some(&born(Some(tracked(0, 5))))).as_deref(), Some("↓5"), "the count is its own button");

        let [_, pull, push] = sync_buttons(Some(&born(Some(tracked(0, 0)))), &origin(), None, true);
        assert_eq!((pull.label.as_str(), push.label.as_str()), ("Pull", "Push"));

        let [fetch, pull, push] = sync_buttons(None, &origin(), None, true);
        assert_eq!((pull.label.as_str(), push.label.as_str()), ("Pull ↓…", "Push ↑…"));
        assert!(!fetch.enabled && !pull.enabled && !push.enabled);
    }

    #[test]
    fn the_incoming_count_is_a_button_when_the_branch_is_behind_its_upstream() {
        let label = |status: Option<&RepoStatus>| review_incoming_label(status);
        assert_eq!(label(Some(&born(Some(tracked(0, 3))))).as_deref(), Some("↓3"));
        assert_eq!(label(Some(&born(Some(tracked(2, 1))))).as_deref(), Some("↓1"), "diverged, and still behind");
        assert_eq!(label(Some(&born(Some(tracked(4, 0))))), None, "nothing behind");
        assert_eq!(label(Some(&born(None))), None, "no upstream: nothing can come in");
        assert_eq!(label(None), None, "not read yet");
    }

    #[test]
    fn the_outgoing_count_is_a_button_whenever_there_is_something_to_review() {
        let label = |status: Option<&RepoStatus>| review_outgoing_label(status);
        assert_eq!(label(Some(&born(Some(tracked(3, 0))))).as_deref(), Some("↑3"));
        assert_eq!(label(Some(&born(Some(tracked(1, 2))))).as_deref(), Some("↑1"), "diverged, and still ahead");
        // No upstream: what would go is on no remote, and is not counted here.
        assert_eq!(label(Some(&born(None))).as_deref(), Some("↑"));
        assert_eq!(label(Some(&born(Some(tracked(0, 4))))), None, "nothing ahead");
        assert_eq!(label(Some(&status(None))), None, "no commits yet");
        assert_eq!(label(None), None, "not read yet");
    }

    #[test]
    fn no_upstream_disables_pull_and_says_why() {
        let [fetch, pull, _] = sync_buttons(Some(&born(None)), &origin(), None, true);
        assert!(fetch.enabled);
        assert_eq!(pull.label, "Pull");
        assert!(!pull.enabled);
        assert!(pull.reason.expect("reason").starts_with("No upstream"));
    }

    #[test]
    fn push_reads_publish_without_an_upstream_and_force_push_when_rewritten_and_diverged() {
        struct Case {
            tracking: Option<TrackingStatus>,
            remotes: &'static [&'static str],
            label: &'static str,
            action: SyncAction,
            reason: Option<&'static str>,
        }
        let cases = [
            Case { tracking: None, remotes: &["origin"], label: "Publish to origin", action: SyncAction::Publish("origin".into()), reason: None },
            Case { tracking: None, remotes: &["fork", "origin"], label: "Publish to origin", action: SyncAction::Publish("origin".into()), reason: None },
            Case { tracking: None, remotes: &["fork"], label: "Publish to fork", action: SyncAction::Publish("fork".into()), reason: None },
            Case {
                tracking: None,
                remotes: &["fork", "upstream"],
                label: "Push",
                action: SyncAction::Push,
                reason: Some("Several remotes and none is origin: publish from the terminal"),
            },
            Case { tracking: None, remotes: &[], label: "Publish…", action: SyncAction::PublishNew, reason: None },
            Case { tracking: Some(rewritten(1, 2)), remotes: &["origin"], label: "Force push", action: SyncAction::ForcePush, reason: None },
            // A colleague pushed, you fetched and committed: the lease would pass and drop theirs.
            Case {
                tracking: Some(tracked(1, 2)),
                remotes: &["origin"],
                label: "Push",
                action: SyncAction::Push,
                reason: Some("Diverged: pull or rebase first"),
            },
            Case { tracking: Some(tracked(3, 0)), remotes: &["origin"], label: "Push", action: SyncAction::Push, reason: None },
            Case { tracking: Some(tracked(0, 4)), remotes: &["origin"], label: "Push", action: SyncAction::Push, reason: None },
        ];
        for case in cases {
            let [_, _, push] = sync_buttons(Some(&born(case.tracking.clone())), &names(case.remotes), None, true);
            assert_eq!(push.label, case.label, "{:?} {:?}", case.tracking, case.remotes);
            assert_eq!(push.action, case.action, "{}", case.label);
            assert_eq!(push.enabled, case.reason.is_none(), "{}", case.label);
            assert_eq!(push.reason, case.reason, "{}", case.label);
        }
    }

    #[test]
    fn publish_is_unavailable_before_the_first_commit() {
        let unborn = status(None);
        let [_, _, push] = sync_buttons(Some(&unborn), &origin(), None, true);
        assert!(!push.enabled);
        assert_eq!(push.reason, Some("No commits yet"));
        assert_eq!(push_kind(Some(&unborn), &origin()), Err("No commits yet"));
    }

    #[test]
    fn publish_and_force_push_say_what_is_running() {
        let [_, _, push] = sync_buttons(Some(&born(None)), &origin(), Some("Publish"), true);
        assert_eq!(push.label, "Publishing…");
        let [_, _, push] = sync_buttons(Some(&born(Some(rewritten(1, 1)))), &origin(), Some("Force push"), true);
        assert_eq!(push.label, "Force pushing…");
        assert!(!push.enabled);
        assert_eq!(push.reason, Some(BUSY_REASON));
    }

    #[test]
    fn a_running_action_names_itself_and_blocks_the_others() {
        let [fetch, pull, push] = sync_buttons(Some(&born(Some(tracked(1, 1)))), &origin(), Some("Pull"), true);
        assert_eq!(pull.label, "Pulling…");
        assert_eq!(fetch.label, "Fetch");
        assert!(!fetch.enabled && !pull.enabled && !push.enabled);
        assert_eq!(push.reason, Some("Another git action is running"));
    }

    #[test]
    fn each_button_carries_its_action() {
        let [fetch, pull, push] = sync_buttons(Some(&born(Some(tracked(0, 0)))), &origin(), None, true);
        assert_eq!((fetch.action, pull.action, push.action), (SyncAction::Fetch, SyncAction::Pull, SyncAction::Push));
        assert_eq!(stash_button(Some(&born(None)), None).action, SyncAction::Stash);
    }

    #[test]
    fn a_detached_head_offers_create_branch_in_place_of_push() {
        let [_, _, push] = sync_buttons(Some(&born(None)), &origin(), None, false);
        assert_eq!(push.label, "Create branch…");
        assert!(push.enabled);
        assert_eq!(push.reason, None);
        assert_eq!(push.action, SyncAction::CreateBranch);

        let [_, _, push] = sync_buttons(Some(&born(None)), &origin(), None, true);
        assert_eq!(push.label, "Publish to origin", "on a branch the same status publishes");
    }

    #[test]
    fn create_branch_waits_while_git_runs() {
        let [_, _, push] = sync_buttons(Some(&born(None)), &origin(), Some("Fetch"), false);
        assert_eq!(push.label, "Create branch…");
        assert!(!push.enabled);
        assert_eq!(push.reason, Some(BUSY_REASON));
    }

    #[test]
    fn the_branch_line_says_what_to_do_on_a_detached_head() {
        assert_eq!(tracking_summary(Some(&born(None)), false, false), "Detached HEAD: create a branch to push");
        // A fresh `git init` lists no branch either, but it is unborn, not detached.
        assert_eq!(tracking_summary(Some(&status(None)), false, false), "No upstream");
        let [_, _, push] = sync_buttons(Some(&status(None)), &origin(), None, false);
        assert_eq!(push.reason, Some(NO_COMMITS_REASON), "an unborn branch keeps No commits yet");
    }

    #[test]
    fn an_unread_branch_list_is_not_a_detached_head() {
        let branch = |name: &str, is_remote: bool, is_head: bool| core_domain::Branch {
            name: name.to_string(),
            is_remote,
            is_head,
            tip: String::new(),
            ahead: 0,
            behind: 0,
        };
        assert!(on_branch(&[]), "status can land before the branch list on a tab's first load");
        assert!(!on_branch(&[branch("main", false, false), branch("origin/main", true, false)]));
        assert!(on_branch(&[branch("main", false, true)]));
    }

    #[test]
    fn stash_counts_distinct_changed_files() {
        let mut changed = status(None);
        changed.staged_files = vec!["a".into(), "b".into()];
        changed.unstaged_files = vec!["b".into(), "c".into()];
        assert_eq!(stash_button(Some(&changed), None).label, "Stash (3 files)");
        let clean = stash_button(Some(&status(None)), None);
        assert_eq!(clean.label, "Stash");
        assert!(!clean.enabled);
        assert_eq!(clean.reason, Some("No tracked changes to stash"));
    }
}
