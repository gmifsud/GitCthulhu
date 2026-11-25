//! Where the time goes while the app loads and runs: each message's `update` and the `view`
//! rebuild after it, plus marks and spans around the background repository reads.
//!
//! Off unless the process starts with `GITCTHULHU_PERF=1`. Then every line goes to a file,
//! because the release build is a Windows GUI app with no console, so redirected stderr comes
//! out empty. The file is `GITCTHULHU_PERF_LOG` if set, else `gitcthulhu-perf.log` in the temp
//! folder. It is truncated at startup. Each line starts with the milliseconds since the first
//! use of this module (startup) and the thread that wrote it. Lines are also copied to stderr,
//! for runs from a terminal.
//!
//! To measure a load on Windows:
//!
//! ```text
//! $env:GITCTHULHU_PERF=1; .\target\release\git_cthulhu.exe <path>
//! ```
//!
//! then read `%TEMP%\gitcthulhu-perf.log`. `usable` is the moment the loading cover first goes
//! away; the spans before it say what the wait was spent on (`read-slot-wait`, `open`, `status`,
//! `log`, `probe`, ...).
//!
//! The message's name is read from its `Debug` form, cut off early: a history chunk's payload
//! would otherwise be formatted in full to learn one word.
//!
//! Nothing here formats or allocates when disabled: details are `Display` values, written only
//! once a line is going out.

use std::cell::Cell;
use std::fmt::{Display, Write as _};
use std::fs::File;
use std::io::{BufWriter, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use iced::{Element, Task};

use crate::app::{GitApp, Message};

const ENV_VAR: &str = "GITCTHULHU_PERF";
const LOG_ENV_VAR: &str = "GITCTHULHU_PERF_LOG";
const LOG_FILE_NAME: &str = "gitcthulhu-perf.log";
/// Bytes of `Debug` output read to find the variant's name.
const NAME_BYTES: usize = 48;

/// Where lines go, and the clock they are timed from. No sink: everything is a no-op.
struct Recorder {
    started: Instant,
    sink: Option<Mutex<BufWriter<File>>>,
}

impl Recorder {
    fn disabled(started: Instant) -> Self {
        Self { started, sink: None }
    }

    /// Truncates `path` and writes there. Lines are flushed as they are written.
    fn to_file(path: &Path, started: Instant) -> std::io::Result<Self> {
        let file = File::create(path)?;
        Ok(Self { started, sink: Some(Mutex::new(BufWriter::new(file))) })
    }

    fn is_on(&self) -> bool {
        self.sink.is_some()
    }

    /// One line: `<ms since start> [<thread>] <label> <detail>`, to the file and to stderr.
    fn mark(&self, label: &str, detail: impl Display) {
        let Some(sink) = &self.sink else {
            return;
        };
        let ms = self.started.elapsed().as_secs_f64() * 1_000.0;
        let thread = std::thread::current();
        let line = match thread.name() {
            Some(name) => format!("{ms:10.3} [{name}] {label} {detail}"),
            None => format!("{ms:10.3} [{:?}] {label} {detail}", thread.id()),
        };
        // A poisoned writer is still a writer: one thread's panic must not silence the rest.
        let mut out = sink.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
        eprintln!("{line}");
    }

    fn span(&'static self, label: &'static str, detail: impl Display) -> SpanGuard {
        if !self.is_on() {
            return SpanGuard(None);
        }
        SpanGuard(Some(OpenSpan { recorder: self, label, detail: detail.to_string(), started: Instant::now() }))
    }
}

struct OpenSpan {
    recorder: &'static Recorder,
    label: &'static str,
    detail: String,
    started: Instant,
}

/// Writes `label detail ms=X` when dropped. Does nothing when perf logging is off.
#[must_use = "a span is timed until it is dropped"]
pub(crate) struct SpanGuard(Option<OpenSpan>);

impl Drop for SpanGuard {
    fn drop(&mut self) {
        if let Some(open) = self.0.take() {
            let ms = open.started.elapsed().as_secs_f64() * 1_000.0;
            open.recorder.mark(open.label, format_args!("{} ms={ms:.3}", open.detail));
        }
    }
}

fn recorder() -> &'static Recorder {
    static RECORDER: OnceLock<Recorder> = OnceLock::new();
    RECORDER.get_or_init(|| {
        // The clock starts here, on first use, which is startup.
        let started = Instant::now();
        if !std::env::var_os(ENV_VAR).is_some_and(|value| value == "1") {
            return Recorder::disabled(started);
        }
        let path = log_path(std::env::var_os(LOG_ENV_VAR).map(PathBuf::from));
        match Recorder::to_file(&path, started) {
            Ok(recorder) => recorder,
            Err(error) => {
                eprintln!("perf: cannot write {}: {error}", path.display());
                Recorder::disabled(started)
            }
        }
    })
}

/// The file the log goes to: the one asked for, else one in the temp folder.
fn log_path(requested: Option<PathBuf>) -> PathBuf {
    requested.unwrap_or_else(|| std::env::temp_dir().join(LOG_FILE_NAME))
}

pub(crate) fn enabled() -> bool {
    recorder().is_on()
}

/// Write one line now. Does nothing when disabled; `detail` is not formatted then.
pub(crate) fn mark(label: &str, detail: impl Display) {
    recorder().mark(label, detail);
}

