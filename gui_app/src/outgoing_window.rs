//! The Outgoing window: Cthulhu Resolve in `outgoing-window` mode, a second top-level window
//! that lists the commits a branch would push, the files of the commits selected in it and one
//! file's comparison. It is read-only, and it stays on the worktree it was opened for.
//!
//! The window draws and asks; everything is decided here. As with the Diff window
//! (`diff_window.rs`, whose outbox, writer and reader this shares) nothing may block the UI
//! thread: the launch, the list and each comparison are read on threads, and an answer for a
//! list, a selection or a file that is no longer the current one is dropped when it lands.

use std::path::Path;
use std::sync::Arc;

use core_domain::{
    outgoing_comparison, outgoing_files, outgoing_rows, DiffTexts, DomainError, FileStatus, FromOutgoing, Incoming,
    IncomingBasis, Outgoing, OutgoingBasis, OutgoingComparison, OutgoingDiff, OutgoingOpener, OutgoingReads,
    OutgoingSide, OutgoingWindowLauncher, OutgoingWindowLink, ReviewDirection, ToOutgoing, WindowHunk, REVISION_NONE,
};
use iced::Task;

use crate::app::{GitApp, Message};
use crate::diff_window::{
    land, receiver_stream_with, release, short_id, spawn_writer_with, working_file, Outbox, Queued, BINARY, IT_CLOSED,
    NOT_BUILT, NOT_IN_TREE, TOO_LARGE,
};
use crate::jobs::{error_message, in_background};

/// What every way in is called: the button beside Push, the palette and the menus.
pub(crate) const REVIEW_LABEL: &str = "Review outgoing commits";

/// The same for the Incoming window: the button beside Pull, the palette and the menus.
pub(crate) const REVIEW_INCOMING_LABEL: &str = "Review incoming commits";

/// Why there is nothing incoming to review: only a branch that follows a remote one has any.
pub(crate) const NO_UPSTREAM_TO_REVIEW: &str = "This branch follows no remote branch, so nothing can come in";

/// In place of the code when the file picked is not one the selection changes: the window
/// asked about a file of an older tree.
pub(crate) const NOT_IN_SELECTION: &str = "No selected commit changes this file.";

/// What the status line says when the window went away on its own.
pub(crate) fn stopped(direction: ReviewDirection, reason: &str) -> String {
    match direction {
        ReviewDirection::Outgoing => format!("The Outgoing window stopped: {reason}"),
        ReviewDirection::Incoming => format!("The Incoming window stopped: {reason}"),
    }
}

/// The message that carries `message` to the window of `direction`: the two windows are told
/// apart by the message's own kind, so an answer never lands in the other one.
fn wrap(direction: ReviewDirection, message: OutgoingMessage) -> Message {
    match direction {
        ReviewDirection::Outgoing => Message::Outgoing(message),
        ReviewDirection::Incoming => Message::Incoming(message),
    }
}

/// Where a finished launch leaves the window's ends, as the Diff window's does.
pub(crate) type Handoff = crate::diff_window::Handoff<OutgoingWindowLink>;

impl Queued for ToOutgoing {
    /// A new list makes what waits about the old one pointless; so does a selection's files to
    /// an older selection's files and code, and one file's code to another's.
    fn replaces(&self, waiting: &Self) -> bool {
        use ToOutgoing::{Files, Outgoing, Placeholder, Show};
        match self {
            Outgoing { .. } => matches!(waiting, Outgoing { .. } | Files { .. } | Show { .. } | Placeholder { .. } | ToOutgoing::Colours { .. }),
            Files { .. } => matches!(waiting, Files { .. } | Show { .. } | Placeholder { .. } | ToOutgoing::Colours { .. }),
            Show { .. } | Placeholder { .. } => matches!(waiting, Show { .. } | Placeholder { .. } | ToOutgoing::Colours { .. }),
            _ => false,
        }
    }

    fn is_close(&self) -> bool {
        matches!(self, ToOutgoing::Close)
    }
}

/// What the window is opened for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Target {
    /// The worktree's folder: where git is asked, and where a file is opened from.
    pub worktree: String,
    /// The repository's name, as tabs show it.
    pub repository: String,
    /// The branch asked for; `None` is whatever is checked out in `worktree`.
    pub branch: Option<String>,
    /// What to list: what the branch would push, or what a pull would bring it.
    pub direction: ReviewDirection,
}

/// What an Incoming list says besides its commits. All empty for an Outgoing one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct IncomingFacts {
    /// The upstream the branch follows, when that remote branch is gone.
    pub gone_upstream: Option<String>,
    /// How many commits the branch has that its upstream lacks.
    pub ahead: u32,
    /// When the repository was last fetched, in seconds since the epoch.
    pub fetched_at: Option<i64>,
}

/// An Incoming list as the window's plumbing holds every list: the commits and the upstream
/// they are on, with what only an Incoming list says beside them. The rules that work out
/// the files and the two sides of a comparison then serve both directions unchanged.
fn as_listed(incoming: Incoming) -> (Outgoing, IncomingFacts) {
    let Incoming { branch, basis, cut, commits, ahead, fetched_at } = incoming;
    let (basis, gone_upstream) = match basis {
        IncomingBasis::Upstream { name } => (OutgoingBasis::Upstream { name }, None),
        IncomingBasis::NoUpstream => (OutgoingBasis::NoRemote, None),
        IncomingBasis::Gone { name } => (OutgoingBasis::NoRemote, Some(name)),
    };
    // `try_from` and not `as`: a count too large for the protocol's number is its largest.
    let ahead = u32::try_from(ahead).unwrap_or(u32::MAX);
    (Outgoing { branch, basis, cut, commits }, IncomingFacts { gone_upstream, ahead, fetched_at })
}

/// The reads the window keeps for its worktree. Wrapped so a message can carry it: a message
/// must be `Debug` and `Clone`, and a `dyn` trait object is neither by itself.
#[derive(Clone)]
pub(crate) struct Reads(pub Arc<dyn OutgoingReads>);

impl std::fmt::Debug for Reads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Reads")
    }
}

/// What a background read of the list found, and the reads it used (opened by it the first time).
#[derive(Debug, Clone)]
pub(crate) struct ListRead {
    pub reads: Reads,
    pub outgoing: Outgoing,
    pub facts: IncomingFacts,
}

/// One comparison to read in the background: which list, selection and file it is for, so its
/// answer can be told from a later one's.
#[derive(Debug, Clone)]
pub(crate) struct CodeAsk {
    pub list: u64,
    pub selection: u64,
    pub path: String,
    pub comparison: OutgoingComparison,
    pub reads: Reads,
    pub worktree: String,
}

/// The texts and hunks of a comparison, and whether its file is in the worktree to open.
#[derive(Debug, Clone)]
pub(crate) struct CodeRead {
    pub diff: OutgoingDiff,
    pub can_open: bool,
}

/// What came of a [`CodeAsk`].
#[derive(Debug, Clone)]
pub(crate) struct CodeAnswer {
    pub list: u64,
    pub selection: u64,
    pub path: String,
    pub comparison: OutgoingComparison,
    pub result: Result<CodeRead, DomainError>,
}

/// The window while it is on.
pub(crate) struct On {
    pub outbox: Arc<Outbox<ToOutgoing>>,
    pub target: Target,
    /// Opened by the first read of the list for `target`, and kept: the window does not depend on
    /// a tab being loaded, or on its repository being the one on screen.
    pub reads: Option<Reads>,
    /// Numbers the reads of the list: an answer to an older one is dropped.
    pub asked: u64,
    /// Numbers the list on show; 0 until one is.
    pub list: u64,
    /// The list on show, so that the same one is not sent twice.
    pub outgoing: Option<Outgoing>,
    /// What the list on show says besides, when it is an Incoming one.
    pub facts: IncomingFacts,
    /// The window's number for its selection, and the commits in it.
    pub selection: u64,
    pub selected: Vec<String>,
    /// The file picked in the tree.
    pub picked: Option<String>,
}

impl On {
    fn new(outbox: Arc<Outbox<ToOutgoing>>, target: Target) -> Self {
        Self { outbox, target, reads: None, asked: 0, list: 0, outgoing: None, facts: IncomingFacts::default(), selection: 0, selected: Vec::new(), picked: None }
    }

    /// Point the window at another worktree or branch. What it shows stays until the new list
    /// is read; nothing asked of the old one is answered.
    fn retarget(&mut self, target: Target) {
        if self.target.worktree != target.worktree {
            self.reads = None;
        }
        self.target = target;
        // Even a list equal to the last is sent: its title names another target.
        self.outgoing = None;
    }

