//! The Diff window: Cthulhu Resolve in `diff-window` mode, a second top-level window that
//! shows the selected change while the Diff pane steps aside.
//!
//! Nothing here may block the UI thread. The launch runs on its own thread; what GitCthulhu
//! says to the window goes through an [`Outbox`] that a writer thread empties; what the window
//! says comes back as a stream. The writer owns the sender, so the sender (whose drop waits for
//! the process) is dropped there too.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;

use core_domain::{
    links, Branch, ChangeKind, DiffSource, DiffTexts, DiffWindowLauncher, DiffWindowReceiver, DiffWindowSender, DomainError,
    EditorLauncher, FileDisposition, FileStatus, FromWindow, GitRepository, Hunk, HunkAction, Patch, ToWindow, WindowFile, WindowHunk,
    REVISION_HEAD, REVISION_INDEX, REVISION_NONE, REVISION_WORKING_TREE,
};
use iced::futures::channel::{mpsc, oneshot};

use crate::jobs::PatchQuery;
use crate::reachability::reachable_commit_ids;
use crate::session::{SessionId, WorktreeSession};
use crate::tracking::{detached, on_branch};

/// The toggle, when Cthulhu Resolve is not there to start.
pub(crate) const NOT_BUILT: &str = "Cthulhu Resolve is not built: dotnet build resolver/src/Resolve.App -c Release";

/// Why the main window's diff actions do nothing while the window is on.
pub(crate) const DIFF_IN_ITS_OWN_WINDOW: &str = "The diff is in its own window";

/// The toggle's label, and while the window starts.
pub(crate) const LABEL: &str = "Diff window";
pub(crate) const STARTING_LABEL: &str = "Starting diff window\u{2026}";

/// What the status line says when the window went away on its own: `reason` is `it closed` at
/// the end of its output, else the error.
pub(crate) fn stopped(reason: &str) -> String {
    format!("The diff window stopped: {reason}")
}

/// What the window's stream says when its output ends.
pub(crate) const IT_CLOSED: &str = "it closed";

/// Both ends of a started window.
pub(crate) type Launched = (Box<dyn DiffWindowSender>, Box<dyn DiffWindowReceiver>);

/// What a launch leaves for the UI thread to take when
/// [`crate::app::Message::DiffWindowStarted`] arrives. A message must be `Clone`; the window's
/// ends are not. `L` is the pair of ends: the Diff window's unless said otherwise, the Outgoing
/// window's in `outgoing_window.rs`.
pub(crate) struct Landing<L = Launched> {
    pub launched: Option<L>,
    /// After a failed launch: whether the window is still there to start, asked on the launch
    /// thread so the UI thread never looks at the disk.
    pub found: Option<bool>,
}

// Written out: `#[derive(Default)]` would ask that `L` has a default, and a pair of ends has none.
impl<L> Default for Landing<L> {
    fn default() -> Self {
        Self { launched: None, found: None }
    }
}

pub(crate) type Handoff<L = Launched> = Arc<Mutex<Landing<L>>>;

/// Where the window stands. There is one, on the app, so `On` being the large one costs nothing.
#[allow(clippy::large_enum_variant)]
pub(crate) enum DiffWindowState {
    Off,
    /// Launched, waiting for its `hello`. The Diff pane is already hidden.
    Starting,
    /// `seq` numbers what was sent last; `last` is what was shown, so the same is not sent twice.
    /// Both start empty; following the selection fills them. `basis` is where a shown diff's
    /// hunks came from, so a request acts only on those; `following` is the tab it follows.
    On {
        outbox: Arc<Outbox>,
        seq: u64,
        last: Option<ToWindow>,
        basis: Option<Basis>,
        following: Option<SessionId>,
    },
}

/// The hunks a `Show` was built from, whole (header and lines), and the tab they belong to. A
/// hunk's ranges alone can survive an edit that changed its lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Basis {
    pub session: SessionId,
    pub path: String,
    pub hunks: Vec<Hunk>,
}

impl Basis {
    /// What `session` holds now for `path`.
    pub(crate) fn of(session: &WorktreeSession, path: &str) -> Self {
        Self {
            session: session.id,
            path: path.to_string(),
            hunks: session.patches.iter().find(|patch| patch.path == path).map(|patch| patch.hunks.clone()).unwrap_or_default(),
        }
    }
}

impl DiffWindowState {
    /// A window just started: nothing shown, nothing followed.
    pub(crate) fn on(outbox: Arc<Outbox>) -> Self {
        Self::On { outbox, seq: 0, last: None, basis: None, following: None }
    }

    /// No window, nor one starting: the diff is in the Diff pane.
    pub(crate) fn is_off(&self) -> bool {
        matches!(self, Self::Off)
    }

    /// The tab the window follows, while it is on.
    pub(crate) fn following(&self) -> Option<SessionId> {
        match self {
            Self::On { following, .. } => *following,
            _ => None,
        }
    }

    pub(crate) fn follow(&mut self, session: Option<SessionId>) {
        if let Self::On { following, .. } = self {
            *following = session;
        }
    }

    /// Send `message` (a `Show` or `Placeholder`; its `seq` is ignored), then `status` at the same
    /// number, unless the window already shows the same diff: then nothing is sent and `seq`
    /// stays, so a request made on what is shown is still current. `basis` is what a `Show` was
    /// built from; it is kept either way, since the same diff may now come from another tab.
    /// The number it was sent under, or `None` when nothing was sent.
    pub(crate) fn show(&mut self, message: ToWindow, status: Option<&str>, basis: Option<Basis>) -> Option<u64> {
        let Self::On { outbox, seq, last, basis: kept, .. } = self else {
            return None;
        };
        *kept = basis;
        // `last` carries `seq`: numbered alike, the two compare on their content alone.
        let message = numbered(message, *seq);
        if last.as_ref() == Some(&message) {
            return None;
        }
        *seq += 1;
        let message = numbered(message, *seq);
        outbox.push(message.clone());
        if let Some(text) = status {
            outbox.push(ToWindow::Status { seq: *seq, text: text.to_string() });
        }
        *last = Some(message);
        Some(*seq)
    }

    /// Send the colours of the code of the diff numbered `seq`, if it is still the one on show.
    pub(crate) fn colours(&self, seq: u64, colours: core_domain::CodeColours) {
        if let Self::On { outbox, seq: current, last: Some(ToWindow::Show { .. }), .. } = self {
            if *current == seq {
                outbox.push(ToWindow::Colours { seq, colours });
            }
        }
    }

    /// A request on the diff on show went to git: no later request acts on what it was built
    /// from, since the hunk it named may be applied already. The next `show` sets it again.
    pub(crate) fn spend(&mut self) {
        if let Self::On { basis, .. } = self {
            *basis = None;
        }
    }

    /// Say `text` on the window's status line, about the diff it shows.
    pub(crate) fn say(&self, text: &str) {
        if let Self::On { outbox, seq, .. } = self {
            outbox.push(ToWindow::Status { seq: *seq, text: text.to_string() });
        }
    }

