//! The Diff window: Cthulhu Resolve in `diff-window` mode, a second top-level window that
//! shows the selected change while the Diff pane steps aside.
//!
//! Nothing here may block the UI thread. The launch runs on its own thread; what GitCthulhu
//! says to the window goes through an [`Outbox`] that a writer thread empties; what the window
//! says comes back as a stream. The writer owns the sender, so the sender (whose drop waits for
//! the process) is dropped there too.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;

use core_domain::{
    ChangeKind, DiffSource, DiffTexts, DiffWindowLauncher, DiffWindowReceiver, DiffWindowSender, DomainError, FileDisposition,
    FileStatus, FromWindow, Hunk, HunkAction, Patch, ToWindow, WindowFile, WindowHunk,
};
use iced::futures::channel::{mpsc, oneshot};

use crate::jobs::PatchQuery;
use crate::session::{SessionId, WorktreeSession};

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
/// ends are not.
#[derive(Default)]
pub(crate) struct Landing {
    pub launched: Option<Launched>,
    /// After a failed launch: whether the window is still there to start, asked on the launch
    /// thread so the UI thread never looks at the disk.
    pub found: Option<bool>,
}

pub(crate) type Handoff = Arc<Mutex<Landing>>;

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
    pub(crate) fn show(&mut self, message: ToWindow, status: Option<&str>, basis: Option<Basis>) {
        let Self::On { outbox, seq, last, basis: kept, .. } = self else {
            return;
        };
        *kept = basis;
        // `last` carries `seq`: numbered alike, the two compare on their content alone.
        let message = numbered(message, *seq);
        if last.as_ref() == Some(&message) {
            return;
        }
        *seq += 1;
        let message = numbered(message, *seq);
        outbox.push(message.clone());
        if let Some(text) = status {
            outbox.push(ToWindow::Status { seq: *seq, text: text.to_string() });
        }
        *last = Some(message);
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

    /// Tell the window its text size. Not about the diff on show, so `seq` stays.
    pub(crate) fn send_settings(&self, font_size: u8) {
        if let Self::On { outbox, .. } = self {
            outbox.push(ToWindow::Settings { font_size });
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
        | ToWindow::Status { seq: number, .. } => *number = seq,
        ToWindow::Settings { .. } | ToWindow::Close => {}
    }
    message
}

/// The window, with nothing selected or a selection that has no diff (a branch, a remote).
pub(crate) const PLACEHOLDER: &str = "Select a changed file or a commit to see its diff.";
pub(crate) const BINARY: &str = "Binary file: no text diff.";
pub(crate) const TOO_LARGE: &str = "Too large to show here (over 4 MiB).";
/// A request made on a diff the window no longer shows.
pub(crate) const STALE: &str = "The diff changed: try again";

/// A short commit id, as the panes' labels show it.
const SHORT_ID: usize = 7;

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
            let patch = focused.or_else(|| session.patches.first())?;
            Some(DiffSource::Commit { id, path: patch.path.clone() })
        }
    }
}