    /// The list was read. Sent unless it is the one on show already.
    fn list_read(&mut self, asked: u64, result: Result<ListRead, DomainError>) {
        if asked != self.asked {
            return;
        }
        let ListRead { reads, outgoing, facts } = match result {
            Ok(read) => read,
            Err(error) => {
                self.outbox.push(ToOutgoing::Status { text: error_message(&error) });
                return;
            }
        };
        self.reads = Some(reads);
        // The time of the last fetch is part of what is on show: a fetch that brought nothing
        // still moves it.
        if self.outgoing.as_ref() == Some(&outgoing) && self.facts == facts {
            return;
        }
        self.list += 1;
        // The window answers a new list with its selection; until then there is none.
        self.selected.clear();
        self.picked = None;
        let (commits, lanes) = outgoing_rows(&outgoing.commits);
        self.outbox.push(ToOutgoing::Outgoing {
            list: self.list,
            repository: self.target.repository.clone(),
            branch: outgoing.branch.clone(),
            basis: outgoing.basis.clone(),
            cut: outgoing.cut,
            lanes,
            commits,
            direction: self.target.direction,
            gone_upstream: facts.gone_upstream.clone(),
            ahead: facts.ahead,
            fetched_at: facts.fetched_at,
        });
        self.outgoing = Some(outgoing);
        self.facts = facts;
    }

    /// The window's selection changed: its files are worked out from the list, with no read.
    fn select(&mut self, list: u64, selection: u64, ids: Vec<String>) {
        let Some(outgoing) = self.outgoing.as_ref().filter(|_| list == self.list) else {
            return;
        };
        let files = outgoing_files(&outgoing.commits, &ids);
        self.selection = selection;
        self.selected = ids;
        self.picked = None;
        self.outbox.push(ToOutgoing::Files { list, selection, files });
    }

    /// The window picked a file of the current selection: what to read for it, if anything.
    fn pick(&mut self, list: u64, selection: u64, path: String) -> Option<CodeAsk> {
        if list != self.list || selection != self.selection {
            return None;
        }
        let ask = self.code_ask(&path);
        if ask.is_none() {
            self.outbox.push(ToOutgoing::Placeholder { list, selection, path: path.clone(), text: NOT_IN_SELECTION.to_string() });
        }
        self.picked = Some(path);
        ask
    }

    /// The comparison the current selection makes of `path`, ready to be read.
    pub(crate) fn code_ask(&self, path: &str) -> Option<CodeAsk> {
        let outgoing = self.outgoing.as_ref()?;
        let comparison = outgoing_comparison(&outgoing.commits, &self.selected, path)
            .filter(|comparison| comparison.left.is_some() || comparison.right.is_some())?;
        Some(CodeAsk {
            list: self.list,
            selection: self.selection,
            path: path.to_string(),
            comparison,
            reads: self.reads.clone()?,
            worktree: self.target.worktree.clone(),
        })
    }

    /// A comparison was read. Shown only if it is still the list, the selection and the file
    /// the window is on: a late answer never replaces what is on show. What comes back is the
    /// code that was shown, to be coloured as the panes here colour it.
    fn code_read(&mut self, answer: CodeAnswer) -> Option<ColourAsk> {
        let CodeAnswer { list, selection, path, comparison, result } = answer;
        if list != self.list || selection != self.selection || self.picked.as_deref() != Some(path.as_str()) {
            return None;
        }
        let placeholder = |text: String| ToOutgoing::Placeholder { list, selection, path: path.clone(), text };
        let message = match result {
            Err(error) => placeholder(error_message(&error)),
            Ok(CodeRead { diff: OutgoingDiff { texts: DiffTexts::Binary, .. }, .. }) => placeholder(BINARY.to_string()),
            Ok(CodeRead { diff: OutgoingDiff { texts: DiffTexts::TooLarge, .. }, .. }) => placeholder(TOO_LARGE.to_string()),
            Ok(CodeRead { diff: OutgoingDiff { texts: DiffTexts::Text { left, right }, hunks }, can_open }) => {
                let (status, old_path) = status_of(&comparison);
                ToOutgoing::Show {
                    list,
                    selection,
                    repository: self.target.repository.clone(),
                    path: path.clone(),
                    status,
                    old_path,
                    left_revision: revision(comparison.left.as_ref()),
                    right_revision: revision(comparison.right.as_ref()),
                    can_open,
                    cannot_open_reason: (!can_open).then(|| NOT_IN_TREE.to_string()),
                    left_absent: left.is_none(),
                    right_absent: right.is_none(),
                    left_text: left.unwrap_or_default(),
                    right_text: right.unwrap_or_default(),
                    hunks: hunks.iter().map(window_hunk).collect(),
                    note: note(&comparison),
                    marked: comparison.unselected_included.iter().chain(&comparison.selected_left_out).cloned().collect(),
                }
            }
        };
        let ask = match &message {
            ToOutgoing::Show { left_text, right_text, .. } => {
                Some(ColourAsk { list, selection, path: path.clone(), left: left_text.clone(), right: right_text.clone() })
            }
            _ => None,
        };
        self.outbox.push(message);
        ask
    }

    /// The code on show was coloured: sent if the window is still on that list, selection and
    /// file. `None` is a kind of file left to the window.
    fn colours_read(&mut self, answer: ColourAnswer) {
        let ColourAnswer { list, selection, path, colours } = answer;
        if list != self.list || selection != self.selection || self.picked.as_deref() != Some(path.as_str()) {
            return;
        }
        if let Some(colours) = colours {
            self.outbox.push(ToOutgoing::Colours { list, selection, path, colours });
        }
    }
}

/// The code of a `Show` that was sent, to colour.
#[derive(Debug, Clone)]
pub(crate) struct ColourAsk {
    pub list: u64,
    pub selection: u64,
    pub path: String,
    pub left: String,
    pub right: String,
}

/// What came of a [`ColourAsk`].
#[derive(Debug, Clone)]
pub(crate) struct ColourAnswer {
    pub list: u64,
    pub selection: u64,
    pub path: String,
    pub colours: Option<core_domain::CodeColours>,
}

/// Colours the code `ask` holds. Blocking.
pub(crate) fn read_colours(ask: ColourAsk) -> ColourAnswer {
    let ColourAsk { list, selection, path, left, right } = ask;
    let colours = crate::code_colours::window_colours(&path, &left, &right);
    ColourAnswer { list, selection, path, colours }
}

/// How the file of `comparison` changed, and where it was before: the rule `outgoing_files`
/// lists it by, so the header and the tree agree.
fn status_of(comparison: &OutgoingComparison) -> (FileStatus, Option<String>) {
    match (&comparison.left, &comparison.right) {
        (None, _) => (FileStatus::Added, None),
        (_, None) => (FileStatus::Deleted, None),
        (Some(left), Some(right)) if left.path != right.path => (FileStatus::Renamed, Some(left.path.clone())),
        _ => (FileStatus::Modified, None),
    }
}

/// What a side is called above the code: its commit's short id, or `(none)` for an absent one.
fn revision(side: Option<&OutgoingSide>) -> String {
    side.map_or_else(|| REVISION_NONE.to_string(), |side| short_id(&side.revision))
}

/// What the comparison holds besides the selected commits' own changes, in words; `None` when
/// it is exactly theirs.
fn note(comparison: &OutgoingComparison) -> Option<String> {
    let included = match comparison.unselected_included.len() {
        0 => None,
        1 => Some("Includes 1 commit not selected".to_string()),
        count => Some(format!("Includes {count} commits not selected")),
    };
    let left_out = match comparison.selected_left_out.len() {
        0 => None,
        1 => Some("1 selected commit on another line is not in this comparison".to_string()),
        count => Some(format!("{count} selected commits on another line are not in this comparison")),
    };
    match (included, left_out) {
        (Some(included), Some(left_out)) => Some(format!("{included}; {left_out}")),
        (included, left_out) => included.or(left_out),
    }
}

/// A hunk as the window places it. It offers nothing: these are commits, not the working tree.
fn window_hunk(hunk: &core_domain::Hunk) -> WindowHunk {
    match hunk.ranges() {
        Some(ranges) => WindowHunk {
            old_start: ranges.old_start,
            old_lines: ranges.old_lines,
            new_start: ranges.new_start,
            new_lines: ranges.new_lines,
            actions: Vec::new(),
        },
        None => WindowHunk { old_start: 0, old_lines: 0, new_start: 0, new_lines: 0, actions: Vec::new() },
    }
}

/// Where the window stands.
// Two exist, one for each direction, so the large variant costs nothing.
#[allow(clippy::large_enum_variant)]
pub(crate) enum OutgoingWindowState {
    Off,
    /// Launched, waiting for its `hello`; `target` is what it will show first.
    Starting { target: Target },
    On(On),
}