    /// Tell the window its text size, font (empty: its own) and colours (empty: its own dark ones). Not about the diff on show, so `seq` stays.
    pub(crate) fn send_settings(&self, settings: core_domain::WindowSettings) {
        if let Self::On { outbox, .. } = self {
            outbox.push(ToWindow::Settings(settings));
        }
    }

    /// The number of the diff on show, what it is and what it was built from, while the window
    /// is on.
    pub(crate) fn current(&self) -> Option<(u64, Option<&ToWindow>, Option<&Basis>)> {
        match self {
            Self::On { seq, last, basis, .. } => Some((*seq, last.as_ref(), basis.as_ref())),
            _ => None,
        }
    }
}

/// `message` with its number set to `seq`.
fn numbered(mut message: ToWindow, seq: u64) -> ToWindow {
    match &mut message {
        ToWindow::Show { seq: number, .. }
        | ToWindow::Placeholder { seq: number, .. }
        | ToWindow::Colours { seq: number, .. }
        | ToWindow::Status { seq: number, .. } => *number = seq,
        ToWindow::Settings(_) | ToWindow::Close => {}
    }
    message
}

/// The window, with nothing selected or a selection that has no diff (a branch, a remote).
pub(crate) const PLACEHOLDER: &str = "Select a changed file or a commit to see its diff.";
pub(crate) const BINARY: &str = "Binary file: no text diff.";
pub(crate) const TOO_LARGE: &str = "Too large to show here (over 4 MiB).";
/// Why Jump to Source cannot open a file: it is gone, or its path leads out of the working tree.
pub(crate) const NOT_IN_TREE: &str = "The file is not in the working tree";
/// A request made on a diff the window no longer shows.
pub(crate) const STALE: &str = "The diff changed: try again";
/// A request for lines that git has not changed.
pub(crate) const NOT_LINES: &str = "git sees no change in those lines";

/// A short commit id, as the panes' labels show it.
const SHORT_ID: usize = 7;

pub(crate) fn short_id(id: &str) -> String {
    id.chars().take(SHORT_ID).collect()
}

/// What each of `patch`'s hunks offers, in order, so a hunk's index is the patch's. `place` is
/// where a working-tree file sits; `None` (a commit, stash or tag) offers nothing. The rules are
/// `edit_hunk`'s: a staged hunk can only be unstaged.
pub(crate) fn window_hunks(patch: &Patch, place: Option<FileDisposition>) -> Vec<WindowHunk> {
    let actions = match place {
        Some(FileDisposition::Unstaged | FileDisposition::Untracked) => vec![HunkAction::Stage, HunkAction::Discard],
        Some(FileDisposition::Staged) => vec![HunkAction::Unstage],
        None => Vec::new(),
    };
    patch
        .hunks
        .iter()
        .map(|hunk| match hunk.ranges() {
            Some(ranges) => WindowHunk {
                old_start: ranges.old_start,
                old_lines: ranges.old_lines,
                new_start: ranges.new_start,
                new_lines: ranges.new_lines,
                actions: actions.clone(),
            },
            // Not a header the window can place: kept, so the indices stay the patch's, but
            // offering nothing.
            None => WindowHunk { old_start: 0, old_lines: 0, new_start: 0, new_lines: 0, actions: Vec::new() },
        })
        .collect()
}

/// Which file of the selection the window shows: the focused one, else the first. `None` when
/// the selection has no diff, or its patches are not here (yet).
pub(crate) fn diff_source(session: &WorktreeSession) -> Option<DiffSource> {
    match session.patch_query()? {
        PatchQuery::File { path, place } => Some(DiffSource::File { path, place }),
        PatchQuery::Commit(id) => {
            let focused = session
                .focused_diff_path
                .as_deref()
                .and_then(|focused| session.patches.iter().find(|patch| patch.path == focused));
            // Nothing focused: the first of the files listed, which a selected folder narrows.
            let patch = focused.or_else(|| session.diff_files().first())?;
            Some(DiffSource::Commit { id, path: patch.path.clone() })
        }
    }
}

/// The branch of the working tree, the index and HEAD while no branch is checked out; HEAD's
/// short commit id follows it when known.
const DETACHED: &str = "detached";

/// What [`branch_for`] needs to know of every commit, worked out once per change to the tab's
/// history rather than on each selection (ADR 0007).
pub(crate) struct CommitBranches {
    /// The session's `history_generation` this was built at.
    generation: u64,
    /// The first branch or tag label on each labelled commit: the checked-out branch, then
    /// local branches, remote ones and tags, as the graph orders its pills. One exception: the
    /// graph puts a branch checked out in another worktree before the other local ones, and the
    /// session does not know the worktrees, so here they keep the order they were read in.
    labels: HashMap<String, String>,
    /// The checked-out branch, when one is.
    head: Option<String>,
    /// The loaded commits that branch reaches.
    on_head: HashSet<String>,
    /// The branch filter last asked about, and the loaded commits it reaches.
    on_filter: Option<(String, HashSet<String>)>,
}

/// The branch checked out in `branches`' folder, when one is.
fn checked_out(branches: &[Branch]) -> Option<&Branch> {
    branches.iter().find(|branch| branch.is_head && !branch.is_remote)
}

impl CommitBranches {
    fn of(session: &WorktreeSession) -> Self {
        let state = &session.state;
        let mut branches: Vec<_> = state.branches.iter().collect();
        branches.sort_by_key(|branch| (!branch.is_head, branch.is_remote));
        let mut labels = HashMap::new();
        for branch in branches {
            labels.entry(branch.tip.clone()).or_insert_with(|| branch.name.clone());
        }
        for tag in &state.tags {
            labels.entry(tag.commit_id.clone()).or_insert_with(|| tag.name.clone());
        }
        let head = checked_out(&state.branches);
        Self {
            generation: session.history_generation,
            labels,
            head: head.map(|branch| branch.name.clone()),
            on_head: head.map(|branch| reachable_commit_ids(&branch.tip, &state.commits)).unwrap_or_default(),
            on_filter: None,
        }
    }

    /// Whether the branch `filter` reaches `id` in the loaded history: never when its tip is not
    /// loaded. Walks the history the first time it is asked about `filter`.
    fn filter_reaches(&mut self, session: &WorktreeSession, filter: &str, id: &str) -> bool {
        if self.on_filter.as_ref().is_none_or(|(name, _)| name != filter) {
            let branch = session.local_branch(filter).or_else(|| session.remote_branch(filter));
            let reached =
                branch.map(|branch| reachable_commit_ids(&branch.tip, &session.state.commits)).unwrap_or_default();
            self.on_filter = Some((filter.to_string(), reached));
        }
        self.on_filter.as_ref().is_some_and(|(_, reached)| reached.contains(id))
    }
}

