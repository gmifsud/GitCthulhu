//! Tags, remotes and the branches on them: the dialogs that change them, and the git commands
//! behind those.
//! Design: `docs/superpowers/specs/2026-12-22-tags-and-remotes-design.md`.

use crate::activity::{Action, ADD_REMOTE, CREATE_AND_PUSH_TAG, DELETE_REMOTE_BRANCH, DELETE_TAG_EVERYWHERE, FETCH_ALL, FETCH_BRANCH, PULL_BRANCH, PUSH_TAG};
use crate::app::{GitApp, Message, WAIT_FOR_GIT};
use crate::jobs::{error_message, in_background};
use crate::opening::redact;
use crate::selection::short_hash;
use crate::session::SessionKey;
use crate::publishing::{HostNote, PublishField, PublishPrompt, UpstreamPrompt};
use crate::bisect::{next_note, stopped_note as bisect_stopped_note, BisectMessage, BisectPrompt, BROKEN};
use crate::gitflow::{finished_note, trimmed, FlowHere, FlowMessage, FlowPrompt};
use crate::lfs::{downloaded_note, stopped_note, tracked_note, LfsMessage, LfsPrompt};
use std::sync::Arc;
use core_domain::{BisectMark, BranchDeletion, CleanUpFound, Creation, FlowFinish, FlowKind, FlowSetup, FlowStep, StaleBranch, StoreSize, DomainError, GitRepository, Host, RemoteBranchDeletion, RemoteInfo, Transport, Visibility};
use iced::Task;

/// The name field of these dialogs, which has the keyboard when one opens.
pub(crate) const REF_NAME_ID: &str = "ref-name";

const NO_REMOTE_TO_TRACK: &str = "There is no remote yet. Press Publish first.";
const NO_BRANCH_CHECKED_OUT: &str = "No branch is checked out.";
/// Shown when the thread that asked the host died before it answered.
const HOST_INTERRUPTED: &str = "Asking the host was interrupted.";
/// The titles of the Activity entries. "Publish" is also what the Push button waits on.
const PUBLISH: &str = "Publish";
const SET_UPSTREAM: &str = "Set upstream";
const STOP_TRACKING: &str = "Stop tracking";
const CLEAN_UP: &str = "Clean up";
const LFS_SET_UP: &str = "Git LFS is set up for this repository.";

/// What [`redact`] leaves where a password or a token was.
const HIDDEN_PART: &str = "***@";

/// A question about a tag, a remote or a branch on one, over the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RefPrompt {
    /// `push` sends it to the remote that [`GitApp::publish_box_remote`] names.
    NewTag { commit_id: String, name: String, message: String, push: bool },
    /// `everywhere` deletes it on that remote too.
    DeleteTag { name: String, everywhere: bool },
    /// `moved`: it was asked before, and the branch had moved by the time of the answer.
    DeleteBranch { found: BranchDeletion, moved: bool },
    /// `local_too` deletes the branch of that name here as well.
    DeleteRemoteBranch { found: RemoteBranchDeletion, local_too: bool },
    AddRemote { name: String, address: String },
    Publish(PublishPrompt),
    Upstream(UpstreamPrompt),
    /// `address` starts as [`redact`] shows the one the remote has.
    EditRemote { was: RemoteInfo, name: String, address: String },
    RemoveRemote(RemoteInfo),
    /// `drop_stale` also drops the local copies of remote branches that `found` lists.
    CleanUp { found: CleanUpFound, drop_stale: bool },
    Flow(FlowPrompt),
    Lfs(LfsPrompt),
    Bisect(BisectPrompt),
}

/// How many KiB a size is given in up to, and how many of one unit make the next.
const UNIT_STEP: u64 = 1024;

/// A size for reading: "512 KB", "38.2 MB", "1.4 GB".
pub(crate) fn size_words(kib: u64) -> String {
    let step = UNIT_STEP as f64;
    match kib {
        small if small < UNIT_STEP => format!("{small} KB"),
        medium if medium < UNIT_STEP * UNIT_STEP => format!("{:.1} MB", medium as f64 / step),
        large => format!("{:.1} GB", large as f64 / (step * step)),
    }
}

/// "1 pack", "3 packs".
pub(crate) fn counted(count: u64, one: &str, many: &str) -> String {
    if count == 1 { format!("1 {one}") } else { format!("{count} {many}") }
}

/// What the object store holds, in words.
pub(crate) fn store_words(size: StoreSize) -> String {
    format!(
        "{}, {}, {}",
        counted(size.loose, "loose object", "loose objects"),
        size_words(size.kib),
        counted(size.packs, "pack", "packs")
    )
}

/// A dialog that git is asked about before it opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RefQuestion {
    /// A local branch.
    DeleteBranch { name: String, moved: bool },
    /// A remote branch, such as `origin/feature/x`.
    DeleteRemoteBranch(String),
    EditRemote(String),
    RemoveRemote(String),
    /// The upstream of a local branch.
    Upstream(String),
    /// The object store, and the remote branches that are gone. Asks the remotes.
    CleanUp,
    /// Git flow, for the repository as the window last read it.
    Flow(FlowHere),
    /// How Git LFS stands here. Asks git-lfs, not a server.
    Lfs,
    /// The bisect under way, if any. `good` fills the field for a commit that still worked.
    Bisect { good: String },
}