/// The message for `session`'s selection, read as `texts`, and the status line that goes with
/// it. A binary or too-large file is a placeholder saying so; inside a commit of several files
/// it is a `Show` with no text instead, so the window keeps the list, and the status says it.
pub(crate) fn show_for(
    session: &WorktreeSession,
    texts: DiffTexts,
    seq: u64,
    repository: &str,
) -> (ToWindow, Option<&'static str>) {
    let Some(source) = diff_source(session) else {
        return (ToWindow::Placeholder { seq, text: PLACEHOLDER.to_string() }, None);
    };
    let (path, place, left_label, right_label) = match &source {
        DiffSource::File { path, place } => {
            let (left, right) = match place {
                FileDisposition::Staged => ("HEAD", "Index"),
                FileDisposition::Unstaged => ("Index", "Working tree"),
                FileDisposition::Untracked => ("(none)", "Working tree"),
            };
            (path.clone(), Some(*place), left.to_string(), right.to_string())
        }
        DiffSource::Commit { id, path } => {
            let short: String = id.chars().take(SHORT_ID).collect();
            (path.clone(), None, format!("{short}^"), short)
        }
    };
    let mut files: Vec<WindowFile> =
        session.patches.iter().map(|patch| window_file(session, place, &patch.path, Some(patch))).collect();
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
        left_label: left_label.clone(),
        right_label: right_label.clone(),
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
/// status, except that a staged rename is sent as added with no old path: `file_patch` limits
/// `diff --cached` to the new name, so its diff is against an empty `HEAD:<path>`. A file in a
/// commit, stash or tag takes its patch's kind and old path: `patch` when the caller has it in
/// hand, else the session's patch for `path`.
fn window_file(session: &WorktreeSession, place: Option<FileDisposition>, path: &str, patch: Option<&Patch>) -> WindowFile {
    let file = |status: FileStatus, old_path: Option<String>| WindowFile { path: path.to_string(), status, old_path };
    match place {
        Some(place) => {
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

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Starts the window and leaves its ends in `handoff`. Blocking: the launch waits for `hello`.
pub(crate) fn launch_into(launcher: &dyn DiffWindowLauncher, handoff: &Handoff) -> Result<(), DomainError> {
    match launcher.launch() {
        Ok(launched) => {
            // A launch nobody took (it cannot happen while the toggle waits) is let go off this thread.
            if let Some(stale) = lock(handoff).launched.replace(launched) {
                release(stale);
            }
            Ok(())
        }
        Err(error) => {
            let found = launcher.found();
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
pub(crate) fn release(launched: Launched) {
    thread::spawn(move || drop(launched));
}

/// What waits to be written to the window. A newer `Show` or `Placeholder` replaces one still
/// waiting, so a run of selections sends only the last; `Status`, `Settings` and `Close` keep
/// their place.
/// Nothing is queued after `Close`, or once the window cannot be written to.
pub(crate) struct Outbox {
    queue: Mutex<Queue>,
    wake: Condvar,
}

#[derive(Default)]
struct Queue {
    waiting: VecDeque<ToWindow>,
    /// `Close` was pushed: GitCthulhu let the window go.
    closed: bool,
    /// A write failed: the window is gone.
    broken: bool,
}

impl Outbox {
    pub(crate) fn new() -> Self {
        Self { queue: Mutex::new(Queue::default()), wake: Condvar::new() }
    }

    /// Queue `message` for the writer. Never blocks for longer than the queue's lock.
    pub(crate) fn push(&self, message: ToWindow) {
        let mut queue = lock(&self.queue);
        if queue.closed || queue.broken {
            return;
        }
        match message {
            ToWindow::Show { .. } | ToWindow::Placeholder { .. } => {
                queue.waiting.retain(|waiting| !matches!(waiting, ToWindow::Show { .. } | ToWindow::Placeholder { .. }));
            }
            ToWindow::Close => queue.closed = true,
            ToWindow::Status { .. } | ToWindow::Settings { .. } => {}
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
    fn next(&self) -> ToWindow {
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
fn write(outbox: &Outbox, mut sender: Box<dyn DiffWindowSender>) {
    loop {
        let message = outbox.next();
        let last = matches!(message, ToWindow::Close);
        if sender.send(&message).is_err() {
            outbox.break_off();
            return;
        }
        if last {
            return;
        }
    }
}

/// An outbox whose writer thread owns `sender`.
pub(crate) fn spawn_writer(sender: Box<dyn DiffWindowSender>) -> Arc<Outbox> {
    let outbox = Arc::new(Outbox::new());
    let writing = Arc::clone(&outbox);
    thread::spawn(move || write(&writing, sender));
    outbox
}

/// What the window says, read on a thread of its own, until its output ends or fails. Once
/// `outbox` is closed (GitCthulhu turned it off) nothing more is passed on, so a window being
/// closed cannot speak to the next one's state.
pub(crate) fn receiver_stream(
    mut receiver: Box<dyn DiffWindowReceiver>,
    outbox: Arc<Outbox>,
) -> impl iced::futures::Stream<Item = Option<Result<FromWindow, DomainError>>> {
    let (sender, stream) = mpsc::unbounded();
    thread::spawn(move || loop {
        let item = receiver.receive();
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
    use core_domain::DiffWindowLauncher;
    use test_support::FakeDiffWindow;

    fn show(seq: u64) -> ToWindow {
        ToWindow::Show {
            seq,
            repository: "repo".into(),
            path: "a.txt".into(),
            left_label: "HEAD".into(),
            right_label: "Index".into(),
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
        let settings = ToWindow::Settings { font_size: 15 };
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