/// The branch `source` is seen on, for both sides of its diff; `None` when none is known, which
/// is better than a wrong one. The working tree, the index and HEAD are on the checked-out
/// branch. A commit (a stash's or a tag's too) takes a label sitting on it, else the branch the
/// history is filtered to, else the checked-out branch, each only if it reaches the commit: a
/// search, a stash or a filter changed since can have a commit on show that is not on the filter.
pub(crate) fn branch_for(session: &WorktreeSession, source: &DiffSource) -> Option<String> {
    let id = match source {
        DiffSource::File { .. } => {
            let state = &session.state;
            if let Some(head) = checked_out(&state.branches) {
                return Some(head.name.clone());
            }
            let on_branch = on_branch(&state.branches);
            return match &state.current_status {
                // No name either with no commits yet, or with the branches not read.
                Some(status) => status
                    .head_commit_id
                    .as_deref()
                    .filter(|_| detached(status, on_branch))
                    .map(|id| format!("{DETACHED} {}", short_id(id))),
                None => (!on_branch).then(|| DETACHED.to_string()),
            };
        }
        DiffSource::Commit { id, .. } => id,
    };
    let mut known = session.commit_branches.borrow_mut();
    if known.as_ref().is_some_and(|known| known.generation != session.history_generation) {
        *known = None;
    }
    let known = known.get_or_insert_with(|| CommitBranches::of(session));
    if let Some(label) = known.labels.get(id) {
        return Some(label.clone());
    }
    if let Some(filter) = &session.branch_filter {
        if known.filter_reaches(session, filter, id) {
            return Some(filter.clone());
        }
    }
    known.head.clone().filter(|_| known.on_head.contains(id))
}

/// What a background read found for one diff: its two texts, and whether its file is in the
/// working tree now, to open in an editor.
#[derive(Debug, Clone)]
pub(crate) struct DiffRead {
    pub texts: DiffTexts,
    pub can_open: bool,
}

/// Reads `source`'s texts and looks for its file under `root`, the repository's working tree.
/// Blocking: `root` may be on a network drive.
pub(crate) fn read_diff(repo: &dyn GitRepository, source: &DiffSource, root: &str) -> Result<DiffRead, DomainError> {
    let (DiffSource::File { path, .. } | DiffSource::Commit { path, .. }) = source;
    Ok(DiffRead { texts: repo.diff_texts(source)?, can_open: working_file(root, path).is_some() })
}

/// The absolute path of `path`'s file in the working tree at `root`, or `None` when there is no
/// such file there. `path` comes from the repository, which the user may not control: only plain
/// names below `root` are taken, and a link in them may not lead out of it. Links are read before
/// anything follows one: this runs for every diff shown, and must not contact a server a link
/// names. Blocking, but short: a look at each name on the way, then one at the file.
pub(crate) fn working_file(root: &str, path: &str) -> Option<PathBuf> {
    working_file_by(root, path, &|file| file.canonicalize())
}

fn working_file_by(root: &str, path: &str, canonicalise: &dyn Fn(&Path) -> std::io::Result<PathBuf>) -> Option<PathBuf> {
    let relative = Path::new(path);
    let plain =
        |part: Component<'_>| matches!(part, Component::Normal(name) if links::plain(&name.to_string_lossy()));
    if path.is_empty() || !relative.components().all(plain) {
        return None;
    }
    let root = std::path::absolute(root).ok()?;
    let real_root = root.canonicalize().ok()?;
    if links::way(&root, &real_root, relative) != links::Way::Inside {
        return None;
    }
    let file = std::path::absolute(root.join(relative)).ok()?;
    let real = canonicalise(&file).ok()?;
    (real.starts_with(real_root) && real.is_file()).then_some(file)
}

/// Opens the working copy of `path` in the user's editor, at `line`. The error is ready to show.
/// Blocking.
pub(crate) fn open_file(editor: &dyn EditorLauncher, command: &str, root: &str, path: &str, line: u32) -> Result<(), String> {
    let file = working_file(root, path).ok_or_else(|| NOT_IN_TREE.to_string())?;
    editor
        .open(command, &file, line.max(1))
        .map_err(|error| format!("Could not start the editor: {}", crate::jobs::error_message(&error)))
}

/// What the two versions of `source` are called.
pub(crate) fn revisions(source: &DiffSource) -> (String, String) {
    match source {
        DiffSource::File { place, .. } => {
            let (left, right) = match place {
                FileDisposition::Staged => (REVISION_HEAD, REVISION_INDEX),
                FileDisposition::Unstaged => (REVISION_INDEX, REVISION_WORKING_TREE),
                FileDisposition::Untracked => (REVISION_NONE, REVISION_WORKING_TREE),
            };
            (left.to_string(), right.to_string())
        }
        DiffSource::Commit { id, .. } => {
            let short = short_id(id);
            (format!("{short}^"), short)
        }
    }
}

/// The message for `session`'s selection, read as `read`, and the status line that goes with
/// it. A binary or too-large file is a placeholder saying so; inside a commit of several files
/// it is a `Show` with no text instead, so the window keeps the list, and the status says it.
pub(crate) fn show_for(
    session: &WorktreeSession,
    read: DiffRead,
    seq: u64,
    repository: &str,
) -> (ToWindow, Option<&'static str>) {
    let Some(source) = diff_source(session) else {
        return (ToWindow::Placeholder { seq, text: PLACEHOLDER.to_string() }, None);
    };
    let DiffRead { texts, can_open } = read;
    let branch = branch_for(session, &source);
    let (left_revision, right_revision) = revisions(&source);
    let (path, place) = match &source {
        DiffSource::File { path, place } => (path.clone(), Some(*place)),
        DiffSource::Commit { path, .. } => (path.clone(), None),
    };
    // The list is what the Diff pane would list: a selected folder's files, else all of them.
    let mut files: Vec<WindowFile> =
        session.diff_files().iter().map(|patch| window_file(session, place, &patch.path, Some(patch))).collect();
    if files.is_empty() {
        files.push(window_file(session, place, &path, None));
    }
    let shown =
        files.iter().find(|file| file.path == path).cloned().unwrap_or_else(|| window_file(session, place, &path, None));
    let show = |left_text: Option<String>, right_text: Option<String>, hunks: Vec<WindowHunk>| ToWindow::Show {
        seq,
        repository: repository.to_string(),
        path: path.clone(),
        status: shown.status,
        old_path: shown.old_path.clone(),
        left_branch: branch.clone(),
        right_branch: branch.clone(),
        left_revision: left_revision.clone(),
        right_revision: right_revision.clone(),
        can_open,
        cannot_open_reason: (!can_open).then(|| NOT_IN_TREE.to_string()),
        left_absent: left_text.is_none(),
        right_absent: right_text.is_none(),
        left_text: left_text.unwrap_or_default(),
        right_text: right_text.unwrap_or_default(),
        hunks,
        files: files.clone(),
    };
    let note = match texts {
        DiffTexts::Text { left, right } => {
            let hunks = session
                .patches
                .iter()
                .find(|patch| patch.path == path)
                .map(|patch| window_hunks(patch, place))
                .unwrap_or_default();
            return (show(left, right, hunks), None);
        }
        DiffTexts::Binary => BINARY,
        DiffTexts::TooLarge => TOO_LARGE,
    };
    if files.len() > 1 {
        (show(Some(String::new()), Some(String::new()), Vec::new()), Some(note))
    } else {
        (ToWindow::Placeholder { seq, text: note.to_string() }, None)
    }
}