/// The window and what starts and feeds it. One value on the app, so a switch of repository
/// carries it across whole: the window is the app's, not the repository's.
pub(crate) struct OutgoingWindow {
    pub launcher: crate::OutgoingWindowKeeper,
    /// `launcher.found()`, asked when the launcher is set and after a failed launch (on its
    /// thread): the answer is a look at the disk, which the UI thread never takes.
    pub found: bool,
    pub opener: crate::OutgoingOpenerKeeper,
    pub state: OutgoingWindowState,
    pub handoff: Handoff,
}

impl Default for OutgoingWindow {
    /// Until the composition root hands the real ones over, and in tests: nothing to start.
    fn default() -> Self {
        Self {
            launcher: Arc::new(NoOutgoingWindow),
            found: false,
            opener: Arc::new(NoOutgoingWindow),
            state: OutgoingWindowState::Off,
            handoff: Default::default(),
        }
    }
}

impl OutgoingWindow {
    /// Tell the window its text size, font and colours, if it is on.
    pub(crate) fn send_settings(&self, settings: core_domain::WindowSettings) {
        if let OutgoingWindowState::On(on) = &self.state {
            on.outbox.push(ToOutgoing::Settings(settings));
        }
    }

    fn on(&mut self) -> Option<&mut On> {
        match &mut self.state {
            OutgoingWindowState::On(on) => Some(on),
            _ => None,
        }
    }
}

struct NoOutgoingWindow;

impl OutgoingWindowLauncher for NoOutgoingWindow {
    fn found(&self) -> bool {
        false
    }

    fn launch(&self) -> Result<OutgoingWindowLink, DomainError> {
        Err(DomainError::Unknown(NOT_BUILT.to_string()))
    }
}

impl OutgoingOpener for NoOutgoingWindow {
    fn open(&self, _worktree: &Path) -> Result<Box<dyn OutgoingReads>, DomainError> {
        Err(DomainError::Unknown("no repository can be opened".to_string()))
    }
}

/// Reads the list for `target`, opening its reads first when there are none yet. Blocking.
pub(crate) fn read_list(opener: &dyn OutgoingOpener, reads: Option<Reads>, target: &Target) -> Result<ListRead, DomainError> {
    let reads = match reads {
        Some(reads) => reads,
        // `Arc::from` turns the opener's `Box` into an `Arc`, which a read on another thread
        // can share with the window.
        None => Reads(Arc::from(opener.open(Path::new(&target.worktree))?)),
    };
    let (outgoing, facts) = match target.direction {
        ReviewDirection::Outgoing => (reads.0.outgoing(target.branch.as_deref())?, IncomingFacts::default()),
        ReviewDirection::Incoming => as_listed(reads.0.incoming(target.branch.as_deref())?),
    };
    Ok(ListRead { reads, outgoing, facts })
}

/// Reads the comparison `ask` names and looks for its file in the worktree. Blocking.
pub(crate) fn read_code(ask: CodeAsk) -> CodeAnswer {
    let CodeAsk { list, selection, path, comparison, reads, worktree } = ask;
    let result = reads
        .0
        .outgoing_diff(comparison.left.as_ref(), comparison.right.as_ref())
        .map(|diff| CodeRead { diff, can_open: working_file(&worktree, &path).is_some() });
    CodeAnswer { list, selection, path, comparison, result }
}

/// `job` on a thread of its own, started when the task is run and not before: an `async fn`
/// does nothing until its future is polled, where `in_background` alone starts its thread at
/// once.
async fn deferred<T: Send + 'static>(
    job: impl FnOnce() -> T + Send + 'static,
    interrupted: impl FnOnce() -> T + Send + 'static,
) -> T {
    in_background(job, interrupted).await
}

/// What the window's messages are to the app.
#[derive(Debug, Clone)]
pub(crate) enum OutgoingMessage {
    /// Open the window, or point the open one, at a worktree (`None`: the tab in front) and a
    /// branch (`None`: what is checked out there).
    Review { worktree: Option<String>, branch: Option<String> },
    /// The window started and said `hello` (its ends wait in the handoff), or why not.
    Started(Result<(), DomainError>),
    /// What the window said; `None` when its output ended.
    Event(Option<Result<FromOutgoing, DomainError>>),
    /// The list was read. `asked` is the read's number: an older read is dropped.
    ListRead { asked: u64, result: Result<ListRead, DomainError> },
    CodeRead(CodeAnswer),
    /// The code that was shown is coloured.
    ColoursRead(ColourAnswer),
    /// The window's Jump to Source started the editor, or why not, ready to show.
    EditorOpened(Result<(), String>),
}

impl GitApp {
    /// Hand over what starts the window and what opens a worktree's reads, and ask once
    /// whether the window is built.
    pub(crate) fn set_outgoing_window(&mut self, launcher: crate::OutgoingWindowKeeper, opener: crate::OutgoingOpenerKeeper) {
        // Asked once, and true of both: the Incoming window is the same program.
        let found = launcher.found();
        for window in [&mut self.outgoing, &mut self.incoming] {
            window.found = found;
            window.launcher = Arc::clone(&launcher);
            window.opener = Arc::clone(&opener);
        }
    }

    /// The window that lists `direction`. There is one of each, so both can be open together.
    fn review_window(&mut self, direction: ReviewDirection) -> &mut OutgoingWindow {
        match direction {
            ReviewDirection::Outgoing => &mut self.outgoing,
            ReviewDirection::Incoming => &mut self.incoming,
        }
    }

    pub(crate) fn on_outgoing(&mut self, message: OutgoingMessage) -> Task<Message> {
        self.on_review(ReviewDirection::Outgoing, message)
    }

    /// A message of the Outgoing or the Incoming window: the same steps on that window.
    pub(crate) fn on_review(&mut self, direction: ReviewDirection, message: OutgoingMessage) -> Task<Message> {
        match message {
            OutgoingMessage::Review { worktree, branch } => self.review_outgoing(direction, worktree, branch),
            OutgoingMessage::Started(result) => self.outgoing_started(direction, result),
            OutgoingMessage::Event(event) => self.outgoing_event(direction, event),
            OutgoingMessage::ListRead { asked, result } => {
                if let Some(on) = self.review_window(direction).on() {
                    on.list_read(asked, result);
                }
                Task::none()
            }
            OutgoingMessage::CodeRead(answer) => {
                let Some(ask) = self.review_window(direction).on().and_then(|on| on.code_read(answer)) else {
                    return Task::none();
                };
                // The window draws the code at once, coloured as it can; these follow.
                let lost = ColourAnswer { list: ask.list, selection: ask.selection, path: ask.path.clone(), colours: None };
                let read = crate::jobs::in_background(move || read_colours(ask), move || lost);
                Task::perform(read, move |answer| wrap(direction, OutgoingMessage::ColoursRead(answer)))
            }
            OutgoingMessage::ColoursRead(answer) => {
                if let Some(on) = self.review_window(direction).on() {
                    on.colours_read(answer);
                }
                Task::none()
            }
            OutgoingMessage::EditorOpened(result) => {
                if let Err(reason) = result {
                    if let Some(on) = self.review_window(direction).on() {
                        on.outbox.push(ToOutgoing::Status { text: reason.clone() });
                    }
                    self.error = Some(reason);
                }
                Task::none()
            }
        }
    }

    /// Open the window for a worktree and a branch, or point the open one at them: the process
    /// is reused. A second ask while it starts changes what it will show first.
    fn review_outgoing(&mut self, direction: ReviewDirection, worktree: Option<String>, branch: Option<String>) -> Task<Message> {
        let Some(worktree) = worktree.or_else(|| self.active_session().map(|session| session.path.clone())) else {
            return Task::none();
        };
        let repository = crate::session::basename(self.repository_root_path().unwrap_or(&worktree)).to_string();
        let target = Target { worktree, repository, branch, direction };
        let window = self.review_window(direction);
        match &mut window.state {
            OutgoingWindowState::Off if !window.found => {
                self.error = Some(NOT_BUILT.to_string());
                Task::none()
            }
            OutgoingWindowState::Off => {
                window.state = OutgoingWindowState::Starting { target };
                let launcher = Arc::clone(&window.launcher);
                let handoff = Arc::clone(&window.handoff);
                // The launch waits for `hello`, so it runs on a thread of its own.
                let launch = deferred(
                    move || land(launcher.launch(), || launcher.found(), &handoff),
                    move || Err(DomainError::Unknown(stopped(direction, "it did not start"))),
                );
                Task::perform(launch, move |result| wrap(direction, OutgoingMessage::Started(result)))
            }
            OutgoingWindowState::Starting { target: waiting } => {
                *waiting = target;
                Task::none()
            }
            OutgoingWindowState::On(on) => {
                on.retarget(target);
                self.read_review_list(direction)
            }
        }
    }