/// Time until the guard drops, then write `label detail ms=X`. Does nothing when disabled.
pub(crate) fn span(label: &'static str, detail: impl Display) -> SpanGuard {
    recorder().span(label, detail)
}

/// Logs `usable` the first time the window stops being held by loading.
pub(crate) fn hold_ended() {
    static LOGGED: AtomicBool = AtomicBool::new(false);
    if enabled() && !LOGGED.swap(true, Ordering::Relaxed) {
        mark("usable", "the loading cover is gone");
    }
}

thread_local! {
    /// The last update's name and cost, reported with the view that follows it.
    static LAST_UPDATE: Cell<Option<(String, Duration)>> = const { Cell::new(None) };
}

/// `GitApp::update`, timed when enabled.
pub(crate) fn update(app: &mut GitApp, message: Message) -> Task<Message> {
    if !enabled() {
        return app.update(message);
    }
    let name = message_name(&message);
    let started = Instant::now();
    let task = app.update(message);
    LAST_UPDATE.with(|last| last.set(Some((name, started.elapsed()))));
    task
}

/// `GitApp::view`, timed when enabled, printed with the update that caused it.
pub(crate) fn view(app: &GitApp) -> Element<'_, Message> {
    if !enabled() {
        return app.view();
    }
    static FIRST_FRAME: AtomicBool = AtomicBool::new(false);
    if !FIRST_FRAME.swap(true, Ordering::Relaxed) {
        mark("first-frame", "first view call");
    }
    let started = Instant::now();
    let element = app.view();
    let view_cost = started.elapsed();
    let (name, update_cost) = LAST_UPDATE
        .with(Cell::take)
        .unwrap_or_else(|| ("(no update)".to_string(), Duration::ZERO));
    mark(
        "msg",
        format_args!(
            "{name} update={:.3}ms view={:.3}ms",
            update_cost.as_secs_f64() * 1_000.0,
            view_cost.as_secs_f64() * 1_000.0
        ),
    );
    element
}

/// The variant's name: `Debug` output up to its first space or bracket.
pub(crate) fn message_name(message: &Message) -> String {
    let mut head = Head::default();
    let _ = write!(head, "{message:?}");
    let text = head.text;
    let end = text.find([' ', '(', '{']).unwrap_or(text.len());
    text[..end].to_string()
}

/// A writer that refuses more than `NAME_BYTES`, so `Debug` stops formatting early.
#[derive(Default)]
struct Head {
    text: String,
}

impl std::fmt::Write for Head {
    fn write_str(&mut self, piece: &str) -> std::fmt::Result {
        if self.text.len() >= NAME_BYTES {
            return Err(std::fmt::Error);
        }
        let room = NAME_BYTES - self.text.len();
        let cut = piece
            .char_indices()
            .map(|(at, _)| at)
            .find(|at| *at >= room)
            .unwrap_or(piece.len());
        self.text.push_str(&piece[..cut]);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Panics if formatted: proves a disabled recorder never builds a detail.
    struct MustNotFormat;

    impl Display for MustNotFormat {
        fn fmt(&self, _: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            panic!("the detail was formatted while disabled");
        }
    }

    #[test]
    fn a_disabled_recorder_formats_nothing_and_writes_nothing() {
        static OFF: OnceLock<Recorder> = OnceLock::new();
        let off = OFF.get_or_init(|| Recorder::disabled(Instant::now()));
        assert!(!off.is_on());
        off.mark("label", MustNotFormat);
        drop(off.span("label", MustNotFormat));
    }

    #[test]
    fn the_log_path_is_the_requested_one_or_in_the_temp_folder() {
        assert_eq!(log_path(Some(PathBuf::from("x.log"))), PathBuf::from("x.log"));
        assert_eq!(log_path(None), std::env::temp_dir().join("gitcthulhu-perf.log"));
    }

    #[test]
    fn the_sink_writes_stamped_lines_and_spans_to_the_file_it_is_given() {
        static ON: OnceLock<Recorder> = OnceLock::new();
        let path = std::env::temp_dir().join(format!("gitcthulhu-perf-test-{}.log", std::process::id()));
        std::fs::write(&path, "stale\n").expect("seed the file");
        let on = ON.get_or_init(|| Recorder::to_file(&path, Instant::now()).expect("create the log"));
        assert!(on.is_on());
        on.mark("probe", "D:/wt/a");
        drop(on.span("status", "D:/wt/a"));
        let text = std::fs::read_to_string(&path).expect("read the log");
        let _ = std::fs::remove_file(&path);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2, "truncated at start, one line each: {text:?}");
        assert!(lines[0].contains("] probe D:/wt/a"), "{}", lines[0]);
        assert!(lines[0].trim_start().starts_with(|c: char| c.is_ascii_digit()));
        assert!(lines[1].contains("] status D:/wt/a ms="), "{}", lines[1]);
    }

    #[test]
    fn a_message_is_named_by_its_variant_alone() {
        assert_eq!(message_name(&Message::CloseContextMenu), "CloseContextMenu");
        assert_eq!(message_name(&Message::TerminalDragMoved { y: 2.0 }), "TerminalDragMoved");
        assert_eq!(message_name(&Message::RefFilterChanged("abc".into())), "RefFilterChanged");
    }

    #[test]
    fn naming_stops_formatting_after_a_few_bytes() {
        let mut head = Head::default();
        let _ = write!(head, "{:?}", "x".repeat(10_000));
        assert!(head.text.len() <= NAME_BYTES);
    }
}