/// `path` as the window lists it. A working-tree file (`place`) takes its status from git's
/// status: conflicted while it is unmerged, else its kind, except that a staged rename is sent as added with no old path: `file_patch` limits
/// `diff --cached` to the new name, so its diff is against an empty `HEAD:<path>`. A file in a
/// commit, stash or tag takes its patch's kind and old path: `patch` when the caller has it in
/// hand, else the session's patch for `path`.
fn window_file(session: &WorktreeSession, place: Option<FileDisposition>, path: &str, patch: Option<&Patch>) -> WindowFile {
    let file = |status: FileStatus, old_path: Option<String>| WindowFile { path: path.to_string(), status, old_path };
    match place {
        Some(place) => {
            // An unmerged file is in the status's own list, and reads as modified in the kinds.
            let conflicted =
                session.state.current_status.as_ref().is_some_and(|status| status.conflicted_files.iter().any(|file| file == path));
            if conflicted {
                return file(FileStatus::Conflicted, None);
            }
            let kind = match &session.state.current_status {
                Some(status) => status.kinds.of(place, path),
                None => core_domain::ChangeKinds::default().of(place, path),
            };
            match (place, kind) {
                (FileDisposition::Staged, ChangeKind::Renamed) => file(FileStatus::Added, None),
                (_, kind) => file(kind.into(), None),
            }
        }
        None => match patch.or_else(|| session.patches.iter().find(|patch| patch.path == path)) {
            Some(patch) => file(patch.kind.into(), patch.old_path.clone()),
            None => file(FileStatus::Modified, None),
        },
    }
}

/// How the top bar draws the toggle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Toggle {
    pub label: &'static str,
    pub on: bool,
    pub enabled: bool,
    /// Why it cannot be pressed, when that needs saying.
    pub reason: Option<&'static str>,
}

pub(crate) fn toggle(found: bool, state: &DiffWindowState) -> Toggle {
    match state {
        DiffWindowState::Off => Toggle {
            label: LABEL,
            on: false,
            enabled: found,
            reason: (!found).then_some(NOT_BUILT),
        },
        DiffWindowState::Starting => Toggle { label: STARTING_LABEL, on: true, enabled: false, reason: None },
        DiffWindowState::On { .. } => Toggle { label: LABEL, on: true, enabled: true, reason: None },
    }
}

/// Used until the composition root hands over a launcher, and in tests: nothing to start.
pub(crate) struct NoDiffWindow;

impl DiffWindowLauncher for NoDiffWindow {
    fn found(&self) -> bool {
        false
    }

    fn launch(&self) -> Result<Launched, DomainError> {
        Err(DomainError::Unknown(NOT_BUILT.to_string()))
    }
}

/// Used until the composition root hands over the real one, and in tests: nothing starts.
pub(crate) struct NoEditor;

impl EditorLauncher for NoEditor {
    fn open(&self, _command: &str, _file: &Path, _line: u32) -> Result<(), DomainError> {
        Err(DomainError::Unknown("no editor can be started".to_string()))
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Starts the window and leaves its ends in `handoff`. Blocking: the launch waits for `hello`.
pub(crate) fn launch_into(launcher: &dyn DiffWindowLauncher, handoff: &Handoff) -> Result<(), DomainError> {
    land(launcher.launch(), || launcher.found(), handoff)
}

/// Leaves a launch's ends in `handoff`, or after a failed one what `found` says. Shared by both
/// windows; called on the launch thread.
pub(crate) fn land<L: Send + 'static>(
    launched: Result<L, DomainError>,
    found: impl FnOnce() -> bool,
    handoff: &Handoff<L>,
) -> Result<(), DomainError> {
    match launched {
        Ok(launched) => {
            // A launch nobody took (it cannot happen while the toggle waits) is let go off this thread.
            if let Some(stale) = lock(handoff).launched.replace(launched) {
                release(stale);
            }
            Ok(())
        }
        Err(error) => {
            let found = found();
            lock(handoff).found = Some(found);
            Err(error)
        }
    }
}

/// [`launch_into`] on a thread of its own. Nothing starts until the task is run.
pub(crate) async fn launch_in_background(
    launcher: Arc<dyn DiffWindowLauncher>,
    handoff: Handoff,
) -> Result<(), DomainError> {
    let (sender, receiver) = oneshot::channel();
    thread::spawn(move || {
        let _ = sender.send(launch_into(launcher.as_ref(), &handoff));
    });
    receiver.await.unwrap_or_else(|_| Err(DomainError::Unknown(stopped("it did not start"))))
}

/// Drops a window's ends on a thread: the sender's drop waits for the process to exit.
pub(crate) fn release<L: Send + 'static>(launched: L) {
    thread::spawn(move || drop(launched));
}

/// What an [`Outbox`] needs to know of the messages it queues.
pub(crate) trait Queued {
    /// Whether `self`, pushed now, makes `waiting` (not yet written) pointless, so that it is
    /// dropped from the queue.
    fn replaces(&self, waiting: &Self) -> bool;
    /// The message that lets the window go: nothing is queued after it.
    fn is_close(&self) -> bool;
}

impl Queued for ToWindow {
    fn replaces(&self, waiting: &Self) -> bool {
        let shows = |message: &Self| matches!(message, ToWindow::Show { .. } | ToWindow::Placeholder { .. });
        // Colours still waiting are for the diff a new one replaces.
        shows(self) && (shows(waiting) || matches!(waiting, ToWindow::Colours { .. }))
    }

    fn is_close(&self) -> bool {
        matches!(self, ToWindow::Close)
    }
}

/// What waits to be written to the window. A newer `Show` or `Placeholder` replaces one still
/// waiting, so a run of selections sends only the last; `Status`, `Settings` and `Close` keep
/// their place.
/// Nothing is queued after `Close`, or once the window cannot be written to.
/// `M` is the window's message type, the Diff window's unless said otherwise; which messages
/// replace which is that type's [`Queued`].
pub(crate) struct Outbox<M = ToWindow> {
    queue: Mutex<Queue<M>>,
    wake: Condvar,
}

struct Queue<M> {
    waiting: VecDeque<M>,
    /// `Close` was pushed: GitCthulhu let the window go.
    closed: bool,
    /// A write failed: the window is gone.
    broken: bool,
}

impl<M: Queued> Outbox<M> {
    pub(crate) fn new() -> Self {
        Self { queue: Mutex::new(Queue { waiting: VecDeque::new(), closed: false, broken: false }), wake: Condvar::new() }
    }

    /// Queue `message` for the writer. Never blocks for longer than the queue's lock.
    pub(crate) fn push(&self, message: M) {
        let mut queue = lock(&self.queue);
        if queue.closed || queue.broken {
            return;
        }
        queue.waiting.retain(|waiting| !message.replaces(waiting));
        if message.is_close() {
            queue.closed = true;
        }
        queue.waiting.push_back(message);
        drop(queue);
        self.wake.notify_one();
    }

    /// `Close` was pushed: what the window says from now on is not news.
    pub(crate) fn closed(&self) -> bool {
        lock(&self.queue).closed
    }