    fn outgoing_started(&mut self, direction: ReviewDirection, result: Result<(), DomainError>) -> Task<Message> {
        let (launched, found) = {
            let mut landing = self.review_window(direction).handoff.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (landing.launched.take(), landing.found.take())
        };
        if let Some(found) = found {
            self.review_window(direction).found = found;
        }
        let target = match std::mem::replace(&mut self.review_window(direction).state, OutgoingWindowState::Off) {
            OutgoingWindowState::Starting { target } => target,
            other => {
                // Nobody is waiting for this window any more.
                self.review_window(direction).state = other;
                if let Some(launched) = launched {
                    release(launched);
                }
                return Task::none();
            }
        };
        match (result, launched) {
            (Ok(()), Some((mut sender, mut receiver))) => {
                // The closures own the window's ends, so both are dropped on their threads.
                let outbox = spawn_writer_with(move |message: &ToOutgoing| sender.send(message));
                let stream = receiver_stream_with(move || receiver.receive(), Arc::clone(&outbox));
                self.review_window(direction).state = OutgoingWindowState::On(On::new(outbox, target));
                self.tell_window_settings(false, true);
                let events = Task::run(stream, move |event| wrap(direction, OutgoingMessage::Event(event)));
                Task::batch([events, self.read_review_list(direction)])
            }
            (Ok(()), None) => {
                self.error = Some(stopped(direction, IT_CLOSED));
                Task::none()
            }
            (Err(error), launched) => {
                if let Some(launched) = launched {
                    release(launched);
                }
                self.error = Some(error_message(&error));
                Task::none()
            }
        }
    }

    /// Read the window's list again, in the background: after it starts or is pointed elsewhere,
    /// on its Refresh, and after every git action GitCthulhu finishes. Nothing while it is not on.
    pub(crate) fn read_outgoing_list(&mut self) -> Task<Message> {
        Task::batch([self.read_review_list(ReviewDirection::Outgoing), self.read_review_list(ReviewDirection::Incoming)])
    }

    /// Read the list of the window of `direction` again, if it is on.
    fn read_review_list(&mut self, direction: ReviewDirection) -> Task<Message> {
        let opener = Arc::clone(&self.review_window(direction).opener);
        let Some(on) = self.review_window(direction).on() else {
            return Task::none();
        };
        on.asked += 1;
        let asked = on.asked;
        let (reads, target) = (on.reads.clone(), on.target.clone());
        let read = deferred(
            move || read_list(opener.as_ref(), reads, &target),
            || Err(DomainError::Unknown("reading the commits was interrupted".to_string())),
        );
        Task::perform(read, move |result| wrap(direction, OutgoingMessage::ListRead { asked, result }))
    }

    /// What the window said: a selection, a file picked or to open, a refresh, a new text size,
    /// or its going away.
    fn outgoing_event(&mut self, direction: ReviewDirection, event: Option<Result<FromOutgoing, DomainError>>) -> Task<Message> {
        let Some(on) = self.review_window(direction).on() else {
            return Task::none();
        };
        match event {
            Some(Ok(FromOutgoing::SelectCommits { list, selection, ids })) => {
                on.select(list, selection, ids);
                Task::none()
            }
            Some(Ok(FromOutgoing::PickFile { list, selection, path })) => match on.pick(list, selection, path) {
                Some(ask) => {
                    // If the thread dies, the answer is still one for this ask.
                    let lost = CodeAnswer {
                        list: ask.list,
                        selection: ask.selection,
                        path: ask.path.clone(),
                        comparison: ask.comparison.clone(),
                        result: Err(DomainError::Unknown("reading the comparison was interrupted".to_string())),
                    };
                    let read = deferred(move || read_code(ask), move || lost);
                    Task::perform(read, move |answer| wrap(direction, OutgoingMessage::CodeRead(answer)))
                }
                None => Task::none(),
            },
            Some(Ok(FromOutgoing::OpenFile { path, line })) => {
                let root = on.target.worktree.clone();
                let opening = crate::jobs::open_file_in_background(
                    Arc::clone(&self.editor),
                    self.settings.editor_command.clone(),
                    root,
                    path,
                    line,
                );
                Task::perform(opening, move |result| wrap(direction, OutgoingMessage::EditorOpened(result)))
            }
            Some(Ok(FromOutgoing::Refresh)) => self.read_review_list(direction),
            // Only a window of before each file had its own zoom says this: zooming changes no setting.
            Some(Ok(FromOutgoing::SetFontSize { .. })) => Task::none(),
            Some(Ok(FromOutgoing::SetWrap { wrap })) => self.window_chose_wrap(wrap, false),
            Some(Ok(FromOutgoing::Closed)) => self.outgoing_off(direction, None),
            // `hello` was read by the launch; another is nothing to act on.
            Some(Ok(FromOutgoing::Hello { .. })) => Task::none(),
            Some(Err(error)) => self.outgoing_off(direction, Some(stopped(direction, &error_message(&error)))),
            None => self.outgoing_off(direction, Some(stopped(direction, IT_CLOSED))),
        }
    }

