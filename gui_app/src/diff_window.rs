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

use core_domain::{DiffWindowLauncher, DiffWindowReceiver, DiffWindowSender, DomainError, FromWindow, ToWindow};
use iced::futures::channel::{mpsc, oneshot};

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
    /// Both start empty; following the selection fills them.
    On {
        outbox: Arc<Outbox>,
        #[allow(dead_code)]
        seq: u64,
        #[allow(dead_code)]
        last: Option<ToWindow>,
    },
}

impl DiffWindowState {
    /// No window, nor one starting: the diff is in the Diff pane.
    pub(crate) fn is_off(&self) -> bool {
        matches!(self, Self::Off)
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
/// waiting, so a run of selections sends only the last; `Status` and `Close` keep their place.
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
            ToWindow::Status { .. } => {}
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
            left_text: String::new(),
            right_text: format!("{seq}\n"),
            hunks: Vec::new(),
            files: vec!["a.txt".into()],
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