    /// The next message to write, waiting for one.
    fn next(&self) -> M {
        let mut queue = lock(&self.queue);
        loop {
            if let Some(message) = queue.waiting.pop_front() {
                return message;
            }
            queue = self.wake.wait(queue).unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn break_off(&self) {
        let mut queue = lock(&self.queue);
        queue.broken = true;
        queue.waiting.clear();
    }
}

/// Writes what is pushed to `outbox` until `Close` is written or a write fails, then drops
/// the sender, which closes the window's input. Blocking: the writer thread's loop.
// Only the tests call it now: the app's writer is `spawn_writer`, which goes by `write_with`.
#[cfg(test)]
fn write(outbox: &Outbox, mut sender: Box<dyn DiffWindowSender>) {
    write_with(outbox, move |message| sender.send(message));
}

/// [`write`] for either window: `send` writes one message, and owns the window's sender, which
/// is therefore dropped on the thread this runs on.
pub(crate) fn write_with<M: Queued>(outbox: &Outbox<M>, mut send: impl FnMut(&M) -> Result<(), DomainError>) {
    loop {
        let message = outbox.next();
        let last = message.is_close();
        if send(&message).is_err() {
            outbox.break_off();
            return;
        }
        if last {
            return;
        }
    }
}

/// An outbox whose writer thread owns `sender`.
pub(crate) fn spawn_writer(mut sender: Box<dyn DiffWindowSender>) -> Arc<Outbox> {
    spawn_writer_with(move |message| sender.send(message))
}

/// [`spawn_writer`] for either window: the writer thread owns `send`, and with it the sender.
pub(crate) fn spawn_writer_with<M: Queued + Send + 'static>(
    send: impl FnMut(&M) -> Result<(), DomainError> + Send + 'static,
) -> Arc<Outbox<M>> {
    let outbox = Arc::new(Outbox::new());
    let writing = Arc::clone(&outbox);
    thread::spawn(move || write_with(&writing, send));
    outbox
}

/// What the window says, read on a thread of its own, until its output ends or fails. Once
/// `outbox` is closed (GitCthulhu turned it off) nothing more is passed on, so a window being
/// closed cannot speak to the next one's state.
pub(crate) fn receiver_stream(
    mut receiver: Box<dyn DiffWindowReceiver>,
    outbox: Arc<Outbox>,
) -> impl iced::futures::Stream<Item = Option<Result<FromWindow, DomainError>>> {
    receiver_stream_with(move || receiver.receive(), outbox)
}

/// [`receiver_stream`] for either window: `receive` blocks for the next thing the window says
/// (`F`), and owns its receiver.
pub(crate) fn receiver_stream_with<F: Send + 'static, M: Queued + Send + 'static>(
    mut receive: impl FnMut() -> Option<Result<F, DomainError>> + Send + 'static,
    outbox: Arc<Outbox<M>>,
) -> impl iced::futures::Stream<Item = Option<Result<F, DomainError>>> {
    let (sender, stream) = mpsc::unbounded();
    thread::spawn(move || loop {
        let item = receive();
        if outbox.closed() {
            return;
        }
        let last = !matches!(item, Some(Ok(_)));
        if sender.unbounded_send(item).is_err() || last {
            return;
        }
    });
    stream
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::{AppSettings, Commit, DiffWindowLauncher, RepoStatus, Tag};
    use test_support::{FakeDiffWindow, FakeGitRepository};

    use crate::selection::Selection;

    #[test]
    fn a_new_diff_drops_the_colours_still_waiting_for_the_one_before() {
        let colours = ToWindow::Colours { seq: 1, colours: Default::default() };
        assert!(show(2).replaces(&colours));
        assert!(ToWindow::Placeholder { seq: 2, text: String::new() }.replaces(&colours));
        assert!(!colours.replaces(&show(1)), "the colours never replace the diff they are for");
        assert!(!colours.replaces(&colours.clone()));
    }

    fn show(seq: u64) -> ToWindow {
        ToWindow::Show {
            seq,
            repository: "repo".into(),
            path: "a.txt".into(),
            left_branch: None,
            right_branch: None,
            left_revision: "HEAD".into(),
            right_revision: "Index".into(),
            can_open: false,
            cannot_open_reason: None,
            status: FileStatus::Modified,
            old_path: None,
            left_text: String::new(),
            right_text: format!("{seq}\n"),
            left_absent: false,
            right_absent: false,
            hunks: Vec::new(),
            files: vec![WindowFile { path: "a.txt".into(), status: FileStatus::Modified, old_path: None }],
        }
    }

    // ---- Files to open ----

    /// A working tree with `a.txt` and `src/b.txt` in it, and `secret.txt` beside it.
    fn tree() -> (tempfile::TempDir, String) {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path().join("repo");
        std::fs::create_dir_all(root.join("src")).expect("folders");
        std::fs::write(root.join("a.txt"), "a").expect("a file");
        std::fs::write(root.join("src").join("b.txt"), "b").expect("a file");
        std::fs::write(folder.path().join("secret.txt"), "s").expect("a file");
        let root = root.to_string_lossy().into_owned();
        (folder, root)
    }

    #[test]
    fn a_working_file_is_an_absolute_path_below_the_root() {
        let (_folder, root) = tree();
        let wanted = std::path::absolute(Path::new(&root).join("src").join("b.txt")).expect("absolute");
        assert_eq!(working_file(&root, "src/b.txt"), Some(wanted));
        assert!(working_file(&root, "a.txt").is_some_and(|file| file.is_absolute()));
        for absent in ["gone.txt", "src", "", "src/gone/b.txt"] {
            assert_eq!(working_file(&root, absent), None, "{absent:?}");
        }
        assert_eq!(working_file("no such folder", "a.txt"), None);
    }

    #[test]
    fn a_path_that_leaves_the_working_tree_is_no_working_file() {
        let (folder, root) = tree();
        let secret = folder.path().join("secret.txt").to_string_lossy().into_owned();
        assert!(Path::new(&secret).is_file());
        let inside = Path::new(&root).join("a.txt").to_string_lossy().into_owned();
        for path in ["../secret.txt", "src/../../secret.txt", "src/../a.txt", "./../secret.txt", &secret, &inside, "/a.txt", "a\0.txt"] {
            assert_eq!(working_file(&root, path), None, "{path:?}");
        }
        #[cfg(windows)]
        for path in [r"..\secret.txt", r"\a.txt", "a.txt:stream", "a.txt::$DATA", "C:a.txt", r"\\?\C:\Windows\win.ini", "nul"] {
            assert_eq!(working_file(&root, path), None, "{path:?}");
        }
    }

    /// A folder link at `link` to `target`: a junction on Windows, which needs no rights.
    fn link_folder(link: &Path, target: &Path) {
        #[cfg(windows)]
        {
            #[expect(clippy::disallowed_methods, reason = "C1: a test makes a junction with cmd; there is no std call for one.")]
            let made = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .stdout(std::process::Stdio::null())
                .status()
                .expect("mklink runs");
            assert!(made.success());
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link).expect("a link");
    }

    #[test]
    fn a_link_out_of_the_working_tree_is_not_followed() {
        let (folder, root) = tree();
        let root_path = Path::new(&root);
        link_folder(&root_path.join("out"), folder.path());
        assert!(root_path.join("out").join("secret.txt").is_file(), "the link works");
        assert_eq!(working_file(&root, "out/secret.txt"), None);
        // One that stays inside is fine, as is a working tree reached through a link.
        link_folder(&root_path.join("in"), &root_path.join("src"));
        assert!(working_file(&root, "in/b.txt").is_some());
        link_folder(&folder.path().join("alias"), root_path);
        let alias = folder.path().join("alias").to_string_lossy().into_owned();
        assert!(working_file(&alias, "a.txt").is_some());
    }

    /// Makes a file link, or a folder link, at `link` with `target` as its text; `false`, said in
    /// the output, where this user may not. Nothing looks at the target. Windows follows only
    /// `\` in a link, as git writes it there.
    fn symlink(link: &Path, target: &str, folder: bool) -> bool {
        let target = if cfg!(windows) && !target.starts_with("//") { target.replace('/', "\\") } else { target.to_string() };
        #[cfg(windows)]
        let made = if folder {
            std::os::windows::fs::symlink_dir(target, link)
        } else {
            std::os::windows::fs::symlink_file(target, link)
        };
        #[cfg(unix)]
        let made = {
            let _ = folder;
            std::os::unix::fs::symlink(target, link)
        };
        if let Err(error) = &made {
            eprintln!("SKIPPED: this user cannot make links ({error})");
        }
        made.is_ok()
    }

    /// Whether `path` can be opened, and whether the check got as far as `canonicalize`, which
    /// opens what a link leads to (and so contacts the server in a UNC target).
    fn look(root: &str, path: &str) -> (bool, bool) {
        let followed = std::cell::Cell::new(false);
        let found = working_file_by(root, path, &|file| {
            followed.set(true);
            file.canonicalize()
        });
        (found.is_some(), followed.get())
    }

    const REFUSED_UNFOLLOWED: (bool, bool) = (false, false);
    const OPENS: (bool, bool) = (true, true);

    #[test]
    fn a_link_to_another_place_is_refused_without_being_followed() {
        let (folder, root) = tree();
        let at = |name: &str| Path::new(&root).join(name);
        if !symlink(&at("up.txt"), "../secret.txt", false) {
            return;
        }
        assert_eq!(look(&root, "up.txt"), REFUSED_UNFOLLOWED);
        assert!(symlink(&at("src").join("up.txt"), "../../secret.txt", false));
        assert_eq!(look(&root, "src/up.txt"), REFUSED_UNFOLLOWED);
        let secret = folder.path().join("secret.txt");
        assert!(symlink(&at("full.txt"), &secret.to_string_lossy(), false));
        assert_eq!(look(&root, "full.txt"), REFUSED_UNFOLLOWED);
        // Back in by the front door: `repo/../repo/a.txt` climbs out on the way.
        assert!(symlink(&at("round.txt"), "../repo/a.txt", false));
        assert_eq!(look(&root, "round.txt"), REFUSED_UNFOLLOWED);
        assert!(symlink(&at("gone.txt"), "nowhere.txt", false));
        assert_eq!(look(&root, "gone.txt"), REFUSED_UNFOLLOWED);

        #[cfg(windows)]
        for (index, target) in [
            r"\\localhost\no-such-share\x.txt",
            "//localhost/no-such-share/x.txt",
            r"\\?\UNC\localhost\no-such-share\x.txt",
            r"\\.\pipe\no-such-pipe",
            r"\\?\GLOBALROOT\Device\Mup\localhost\no-such-share\x.txt",
            r"\Windows\win.ini",
            r"Q:\x.txt",
            r"C:\Windows\win.ini",
        ]
        .into_iter()
        .enumerate()
        {
            let name = format!("away{index}.txt");
            assert!(symlink(&at(&name), target, false), "{target}");
            assert_eq!(look(&root, &name), REFUSED_UNFOLLOWED, "{target}");
            let name = format!("away{index}");
            assert!(symlink(&at(&name), target, true), "{target}");
            assert_eq!(look(&root, &format!("{name}/x.txt")), REFUSED_UNFOLLOWED, "a folder link to {target}");
        }
    }

    #[test]
    fn a_junction_out_is_refused_without_being_followed() {
        let (folder, root) = tree();
        link_folder(&Path::new(&root).join("out"), folder.path());
        assert_eq!(look(&root, "out/secret.txt"), REFUSED_UNFOLLOWED);
        link_folder(&Path::new(&root).join("in"), &Path::new(&root).join("src"));
        assert_eq!(look(&root, "in/b.txt"), OPENS);
    }

    #[test]
    fn a_chain_of_links_is_judged_by_its_end() {
        let (_folder, root) = tree();
        let at = |name: &str| Path::new(&root).join(name);
        let away = if cfg!(windows) { r"\\localhost\no-such-share\x.txt" } else { "/no-such-folder/x.txt" };
        if !symlink(&at("c.txt"), away, false) {
            return;
        }
        assert!(symlink(&at("src").join("b.lnk.txt"), "../c.txt", false));
        assert!(symlink(&at("a1.txt"), "src/b.lnk.txt", false));
        assert_eq!(look(&root, "a1.txt"), REFUSED_UNFOLLOWED);
        // The bad link may sit behind a folder link too.
        assert!(symlink(&at("folder"), "src", true));
        assert_eq!(look(&root, "folder/b.lnk.txt"), REFUSED_UNFOLLOWED);
        // A ring never ends.
        assert!(symlink(&at("ring1.txt"), "ring2.txt", false));
        assert!(symlink(&at("ring2.txt"), "ring1.txt", false));
        assert_eq!(look(&root, "ring1.txt"), REFUSED_UNFOLLOWED);
    }

    #[test]
    fn links_inside_the_tree_still_open() {
        let (folder, root) = tree();
        let at = |name: &str| Path::new(&root).join(name);
        if !symlink(&at("same.txt"), "a.txt", false) {
            return;
        }
        assert_eq!(look(&root, "same.txt"), OPENS);
        assert!(symlink(&at("src").join("up.txt"), "../a.txt", false));
        assert_eq!(look(&root, "src/up.txt"), OPENS);
        assert!(symlink(&at("folder"), "src", true));
        assert_eq!(look(&root, "folder/b.txt"), OPENS);
        // Whose parent is `..` behind a folder link? In doubt, no.
        assert_eq!(look(&root, "folder/up.txt"), REFUSED_UNFOLLOWED);
        assert!(symlink(&at("chain.txt"), "same.txt", false));
        assert_eq!(look(&root, "chain.txt"), OPENS);
        assert!(symlink(&at("full.txt"), &at("a.txt").to_string_lossy(), false));
        assert_eq!(look(&root, "full.txt"), OPENS);
        // A tree opened by another name for it: full targets may use either.
        link_folder(&folder.path().join("alias"), Path::new(&root));
        let alias = folder.path().join("alias").to_string_lossy().into_owned();
        assert_eq!(look(&alias, "full.txt"), OPENS);
        // Windows does not tell case apart.
        #[cfg(windows)]
        {
            assert!(symlink(&at("shout.txt"), &at("a.txt").to_string_lossy().to_uppercase(), false));
            assert_eq!(look(&root, "shout.txt"), OPENS);
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_name_windows_would_rewrite_is_no_working_file() {
        let (_folder, root) = tree();
        for path in ["a.txt.", "a.txt ", "a.txt. .", "src./b.txt", "src /b.txt"] {
            assert_eq!(look(&root, path), REFUSED_UNFOLLOWED, "{path:?}");
        }
    }

    // ---- The branch each side is on ----

    const TIP: &str = "ccccccc3333";
    const BASE: &str = "aaaaaaa1111";
    /// A loaded commit `main` does not reach, with no label on it.
    const ELSEWHERE: &str = "eeeeeee5555";

    fn branch(name: &str, tip: &str, is_remote: bool, is_head: bool) -> Branch {
        Branch { name: name.into(), is_remote, is_head, tip: tip.into(), ahead: 0, behind: 0 }
    }

    fn commit(id: &str, parents: &[&str]) -> Commit {
        Commit {
            id: id.into(),
            parent_ids: parents.iter().map(|parent| (*parent).to_string()).collect(),
            author: "a".into(),
            message: id.into(),
            timestamp: 0,
        }
    }

    /// [`session`] with `filter` added and the history filtered to it.
    fn filtered_to(filter: Branch) -> WorktreeSession {
        let mut session = session();
        session.branch_filter = Some(filter.name.clone());
        session.state.branches.push(filter);
        session
    }

    /// `main`, checked out at `TIP`, whose parent is `BASE`; `ELSEWHERE` is beside it.
    fn session() -> WorktreeSession {
        let mut session =
            WorktreeSession::new("repo".into(), Arc::new(FakeGitRepository::ok()), AppSettings::default());
        session.state.commits = vec![commit(ELSEWHERE, &[BASE]), commit(TIP, &[BASE]), commit(BASE, &[])];
        session.state.branches = vec![branch("main", TIP, false, true)];
        session.state.current_status = Some(RepoStatus {
            staged_files: Vec::new(),
            unstaged_files: Vec::new(),
            untracked_files: Vec::new(),
            tracking: None,
            head_commit_id: Some(TIP.into()),
            kinds: Default::default(),
            operation: None,
            conflicted_files: Vec::new(),
            rebase: None,
        });
        session
    }

    fn file(place: FileDisposition) -> DiffSource {
        DiffSource::File { path: "a.txt".into(), place }
    }

    fn commit_source(id: &str) -> DiffSource {
        DiffSource::Commit { id: id.into(), path: "a.txt".into() }
    }

    const PLACES: [FileDisposition; 3] =
        [FileDisposition::Staged, FileDisposition::Unstaged, FileDisposition::Untracked];

    /// The branches and revisions of the show for `selection`: left branch, right branch, left
    /// revision, right revision.
    fn sides(mut session: WorktreeSession, selection: Selection) -> (Option<String>, Option<String>, String, String) {
        session.selection = Some(selection);
        session.patches =
            vec![Patch { path: "a.txt".into(), hunks: Vec::new(), binary: false, kind: ChangeKind::Modified, old_path: None }];
        let texts = DiffTexts::Text { left: Some("a\n".into()), right: Some("b\n".into()) };
        match show_for(&session, DiffRead { texts, can_open: true }, 1, "repo").0 {
            ToWindow::Show {
                left_branch, right_branch, left_revision, right_revision, can_open, cannot_open_reason, ..
            } => {
                assert_eq!((can_open, cannot_open_reason), (true, None));
                (left_branch, right_branch, left_revision, right_revision)
            }
            other => panic!("a show, not {other:?}"),
        }
    }

    #[test]
    fn the_working_tree_names_the_checked_out_branch() {
        let mut session = session();
        // Neither a filter nor another branch at HEAD's commit changes what is checked out.
        session.branch_filter = Some("feature".into());
        session.state.branches.insert(0, branch("beside", TIP, false, false));
        for place in PLACES {
            assert_eq!(branch_for(&session, &file(place)).as_deref(), Some("main"), "{place:?}");
        }
    }

    #[test]
    fn a_detached_head_says_detached() {
        let mut session = session();
        session.state.branches[0].is_head = false;
        for place in PLACES {
            assert_eq!(branch_for(&session, &file(place)).as_deref(), Some("detached ccccccc"), "{place:?}");
        }
        // A commit is not on "detached": there is no checked-out branch to name.
        assert_eq!(branch_for(&session, &commit_source(BASE)), None);
        // The status, which holds HEAD's commit, is not read yet.
        session.state.current_status = None;
        assert_eq!(branch_for(&session, &file(FileDisposition::Unstaged)).as_deref(), Some("detached"));
    }

    #[test]
    fn a_head_not_known_to_be_detached_names_nothing() {
        // The status landed before the branches.
        let mut session = session();
        session.state.branches.clear();
        assert_eq!(branch_for(&session, &file(FileDisposition::Unstaged)), None);
        // No commits yet: the branch exists in name only, and is not listed.
        session.state.branches = vec![branch("origin/main", TIP, true, false)];
        session.state.current_status.as_mut().expect("read").head_commit_id = None;
        assert_eq!(branch_for(&session, &file(FileDisposition::Untracked)), None);
    }

    #[test]
    fn a_commit_with_a_branch_label_names_it() {
        let mut session = session();
        // The label wins over the filter and over the checked-out branch, which both reach it.
        session.branch_filter = Some("filtered".into());
        session.state.branches.push(branch("filtered", ELSEWHERE, false, false));
        let tag = |name: &str| Tag { name: name.into(), commit_id: BASE.into() };
        let named = |session: &mut WorktreeSession| {
            session.history_generation += 1;
            branch_for(session, &commit_source(BASE))
        };
        session.state.tags = vec![tag("v1"), tag("v2")];
        assert_eq!(named(&mut session).as_deref(), Some("v1"));
        session.state.branches.push(branch("origin/old", BASE, true, false));
        assert_eq!(named(&mut session).as_deref(), Some("origin/old"));
        session.state.branches.push(branch("old", BASE, false, false));
        session.state.branches.push(branch("older", BASE, false, false));
        assert_eq!(named(&mut session).as_deref(), Some("old"), "the first local one");
        // The graph puts the checked-out branch first.
        assert_eq!(branch_for(&session, &commit_source(TIP)).as_deref(), Some("main"));
        session.state.branches.insert(0, branch("beside", TIP, false, false));
        session.history_generation += 1;
        assert_eq!(branch_for(&session, &commit_source(TIP)).as_deref(), Some("main"));
    }

    #[test]
    fn a_commit_under_a_branch_filter_names_the_filter() {
        // `BASE` is on `main` too: the branch it is being viewed from wins.
        let session = filtered_to(branch("origin/feature", ELSEWHERE, true, false));
        assert_eq!(branch_for(&session, &commit_source(BASE)).as_deref(), Some("origin/feature"));
    }

    #[test]
    fn a_commit_off_the_filtered_branch_does_not_take_its_name() {
        let mut session = filtered_to(branch("feature", BASE, false, false));
        assert_eq!(branch_for(&session, &commit_source(ELSEWHERE)), None);
        // `main` moves on, so `TIP` has no label: it is still on `main`, not on `feature`.
        session.state.commits.insert(0, commit("ddddddd4444", &[TIP]));
        session.state.branches[0].tip = "ddddddd4444".into();
        session.history_generation += 1;
        assert_eq!(branch_for(&session, &commit_source(TIP)).as_deref(), Some("main"));
    }

    #[test]
    fn a_stash_off_the_filtered_branch_names_nothing() {
        let mut session = filtered_to(branch("feature", TIP, false, false));
        session.state.stashes =
            vec![core_domain::Stash { index: 0, message: "wip".into(), commit_id: "5555555aaaa".into() }];
        let (left, right, _, revision) = sides(session, Selection::Stash { index: 0, message: "wip".into(), commit_id: "5555555aaaa".into() });
        assert_eq!((left, right, revision.as_str()), (None, None, "5555555"));
    }

    #[test]
    fn a_filter_whose_tip_is_not_loaded_names_nothing() {
        let session = filtered_to(branch("origin/feature", "not-loaded", true, false));
        assert_eq!(branch_for(&session, &commit_source(ELSEWHERE)), None);
        // The checked-out branch is still known.
        assert_eq!(branch_for(&session, &commit_source(BASE)).as_deref(), Some("main"));
    }

    #[test]
    fn the_filtered_branch_is_walked_once_per_change_and_filter() {
        let mut session = filtered_to(branch("feature", TIP, false, false));
        session.state.commits.insert(0, commit("ddddddd4444", &[ELSEWHERE]));
        assert_eq!(branch_for(&session, &commit_source(ELSEWHERE)), None);
        // No change was announced, so the answer stands.
        session.state.branches[1].tip = "ddddddd4444".into();
        assert_eq!(branch_for(&session, &commit_source(ELSEWHERE)), None);
        // Another filter is worked out without a change to the history.
        session.state.branches.push(branch("other", "ddddddd4444", false, false));
        session.branch_filter = Some("other".into());
        assert_eq!(branch_for(&session, &commit_source(ELSEWHERE)).as_deref(), Some("other"));
        session.history_generation += 1;
        session.branch_filter = Some("feature".into());
        assert_eq!(branch_for(&session, &commit_source(ELSEWHERE)).as_deref(), Some("feature"));
    }

    #[test]
    fn a_commit_on_the_checked_out_branch_names_it() {
        assert_eq!(branch_for(&session(), &commit_source(BASE)).as_deref(), Some("main"));
    }

    #[test]
    fn the_loaded_history_is_walked_once_per_change() {
        let mut session = session();
        assert_eq!(branch_for(&session, &commit_source(ELSEWHERE)), None);
        // No change was announced, so the answer worked out for this history stands.
        session.state.branches[0].tip = ELSEWHERE.into();
        assert_eq!(branch_for(&session, &commit_source(ELSEWHERE)), None);
        session.history_generation += 1;
        assert_eq!(branch_for(&session, &commit_source(ELSEWHERE)).as_deref(), Some("main"));
    }

    #[test]
    fn no_branch_when_none_applies() {
        assert_eq!(branch_for(&session(), &commit_source(ELSEWHERE)), None);
        assert_eq!(branch_for(&session(), &commit_source("not-loaded")), None);
        let (left, right, ..) = sides(session(), Selection::Commit { id: ELSEWHERE.into() });
        assert_eq!((left, right), (None, None));
    }

    #[test]
    fn both_sides_take_the_same_branch() {
        let main = Some("main".to_string());
        let (left, right, ..) = sides(session(), Selection::Commit { id: BASE.into() });
        assert_eq!((left, right), (main.clone(), main.clone()));
        let (left, right, ..) =
            sides(session(), Selection::File { path: "a.txt".into(), place: FileDisposition::Staged });
        assert_eq!((left, right), (main.clone(), main));
    }

    #[test]
    fn revisions_are_sent_beside_the_labels() {
        let revisions = |selection: Selection| {
            let (.., left, right) = sides(session(), selection);
            (left, right)
        };
        let pair = |left: &str, right: &str| (left.to_string(), right.to_string());
        let file = |place| Selection::File { path: "a.txt".into(), place };
        assert_eq!(revisions(Selection::Commit { id: BASE.into() }), pair("aaaaaaa^", "aaaaaaa"));
        assert_eq!(revisions(file(FileDisposition::Staged)), pair("HEAD", "Index"));
        assert_eq!(revisions(file(FileDisposition::Unstaged)), pair("Index", "Working tree"));
        assert_eq!(revisions(file(FileDisposition::Untracked)), pair("(none)", "Working tree"));
    }

    // ---- The outbox ----

    #[test]
    fn the_outbox_keeps_only_the_latest_show() {
        let window = FakeDiffWindow::new(true);
        let (sender, _receiver) = window.launch().expect("launches");
        let outbox = Outbox::new();
        let status = ToWindow::Status { seq: 2, text: "Staged".into() };
        outbox.push(show(1));
        outbox.push(show(2));
        outbox.push(status.clone());
        outbox.push(show(3));
        outbox.push(ToWindow::Close);
        // Nothing after Close is sent: the window is going.
        outbox.push(show(4));
        write(&outbox, sender);
        assert_eq!(*window.sent.lock().expect("unpoisoned"), vec![status, show(3), ToWindow::Close]);
    }

    #[test]
    fn a_placeholder_and_a_show_replace_each_other() {
        let window = FakeDiffWindow::new(true);
        let (sender, _receiver) = window.launch().expect("launches");
        let outbox = Outbox::new();
        let placeholder = ToWindow::Placeholder { seq: 2, text: "Select a changed file or a commit to see its diff.".into() };
        outbox.push(show(1));
        outbox.push(placeholder.clone());
        outbox.push(ToWindow::Close);
        write(&outbox, sender);
        assert_eq!(*window.sent.lock().expect("unpoisoned"), vec![placeholder, ToWindow::Close]);
    }

    #[test]
    fn settings_neither_drop_nor_are_dropped_by_a_show() {
        let window = FakeDiffWindow::new(true);
        let (sender, _receiver) = window.launch().expect("launches");
        let outbox = Outbox::new();
        let settings = ToWindow::Settings(core_domain::WindowSettings { font_size: 15, ..Default::default() });
        outbox.push(show(1));
        outbox.push(settings.clone());
        outbox.push(show(2));
        outbox.push(ToWindow::Close);
        write(&outbox, sender);
        assert_eq!(*window.sent.lock().expect("unpoisoned"), vec![settings, show(2), ToWindow::Close]);
    }

    #[test]
    fn the_writer_thread_sends_what_is_pushed_after_it_starts() {
        let window = FakeDiffWindow::new(true);
        let (sender, _receiver) = window.launch().expect("launches");
        let outbox = spawn_writer(sender);
        outbox.push(show(1));
        outbox.push(ToWindow::Close);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !window.sent.lock().expect("unpoisoned").contains(&ToWindow::Close) {
            assert!(std::time::Instant::now() < deadline, "the writer never sent Close");
            std::thread::yield_now();
        }
        let sent = window.sent.lock().expect("unpoisoned").clone();
        assert_eq!(sent.last(), Some(&ToWindow::Close));
        assert!(sent.len() <= 2, "{sent:?}");
    }
}