    /// Let the window go. `error` is put on the status line as it is.
    fn outgoing_off(&mut self, direction: ReviewDirection, error: Option<String>) -> Task<Message> {
        if let OutgoingWindowState::On(on) = std::mem::replace(&mut self.review_window(direction).state, OutgoingWindowState::Off) {
            // The writer sends it, then drops the sender on its own thread and exits.
            on.outbox.push(ToOutgoing::Close);
        }
        if error.is_some() {
            self.error = error;
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use core_domain::{Hunk, OutgoingBasis, OutgoingCommit, OutgoingFile, WindowFile};
    use test_support::{FakeGitRepository, FakeOutgoingOpener, FakeOutgoingReads, FakeOutgoingWindow};

    use super::*;

    const BASE: &str = "0000000base";
    const OLDEST: &str = "aaaaaaa1111";
    const MIDDLE: &str = "bbbbbbb2222";
    const NEWEST: &str = "ccccccc3333";

    fn commit(id: &str, parent: &str, files: &[(&str, FileStatus)]) -> OutgoingCommit {
        OutgoingCommit {
            id: id.into(),
            parent_ids: vec![parent.into()],
            summary: format!("Change {id}"),
            author: "G".into(),
            time: 1_800_000_000,
            files: files.iter().map(|(path, status)| OutgoingFile { path: (*path).into(), old_path: None, status: *status }).collect(),
        }
    }

    /// Three commits on `main` ahead of `origin/main`, newest first: all change `a.txt`, and
    /// the middle one adds `b.txt`.
    fn three_ahead() -> Outgoing {
        Outgoing {
            branch: Some("main".into()),
            basis: OutgoingBasis::Upstream { name: "origin/main".into() },
            cut: false,
            commits: vec![
                commit(NEWEST, MIDDLE, &[("a.txt", FileStatus::Modified)]),
                commit(MIDDLE, OLDEST, &[("a.txt", FileStatus::Modified), ("b.txt", FileStatus::Added)]),
                commit(OLDEST, BASE, &[("a.txt", FileStatus::Modified)]),
            ],
        }
    }

    fn all() -> Vec<String> {
        vec![NEWEST.into(), MIDDLE.into(), OLDEST.into()]
    }

    /// An app with a repository open, a window that can start and reads that list [`three_ahead`].
    struct Fixture {
        app: GitApp,
        window: Arc<FakeOutgoingWindow>,
        opener: Arc<FakeOutgoingOpener>,
    }

    fn fixture() -> Fixture {
        let window = Arc::new(FakeOutgoingWindow::new(true));
        let opener = Arc::new(FakeOutgoingOpener::with(FakeOutgoingReads::with(three_ahead())));
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.set_outgoing_window(Arc::clone(&window) as crate::OutgoingWindowKeeper, Arc::clone(&opener) as crate::OutgoingOpenerKeeper);
        Fixture { app, window, opener }
    }

    fn say(app: &mut GitApp, message: OutgoingMessage) {
        let _ = app.update(Message::Outgoing(message));
    }

    fn hear(app: &mut GitApp, event: FromOutgoing) {
        say(app, OutgoingMessage::Event(Some(Ok(event))));
    }

    fn review(worktree: Option<&str>, branch: Option<&str>) -> OutgoingMessage {
        OutgoingMessage::Review { worktree: worktree.map(Into::into), branch: branch.map(Into::into) }
    }

    fn on(app: &GitApp) -> &On {
        match &app.outgoing.state {
            OutgoingWindowState::On(on) => on,
            _ => panic!("the window is not on"),
        }
    }

    /// Runs the launch the open asked for, here rather than on a thread, and reports it.
    fn finish_launch(app: &mut GitApp) {
        let launcher = Arc::clone(&app.outgoing.launcher);
        let launched = land(launcher.launch(), || launcher.found(), &app.outgoing.handoff);
        say(app, OutgoingMessage::Started(launched));
    }

    /// Runs the read of the list that was asked for last, here, and reports it.
    fn finish_list(fixture: &mut Fixture) {
        let (asked, reads, target) = {
            let on = on(&fixture.app);
            (on.asked, on.reads.clone(), on.target.clone())
        };
        let result = read_list(fixture.opener.as_ref(), reads, &target);
        say(&mut fixture.app, OutgoingMessage::ListRead { asked, result });
    }

    /// Runs the read of the current selection's comparison of `path`, here, and reports it.
    fn finish_code(app: &mut GitApp, path: &str) {
        let ask = on(app).code_ask(path).expect("something to read");
        say(app, OutgoingMessage::CodeRead(read_code(ask)));
    }

    /// Opens the window for the tab in front and lets its first list land.
    fn opened() -> Fixture {
        let mut fixture = fixture();
        say(&mut fixture.app, review(None, None));
        finish_launch(&mut fixture.app);
        finish_list(&mut fixture);
        fixture
    }

    /// The same, with every commit selected, as the window does on its first list.
    fn opened_with_all_selected() -> Fixture {
        let mut fixture = opened();
        hear(&mut fixture.app, FromOutgoing::SelectCommits { list: 1, selection: 1, ids: all() });
        fixture
    }

    /// Everything the window has been sent so far, settings aside. The writer is a thread, so
    /// a marker is queued behind what is waiting and waited for.
    fn sent(fixture: &Fixture) -> Vec<ToOutgoing> {
        static MARKERS: AtomicUsize = AtomicUsize::new(0);
        let marker = ToOutgoing::Status { text: format!("marker {}", MARKERS.fetch_add(1, Ordering::Relaxed)) };
        on(&fixture.app).outbox.push(marker.clone());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let sent = fixture.window.sent.lock().expect("unpoisoned").clone();
            if sent.contains(&marker) {
                let is_marker = |message: &ToOutgoing| matches!(message, ToOutgoing::Status { text } if text.starts_with("marker "));
                return sent.into_iter().filter(|message| !is_marker(message) && !matches!(message, ToOutgoing::Settings(_))).collect();
            }
            assert!(std::time::Instant::now() < deadline, "the writer never caught up: {sent:?}");
            std::thread::yield_now();
        }
    }

    fn lists(sent: &[ToOutgoing]) -> Vec<u64> {
        sent.iter().filter_map(|message| if let ToOutgoing::Outgoing { list, .. } = message { Some(*list) } else { None }).collect()
    }

    fn shows(sent: &[ToOutgoing]) -> Vec<&ToOutgoing> {
        sent.iter().filter(|message| matches!(message, ToOutgoing::Show { .. } | ToOutgoing::Placeholder { .. })).collect()
    }

    #[test]
    fn opening_sends_the_list() {
        let mut fixture = fixture();
        say(&mut fixture.app, review(None, None));
        assert!(matches!(fixture.app.outgoing.state, OutgoingWindowState::Starting { .. }));
        finish_launch(&mut fixture.app);
        // It is told how to look as soon as it is on.
        assert!(fixture.window.sent.lock().expect("unpoisoned").iter().all(|message| !matches!(message, ToOutgoing::Outgoing { .. })));
        finish_list(&mut fixture);

        let worktree = fixture.app.session().path.clone();
        let sent = sent(&fixture);
        let [ToOutgoing::Outgoing { list, repository, branch, basis, cut, lanes, commits, direction, gone_upstream, ahead, fetched_at }] = sent.as_slice() else {
            panic!("one list, not {sent:?}");
        };
        assert_eq!((*list, branch.as_deref(), *cut), (1, Some("main"), false));
        assert_eq!((*direction, gone_upstream, *ahead, *fetched_at), (ReviewDirection::Outgoing, &None, 0, None), "an Outgoing list says nothing of a pull");
        assert_eq!(repository, crate::session::basename(&worktree));
        assert_eq!(*basis, OutgoingBasis::Upstream { name: "origin/main".into() });
        assert_eq!(commits.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), [NEWEST, MIDDLE, OLDEST]);
        assert_eq!((commits[0].summary.as_str(), *lanes), ("Change ccccccc3333", 1));
        // The tab in front, and what is checked out there.
        assert_eq!(*fixture.opener.opened.lock().expect("unpoisoned"), vec![std::path::PathBuf::from(&worktree)]);
        assert_eq!(*fixture.opener.reads.outgoing_asks.lock().expect("unpoisoned"), vec![None]);
        assert!(fixture.window.sent.lock().expect("unpoisoned").iter().any(|message| matches!(message, ToOutgoing::Settings(_))));
    }

    /// What a pull would bring `main`: the fixture's three commits, with two of its own that
    /// `origin/main` lacks, as of a fetch at 1,700,000,000.
    fn three_behind() -> Incoming {
        let Outgoing { branch, cut, commits, .. } = three_ahead();
        Incoming { branch, basis: IncomingBasis::Upstream { name: "origin/main".into() }, cut, commits, ahead: 2, fetched_at: Some(1_700_000_000) }
    }

    fn incoming_on(app: &GitApp) -> &On {
        match &app.incoming.state {
            OutgoingWindowState::On(on) => on,
            _ => panic!("the Incoming window is not on"),
        }
    }

    /// Opens the Incoming window for the tab in front and lets its first list land.
    fn open_incoming(fixture: &mut Fixture) {
        let _ = fixture.app.update(Message::Incoming(review(None, None)));
        let launcher = Arc::clone(&fixture.app.incoming.launcher);
        let launched = land(launcher.launch(), || launcher.found(), &fixture.app.incoming.handoff);
        let _ = fixture.app.update(Message::Incoming(OutgoingMessage::Started(launched)));
        finish_incoming_list(fixture);
    }

    /// Runs the read of the Incoming list that was asked for last, here, and reports it.
    fn finish_incoming_list(fixture: &mut Fixture) {
        let (asked, reads, target) = {
            let on = incoming_on(&fixture.app);
            (on.asked, on.reads.clone(), on.target.clone())
        };
        let result = read_list(fixture.opener.as_ref(), reads, &target);
        let _ = fixture.app.update(Message::Incoming(OutgoingMessage::ListRead { asked, result }));
    }