impl RefQuestion {
    pub(crate) fn read(&self, repo: &dyn GitRepository) -> Result<RefPrompt, DomainError> {
        match self {
            Self::DeleteBranch { name, moved } => {
                let found = repo.branch_deletion(name)?;
                if let Some(folder) = &found.worktree {
                    return Err(DomainError::Unknown(format!("{name} is checked out in {folder}, so it is not deleted.")));
                }
                Ok(RefPrompt::DeleteBranch { found, moved: *moved })
            }
            Self::DeleteRemoteBranch(name) => {
                let found = repo.remote_branch_deletion(name)?;
                if found.is_default {
                    let (branch, remote) = (&found.branch, &found.remote);
                    return Err(DomainError::Unknown(format!(
                        "{branch} is the default branch of {remote}, so it is not deleted from here."
                    )));
                }
                Ok(RefPrompt::DeleteRemoteBranch { found, local_too: false })
            }
            Self::EditRemote(name) => {
                let was = repo.remote_info(name)?;
                Ok(RefPrompt::EditRemote { name: was.name.clone(), address: redact(&was.address), was })
            }
            Self::RemoveRemote(name) => repo.remote_info(name).map(RefPrompt::RemoveRemote),
            Self::Flow(here) => Ok(RefPrompt::Flow(FlowPrompt::new(repo.flow_setup()?, here))),
            Self::Lfs => Ok(RefPrompt::Lfs(LfsPrompt::new(repo.lfs_found()?))),
            Self::Bisect { good } => Ok(RefPrompt::Bisect(BisectPrompt { run: repo.bisect_state()?, good: good.clone() })),
            Self::CleanUp => {
                let mut found = repo.clean_up_found()?;
                // git's own words may carry the remote's address.
                found.stale = found.stale.map_err(|why| redact(&why));
                Ok(RefPrompt::CleanUp { found, drop_stale: false })
            }
            Self::Upstream(name) => {
                let remotes = repo.remotes()?;
                if remotes.is_empty() {
                    return Err(DomainError::Unknown(NO_REMOTE_TO_TRACK.to_string()));
                }
                let found = repo.branch_deletion(name)?;
                let mut prompt = UpstreamPrompt::new(name, found.upstream, remotes);
                prompt.gone = found.upstream_gone;
                Ok(RefPrompt::Upstream(prompt))
            }
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum RefMessage {
    AskNewTag { commit_id: String },
    AskDeleteTag { name: String },
    PushTag { remote: String, name: String },
    AskAddRemote,
    /// The first push of a repository without a remote.
    AskPublish,
    HostChosen(Host),
    TransportChosen(Transport),
    PublishTyped(PublishField, String),
    /// Put the address of the host's new-repository page on the clipboard.
    CopyHostPage,
    VisibilityChosen(Visibility),
    /// Ask the host's tool to make the repository.
    CreateHosted,
    HostedCreated(Result<Creation, String>),
    /// Open the host's new-repository page in the browser.
    OpenHostPage,
    HostPageOpened(Result<(), String>),
    UpstreamRemoteChosen(String),
    UpstreamNameTyped(String),
    StopTracking,
    /// Read what the dialog shows, then open it.
    Ask(RefQuestion),
    /// Open the Git flow dialog for the repository as it is now.
    AskFlow,
    Flow(FlowMessage),
    Lfs(LfsMessage),
    Bisect(BisectMessage),
    Read(SessionKey, Result<RefPrompt, DomainError>),
    FetchAll,
    /// Fetch the branch this local branch follows, whatever is checked out.
    FetchBranch(String),
    /// Bring this local branch up to the branch it follows, forwards only, whatever is checked out.
    PullBranch(String),
    NameChanged(String),
    /// The dialog's other field: a tag's message, a remote's address.
    TextChanged(String),
    /// The dialog's one tick box.
    BoxToggled(bool),
    Confirm,
    Cancel,
    /// `Ok` carries what the user should know although it worked.
    Finished(SessionKey, Result<Option<String>, DomainError>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RefAction {
    CreateTag { name: String, commit_id: String, message: String, push_to: Option<String> },
    DeleteTag { name: String, remote: Option<String> },
    PushTag { remote: String, name: String },
    DeleteRemoteBranch { remote: String, branch: String, tip: String, local_too: bool },
    /// Make a deleted branch again at the commit it was at.
    RestoreBranch { name: String, tip: String, upstream: Option<String> },
    AddRemote { name: String, address: String },
    EditRemote { name: String, new_name: String, address: Option<String> },
    RemoveRemote { name: String },
    FetchAll { prune: bool },
    FetchBranch { branch: String },
    /// Forwards only. A worktree that has `branch` checked out gets the files too.
    PullBranch { branch: String },
    /// Add `remote` at `address`, then push `branch` there as `name` and track it.
    PublishNew { remote: String, address: String, branch: String, name: String },
    /// Push `branch` to `remote` as `name` and track it.
    PublishAs { branch: String, remote: String, name: String },
    SetUpstream { branch: String, upstream: String },
    StopTracking { branch: String },
    /// `git gc`, then drop `stale`. `before` is what the store held when it was asked.
    CleanUp { before: StoreSize, stale: Vec<StaleBranch> },
    SetUpFlow(FlowSetup),
    /// Make the branch for `name` where its kind starts, and switch to it.
    StartFlow { setup: FlowSetup, kind: FlowKind, name: String },
    FinishFlow { setup: FlowSetup, finish: FlowFinish },
    LfsSetUp,
    LfsTrack(String),
    LfsUntrack(String),
    /// `waiting` is how many files were pointers when it was asked.
    LfsDownload { waiting: u64 },
    /// Bisect between where the working tree is and `good`.
    BisectStart { good: String },
    BisectMark(BisectMark),
    BisectStop,
}

impl RefAction {
    /// `Ok` carries what the user should know although it worked. No password or token of a
    /// remote's address is in what comes back.
    pub(crate) fn run(&self, repo: &dyn GitRepository) -> Result<Option<String>, DomainError> {
        self.run_plain(repo).map_err(|error| match error {
            DomainError::Unknown(text) => DomainError::Unknown(redact(&text)),
            other => other,
        })
    }

    fn run_plain(&self, repo: &dyn GitRepository) -> Result<Option<String>, DomainError> {
        match self {
            Self::CreateTag { name, commit_id, message, push_to } => {
                repo.create_tag(name, commit_id, message)?;
                if let Some(remote) = push_to {
                    repo.push_tag(remote, name).map_err(|error| {
                        let reason = error_message(&error);
                        DomainError::Unknown(format!("{name} was made here, but not pushed to {remote}.\n{reason}"))
                    })?;
                }
                Ok(None)
            }
            // The remote first: when that fails the tag is still in the list, to try again.
            Self::DeleteTag { name, remote } => {
                let missing = match remote {
                    Some(remote) if !repo.delete_remote_tag(remote, name)? => Some(remote),
                    _ => None,
                };
                repo.delete_tag(name)?;
                Ok(missing.map(|remote| format!("{name} was deleted here. {remote} did not have it.")))
            }
            Self::PushTag { remote, name } => repo.push_tag(remote, name).map(|()| None),
            Self::DeleteRemoteBranch { remote, branch, tip, local_too } => {
                repo.delete_remote_branch(remote, branch, tip)?;
                if *local_too {
                    repo.delete_branch(branch).map_err(|error| {
                        let reason = error_message(&error);
                        DomainError::Unknown(format!("{branch} was deleted on {remote}, but not here.\n{reason}"))
                    })?;
                }
                Ok(None)
            }
            Self::RestoreBranch { name, tip, upstream } => {
                repo.create_branch(name, tip, false)?;
                if let Some(upstream) = upstream {
                    repo.set_upstream(name, upstream).map_err(|error| {
                        let reason = error_message(&error);
                        DomainError::Unknown(format!("{name} is back, but does not follow {upstream}.\n{reason}"))
                    })?;
                }
                Ok(None)
            }
            Self::AddRemote { name, address } => {
                repo.add_remote(name, address)?;
                repo.fetch_remote(name, false).map(|()| None).map_err(|error| {
                    let reason = error_message(&error);
                    DomainError::Unknown(format!("{name} was added, but nothing was fetched from it.\n{reason}"))
                })
            }
            Self::EditRemote { name, new_name, address } => {
                repo.edit_remote(name, new_name, address.as_deref()).map(|()| None)
            }
            Self::RemoveRemote { name } => repo.remove_remote(name).map(|()| None),
            Self::FetchAll { prune } => repo.fetch_all(*prune).map(|()| None),
            Self::FetchBranch { branch } => repo.fetch_branch(branch).map(|()| None),
            // It is not the branch in front, so nothing else on screen says what came of it.
            Self::PullBranch { branch } => repo.pull_branch(branch).map(|gained| {
                Some(match gained {
                    0 => format!("{branch} was already up to date."),
                    1 => format!("{branch} is 1 commit further on."),
                    more => format!("{branch} is {more} commits further on."),
                })
            }),
            // The remote stays when the push fails: the address was the work, and Push then
            // publishes to it.
            Self::PublishNew { remote, address, branch, name } => {
                repo.add_remote(remote, address)?;
                repo.publish_as(branch, remote, name).map(|()| None).map_err(|error| {
                    let reason = error_message(&error);
                    DomainError::Unknown(format!(
                        "{remote} was added, but {branch} was not pushed. Push now reads Publish to {remote}.\n{reason}"
                    ))
                })
            }
            Self::PublishAs { branch, remote, name } => repo.publish_as(branch, remote, name).map(|()| None),
            Self::SetUpstream { branch, upstream } => repo.set_upstream(branch, upstream).map(|()| None),
            Self::StopTracking { branch } => repo.unset_upstream(branch).map(|()| None),
            Self::SetUpFlow(setup) => repo.set_up_flow(setup).map(|()| None),
            Self::BisectStart { good } => {
                repo.bisect_start(BROKEN, good)?;
                Ok(next_note(repo.bisect_state()?.as_ref()))
            }
            Self::BisectMark(mark) => {
                repo.bisect_mark(*mark)?;
                Ok(next_note(repo.bisect_state()?.as_ref()))
            }
            Self::BisectStop => {
                let was = repo.bisect_state()?;
                let kept = repo.bisect_stop()?;
                Ok(Some(bisect_stopped_note(was.as_ref(), &kept)))
            }
            Self::LfsSetUp => repo.lfs_set_up().map(|()| Some(LFS_SET_UP.to_string())),
            Self::LfsTrack(pattern) => repo.lfs_track(pattern).map(|()| Some(tracked_note(pattern))),
            Self::LfsUntrack(pattern) => repo.lfs_untrack(pattern).map(|()| Some(stopped_note(pattern))),
            Self::LfsDownload { waiting } => {
                repo.lfs_download()?;
                Ok(Some(downloaded_note(*waiting, repo.lfs_found()?.waiting)))
            }
            Self::StartFlow { setup, kind, name } => core_domain::start_flow(repo, setup, *kind, name).map(|_| None),
            Self::FinishFlow { setup, finish } => {
                core_domain::finish_flow(repo, setup, finish).map(|()| Some(finished_note(setup, finish)))
            }
            // The objects first: a branch dropped after it keeps its commits out of this gc, and
            // git keeps them two weeks from the next one.
            Self::CleanUp { before, stale } => {
                let after = repo.collect_garbage()?;
                // A first line short enough for the status bar; the rest unfolds under it.
                let mut told = format!(
                    "Cleaned up: {} before, {} now.\nBefore: {}.\nNow: {}.",
                    size_words(before.kib),
                    size_words(after.kib),
                    store_words(*before),
                    store_words(after)
                );
                if !stale.is_empty() {
                    repo.drop_stale_branches(stale).map_err(|error| {
                        let reason = error_message(&error);
                        DomainError::Unknown(format!("{told}\nNo remote branch was dropped.\n{reason}"))
                    })?;
                    let dropped: Vec<String> =
                        stale.iter().map(|branch| format!("{} (was at {})", branch.name, short_hash(&branch.tip))).collect();
                    told.push_str(&format!("\nDropped here: {}.", dropped.join(", ")));
                }
                Ok(Some(told))
            }
        }
    }

    pub(crate) fn activity(&self) -> Action {
        match self {
            Self::CreateTag { name, commit_id, message, push_to } => {
                let at = short_hash(commit_id);
                let create = if message.trim().is_empty() {
                    format!("git tag {name} {at}")
                } else {
                    format!("git tag -a {name} {at}")
                };
                match push_to {
                    None => Action::new("Create tag", format!("{name} at {at}"), create),
                    Some(remote) => Action::new(
                        CREATE_AND_PUSH_TAG,
                        format!("{name} at {at} → {remote}"),
                        format!("{create} && git push {remote} refs/tags/{name}"),
                    ),
                }
            }
            Self::DeleteTag { name, remote: None } => Action::new("Delete tag", name.clone(), format!("git tag -d {name}")),
            Self::DeleteTag { name, remote: Some(remote) } => Action::new(
                DELETE_TAG_EVERYWHERE,
                format!("{name}, {remote}"),
                format!("git push {remote} :refs/tags/{name} && git tag -d {name}"),
            ),
            Self::PushTag { remote, name } => {
                Action::new(PUSH_TAG, format!("{name} → {remote}"), format!("git push {remote} refs/tags/{name}"))
            }
            Self::DeleteRemoteBranch { remote, branch, tip, local_too } => {
                let push = format!("git push --force-with-lease={branch}:{} {remote} :{branch}", short_hash(tip));
                let (detail, command) = if *local_too {
                    (format!("{remote}/{branch}, and {branch} here"), format!("{push} && git branch -d {branch}"))
                } else {
                    (format!("{remote}/{branch}"), push)
                };
                Action::new(DELETE_REMOTE_BRANCH, detail, command)
            }
            Self::RestoreBranch { name, tip, upstream } => {
                let at = short_hash(tip);
                let make = format!("git branch {name} {at}");
                let command = match upstream {
                    Some(upstream) => format!("{make} && git branch --set-upstream-to={upstream} {name}"),
                    None => make,
                };
                Action::new("Restore branch", format!("{name} at {at}"), command)
            }
            Self::AddRemote { name, address } => {
                let address = redact(address);
                Action::new(ADD_REMOTE, format!("{name}, {address}"), format!("git remote add {name} {address} && git fetch {name}"))
            }
            Self::EditRemote { name, new_name, address } => {
                let rename = (new_name != name).then(|| format!("git remote rename {name} {new_name}"));
                let set = address.as_ref().map(|address| format!("git remote set-url {new_name} {}", redact(address)));
                let detail = if new_name == name { name.clone() } else { format!("{name} → {new_name}") };
                Action::new("Edit remote", detail, rename.into_iter().chain(set).collect::<Vec<_>>().join(" && "))
            }
            Self::RemoveRemote { name } => Action::new("Remove remote", name.clone(), format!("git remote remove {name}")),
            Self::FetchAll { prune } => {
                Action::new(FETCH_ALL, "all remotes", if *prune { "git fetch --all --prune" } else { "git fetch --all" })
            }
            // Which remote and branch is git's to say when it runs; the window has only the counts.
            Self::FetchBranch { branch } => {
                Action::new(FETCH_BRANCH, branch.clone(), format!("git fetch <remote> <the branch {branch} follows>"))
            }
            Self::PullBranch { branch } => Action::new(
                PULL_BRANCH,
                branch.clone(),
                format!("git fetch <remote> <the branch {branch} follows>:{branch} (fast-forward only)"),
            ),
            Self::PublishNew { remote, address, branch, name } => Action::new(
                PUBLISH,
                format!("{branch} to {remote}/{name}"),
                format!("git remote add {remote} {} && git push --set-upstream {remote} {branch}:{name}", redact(address)),
            ),
            Self::PublishAs { branch, remote, name } => Action::new(
                PUBLISH,
                format!("{branch} to {remote}/{name}"),
                format!("git push --set-upstream {remote} {branch}:{name}"),
            ),
            Self::SetUpstream { branch, upstream } => Action::new(
                SET_UPSTREAM,
                format!("{branch} tracks {upstream}"),
                format!("git branch --set-upstream-to={upstream} {branch}"),
            ),
            Self::StopTracking { branch } => {
                Action::new(STOP_TRACKING, branch.clone(), format!("git branch --unset-upstream {branch}"))
            }
            Self::BisectStart { good } => Action::new("Start bisect", format!("{good} worked"), format!("git bisect start {BROKEN} {good}")),
            Self::BisectMark(mark) => {
                let word = mark.label().to_lowercase();
                Action::new(format!("Bisect: {word}"), "the commit checked out", format!("git bisect {word}"))
            }
            Self::BisectStop => Action::new("Stop bisect", "back to where it started", "git bisect reset"),
            Self::LfsSetUp => Action::new("Set up Git LFS", "this repository", "git lfs install --local"),
            Self::LfsTrack(pattern) => Action::new("Track with Git LFS", pattern.clone(), format!("git lfs track -- {pattern:?}")),
            Self::LfsUntrack(pattern) => Action::new("Stop tracking with Git LFS", pattern.clone(), format!("git lfs untrack -- {pattern:?}")),
            Self::LfsDownload { waiting } => Action::new("Download LFS files", counted(*waiting, "file", "files"), "git lfs pull"),
            Self::SetUpFlow(setup) => Action::new(
                "Set up Git flow",
                format!("{} and {}", setup.main, setup.develop),
                format!("git config gitflow.branch.master {} && git config gitflow.branch.develop {}", setup.main, setup.develop),
            ),
            Self::StartFlow { setup, kind, name } => {
                let (branch, from) = (setup.branch(*kind, name), setup.starts_from(*kind));
                Action::new(
                    format!("Start {}", kind.label().to_lowercase()),
                    format!("{branch} from {from}"),
                    format!("git switch -c {branch} {from}"),
                )
            }
            Self::FinishFlow { setup, finish } => Action::new(
                format!("Finish {}", finish.kind.label().to_lowercase()),
                finish.branch.clone(),
                finish.steps(setup).iter().map(FlowStep::command).collect::<Vec<_>>().join(" && "),
            ),
            Self::CleanUp { stale, .. } => {
                let drops = stale
                    .iter()
                    // The whole commit id: the Activity log is where a dropped copy is found again.
                    .map(|branch| format!("git update-ref -d refs/remotes/{} {}", branch.name, branch.tip));
                let command = std::iter::once("git gc".to_string()).chain(drops).collect::<Vec<_>>().join(" && ");
                let detail = match stale.len() {
                    0 => "the object store".to_string(),
                    count => format!("the object store, and {}", counted(count as u64, "stale remote branch", "stale remote branches")),
                };
                Action::new(CLEAN_UP, detail, command)
            }
        }
    }
}

impl GitApp {
    pub(crate) fn on_ref_message(&mut self, message: RefMessage) -> Task<Message> {
        match message {
            RefMessage::AskNewTag { commit_id } => {
                let asked = self.ask_ref(RefPrompt::NewTag {
                    commit_id,
                    name: String::new(),
                    message: String::new(),
                    push: false,
                });
                Task::batch([asked, iced::widget::text_input::focus(REF_NAME_ID)])
            }
            RefMessage::AskAddRemote => {
                let asked = self.ask_ref(RefPrompt::AddRemote { name: String::new(), address: String::new() });
                Task::batch([asked, iced::widget::text_input::focus(REF_NAME_ID)])
            }
            RefMessage::Ask(question) => self.read_for(question),
            RefMessage::AskFlow => self.read_for(RefQuestion::Flow(self.flow_here())),
            RefMessage::Flow(message) => self.on_flow_message(message),
            RefMessage::Lfs(message) => self.on_lfs_message(message),
            RefMessage::Bisect(message) => self.on_bisect_message(message),
            RefMessage::Read(key, result) => {
                // The user has gone on to something else.
                if self.active_session().map(|session| session.key()) != Some(key) || self.modal_open() {
                    return Task::none();
                }
                match result {
                    Ok(prompt) => {
                        let asked = self.ask_ref(prompt);
                        // Does nothing in a dialog without the field.
                        Task::batch([asked, iced::widget::text_input::focus(REF_NAME_ID)])
                    }
                    Err(error) => {
                        self.error = Some(redact(&error_message(&error)));
                        Task::none()
                    }
                }
            }
            RefMessage::FetchAll => self.run_ref(RefAction::FetchAll { prune: self.git_here().fetch_prune }),
            RefMessage::FetchBranch(branch) => self.run_ref(RefAction::FetchBranch { branch }),
            RefMessage::PullBranch(branch) => self.run_ref(RefAction::PullBranch { branch }),
            RefMessage::AskPublish => {
                let Some(session) = self.active_session() else {
                    return Task::none();
                };
                // With a remote, Push publishes to it; this is only for the first one.
                if !session.state.remotes.is_empty() {
                    return Task::none();
                }
                let Some(branch) = session.state.branches.iter().find(|branch| branch.is_head && !branch.is_remote) else {
                    self.error = Some(NO_BRANCH_CHECKED_OUT.to_string());
                    return Task::none();
                };
                let prompt = PublishPrompt::new(&session.path, &branch.name);
                let asked = self.ask_ref(RefPrompt::Publish(prompt));
                Task::batch([asked, iced::widget::text_input::focus(REF_NAME_ID)])
            }
            RefMessage::HostChosen(host) => {
                if let Some(RefPrompt::Publish(prompt)) = &mut self.ref_prompt {
                    prompt.host = host;
                    // What was said, and an answer still on its way, were about the other host.
                    prompt.note = None;
                    prompt.creating = false;
                }
                Task::none()
            }
            RefMessage::TransportChosen(transport) => {
                if let Some(RefPrompt::Publish(prompt)) = &mut self.ref_prompt {
                    prompt.transport = transport;
                }
                Task::none()
            }
            RefMessage::PublishTyped(field, typed) => {
                if let Some(RefPrompt::Publish(prompt)) = &mut self.ref_prompt {
                    prompt.type_in(field, typed);
                }
                Task::none()
            }
            RefMessage::CopyHostPage => match &self.ref_prompt {
                Some(RefPrompt::Publish(prompt)) => prompt.page().map_or_else(Task::none, iced::clipboard::write),
                _ => Task::none(),
            },
            RefMessage::VisibilityChosen(visibility) => {
                if let Some(RefPrompt::Publish(prompt)) = &mut self.ref_prompt {
                    prompt.visibility = visibility;
                }
                Task::none()
            }
            RefMessage::CreateHosted => {
                let Some(RefPrompt::Publish(prompt)) = &mut self.ref_prompt else {
                    return Task::none();
                };
                if !prompt.can_create() {
                    return Task::none();
                }
                prompt.creating = true;
                prompt.note = None;
                let (hosts, hosted, visibility) = (Arc::clone(&self.hosts), prompt.hosted(), prompt.visibility);
                // The tool talks to the host: off the UI thread.
                let job = in_background(
                    move || hosts.create(&hosted, visibility).map_err(|error| error_message(&error)),
                    || Err(HOST_INTERRUPTED.to_string()),
                );
                Task::perform(job, |result| Message::Refs(RefMessage::HostedCreated(result)))
            }
            RefMessage::HostedCreated(result) => match &mut self.ref_prompt {
                Some(RefPrompt::Publish(prompt)) if prompt.creating => {
                    if prompt.created(result) {
                        self.open_host_page()
                    } else {
                        Task::none()
                    }
                }
                // The dialog was closed meanwhile: the answer is for nobody.
                _ => Task::none(),
            },
            RefMessage::OpenHostPage => self.open_host_page(),
            RefMessage::HostPageOpened(result) => {
                if let (Err(text), Some(RefPrompt::Publish(prompt))) = (result, &mut self.ref_prompt) {
                    prompt.note = Some(HostNote { text, failed: true });
                }
                Task::none()
            }
            RefMessage::UpstreamRemoteChosen(remote) => {
                if let Some(RefPrompt::Upstream(prompt)) = &mut self.ref_prompt {
                    prompt.remote = remote;
                }
                Task::none()
            }
            RefMessage::UpstreamNameTyped(name) => {
                if let Some(RefPrompt::Upstream(prompt)) = &mut self.ref_prompt {
                    prompt.name = name;
                }
                Task::none()
            }
            RefMessage::StopTracking => match self.ref_prompt.clone() {
                Some(RefPrompt::Upstream(prompt)) if prompt.tracks() => {
                    self.run_ref(RefAction::StopTracking { branch: prompt.branch })
                }
                _ => Task::none(),
            },
            RefMessage::AskDeleteTag { name } => self.ask_ref(RefPrompt::DeleteTag { name, everywhere: false }),
            RefMessage::PushTag { remote, name } => self.run_ref(RefAction::PushTag { remote, name }),
            RefMessage::NameChanged(typed) => {
                if let Some(
                    RefPrompt::NewTag { name, .. } | RefPrompt::AddRemote { name, .. } | RefPrompt::EditRemote { name, .. },
                ) = &mut self.ref_prompt
                {
                    *name = typed;
                }
                Task::none()
            }
            RefMessage::TextChanged(typed) => {
                if let Some(
                    RefPrompt::NewTag { message: text, .. }
                    | RefPrompt::AddRemote { address: text, .. }
                    | RefPrompt::EditRemote { address: text, .. },
                ) = &mut self.ref_prompt
                {
                    *text = typed;
                }
                Task::none()
            }
            RefMessage::BoxToggled(on) => {
                if let Some(
                    RefPrompt::NewTag { push: ticked, .. }
                    | RefPrompt::DeleteTag { everywhere: ticked, .. }
                    | RefPrompt::DeleteRemoteBranch { local_too: ticked, .. }
                    | RefPrompt::Upstream(UpstreamPrompt { push: ticked, .. }),
                ) = &mut self.ref_prompt
                {
                    *ticked = on;
                }
                // Only what the dialog lists can be asked for.
                if let Some(RefPrompt::CleanUp { found, drop_stale }) = &mut self.ref_prompt {
                    *drop_stale = on && found.stale.as_ref().is_ok_and(|stale| !stale.is_empty());
                }
                Task::none()
            }
            RefMessage::Confirm => self.confirm_ref(),
            RefMessage::Cancel => {
                self.ref_prompt = None;
                Task::none()
            }
            RefMessage::Finished(key, result) => {
                let told = match result {
                    Ok(note) => note,
                    Err(error) => Some(error_message(&error)),
                };
                let Some(session) = self.session_mut_for(&key) else {
                    return self.land_parked(&key, told).unwrap_or_else(Task::none);
                };
                session.state.loading = false;
                // Read again after a failure too: half of it may have been done.
                let reload = self.begin_refresh_for(&key, true);
                self.error = told;
                reload
            }
        }
    }

    pub(crate) fn read_for(&mut self, question: RefQuestion) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        let repo = session.adapter.clone();
        let key = session.key();
        let job = in_background(
            move || question.read(repo.as_ref()),
            || Err(DomainError::Unknown("the git action was interrupted".to_string())),
        );
        Task::perform(job, move |result| Message::Refs(RefMessage::Read(key.clone(), result)))
    }

    fn ask_ref(&mut self, prompt: RefPrompt) -> Task<Message> {
        if self.active_session().is_none_or(|session| session.state.loading) {
            self.error = Some(WAIT_FOR_GIT.to_string());
            return Task::none();
        }
        self.close_prompts();
        self.ref_prompt = Some(prompt);
        Task::none()
    }

    fn confirm_ref(&mut self) -> Task<Message> {
        let Some(prompt) = self.ref_prompt.clone() else {
            return Task::none();
        };
        if !self.ref_prompt_ready() {
            return Task::none();
        }
        let remote = self.publish_box_remote().map(str::to_string);
        match prompt {
            RefPrompt::NewTag { commit_id, name, message, push } => {
                let name = name.trim().to_string();
                self.run_ref(RefAction::CreateTag { name, commit_id, message, push_to: remote.filter(|_| push) })
            }
            RefPrompt::DeleteTag { name, everywhere } => {
                if !self.has_tag(&name) {
                    self.ref_prompt = None;
                    self.error = Some("That tag is no longer there.".to_string());
                    return Task::none();
                }
                self.run_ref(RefAction::DeleteTag { name, remote: remote.filter(|_| everywhere) })
            }
            RefPrompt::DeleteBranch { found, .. } => self.run_branch_removal(found),
            RefPrompt::DeleteRemoteBranch { found, local_too } => self.run_ref(RefAction::DeleteRemoteBranch {
                local_too: local_too && found.local_can_go,
                remote: found.remote,
                branch: found.branch,
                tip: found.tip,
            }),
            RefPrompt::AddRemote { name, address } => {
                self.run_ref(RefAction::AddRemote { name: name.trim().to_string(), address: address.trim().to_string() })
            }
            RefPrompt::EditRemote { was, name, address } => {
                let address = Some(address.trim().to_string()).filter(|address| *address != redact(&was.address));
                self.run_ref(RefAction::EditRemote { name: was.name, new_name: name.trim().to_string(), address })
            }
            RefPrompt::RemoveRemote(was) => self.run_ref(RefAction::RemoveRemote { name: was.name }),
            RefPrompt::CleanUp { found, drop_stale } => {
                let stale = found.stale.ok().filter(|_| drop_stale).unwrap_or_default();
                self.run_ref(RefAction::CleanUp { before: found.size, stale })
            }
            RefPrompt::Lfs(prompt) => self.run_ref(RefAction::LfsTrack(prompt.pattern.trim().to_string())),
            RefPrompt::Bisect(prompt) => self.run_ref(RefAction::BisectStart { good: prompt.good.trim().to_string() }),
            RefPrompt::Flow(FlowPrompt::SetUp(setup)) => self.run_ref(RefAction::SetUpFlow(trimmed(&setup))),
            RefPrompt::Flow(FlowPrompt::Use(used)) => {
                self.run_ref(RefAction::StartFlow { setup: used.setup, kind: used.kind, name: used.name.trim().to_string() })
            }
            RefPrompt::Publish(prompt) => {
                let Some(address) = prompt.built_address() else {
                    return Task::none();
                };
                self.run_ref(RefAction::PublishNew {
                    remote: prompt.remote.trim().to_string(),
                    address,
                    branch: prompt.branch,
                    name: prompt.name.trim().to_string(),
                })
            }
            RefPrompt::Upstream(prompt) => {
                let name = prompt.name.trim().to_string();
                if prompt.pushes(self.has_remote_branch(&prompt.upstream())) {
                    self.run_ref(RefAction::PublishAs { branch: prompt.branch, remote: prompt.remote, name })
                } else {
                    self.run_ref(RefAction::SetUpstream { upstream: prompt.upstream(), branch: prompt.branch })
                }
            }
        }
    }

    /// Whether the last fetch saw `name`, such as `origin/main`, on its remote.
    pub(crate) fn has_remote_branch(&self, name: &str) -> bool {
        self.active_session().is_some_and(|session| {
            session.state.branches.iter().any(|branch| crate::palette::is_upstream_candidate(branch) && branch.name == name)
        })
    }

    /// Open the host's new-repository page of the Publish dialog in the browser.
    fn open_host_page(&mut self) -> Task<Message> {
        let Some(page) = (match &self.ref_prompt {
            Some(RefPrompt::Publish(prompt)) => prompt.page(),
            _ => None,
        }) else {
            return Task::none();
        };
        let hosts = Arc::clone(&self.hosts);
        let job = in_background(
            move || hosts.open_page(&page).map_err(|error| error_message(&error)),
            || Err(HOST_INTERRUPTED.to_string()),
        );
        Task::perform(job, |result| Message::Refs(RefMessage::HostPageOpened(result)))
    }

    fn run_ref(&mut self, action: RefAction) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        if session.state.loading {
            self.error = Some(WAIT_FOR_GIT.to_string());
            return Task::none();
        }
        let repo = session.adapter.clone();
        let key = session.key();
        self.close_prompts();
        self.session_mut().state.loading = true;
        self.error = None;
        self.begin_activity(&key.path, action.activity());
        let job = in_background(
            move || action.run(repo.as_ref()),
            || Err(DomainError::Unknown("the git action was interrupted".to_string())),
        );
        Task::perform(job, move |result| Message::Refs(RefMessage::Finished(key.clone(), result)))
    }

    /// What the Git flow dialog checks against: the active repository as it was last read.
    pub(crate) fn flow_here(&self) -> FlowHere {
        let Some(session) = self.active_session() else {
            return FlowHere::default();
        };
        let state = &session.state;
        let local = || state.branches.iter().filter(|branch| !branch.is_remote);
        FlowHere {
            branches: local().map(|branch| branch.name.clone()).collect(),
            tags: state.tags.iter().map(|tag| tag.name.clone()).collect(),
            current: local().find(|branch| branch.is_head).map(|branch| branch.name.clone()),
            dirty: state.current_status.as_ref().is_some_and(|status| {
                status.operation.is_some()
                    || !(status.staged_files.is_empty() && status.unstaged_files.is_empty() && status.conflicted_files.is_empty())
            }),
        }
    }

    /// Why the open Git flow dialog's Finish cannot run now.
    pub(crate) fn flow_finish_fault(&self) -> Option<String> {
        match &self.ref_prompt {
            Some(RefPrompt::Flow(prompt)) => prompt.finish_fault(&self.flow_here()),
            _ => None,
        }
    }

    fn on_flow_message(&mut self, message: FlowMessage) -> Task<Message> {
        let finish_fault = self.flow_finish_fault();
        let Some(RefPrompt::Flow(prompt)) = &mut self.ref_prompt else {
            return Task::none();
        };
        match (message, prompt) {
            (FlowMessage::Typed(field, typed), prompt) => prompt.type_in(field, typed),
            (FlowMessage::KindChosen(kind), FlowPrompt::Use(used)) => used.kind = kind,
            (FlowMessage::DeleteToggled(on), FlowPrompt::Use(used)) => {
                if let Some(finish) = &mut used.finish {
                    finish.delete = on;
                }
            }
            (FlowMessage::Finish, FlowPrompt::Use(used)) => {
                if let (Some(finish), None) = (used.finish.clone(), finish_fault) {
                    let setup = used.setup.clone();
                    return self.run_ref(RefAction::FinishFlow { setup, finish });
                }
            }
            (_, FlowPrompt::SetUp(_)) => {}
        }
        Task::none()
    }

    fn on_bisect_message(&mut self, message: BisectMessage) -> Task<Message> {
        let Some(RefPrompt::Bisect(prompt)) = &mut self.ref_prompt else {
            return Task::none();
        };
        let found = prompt.run.as_ref().and_then(|run| run.first_bad.clone());
        let action = match (message, &prompt.run) {
            (BisectMessage::Typed(typed), _) => {
                prompt.good = typed;
                return Task::none();
            }
            (BisectMessage::CopyFound, _) => return found.map_or_else(Task::none, |found| iced::clipboard::write(found.id)),
            // Once the answer is there, another mark would spoil it.
            (BisectMessage::Mark(mark), Some(_)) if found.is_none() => RefAction::BisectMark(mark),
            (BisectMessage::Stop, Some(_)) => RefAction::BisectStop,
            _ => return Task::none(),
        };
        self.run_ref(action)
    }

    fn on_lfs_message(&mut self, message: LfsMessage) -> Task<Message> {
        let Some(RefPrompt::Lfs(prompt)) = &mut self.ref_prompt else {
            return Task::none();
        };
        // Nothing is asked of git-lfs where it is not installed.
        let action = match message {
            LfsMessage::Typed(typed) => {
                prompt.pattern = typed;
                return Task::none();
            }
            _ if !prompt.installed() => return Task::none(),
            LfsMessage::SetUp => RefAction::LfsSetUp,
            // Only what the dialog lists can be stopped.
            LfsMessage::Stop(pattern) => {
                if !prompt.found.patterns.iter().any(|known| known.at_the_top() && known.pattern == pattern) {
                    return Task::none();
                }
                RefAction::LfsUntrack(pattern)
            }
            LfsMessage::Download => RefAction::LfsDownload { waiting: prompt.found.waiting },
        };
        self.run_ref(action)
    }

    fn has_tag(&self, name: &str) -> bool {
        self.active_session().is_some_and(|session| session.state.tags.iter().any(|tag| tag.name == name))
    }

    fn has_remote(&self, name: &str) -> bool {
        self.active_session().is_some_and(|session| session.state.remotes.iter().any(|remote| remote == name))
    }

    /// Why the dialog will not take what is typed in it.
    pub(crate) fn ref_prompt_fault(&self) -> Option<String> {
        let taken = |what: &str, name: &str| Some(format!("There is already a {what} named {name}."));
        match self.ref_prompt.as_ref()? {
            RefPrompt::NewTag { name, .. } if self.has_tag(name.trim()) => taken("tag", name.trim()),
            RefPrompt::AddRemote { name, .. } if self.has_remote(name.trim()) => taken("remote", name.trim()),
            RefPrompt::Publish(prompt) => prompt.fault(),
            RefPrompt::Upstream(prompt) => prompt.fault(),
            RefPrompt::Flow(prompt) => prompt.fault(&self.flow_here()),
            RefPrompt::Lfs(prompt) => prompt.fault(),
            RefPrompt::Bisect(prompt) => prompt.fault(self.flow_here().dirty),
            RefPrompt::EditRemote { was, name, .. } if name.trim() != was.name && self.has_remote(name.trim()) => {
                taken("remote", name.trim())
            }
            RefPrompt::EditRemote { was, address, .. }
                if address.contains(HIDDEN_PART) && address.trim() != redact(&was.address) =>
            {
                Some("Type the whole address: its hidden part is not kept in a new one.".to_string())
            }
            _ => None,
        }
    }

    /// Whether the dialog's main button does anything.
    pub(crate) fn ref_prompt_ready(&self) -> bool {
        let filled = |text: &str| !text.trim().is_empty();
        let complete = match &self.ref_prompt {
            None => false,
            Some(RefPrompt::NewTag { name, .. }) => filled(name),
            Some(RefPrompt::AddRemote { name, address }) => filled(name) && filled(address),
            Some(RefPrompt::EditRemote { was, name, address }) => {
                let changed = name.trim() != was.name || address.trim() != redact(&was.address);
                filled(name) && filled(address) && changed
            }
            Some(
                RefPrompt::DeleteTag { .. }
                | RefPrompt::DeleteBranch { .. }
                | RefPrompt::DeleteRemoteBranch { .. }
                | RefPrompt::RemoveRemote(_)
                | RefPrompt::CleanUp { .. },
            ) => true,
            Some(RefPrompt::Publish(prompt)) => prompt.ready(),
            Some(RefPrompt::Flow(prompt)) => prompt.ready(&self.flow_here()),
            Some(RefPrompt::Lfs(prompt)) => prompt.ready(),
            Some(RefPrompt::Bisect(prompt)) => prompt.ready(),
            Some(RefPrompt::Upstream(prompt)) => prompt.ready(self.has_remote_branch(&prompt.upstream())),
        };
        complete && self.ref_prompt_fault().is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_menu::ContextActionKind;
    use core_domain::{ActivityOutcome, Tag};
    use std::sync::Arc;
    use test_support::FakeGitRepository;

    const HEAD: &str = "1111111111111111111111111111111111111111";

    fn create(push_to: Option<&str>) -> RefAction {
        RefAction::CreateTag {
            name: "v1".into(),
            commit_id: HEAD.into(),
            message: "First".into(),
            push_to: push_to.map(str::to_string),
        }
    }

    fn delete(remote: Option<&str>) -> RefAction {
        RefAction::DeleteTag { name: "v1".into(), remote: remote.map(str::to_string) }
    }

    fn calls(repo: &FakeGitRepository) -> Vec<String> {
        repo.ref_calls.lock().expect("calls").clone()
    }

    fn failing(method: &'static str) -> FakeGitRepository {
        FakeGitRepository { ref_failures: vec![method], ..FakeGitRepository::ok() }
    }

    #[test]
    fn a_tag_is_made_and_then_pushed_when_asked() {
        let repo = FakeGitRepository::ok();
        assert_eq!(create(None).run(&repo), Ok(None));
        assert_eq!(create(Some("origin")).run(&repo), Ok(None));
        let made = format!("create_tag v1 {HEAD} First");
        assert_eq!(calls(&repo), [made.clone(), made, "push_tag origin v1".to_string()]);
    }

    #[test]
    fn a_failed_push_says_that_the_tag_is_here_all_the_same() {
        let error = create(Some("origin")).run(&failing("push_tag")).expect_err("not pushed");
        assert_eq!(error_message(&error), "v1 was made here, but not pushed to origin.\npush_tag refused");
    }

    #[test]
    fn a_tag_goes_on_the_remote_first_so_that_a_failure_leaves_it_to_try_again() {
        let repo = FakeGitRepository::ok();
        assert_eq!(delete(Some("origin")).run(&repo), Ok(None));
        assert_eq!(calls(&repo), ["delete_remote_tag origin v1", "delete_tag v1"]);

        let offline = failing("delete_remote_tag");
        delete(Some("origin")).run(&offline).expect_err("nothing deleted");
        assert_eq!(calls(&offline), ["delete_remote_tag origin v1"]);
    }

    #[test]
    fn a_remote_without_the_tag_is_told_and_is_no_failure() {
        let repo = FakeGitRepository { remote_has_tag: false, ..FakeGitRepository::ok() };
        assert_eq!(delete(Some("origin")).run(&repo), Ok(Some("v1 was deleted here. origin did not have it.".to_string())));
        assert_eq!(calls(&repo), ["delete_remote_tag origin v1", "delete_tag v1"]);
    }

    fn app() -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let state = &mut app.session_mut().state;
        state.remotes = vec!["origin".to_string()];
        state.tags = vec![Tag { name: "v0".into(), commit_id: HEAD.into() }];
        app
    }

    fn send(app: &mut GitApp, message: RefMessage) {
        let _ = app.update(Message::Refs(message));
    }

    fn running(app: &GitApp) -> (String, String) {
        let record = &app.activity.running().expect("something runs").record;
        (record.title.clone(), record.command.clone())
    }

    #[test]
    fn a_new_tag_needs_a_name_that_is_free() {
        let mut app = app();
        let _ = app.update(Message::ContextMenuAction(ContextActionKind::NewTag { commit_id: HEAD.into() }));
        assert!(app.modal_open());
        send(&mut app, RefMessage::Confirm);
        assert!(app.activity.running().is_none(), "no name yet");

        send(&mut app, RefMessage::NameChanged("v0".into()));
        assert_eq!(app.ref_prompt_fault().as_deref(), Some("There is already a tag named v0."));
        send(&mut app, RefMessage::Confirm);
        assert!(app.activity.running().is_none(), "taken");

        send(&mut app, RefMessage::NameChanged(" v1 ".into()));
        assert_eq!(app.ref_prompt_fault(), None);
        send(&mut app, RefMessage::Confirm);
        assert_eq!(running(&app), ("Create tag".into(), "git tag v1 1111111".into()));
        assert!(app.ref_prompt.is_none());
        assert_eq!(app.cancellable(), None, "nothing is asked of a server");
    }

    #[test]
    fn a_new_tag_is_pushed_only_when_the_box_is_ticked() {
        let mut app = app();
        send(&mut app, RefMessage::AskNewTag { commit_id: HEAD.into() });
        send(&mut app, RefMessage::NameChanged("v1".into()));
        send(&mut app, RefMessage::TextChanged("First".into()));
        send(&mut app, RefMessage::BoxToggled(true));
        send(&mut app, RefMessage::Confirm);
        assert_eq!(
            running(&app),
            ("Create and push tag".into(), "git tag -a v1 1111111 && git push origin refs/tags/v1".into())
        );
        assert_eq!(app.cancellable(), Some("Create and push tag"));
    }

    #[test]
    fn deleting_a_tag_asks_and_leaves_the_remote_alone_unless_ticked() {
        let mut here = app();
        let _ = here.update(Message::ContextMenuAction(ContextActionKind::DeleteTag { name: "v0".into() }));
        assert_eq!(here.ref_prompt, Some(RefPrompt::DeleteTag { name: "v0".into(), everywhere: false }));
        send(&mut here, RefMessage::Confirm);
        assert_eq!(running(&here), ("Delete tag".into(), "git tag -d v0".into()));

        let mut both = app();
        send(&mut both, RefMessage::AskDeleteTag { name: "v0".into() });
        send(&mut both, RefMessage::BoxToggled(true));
        send(&mut both, RefMessage::Confirm);
        assert_eq!(
            running(&both),
            ("Delete tag here and on the remote".into(), "git push origin :refs/tags/v0 && git tag -d v0".into())
        );
        assert!(both.cancellable().is_some());

        let mut gone = app();
        send(&mut gone, RefMessage::AskDeleteTag { name: "v0".into() });
        gone.session_mut().state.tags.clear();
        send(&mut gone, RefMessage::Confirm);
        assert!(gone.activity.running().is_none() && gone.ref_prompt.is_none());
        assert_eq!(gone.error.as_deref(), Some("That tag is no longer there."));
    }

    #[test]
    fn a_tag_is_pushed_from_its_menu_and_can_be_cancelled() {
        let mut app = app();
        let push = ContextActionKind::PushTag { remote: "origin".into(), name: "v0".into() };
        let _ = app.update(Message::ContextMenuAction(push));
        assert_eq!(running(&app), ("Push tag".into(), "git push origin refs/tags/v0".into()));
        assert_eq!(app.cancellable(), Some("Push tag"));
    }

    #[test]
    fn a_branch_that_is_not_checked_out_is_fetched_or_pulled_by_name() {
        let mut app = app();
        send(&mut app, RefMessage::FetchBranch("feature".into()));
        assert_eq!(running(&app), ("Fetch branch".into(), "git fetch <remote> <the branch feature follows>".into()));
        assert_eq!(app.cancellable(), Some("Fetch branch"));

        let mut app = self::app();
        send(&mut app, RefMessage::PullBranch("feature".into()));
        assert_eq!(
            running(&app),
            ("Pull branch".into(), "git fetch <remote> <the branch feature follows>:feature (fast-forward only)".into())
        );
        assert_eq!(app.cancellable(), Some("Pull branch"));

        let repo = FakeGitRepository::ok();
        assert_eq!(RefAction::FetchBranch { branch: "feature".into() }.run(&repo), Ok(None));
        let pull = RefAction::PullBranch { branch: "feature".into() };
        assert_eq!(pull.run(&repo), Ok(Some("feature was already up to date.".to_string())));
        assert_eq!(calls(&repo), ["fetch_branch feature", "pull_branch feature"]);
        for (pulled, said) in [(1, "feature is 1 commit further on."), (69, "feature is 69 commits further on.")] {
            let repo = FakeGitRepository { pulled, ..FakeGitRepository::ok() };
            assert_eq!(pull.run(&repo), Ok(Some(said.to_string())));
        }
        pull.run(&failing("pull_branch")).expect_err("refused");
    }

    #[test]
    fn the_lists_are_read_again_whatever_came_of_it() {
        for (result, shown, outcome) in [
            (Ok(None), None, ActivityOutcome::Succeeded),
            (Ok(Some("a note".to_string())), Some("a note"), ActivityOutcome::Succeeded),
            (
                Err(DomainError::Unknown("half done".into())),
                Some("half done"),
                ActivityOutcome::Failed("half done".into()),
            ),
        ] {
            let mut app = app();
            send(&mut app, RefMessage::PushTag { remote: "origin".into(), name: "v0".into() });
            let before = app.session_mut().load_generation;
            let key = app.active_key();
            send(&mut app, RefMessage::Finished(key, result));
            assert_eq!(app.error.as_deref(), shown);
            assert_ne!(app.session_mut().load_generation, before, "read again");
            assert_eq!(app.activity.recent_result().expect("logged").record.outcome, outcome);
        }
    }

    // ── Branches on a remote, and remotes ─────────────────────────────────────

    const SECRET: &str = "https://bob:hunter2@example.com/a.git";

    fn found(local_can_go: bool) -> RemoteBranchDeletion {
        RemoteBranchDeletion {
            remote: "origin".into(),
            branch: "feature/x".into(),
            tip: HEAD.into(),
            local_can_go,
            ..RemoteBranchDeletion::default()
        }
    }

    fn origin() -> RemoteInfo {
        RemoteInfo { name: "origin".into(), address: SECRET.into(), ..RemoteInfo::default() }
    }

    fn open(app: &mut GitApp, question: RefQuestion, repo: &FakeGitRepository) {
        let key = app.active_key();
        send(app, RefMessage::Read(key, question.read(repo)));
    }

    #[test]
    fn deleting_on_the_remote_keeps_the_local_branch_unless_ticked() {
        for (can_go, ticked, command) in [
            (true, false, "git push --force-with-lease=feature/x:1111111 origin :feature/x"),
            (true, true, "git push --force-with-lease=feature/x:1111111 origin :feature/x && git branch -d feature/x"),
            (false, true, "git push --force-with-lease=feature/x:1111111 origin :feature/x"),
        ] {
            let mut app = app();
            let repo = FakeGitRepository { remote_branch_deletion: found(can_go), ..FakeGitRepository::ok() };
            open(&mut app, RefQuestion::DeleteRemoteBranch("origin/feature/x".into()), &repo);
            assert_eq!(app.ref_prompt, Some(RefPrompt::DeleteRemoteBranch { found: found(can_go), local_too: false }));
            send(&mut app, RefMessage::BoxToggled(ticked));
            send(&mut app, RefMessage::Confirm);
            assert_eq!(running(&app), ("Delete branch on the remote".into(), command.into()));
            assert!(app.cancellable().is_some());
        }
    }

    // ── Bisect ────────────────────────────────────────────────────────────────

    fn bisecting(first_bad: Option<&str>) -> FakeGitRepository {
        let commit = |id: &str, subject: &str| core_domain::BisectCommit { id: id.repeat(40), subject: subject.into() };
        FakeGitRepository {
            bisect: Some(core_domain::BisectRun {
                started_on: "main".into(),
                testing: commit("a", "add the cache"),
                steps_left: Some(2),
                marked: vec![(BisectMark::Bad, commit("c", "tip")), (BisectMark::Good, commit("d", "root"))],
                first_bad: first_bad.map(|id| commit(id, "drop the lock")),
            }),
            ..FakeGitRepository::ok()
        }
    }

    fn ask_bisect(app: &mut GitApp, repo: &FakeGitRepository, good: &str) {
        open(app, RefQuestion::Bisect { good: good.into() }, repo);
    }

    fn bisect(message: BisectMessage) -> RefMessage {
        RefMessage::Bisect(message)
    }

    #[test]
    fn bisect_starts_from_here_against_the_commit_typed_and_not_over_changes() {
        let mut app = app();
        ask_bisect(&mut app, &FakeGitRepository::ok(), "");
        send(&mut app, RefMessage::Confirm);
        assert!(app.activity.running().is_none(), "no commit that worked is named");
        send(&mut app, bisect(BisectMessage::Typed(" v0 ".into())));
        for message in [BisectMessage::Mark(BisectMark::Good), BisectMessage::Stop, BisectMessage::CopyFound] {
            send(&mut app, bisect(message));
            assert!(app.activity.running().is_none(), "there is no bisect to mark or stop");
        }
        send(&mut app, RefMessage::Confirm);
        assert_eq!(running(&app), ("Start bisect".into(), "git bisect start HEAD v0".into()));

        let mut dirty = flow_app("main");
        let mut status = FakeGitRepository::ok().status().expect("status");
        status.unstaged_files = vec!["a.txt".into()];
        dirty.session_mut().state.current_status = Some(status);
        ask_bisect(&mut dirty, &FakeGitRepository::ok(), "v0");
        assert_eq!(dirty.ref_prompt_fault().as_deref(), Some(crate::bisect::CHANGES_FIRST));
        send(&mut dirty, RefMessage::Confirm);
        assert!(dirty.activity.running().is_none());
    }

    #[test]
    fn a_bisect_under_way_is_marked_or_stopped_and_a_found_one_only_stopped() {
        for (message, title, command) in [
            (BisectMessage::Mark(BisectMark::Good), "Bisect: good", "git bisect good"),
            (BisectMessage::Mark(BisectMark::Skip), "Bisect: skip", "git bisect skip"),
            (BisectMessage::Stop, "Stop bisect", "git bisect reset"),
        ] {
            let mut app = app();
            ask_bisect(&mut app, &bisecting(None), "");
            send(&mut app, RefMessage::Confirm);
            assert!(app.activity.running().is_none(), "a second bisect is not started over the first");
            send(&mut app, bisect(message));
            assert_eq!(running(&app), (title.into(), command.into()));
        }
        let mut app = app();
        ask_bisect(&mut app, &bisecting(Some("b")), "");
        send(&mut app, bisect(BisectMessage::Mark(BisectMark::Bad)));
        assert!(app.activity.running().is_none(), "the answer is not spoiled");
        send(&mut app, bisect(BisectMessage::Stop));
        assert_eq!(running(&app).0, "Stop bisect");
    }

    #[test]
    fn bisect_says_afterwards_what_to_test_and_where_the_log_is() {
        let repo = bisecting(Some("b"));
        let told = |action: RefAction| action.run(&repo).expect("runs").expect("says what it did");
        assert!(told(RefAction::BisectMark(BisectMark::Bad)).starts_with("First bad commit: bbbbbbb."));
        let stopped = told(RefAction::BisectStop);
        assert!(stopped.starts_with("Bisect stopped. You are back on main.\nIts log is kept in .git/gitcthulhu-bisect.log"), "{stopped}");
        assert!(stopped.contains(&"b".repeat(40)), "{stopped}");
        assert!(told(RefAction::BisectStart { good: "v0".into() }).starts_with("First bad commit"), "the fake is already at its answer");
        let calls = repo.ref_calls.lock().expect("calls").clone();
        assert_eq!(calls, ["bisect_mark Bad", "bisect_stop", "bisect_start HEAD v0"]);
    }

    // ── Git LFS ───────────────────────────────────────────────────────────────

    fn lfs_repo(waiting: u64) -> FakeGitRepository {
        let top = |pattern: &str, source: &str| core_domain::LfsPattern { pattern: pattern.into(), source: source.into() };
        FakeGitRepository {
            lfs_found: core_domain::LfsFound {
                version: Some("3.8.1".into()),
                set_up: false,
                patterns: vec![top("*.psd", ".gitattributes"), top("art/*.bin", "art/.gitattributes")],
                files: 3,
                bytes: 4096,
                waiting,
            },
            ..FakeGitRepository::ok()
        }
    }

    fn lfs(message: LfsMessage) -> RefMessage {
        RefMessage::Lfs(message)
    }

    #[test]
    fn each_git_lfs_button_runs_the_one_command_it_names() {
        let typed: fn(&mut GitApp) = |app| {
            send(app, lfs(LfsMessage::Typed(" *.zip ".into())));
            send(app, RefMessage::Confirm);
        };
        type Press = fn(&mut GitApp);
        let cases: [(&str, &str, Press); 4] = [
            ("Set up Git LFS", "git lfs install --local", |app| send(app, lfs(LfsMessage::SetUp))),
            ("Track with Git LFS", "git lfs track -- \"*.zip\"", typed),
            ("Stop tracking with Git LFS", "git lfs untrack -- \"*.psd\"", |app| send(app, lfs(LfsMessage::Stop("*.psd".into())))),
            ("Download LFS files", "git lfs pull", |app| send(app, lfs(LfsMessage::Download))),
        ];
        for (title, command, press) in cases {
            let mut app = app();
            open(&mut app, RefQuestion::Lfs, &lfs_repo(2));
            assert!(matches!(app.ref_prompt, Some(RefPrompt::Lfs(_))));
            press(&mut app);
            assert_eq!(running(&app), (title.into(), command.into()));
        }
    }

    #[test]
    fn git_lfs_stops_only_a_pattern_the_top_file_names_and_tracks_only_a_new_one() {
        let mut app = app();
        open(&mut app, RefQuestion::Lfs, &lfs_repo(0));
        for pattern in ["art/*.bin", "*.zip"] {
            send(&mut app, lfs(LfsMessage::Stop(pattern.into())));
            assert!(app.activity.running().is_none(), "{pattern} is not the top file's to stop");
        }
        send(&mut app, lfs(LfsMessage::Typed("*.psd".into())));
        assert_eq!(app.ref_prompt_fault().as_deref(), Some("*.psd is already tracked."));
        send(&mut app, RefMessage::Confirm);
        assert!(app.activity.running().is_none());
    }

    #[test]
    fn without_git_lfs_the_dialog_opens_and_runs_nothing() {
        let mut app = app();
        open(&mut app, RefQuestion::Lfs, &FakeGitRepository::ok());
        for message in [LfsMessage::SetUp, LfsMessage::Download, LfsMessage::Typed("*.zip".into())] {
            send(&mut app, lfs(message));
        }
        send(&mut app, RefMessage::Confirm);
        assert!(app.activity.running().is_none());
        assert!(app.modal_open(), "it stays to say git-lfs is missing");
    }

    #[test]
    fn git_lfs_says_afterwards_what_was_done_and_what_still_waits() {
        let repo = lfs_repo(2);
        let told = |action: RefAction| action.run(&repo).expect("runs").expect("says what it did");
        assert_eq!(told(RefAction::LfsDownload { waiting: 5 }), "Downloaded 3 LFS files. 2 are still waiting.");
        assert!(told(RefAction::LfsTrack("*.zip".into())).starts_with("Tracking *.zip with Git LFS.\n.gitattributes is in the changes list"));
        assert!(told(RefAction::LfsUntrack("*.psd".into())).contains("Files already in LFS stay there."));
        assert_eq!(told(RefAction::LfsSetUp), LFS_SET_UP);
        let calls = repo.ref_calls.lock().expect("calls").clone();
        assert_eq!(calls, ["lfs_download", "lfs_track *.zip", "lfs_untrack *.psd", "lfs_set_up"]);
    }

    // ── Git flow ──────────────────────────────────────────────────────────────

    fn branch(name: &str, is_head: bool) -> core_domain::Branch {
        core_domain::Branch { name: name.into(), is_remote: false, is_head, tip: HEAD.into(), ahead: 0, behind: 0 }
    }

    /// The window with `main`, `develop` and `on` as local branches, `on` checked out.
    fn flow_app(on: &str) -> GitApp {
        let mut app = app();
        let mut names = vec!["main", "develop"];
        if !names.contains(&on) {
            names.push(on);
        }
        app.session_mut().state.branches = names.into_iter().map(|name| branch(name, name == on)).collect();
        app
    }

    fn set_up_repo() -> FakeGitRepository {
        FakeGitRepository { flow_setup: Some(FlowSetup { tag: "v".into(), ..FlowSetup::default() }), ..FakeGitRepository::ok() }
    }

    fn ask_flow(app: &mut GitApp, repo: &FakeGitRepository) {
        let here = app.flow_here();
        open(app, RefQuestion::Flow(here), repo);
    }

    fn flow(message: FlowMessage) -> RefMessage {
        RefMessage::Flow(message)
    }

    #[test]
    fn a_repository_without_git_flow_is_set_up_with_the_names_typed() {
        let mut app = flow_app("main");
        let repo = FakeGitRepository::ok();
        ask_flow(&mut app, &repo);
        assert_eq!(app.ref_prompt, Some(RefPrompt::Flow(FlowPrompt::SetUp(FlowSetup::default()))));
        send(&mut app, flow(FlowMessage::Typed(crate::gitflow::FlowField::Tag, " v ".into())));
        assert_eq!(app.ref_prompt_fault().as_deref(), Some("A branch or tag name cannot hold a space."));
        send(&mut app, RefMessage::Confirm);
        assert!(app.ref_prompt.is_some(), "not run with a fault");
        send(&mut app, flow(FlowMessage::Typed(crate::gitflow::FlowField::Tag, "v".into())));
        send(&mut app, RefMessage::Confirm);
        assert_eq!(
            running(&app),
            ("Set up Git flow".into(), "git config gitflow.branch.master main && git config gitflow.branch.develop develop".into())
        );
        let wanted = FlowSetup { tag: "v".into(), ..FlowSetup::default() };
        RefAction::SetUpFlow(wanted).run(&repo).expect("runs");
        assert_eq!(calls(&repo), ["set_up_flow main develop feature/ release/ hotfix/ v"]);
    }

    #[test]
    fn a_branch_starts_where_its_kind_does_under_the_name_typed() {
        for (kind, command) in [
            (FlowKind::Feature, "git switch -c feature/login develop"),
            (FlowKind::Release, "git switch -c release/login develop"),
            (FlowKind::Hotfix, "git switch -c hotfix/login main"),
        ] {
            let mut app = flow_app("develop");
            let repo = set_up_repo();
            ask_flow(&mut app, &repo);
            assert!(!app.ref_prompt_ready(), "no name yet");
            send(&mut app, flow(FlowMessage::KindChosen(kind)));
            send(&mut app, flow(FlowMessage::Typed(crate::gitflow::FlowField::Name, " login ".into())));
            send(&mut app, RefMessage::Confirm);
            assert_eq!(running(&app).1, command);
        }
        let repo = set_up_repo();
        let setup = repo.flow_setup.clone().expect("set up");
        RefAction::StartFlow { setup, kind: FlowKind::Hotfix, name: "1.2.1".into() }.run(&repo).expect("runs");
        assert_eq!(repo.branches_created.lock().expect("branches").as_slice(), [("hotfix/1.2.1".to_string(), "main".to_string())]);
    }

    #[test]
    fn finish_is_for_the_git_flow_branch_checked_out_and_keeps_it_unless_ticked() {
        let mut app = flow_app("develop");
        ask_flow(&mut app, &set_up_repo());
        send(&mut app, flow(FlowMessage::Finish));
        assert!(app.activity.running().is_none(), "develop is not finished");

        for (ticked, command) in [
            (false, "git switch main && git merge --no-ff release/1.2 && git tag -a v1.2 && git switch develop && git merge --no-ff release/1.2"),
            (
                true,
                "git switch main && git merge --no-ff release/1.2 && git tag -a v1.2 && git switch develop && git merge --no-ff release/1.2 && git branch -d release/1.2",
            ),
        ] {
            let mut app = flow_app("release/1.2");
            ask_flow(&mut app, &set_up_repo());
            send(&mut app, flow(FlowMessage::DeleteToggled(ticked)));
            send(&mut app, flow(FlowMessage::Finish));
            assert_eq!(running(&app), ("Finish release".into(), command.into()));
        }
    }

    #[test]
    fn finish_waits_for_a_clean_worktree_and_a_free_tag() {
        let mut app = flow_app("release/1.2");
        app.session_mut().state.tags.push(Tag { name: "v1.2".into(), commit_id: HEAD.into() });
        ask_flow(&mut app, &set_up_repo());
        assert_eq!(app.flow_finish_fault().as_deref(), Some("There is already a tag named v1.2."));
        send(&mut app, flow(FlowMessage::Finish));
        assert!(app.activity.running().is_none());
        assert!(app.ref_prompt.is_some(), "the dialog stays, with the reason");
    }

    // ── Clean up ──────────────────────────────────────────────────────────────

    fn gone() -> StaleBranch {
        StaleBranch { name: "origin/gone".into(), tip: HEAD.into() }
    }

    fn store(loose: u64, packs: u64, kib: u64) -> StoreSize {
        StoreSize { loose, packs, kib }
    }

    fn cleaning(stale: Result<Vec<StaleBranch>, String>) -> FakeGitRepository {
        FakeGitRepository {
            clean_up_found: CleanUpFound { size: store(4210, 7, 39_117), stale },
            store_after: store(0, 1, 21_504),
            ..FakeGitRepository::ok()
        }
    }

    #[test]
    fn sizes_and_counts_read_as_words() {
        assert_eq!(size_words(512), "512 KB");
        assert_eq!(size_words(39_117), "38.2 MB");
        assert_eq!(size_words(3 * 1024 * 1024 / 2), "1.5 GB");
        assert_eq!(store_words(store(1, 1, 4)), "1 loose object, 4 KB, 1 pack");
        assert_eq!(store_words(store(4210, 7, 39_117)), "4210 loose objects, 38.2 MB, 7 packs");
    }

    #[test]
    fn clean_up_leaves_the_remote_branches_unless_ticked() {
        for (ticked, command, called) in [
            (false, "git gc", vec!["collect_garbage"]),
            (
                true,
                "git gc && git update-ref -d refs/remotes/origin/gone 1111111111111111111111111111111111111111",
                vec!["collect_garbage", "drop_stale_branches origin/gone"],
            ),
        ] {
            let mut app = app();
            let repo = cleaning(Ok(vec![gone()]));
            open(&mut app, RefQuestion::CleanUp, &repo);
            let Some(RefPrompt::CleanUp { found, drop_stale: false }) = app.ref_prompt.clone() else {
                panic!("the dialog opens with the box unticked: {:?}", app.ref_prompt);
            };
            assert!(app.ref_prompt_ready());
            send(&mut app, RefMessage::BoxToggled(ticked));
            send(&mut app, RefMessage::Confirm);
            assert_eq!(running(&app), ("Clean up".into(), command.into()));
            assert!(app.cancellable().is_none(), "nothing waits on a server");

            let stale = if ticked { vec![gone()] } else { vec![] };
            let told = RefAction::CleanUp { before: found.size, stale }.run(&repo).expect("runs").expect("says what it did");
            let figures = "Cleaned up: 38.2 MB before, 21.0 MB now.\n\
                 Before: 4210 loose objects, 38.2 MB, 7 packs.\nNow: 0 loose objects, 21.0 MB, 1 pack.";
            assert!(told.starts_with(figures), "{told}");
            assert_eq!(told.contains("Dropped here: origin/gone (was at 1111111)."), ticked, "{told}");
            assert_eq!(calls(&repo), called);
        }
    }

    #[test]
    fn the_box_does_nothing_when_no_branch_is_listed() {
        for stale in [Ok(vec![]), Err("origin could not be asked.\nfatal: https://bob:hunter2@example.com/a.git".to_string())] {
            let mut app = app();
            let repo = cleaning(stale);
            open(&mut app, RefQuestion::CleanUp, &repo);
            if let Some(RefPrompt::CleanUp { found, .. }) = &app.ref_prompt {
                assert!(!format!("{:?}", found.stale).contains("hunter2"), "no password on the screen");
            }
            send(&mut app, RefMessage::BoxToggled(true));
            assert!(matches!(app.ref_prompt, Some(RefPrompt::CleanUp { drop_stale: false, .. })));
            send(&mut app, RefMessage::Confirm);
            assert_eq!(running(&app).1, "git gc");
        }
    }

    #[test]
    fn a_branch_that_could_not_be_dropped_is_told_with_what_was_done() {
        let repo = FakeGitRepository { ..failing("drop_stale_branches") };
        let action = RefAction::CleanUp { before: store(9, 0, 40), stale: vec![gone()] };
        let told = error_message(&action.run(&repo).expect_err("half done"));
        assert!(told.starts_with("Cleaned up: "), "{told}");
        assert!(told.ends_with("No remote branch was dropped.\ndrop_stale_branches refused"), "{told}");

        // gc refused: no branch is touched.
        let repo = failing("collect_garbage");
        action.run(&repo).expect_err("refused");
        assert_eq!(calls(&repo), ["collect_garbage"]);
    }

    #[test]
    fn a_default_branch_is_not_asked_about() {
        let mut app = app();
        let default = RemoteBranchDeletion { is_default: true, branch: "main".into(), ..found(false) };
        let repo = FakeGitRepository { remote_branch_deletion: default, ..FakeGitRepository::ok() };
        open(&mut app, RefQuestion::DeleteRemoteBranch("origin/main".into()), &repo);
        assert!(app.ref_prompt.is_none());
        assert_eq!(app.error.as_deref(), Some("main is the default branch of origin, so it is not deleted from here."));
    }

    #[test]
    fn a_local_branch_that_stays_after_all_is_told() {
        let delete = RefAction::DeleteRemoteBranch {
            remote: "origin".into(),
            branch: "x".into(),
            tip: HEAD.into(),
            local_too: true,
        };
        let refused = Err(DomainError::Unknown("in use".into()));
        let repo = FakeGitRepository { delete_branch_result: refused, ..FakeGitRepository::ok() };
        let error = delete.run(&repo).expect_err("half done");
        assert_eq!(error_message(&error), "x was deleted on origin, but not here.\nin use");
        assert_eq!(calls(&repo), [format!("delete_remote_branch origin x {HEAD}")]);

        // The remote refused, so the local branch is not touched.
        let repo = FakeGitRepository {
            delete_branch_result: Err(DomainError::Unknown("asked".into())),
            ..failing("delete_remote_branch")
        };
        assert_eq!(error_message(&delete.run(&repo).expect_err("refused")), "delete_remote_branch refused");
    }

    #[test]
    fn a_question_that_comes_late_does_not_open_over_something_else() {
        let mut app = app();
        send(&mut app, RefMessage::AskDeleteTag { name: "v0".into() });
        let before = app.ref_prompt.clone();
        let repo = FakeGitRepository { remote_info: origin(), ..FakeGitRepository::ok() };
        open(&mut app, RefQuestion::RemoveRemote("origin".into()), &repo);
        assert_eq!(app.ref_prompt, before);
    }

    #[test]
    fn a_remote_is_added_then_fetched_and_its_password_is_not_shown() {
        let mut app = app();
        send(&mut app, RefMessage::AskAddRemote);
        send(&mut app, RefMessage::NameChanged("origin".into()));
        send(&mut app, RefMessage::TextChanged(SECRET.into()));
        assert_eq!(app.ref_prompt_fault().as_deref(), Some("There is already a remote named origin."));
        send(&mut app, RefMessage::NameChanged(" fork ".into()));
        assert!(app.ref_prompt_ready());
        send(&mut app, RefMessage::Confirm);
        assert_eq!(
            running(&app),
            ("Add remote".into(), "git remote add fork https://***@example.com/a.git && git fetch fork".into())
        );
        assert!(!format!("{:?}", app.activity.running().expect("runs").record).contains("hunter2"));
        assert_eq!(app.cancellable(), Some("Add remote"));

        let add = RefAction::AddRemote { name: "fork".into(), address: SECRET.into() };
        let repo = failing("fetch_remote");
        let error = add.run(&repo).expect_err("not fetched");
        assert_eq!(error_message(&error), "fork was added, but nothing was fetched from it.\nfetch_remote refused");
        assert_eq!(calls(&repo), [format!("add_remote fork {SECRET}"), "fetch_remote fork".to_string()]);
    }

    fn bare_app() -> GitApp {
        let mut app = app();
        let state = &mut app.session_mut().state;
        state.remotes.clear();
        state.branches = vec![local_branch("main", true), local_branch("topic", false)];
        app
    }

    fn publishing(result: Result<Creation, DomainError>) -> (GitApp, Arc<test_support::FakeHosts>) {
        let hosts = Arc::new(test_support::FakeHosts::new(result));
        let mut app = bare_app();
        app.hosts = Arc::clone(&hosts) as crate::HostsKeeper;
        send(&mut app, RefMessage::AskPublish);
        send(&mut app, RefMessage::PublishTyped(PublishField::Owner, "acme".into()));
        send(&mut app, RefMessage::PublishTyped(PublishField::Repository, "shop".into()));
        (app, hosts)
    }

    fn publish(app: &GitApp) -> &PublishPrompt {
        match &app.ref_prompt {
            Some(RefPrompt::Publish(prompt)) => prompt,
            other => panic!("the Publish dialog, not {other:?}"),
        }
    }

    /// What a background thread wrote down, once it has.
    fn written(list: &std::sync::Mutex<Vec<String>>) -> Vec<String> {
        for _ in 0..200 {
            if !list.lock().expect("unpoisoned").is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        list.lock().expect("unpoisoned").clone()
    }

    const NEW_SHOP_PAGE: &str = "https://github.com/new?owner=acme&name=shop";

    #[test]
    fn the_hosts_tool_is_asked_for_the_repository_as_typed_and_private_unless_chosen() {
        let (mut app, hosts) = publishing(Ok(Creation::Made));
        assert_eq!(publish(&app).visibility, Visibility::Private);
        send(&mut app, RefMessage::VisibilityChosen(Visibility::Public));
        send(&mut app, RefMessage::CreateHosted);
        assert!(publish(&app).creating);
        assert!(!publish(&app).can_create(), "not twice at once");
        assert_eq!(written(&hosts.created), ["GitHub acme/shop Public"]);
        // Pressed again while it runs: nothing more is asked.
        send(&mut app, RefMessage::CreateHosted);
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert_eq!(hosts.created.lock().unwrap().len(), 1);

        send(&mut app, RefMessage::HostedCreated(Ok(Creation::Made)));
        let prompt = publish(&app);
        assert!(!prompt.creating);
        assert_eq!(prompt.note, Some(HostNote { text: "acme/shop is on GitHub now. Press Publish.".into(), failed: false }));
        assert!(hosts.opened.lock().unwrap().is_empty());
    }

    #[test]
    fn nothing_is_asked_of_a_host_before_its_fields_are_filled_or_without_a_tool() {
        let (mut app, hosts) = publishing(Ok(Creation::Made));
        send(&mut app, RefMessage::PublishTyped(PublishField::Owner, String::new()));
        assert!(!publish(&app).can_create());
        send(&mut app, RefMessage::CreateHosted);
        send(&mut app, RefMessage::PublishTyped(PublishField::Owner, "acme".into()));
        assert!(publish(&app).can_create());
        send(&mut app, RefMessage::HostChosen(Host::Bitbucket));
        assert!(!publish(&app).can_create(), "Bitbucket has no tool");
        send(&mut app, RefMessage::CreateHosted);
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(hosts.created.lock().unwrap().is_empty());
        assert!(!publish(&app).creating);
    }

    #[test]
    fn without_the_tool_the_hosts_page_is_opened_and_the_dialog_says_so() {
        let (mut app, hosts) = publishing(Ok(Creation::NoTool("gh")));
        send(&mut app, RefMessage::CreateHosted);
        send(&mut app, RefMessage::HostedCreated(Ok(Creation::NoTool("gh"))));
        assert_eq!(written(&hosts.opened), [NEW_SHOP_PAGE]);
        let note = publish(&app).note.clone().expect("a note");
        assert_eq!(note.text, "gh is not installed, so GitHub's page for a new repository was opened in the browser.");
        assert!(!note.failed && !publish(&app).creating);
    }

    #[test]
    fn what_the_tool_said_is_shown_and_the_dialog_stays_open() {
        let (mut app, hosts) = publishing(Ok(Creation::Made));
        send(&mut app, RefMessage::CreateHosted);
        send(&mut app, RefMessage::HostedCreated(Err("gh: not signed in".into())));
        assert_eq!(publish(&app).note, Some(HostNote { text: "gh: not signed in".into(), failed: true }));
        assert!(publish(&app).can_create(), "to try again");
        assert!(hosts.opened.lock().unwrap().is_empty(), "the page is the user's to open");
        // Another repository: the note was about the old one.
        send(&mut app, RefMessage::PublishTyped(PublishField::Repository, "store".into()));
        assert_eq!(publish(&app).note, None);
        // Nor does it follow the dialog to another host.
        send(&mut app, RefMessage::HostedCreated(Err("gh: not signed in".into())));
        send(&mut app, RefMessage::CreateHosted);
        send(&mut app, RefMessage::HostedCreated(Err("gh: not signed in".into())));
        send(&mut app, RefMessage::HostChosen(Host::Bitbucket));
        assert_eq!(publish(&app).note, None);
    }

    #[test]
    fn the_hosts_page_opens_in_the_browser_when_asked() {
        let (mut app, hosts) = publishing(Ok(Creation::Made));
        send(&mut app, RefMessage::OpenHostPage);
        assert_eq!(written(&hosts.opened), [NEW_SHOP_PAGE]);
        send(&mut app, RefMessage::HostPageOpened(Err("no browser".into())));
        assert_eq!(publish(&app).note, Some(HostNote { text: "no browser".into(), failed: true }));
    }

    #[test]
    fn an_answer_that_comes_after_the_dialog_closed_changes_nothing() {
        let (mut app, _hosts) = publishing(Ok(Creation::Made));
        send(&mut app, RefMessage::CreateHosted);
        send(&mut app, RefMessage::Cancel);
        send(&mut app, RefMessage::HostedCreated(Err("gh: not signed in".into())));
        assert!(app.ref_prompt.is_none() && app.error.is_none());
    }

    fn local_branch(name: &str, head: bool) -> core_domain::Branch {
        core_domain::Branch { name: name.into(), is_remote: false, is_head: head, tip: HEAD.into(), ahead: 0, behind: 0 }
    }

    fn remote_branch(name: &str) -> core_domain::Branch {
        core_domain::Branch { is_remote: true, ..local_branch(name, false) }
    }

    #[test]
    fn publish_adds_the_remote_and_pushes_the_branch_under_the_name_typed() {
        let mut app = bare_app();
        send(&mut app, RefMessage::AskPublish);
        let Some(RefPrompt::Publish(prompt)) = &app.ref_prompt else { panic!("not open") };
        assert_eq!((prompt.branch.as_str(), prompt.name.as_str(), prompt.remote.as_str()), ("main", "main", "origin"));
        send(&mut app, RefMessage::Confirm);
        assert!(app.activity.running().is_none(), "no owner yet");

        send(&mut app, RefMessage::PublishTyped(PublishField::Owner, "acme".into()));
        send(&mut app, RefMessage::PublishTyped(PublishField::Repository, "shop".into()));
        send(&mut app, RefMessage::TransportChosen(Transport::Ssh));
        send(&mut app, RefMessage::HostChosen(Host::GitLab));
        send(&mut app, RefMessage::PublishTyped(PublishField::Name, "trunk".into()));
        assert!(app.ref_prompt_ready());
        send(&mut app, RefMessage::Confirm);
        assert_eq!(
            running(&app),
            ("Publish".into(), "git remote add origin git@gitlab.com:acme/shop.git && git push --set-upstream origin main:trunk".into())
        );
        assert_eq!(app.cancellable(), Some("Publish"));
        assert!(app.ref_prompt.is_none());
    }

    #[test]
    fn publish_is_only_for_a_repository_without_a_remote_and_with_a_branch() {
        let mut with_remote = app();
        with_remote.session_mut().state.branches = vec![local_branch("main", true)];
        send(&mut with_remote, RefMessage::AskPublish);
        assert!(with_remote.ref_prompt.is_none());

        let mut detached = bare_app();
        detached.session_mut().state.branches = vec![local_branch("main", false)];
        send(&mut detached, RefMessage::AskPublish);
        assert!(detached.ref_prompt.is_none());
        assert_eq!(detached.error.as_deref(), Some("No branch is checked out."));
    }

    #[test]
    fn a_push_that_fails_leaves_the_remote_and_says_so_without_its_password() {
        let publish = RefAction::PublishNew { remote: "origin".into(), address: SECRET.into(), branch: "main".into(), name: "trunk".into() };
        let repo = FakeGitRepository::ok();
        assert_eq!(publish.run(&repo), Ok(None));
        assert_eq!(calls(&repo), [format!("add_remote origin {SECRET}"), "publish_as main origin trunk".to_string()]);

        let refused = failing("publish_as");
        let error = publish.run(&refused).expect_err("not pushed");
        assert_eq!(
            error_message(&error),
            "origin was added, but main was not pushed. Push now reads Publish to origin.\npublish_as refused"
        );
        assert!(!publish.activity().command.contains("hunter2"));
    }

    fn tracking(upstream: Option<&str>) -> FakeGitRepository {
        FakeGitRepository {
            branch_deletion: BranchDeletion { name: "topic".into(), upstream: upstream.map(str::to_string), ..BranchDeletion::default() },
            remotes_result: Ok(vec!["fork".into(), "origin".into()]),
            ..FakeGitRepository::ok()
        }
    }

    fn upstream_app(upstream: Option<&str>) -> GitApp {
        let mut app = bare_app();
        let state = &mut app.session_mut().state;
        state.remotes = vec!["fork".into(), "origin".into()];
        state.branches.extend([remote_branch("origin/topic"), remote_branch("origin/other"), remote_branch("origin/HEAD")]);
        open(&mut app, RefQuestion::Upstream("topic".into()), &tracking(upstream));
        app
    }

    #[test]
    fn the_upstream_dialog_opens_on_what_the_branch_tracks() {
        let app = upstream_app(Some("origin/topic"));
        let Some(RefPrompt::Upstream(prompt)) = &app.ref_prompt else { panic!("not open") };
        assert_eq!((prompt.branch.as_str(), prompt.remote.as_str(), prompt.name.as_str()), ("topic", "origin", "topic"));
        assert_eq!(prompt.remotes, ["fork", "origin"]);
        assert!(!app.ref_prompt_ready(), "nothing changed");
    }

    #[test]
    fn another_name_that_is_on_the_remote_is_only_tracked() {
        let mut app = upstream_app(Some("origin/topic"));
        send(&mut app, RefMessage::UpstreamNameTyped("other".into()));
        assert!(app.ref_prompt_ready());
        send(&mut app, RefMessage::Confirm);
        assert_eq!(running(&app), ("Set upstream".into(), "git branch --set-upstream-to=origin/other topic".into()));
    }

    #[test]
    fn a_name_the_remote_lacks_or_a_ticked_box_pushes_the_branch_there() {
        let mut app = upstream_app(None);
        send(&mut app, RefMessage::UpstreamNameTyped("feature/renamed".into()));
        send(&mut app, RefMessage::Confirm);
        assert_eq!(running(&app), ("Publish".into(), "git push --set-upstream origin topic:feature/renamed".into()));

        let mut app = upstream_app(Some("origin/topic"));
        send(&mut app, RefMessage::BoxToggled(true));
        send(&mut app, RefMessage::Confirm);
        assert_eq!(running(&app), ("Publish".into(), "git push --set-upstream origin topic:topic".into()));

        let mut app = upstream_app(None);
        send(&mut app, RefMessage::UpstreamRemoteChosen("fork".into()));
        send(&mut app, RefMessage::Confirm);
        assert_eq!(running(&app), ("Publish".into(), "git push --set-upstream fork topic:topic".into()), "fork has no topic yet");
    }

    #[test]
    fn stop_tracking_is_for_a_branch_that_tracks_something() {
        let mut app = upstream_app(Some("origin/topic"));
        send(&mut app, RefMessage::StopTracking);
        assert_eq!(running(&app), ("Stop tracking".into(), "git branch --unset-upstream topic".into()));

        let mut app = upstream_app(None);
        send(&mut app, RefMessage::StopTracking);
        assert!(app.activity.running().is_none());
    }

    #[test]
    fn the_upstream_actions_run_the_one_git_command_each() {
        let repo = FakeGitRepository::ok();
        let run = |action: RefAction| assert_eq!(action.run(&repo), Ok(None));
        run(RefAction::PublishAs { branch: "topic".into(), remote: "origin".into(), name: "x".into() });
        run(RefAction::StopTracking { branch: "topic".into() });
        run(RefAction::SetUpstream { branch: "topic".into(), upstream: "origin/x".into() });
        assert_eq!(calls(&repo), ["publish_as topic origin x", "unset_upstream topic"]);
        assert_eq!(*repo.set_upstreams.lock().expect("unpoisoned"), [("topic".to_string(), "origin/x".to_string())]);
    }

    #[test]
    fn a_failure_never_shows_a_password() {
        let text = format!("unable to access '{SECRET}'");
        let repo = FakeGitRepository {
            delete_branch_result: Err(DomainError::Unknown(text)),
            ..FakeGitRepository::ok()
        };
        let delete = RefAction::DeleteRemoteBranch { remote: "o".into(), branch: "x".into(), tip: HEAD.into(), local_too: true };
        assert!(!error_message(&delete.run(&repo).expect_err("fails")).contains("hunter2"));
    }

    #[test]
    fn editing_a_remote_leaves_a_hidden_password_alone_unless_the_address_is_replaced() {
        let repo = FakeGitRepository { remote_info: origin(), ..FakeGitRepository::ok() };
        let mut app = app();
        open(&mut app, RefQuestion::EditRemote("origin".into()), &repo);
        let Some(RefPrompt::EditRemote { address, .. }) = &app.ref_prompt else { panic!("not open") };
        assert_eq!(address, "https://***@example.com/a.git");
        assert!(!app.ref_prompt_ready(), "nothing changed");

        send(&mut app, RefMessage::TextChanged("https://***@example.com/b.git".into()));
        assert!(app.ref_prompt_fault().is_some(), "the password would be lost");
        send(&mut app, RefMessage::TextChanged("https://***@example.com/a.git".into()));
        send(&mut app, RefMessage::NameChanged("up".into()));
        send(&mut app, RefMessage::Confirm);
        assert_eq!(running(&app), ("Edit remote".into(), "git remote rename origin up".into()));
        assert_eq!(app.cancellable(), None);

        let mut app = self::app();
        open(&mut app, RefQuestion::EditRemote("origin".into()), &repo);
        send(&mut app, RefMessage::TextChanged("https://eve:pw@example.com/b.git".into()));
        send(&mut app, RefMessage::Confirm);
        assert_eq!(running(&app).1, "git remote set-url origin https://***@example.com/b.git");
    }

    #[test]
    fn a_remote_is_removed_after_a_question() {
        let repo = FakeGitRepository { remote_info: origin(), ..FakeGitRepository::ok() };
        let mut app = app();
        open(&mut app, RefQuestion::RemoveRemote("origin".into()), &repo);
        assert!(app.modal_open());
        send(&mut app, RefMessage::Confirm);
        assert_eq!(running(&app), ("Remove remote".into(), "git remote remove origin".into()));
    }

    #[test]
    fn every_remote_is_fetched_with_the_prune_setting_and_can_be_cancelled() {
        for (prune, command) in [(false, "git fetch --all"), (true, "git fetch --all --prune")] {
            let mut app = app();
            app.settings.git.fetch_prune = prune;
            let _ = app.update(app.message_for(crate::actions::ActionId::FetchAll));
            assert_eq!(running(&app), ("Fetch every remote".into(), command.into()));
            assert_eq!(app.cancellable(), Some("Fetch every remote"));
        }
    }

    #[test]
    fn escape_closes_the_dialog_and_does_nothing() {
        let mut app = app();
        send(&mut app, RefMessage::AskDeleteTag { name: "v0".into() });
        assert!(app.ref_prompt.is_some());
        send(&mut app, RefMessage::Cancel);
        assert!(app.ref_prompt.is_none() && app.activity.running().is_none());
    }
}