    /// Every list the Incoming window has been sent so far, waited for as `sent` waits.
    fn incoming_lists(fixture: &Fixture) -> Vec<ToOutgoing> {
        let marker = ToOutgoing::Status { text: "marker of the incoming window".to_string() };
        incoming_on(&fixture.app).outbox.push(marker.clone());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let sent = fixture.window.sent.lock().expect("unpoisoned").clone();
            if sent.contains(&marker) {
                let incoming = |message: &ToOutgoing| matches!(message, ToOutgoing::Outgoing { direction: ReviewDirection::Incoming, .. });
                return sent.into_iter().filter(incoming).collect();
            }
            assert!(std::time::Instant::now() < deadline, "the writer never caught up: {sent:?}");
            std::thread::yield_now();
        }
    }

    #[test]
    fn the_incoming_window_lists_what_a_pull_would_bring_and_says_what_only_it_knows() {
        let mut fixture = fixture();
        *fixture.opener.reads.incoming_result.lock().expect("unpoisoned") = Ok(three_behind());
        open_incoming(&mut fixture);

        let lists = incoming_lists(&fixture);
        let [ToOutgoing::Outgoing { list, branch, basis, commits, direction, gone_upstream, ahead, fetched_at, .. }] = lists.as_slice() else {
            panic!("one list, not {lists:?}");
        };
        assert_eq!((*list, branch.as_deref(), *direction), (1, Some("main"), ReviewDirection::Incoming));
        assert_eq!(*basis, OutgoingBasis::Upstream { name: "origin/main".into() });
        assert_eq!(commits.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), [NEWEST, MIDDLE, OLDEST]);
        assert_eq!((gone_upstream, *ahead, *fetched_at), (&None, 2, Some(1_700_000_000)));
        // The incoming read was asked, of what is checked out, and the outgoing one was not.
        assert_eq!(*fixture.opener.reads.incoming_asks.lock().expect("unpoisoned"), vec![None]);
        assert!(fixture.opener.reads.outgoing_asks.lock().expect("unpoisoned").is_empty());
        // The Outgoing window is a window of its own, and was not opened by this.
        assert!(matches!(fixture.app.outgoing.state, OutgoingWindowState::Off));
    }

    #[test]
    fn an_upstream_that_is_gone_is_named_to_the_incoming_window() {
        let mut fixture = fixture();
        let gone = Incoming { basis: IncomingBasis::Gone { name: "origin/main".into() }, commits: Vec::new(), ahead: 0, ..three_behind() };
        *fixture.opener.reads.incoming_result.lock().expect("unpoisoned") = Ok(gone);
        open_incoming(&mut fixture);

        let lists = incoming_lists(&fixture);
        let [ToOutgoing::Outgoing { basis, commits, gone_upstream, .. }] = lists.as_slice() else {
            panic!("one list, not {lists:?}");
        };
        assert_eq!((basis, commits.len(), gone_upstream.as_deref()), (&OutgoingBasis::NoRemote, 0, Some("origin/main")));
    }

    #[test]
    fn both_windows_are_open_together_and_each_reads_its_own_list_again() {
        let mut fixture = opened();
        *fixture.opener.reads.incoming_result.lock().expect("unpoisoned") = Ok(three_behind());
        open_incoming(&mut fixture);
        assert!(matches!(fixture.app.outgoing.state, OutgoingWindowState::On(_)), "opening one leaves the other");
        assert_eq!(*fixture.window.launches.lock().expect("unpoisoned"), 2, "a process each");

        // A fetch brought nothing new: only its time moved, and the Incoming window is told.
        let later = Incoming { fetched_at: Some(1_700_000_600), ..three_behind() };
        *fixture.opener.reads.incoming_result.lock().expect("unpoisoned") = Ok(later);
        let _ = fixture.app.read_outgoing_list();
        assert_eq!((on(&fixture.app).asked, incoming_on(&fixture.app).asked), (2, 2), "both lists are read again");
        finish_list(&mut fixture);
        finish_incoming_list(&mut fixture);

        let lists = incoming_lists(&fixture);
        // The first list may have been replaced in the queue before it was written.
        assert!(matches!(lists.last(), Some(ToOutgoing::Outgoing { list: 2, fetched_at: Some(1_700_000_600), .. })), "{lists:?}");
        let outgoing = sent(&fixture);
        let out_lists: Vec<&ToOutgoing> = outgoing.iter().filter(|m| matches!(m, ToOutgoing::Outgoing { direction: ReviewDirection::Outgoing, .. })).collect();
        assert!(matches!(out_lists.as_slice(), [ToOutgoing::Outgoing { list: 1, .. }]), "the Outgoing list did not change, so it is not sent again: {out_lists:?}");
    }

    #[test]
    fn closing_the_incoming_window_leaves_the_outgoing_one_on() {
        let mut fixture = opened();
        open_incoming(&mut fixture);
        let _ = fixture.app.update(Message::Incoming(OutgoingMessage::Event(Some(Ok(FromOutgoing::Closed)))));
        assert!(matches!(fixture.app.incoming.state, OutgoingWindowState::Off));
        assert!(matches!(fixture.app.outgoing.state, OutgoingWindowState::On(_)));
    }

    #[test]
    fn opening_says_when_resolve_is_not_built_and_when_the_list_cannot_be_read() {
        let mut fixture = fixture();
        fixture.app.outgoing.found = false;
        say(&mut fixture.app, review(None, None));
        assert!(matches!(fixture.app.outgoing.state, OutgoingWindowState::Off));
        assert_eq!(fixture.app.error.as_deref(), Some(NOT_BUILT));

        let mut fixture = self::fixture();
        *fixture.opener.reads.outgoing_result.lock().expect("unpoisoned") = Err(DomainError::Unknown("not a repository".into()));
        say(&mut fixture.app, review(None, None));
        finish_launch(&mut fixture.app);
        finish_list(&mut fixture);
        assert_eq!(sent(&fixture), [ToOutgoing::Status { text: "not a repository".into() }]);
    }

    #[test]
    fn selecting_sends_the_files() {
        let mut fixture = opened_with_all_selected();
        let file = |path: &str, status| WindowFile { path: path.into(), status, old_path: None };
        let wanted = ToOutgoing::Files {
            list: 1,
            selection: 1,
            files: vec![file("a.txt", FileStatus::Modified), file("b.txt", FileStatus::Added)],
        };
        assert_eq!(sent(&fixture).last(), Some(&wanted));

        hear(&mut fixture.app, FromOutgoing::SelectCommits { list: 1, selection: 2, ids: vec![NEWEST.into()] });
        let wanted = ToOutgoing::Files { list: 1, selection: 2, files: vec![file("a.txt", FileStatus::Modified)] };
        assert_eq!(sent(&fixture).last(), Some(&wanted));
        // Worked out from the list: git was not asked again.
        assert!(fixture.opener.reads.outgoing_diff_asks.lock().expect("unpoisoned").is_empty());
        assert_eq!(fixture.opener.reads.outgoing_asks.lock().expect("unpoisoned").len(), 1);

        // A selection made on a list that has been replaced is not answered.
        hear(&mut fixture.app, FromOutgoing::SelectCommits { list: 7, selection: 3, ids: all() });
        assert_eq!(sent(&fixture).last(), Some(&wanted));
    }

    #[test]
    fn picking_a_file_sends_its_comparison() {
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::write(folder.path().join("a.txt"), "now").expect("a file");
        let worktree = folder.path().to_string_lossy().into_owned();
        let mut fixture = fixture();
        *fixture.opener.reads.outgoing_diff_result.lock().expect("unpoisoned") = Ok(OutgoingDiff {
            texts: DiffTexts::Text { left: Some("one\n".into()), right: Some("one\ntwo\n".into()) },
            hunks: vec![Hunk { header: "@@ -1 +1,2 @@".into(), lines: Vec::new() }],
        });
        say(&mut fixture.app, review(Some(&worktree), None));
        finish_launch(&mut fixture.app);
        finish_list(&mut fixture);
        hear(&mut fixture.app, FromOutgoing::SelectCommits { list: 1, selection: 1, ids: all() });

        hear(&mut fixture.app, FromOutgoing::PickFile { list: 1, selection: 1, path: "a.txt".into() });
        finish_code(&mut fixture.app, "a.txt");
        let side = |revision: &str, path: &str| Some(OutgoingSide { revision: revision.into(), path: path.into() });
        assert_eq!(*fixture.opener.reads.outgoing_diff_asks.lock().expect("unpoisoned"), vec![(side(BASE, "a.txt"), side(NEWEST, "a.txt"))]);
        let repository = on(&fixture.app).target.repository.clone();
        let wanted = ToOutgoing::Show {
            list: 1,
            selection: 1,
            repository,
            path: "a.txt".into(),
            status: FileStatus::Modified,
            old_path: None,
            // Short ids: the commit before the oldest selected one, and the newest.
            left_revision: "0000000".into(),
            right_revision: "ccccccc".into(),
            can_open: true,
            cannot_open_reason: None,
            left_text: "one\n".into(),
            right_text: "one\ntwo\n".into(),
            left_absent: false,
            right_absent: false,
            // Read-only: a hunk offers nothing.
            hunks: vec![WindowHunk { old_start: 1, old_lines: 1, new_start: 1, new_lines: 2, actions: Vec::new() }],
            note: None,
            marked: Vec::new(),
        };
        assert_eq!(sent(&fixture).last(), Some(&wanted));

        // A file the selection added has no left side, and one the worktree lacks cannot be opened.
        *fixture.opener.reads.outgoing_diff_result.lock().expect("unpoisoned") =
            Ok(OutgoingDiff { texts: DiffTexts::Text { left: None, right: Some("new\n".into()) }, hunks: Vec::new() });
        hear(&mut fixture.app, FromOutgoing::PickFile { list: 1, selection: 1, path: "b.txt".into() });
        finish_code(&mut fixture.app, "b.txt");
        let sent_now = sent(&fixture);
        let Some(ToOutgoing::Show { status, left_revision, right_revision, left_absent, can_open, cannot_open_reason, .. }) = sent_now.last() else {
            panic!("a show, not {:?}", sent_now.last());
        };
        assert_eq!((*status, left_revision.as_str(), right_revision.as_str(), *left_absent), (FileStatus::Added, "(none)", "bbbbbbb", true));
        assert_eq!((*can_open, cannot_open_reason.as_deref()), (false, Some("The file is not in the working tree")));

        // A binary file, and a read that failed, are said in place of the code.
        *fixture.opener.reads.outgoing_diff_result.lock().expect("unpoisoned") = Ok(OutgoingDiff { texts: DiffTexts::Binary, hunks: Vec::new() });
        hear(&mut fixture.app, FromOutgoing::PickFile { list: 1, selection: 1, path: "a.txt".into() });
        finish_code(&mut fixture.app, "a.txt");
        let placeholder = |text: &str| ToOutgoing::Placeholder { list: 1, selection: 1, path: "a.txt".into(), text: text.into() };
        assert_eq!(sent(&fixture).last(), Some(&placeholder("Binary file: no text diff.")));
        *fixture.opener.reads.outgoing_diff_result.lock().expect("unpoisoned") = Err(DomainError::Unknown("no such object".into()));
        finish_code(&mut fixture.app, "a.txt");
        assert_eq!(sent(&fixture).last(), Some(&placeholder("no such object")));
        // A file of an older tree is not one of this selection's.
        hear(&mut fixture.app, FromOutgoing::PickFile { list: 1, selection: 1, path: "gone.txt".into() });
        let gone = ToOutgoing::Placeholder { list: 1, selection: 1, path: "gone.txt".into(), text: NOT_IN_SELECTION.into() };
        assert_eq!(sent(&fixture).last(), Some(&gone));
    }

    #[test]
    fn the_codes_colours_follow_its_show_and_late_ones_are_dropped() {
        let mut fixture = opened_with_all_selected();
        hear(&mut fixture.app, FromOutgoing::PickFile { list: 1, selection: 1, path: "a.txt".into() });
        finish_code(&mut fixture.app, "a.txt");
        let sent_now = sent(&fixture);
        let Some(ToOutgoing::Show { left_text, right_text, .. }) = shows(&sent_now).last().copied() else { panic!("a show: {sent_now:?}") };
        let ask = ColourAsk { list: 1, selection: 1, path: "a.txt".into(), left: left_text.clone(), right: right_text.clone() };
        let answer = read_colours(ask);
        let colours = answer.colours.clone().expect("plain text has a grammar");
        assert_eq!(colours.right.len(), right_text.lines().count(), "a line of runs for each line");

        say(&mut fixture.app, OutgoingMessage::ColoursRead(answer.clone()));
        let wanted = ToOutgoing::Colours { list: 1, selection: 1, path: "a.txt".into(), colours };
        assert_eq!(sent(&fixture).last(), Some(&wanted), "after the show");

        // Another file is picked: colours for the one before are not sent.
        hear(&mut fixture.app, FromOutgoing::PickFile { list: 1, selection: 1, path: "b.txt".into() });
        say(&mut fixture.app, OutgoingMessage::ColoursRead(answer.clone()));
        // Nor for an older selection, nor when the kind of file is left to the window.
        hear(&mut fixture.app, FromOutgoing::SelectCommits { list: 1, selection: 2, ids: all() });
        hear(&mut fixture.app, FromOutgoing::PickFile { list: 1, selection: 2, path: "a.txt".into() });
        say(&mut fixture.app, OutgoingMessage::ColoursRead(answer));
        say(&mut fixture.app, OutgoingMessage::ColoursRead(ColourAnswer { list: 1, selection: 2, path: "a.txt".into(), colours: None }));
        let count = sent(&fixture).iter().filter(|message| matches!(message, ToOutgoing::Colours { .. })).count();
        assert_eq!(count, 1);

        // A new code or list makes colours still waiting pointless.
        let waiting = wanted;
        assert!(ToOutgoing::Placeholder { list: 1, selection: 2, path: "a.txt".into(), text: String::new() }.replaces(&waiting));
        assert!(ToOutgoing::Files { list: 1, selection: 2, files: vec![] }.replaces(&waiting));
        assert!(!waiting.replaces(&waiting.clone()));
    }

    #[test]
    fn a_late_answer_for_an_old_selection_is_dropped() {
        let mut fixture = opened_with_all_selected();
        hear(&mut fixture.app, FromOutgoing::PickFile { list: 1, selection: 1, path: "a.txt".into() });
        let late = read_code(on(&fixture.app).code_ask("a.txt").expect("something to read"));

        // The selection moves on before the first read lands.
        hear(&mut fixture.app, FromOutgoing::SelectCommits { list: 1, selection: 2, ids: vec![NEWEST.into()] });
        hear(&mut fixture.app, FromOutgoing::PickFile { list: 1, selection: 2, path: "a.txt".into() });
        finish_code(&mut fixture.app, "a.txt");
        say(&mut fixture.app, OutgoingMessage::CodeRead(late));
        let sent_now = sent(&fixture);
        let shown = shows(&sent_now);
        assert!(matches!(shown.as_slice(), [ToOutgoing::Show { selection: 2, right_revision, left_revision, .. }] if right_revision == "ccccccc" && left_revision == "bbbbbbb"), "{shown:?}");

        // A pick made on the old selection is not read at all.
        hear(&mut fixture.app, FromOutgoing::PickFile { list: 1, selection: 1, path: "b.txt".into() });
        assert_eq!(on(&fixture.app).picked.as_deref(), Some("a.txt"));

        // Nor does an answer for a file that is no longer the one picked replace the one that is.
        hear(&mut fixture.app, FromOutgoing::SelectCommits { list: 1, selection: 3, ids: all() });
        hear(&mut fixture.app, FromOutgoing::PickFile { list: 1, selection: 3, path: "a.txt".into() });
        let late = read_code(on(&fixture.app).code_ask("a.txt").expect("something to read"));
        hear(&mut fixture.app, FromOutgoing::PickFile { list: 1, selection: 3, path: "b.txt".into() });
        finish_code(&mut fixture.app, "b.txt");
        say(&mut fixture.app, OutgoingMessage::CodeRead(late));
        let sent_now = sent(&fixture);
        assert!(matches!(shows(&sent_now).last(), Some(ToOutgoing::Show { selection: 3, path, .. }) if path == "b.txt"));

        // A list read that was overtaken by a later ask is dropped too.
        let stale = on(&fixture.app).asked;
        let _ = fixture.app.read_outgoing_list();
        let mut newer = three_ahead();
        newer.commits.remove(0);
        let reads = on(&fixture.app).reads.clone().expect("kept");
        say(&mut fixture.app, OutgoingMessage::ListRead { asked: stale, result: Ok(ListRead { reads, outgoing: newer, facts: IncomingFacts::default() }) });
        assert_eq!(lists(&sent(&fixture)), [1]);
    }

    #[test]
    fn gaps_are_said_in_the_note() {
        let mut fixture = opened();
        // The newest and the oldest, with the middle one left out.
        hear(&mut fixture.app, FromOutgoing::SelectCommits { list: 1, selection: 1, ids: vec![NEWEST.into(), OLDEST.into()] });
        hear(&mut fixture.app, FromOutgoing::PickFile { list: 1, selection: 1, path: "a.txt".into() });
        finish_code(&mut fixture.app, "a.txt");
        let sent_now = sent(&fixture);
        let Some(ToOutgoing::Show { note, marked, left_revision, right_revision, .. }) = sent_now.last() else {
            panic!("a show, not {:?}", sent_now.last());
        };
        assert_eq!(note.as_deref(), Some("Includes 1 commit not selected"));
        assert_eq!(*marked, vec![MIDDLE.to_string()]);
        assert_eq!((left_revision.as_str(), right_revision.as_str()), ("0000000", "ccccccc"));
    }

    #[test]
    fn the_note_counts_both_kinds_of_commit() {
        let comparison = |included: &[&str], left_out: &[&str]| OutgoingComparison {
            left: None,
            right: None,
            unselected_included: included.iter().map(|id| (*id).to_string()).collect(),
            selected_left_out: left_out.iter().map(|id| (*id).to_string()).collect(),
        };
        assert_eq!(note(&comparison(&[], &[])), None);
        assert_eq!(note(&comparison(&["a", "b"], &[])).as_deref(), Some("Includes 2 commits not selected"));
        assert_eq!(
            note(&comparison(&[], &["c"])).as_deref(),
            Some("1 selected commit on another line is not in this comparison")
        );
        assert_eq!(
            note(&comparison(&["a"], &["c", "d"])).as_deref(),
            Some("Includes 1 commit not selected; 2 selected commits on another line are not in this comparison")
        );
    }

    #[test]
    fn an_unchanged_list_is_not_sent_again() {
        let mut fixture = opened_with_all_selected();
        hear(&mut fixture.app, FromOutgoing::Refresh);
        assert_eq!(on(&fixture.app).asked, 2, "the Refresh button reads again");
        finish_list(&mut fixture);
        // A git action that finished reads again as well, whatever came of it.
        let key = fixture.app.session().key();
        let _ = fixture.app.update(Message::UndoCommitFinished(key, Err(DomainError::Unknown("refused".into()))));
        assert_eq!(on(&fixture.app).asked, 3);
        finish_list(&mut fixture);
        assert_eq!(lists(&sent(&fixture)), [1], "the same list, sent once");
        assert_eq!(on(&fixture.app).selected, all(), "and the selection stands");

        // A commit was pushed away: the list changed, and is sent under the next number.
        let mut fewer = three_ahead();
        fewer.commits.remove(2);
        *fixture.opener.reads.outgoing_result.lock().expect("unpoisoned") = Ok(fewer);
        hear(&mut fixture.app, FromOutgoing::Refresh);
        finish_list(&mut fixture);
        let sent_now = sent(&fixture);
        assert_eq!(lists(&sent_now), [1, 2]);
        assert!(matches!(sent_now.last(), Some(ToOutgoing::Outgoing { list: 2, commits, .. }) if commits.len() == 2));
    }

    #[test]
    fn a_second_open_retargets_the_same_window() {
        let mut fixture = opened_with_all_selected();
        // Let the writer send the first list: one still waiting would be replaced by the next.
        assert_eq!(lists(&sent(&fixture)), [1]);
        say(&mut fixture.app, review(Some(r"D:\elsewhere\wt"), Some("topic")));
        assert_eq!(on(&fixture.app).asked, 2);
        finish_list(&mut fixture);

        assert_eq!(*fixture.window.launches.lock().expect("unpoisoned"), 1, "the window is reused");
        let sent_now = sent(&fixture);
        // The commits are the same; the list is sent all the same, as its title is another's.
        assert_eq!(lists(&sent_now), [1, 2]);
        assert!(matches!(sent_now.last(), Some(ToOutgoing::Outgoing { list: 2, .. })));
        assert_eq!(fixture.opener.opened.lock().expect("unpoisoned").last(), Some(&std::path::PathBuf::from(r"D:\elsewhere\wt")));
        // The branch is asked for by name: nothing is checked out.
        assert_eq!(fixture.opener.reads.outgoing_asks.lock().expect("unpoisoned").last(), Some(&Some("topic".to_string())));
        assert_eq!(on(&fixture.app).target.branch.as_deref(), Some("topic"));

        // Asked for again while it starts, it starts once, on what was asked for last.
        let mut fixture = self::fixture();
        say(&mut fixture.app, review(None, None));
        say(&mut fixture.app, review(None, Some("topic")));
        finish_launch(&mut fixture.app);
        assert_eq!(on(&fixture.app).target.branch.as_deref(), Some("topic"));
        assert_eq!(*fixture.window.launches.lock().expect("unpoisoned"), 1);
    }

    #[test]
    fn the_window_survives_a_switch_of_repository() {
        let mut fixture = opened_with_all_selected();
        let target = on(&fixture.app).target.clone();
        let other = crate::app::tests::opened(Arc::new(FakeGitRepository::ok()));
        let _ = fixture.app.update(Message::RepositoryOpened(r"D:\other".to_string(), Ok(other)));

        // Still on, on the worktree it was opened for, with its own reads and its selection.
        assert_eq!(on(&fixture.app).target, target);
        assert_eq!(on(&fixture.app).selected, all());
        hear(&mut fixture.app, FromOutgoing::PickFile { list: 1, selection: 1, path: "a.txt".into() });
        finish_code(&mut fixture.app, "a.txt");
        hear(&mut fixture.app, FromOutgoing::Refresh);
        finish_list(&mut fixture);
        let sent_now = sent(&fixture);
        assert!(matches!(shows(&sent_now).as_slice(), [ToOutgoing::Show { path, .. }] if path == "a.txt"));
        assert!(!sent_now.contains(&ToOutgoing::Close));
        assert_eq!(fixture.opener.opened.lock().expect("unpoisoned").len(), 1, "nothing was opened again");
        assert_eq!(*fixture.window.launches.lock().expect("unpoisoned"), 1);
    }

    #[test]
    fn the_window_going_away_turns_it_off() {
        let mut fixture = opened();
        let window = Arc::clone(&fixture.window);
        hear(&mut fixture.app, FromOutgoing::Closed);
        assert!(matches!(fixture.app.outgoing.state, OutgoingWindowState::Off));
        assert_eq!(fixture.app.error, None, "closed by the user: nothing to report");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !window.sent.lock().expect("unpoisoned").contains(&ToOutgoing::Close) {
            assert!(std::time::Instant::now() < deadline, "the writer never sent Close");
            std::thread::yield_now();
        }

        let mut fixture = opened();
        say(&mut fixture.app, OutgoingMessage::Event(None));
        assert!(matches!(fixture.app.outgoing.state, OutgoingWindowState::Off));
        assert_eq!(fixture.app.error.as_deref(), Some("The Outgoing window stopped: it closed"));
        // What a window that is gone still says is nothing to act on.
        hear(&mut fixture.app, FromOutgoing::Refresh);
        assert!(matches!(fixture.app.outgoing.state, OutgoingWindowState::Off));
    }

    #[test]
    fn wrap_flipped_in_the_window_is_the_one_choice_of_settings() {
        let mut fixture = opened();
        assert!(!fixture.app.settings.look.wrap_code, "off until chosen");
        hear(&mut fixture.app, FromOutgoing::SetWrap { wrap: true });
        assert!(fixture.app.settings.look.wrap_code);
        assert!(fixture.app.session().state.settings.look.wrap_code, "kept with the settings");
        hear(&mut fixture.app, FromOutgoing::SetWrap { wrap: false });
        assert!(!fixture.app.settings.look.wrap_code);
    }

    #[test]
    fn zooming_in_a_window_of_before_changes_no_setting() {
        let mut fixture = opened();
        let before = fixture.app.settings.clone();
        hear(&mut fixture.app, FromOutgoing::SetFontSize { size: 20 });
        assert_eq!(fixture.app.settings, before);
    }

    #[test]
    fn the_action_is_offered_while_git_is_busy() {
        use crate::actions::{availability, touches_git, ActionContext, ActionId, ACTIONS};
        let spec = ACTIONS.iter().find(|spec| spec.id == ActionId::ReviewOutgoing).expect("in the catalogue");
        assert_eq!((spec.label, spec.category), ("Review outgoing commits", "Git"));
        // It only reads: a running action, a load or an open dialog does not hold it back.
        assert!(!touches_git(ActionId::ReviewOutgoing));
        let busy = ActionContext { has_session: true, busy: true, loading: true, modal_open: true, ..ActionContext::default() };
        assert_eq!(availability(ActionId::ReviewOutgoing, &busy), Ok(()));
        assert!(availability(ActionId::Push, &busy).is_err());
        assert!(availability(ActionId::ReviewOutgoing, &ActionContext::default()).is_err(), "it needs a repository");

        // From the palette it opens the window for the tab in front.
        let mut fixture = fixture();
        let message = fixture.app.message_for(ActionId::ReviewOutgoing);
        let _ = fixture.app.update(message);
        assert!(matches!(&fixture.app.outgoing.state, OutgoingWindowState::Starting { target } if target.branch.is_none() && target.worktree == fixture.app.session().path));
    }

    #[test]
    fn a_newer_list_or_selection_replaces_what_waits_to_be_written() {
        let outbox: Outbox<ToOutgoing> = Outbox::new();
        let list = |list| ToOutgoing::Outgoing { list, repository: "r".into(), branch: None, basis: OutgoingBasis::NoRemote, cut: false, lanes: 0, commits: Vec::new(), direction: ReviewDirection::Outgoing, gone_upstream: None, ahead: 0, fetched_at: None };
        let files = |selection| ToOutgoing::Files { list: 2, selection, files: Vec::new() };
        let placeholder = |path: &str| ToOutgoing::Placeholder { list: 2, selection: 2, path: path.into(), text: String::new() };
        let status = ToOutgoing::Status { text: "kept".into() };
        outbox.push(list(1));
        outbox.push(files(1));
        outbox.push(status.clone());
        outbox.push(list(2));
        outbox.push(files(1));
        outbox.push(placeholder("a"));
        outbox.push(files(2));
        outbox.push(placeholder("a"));
        outbox.push(placeholder("b"));
        outbox.push(ToOutgoing::Close);
        outbox.push(list(3));
        let window = FakeOutgoingWindow::new(true);
        let (mut sender, _receiver) = window.launch().expect("launches");
        // The writer's own loop, run here: the `Close` pushed above ends it.
        crate::diff_window::write_with(&outbox, move |message| sender.send(message));
        assert_eq!(*window.sent.lock().expect("unpoisoned"), vec![status, list(2), files(2), placeholder("b"), ToOutgoing::Close]);
    }
}
