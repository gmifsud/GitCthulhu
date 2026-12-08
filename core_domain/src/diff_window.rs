//! The diff window: a separate process (Cthulhu Resolve) that GitCthulhu feeds diffs to as
//! JSON lines, one object per line, `"type"` first. The window's stdout carries only
//! protocol lines; it exits when its stdin closes.

use serde::{Deserialize, Serialize};

use crate::DomainError;

/// The protocol version both sides say in `hello`.
pub const DIFF_WINDOW_PROTOCOL: u32 = 1;

/// What a hunk's buttons can do. Which are offered depends on where the file sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HunkAction {
    Stage,
    Unstage,
    Discard,
}

/// One hunk of the diff on show, with the 1-based ranges from its `@@` header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowHunk {
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub actions: Vec<HunkAction>,
}

/// GitCthulhu to the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToWindow {
    Show {
        seq: u64,
        repository: String,
        path: String,
        left_label: String,
        right_label: String,
        left_text: String,
        right_text: String,
        hunks: Vec<WindowHunk>,
        files: Vec<String>,
    },
    Placeholder { seq: u64, text: String },
    Status { seq: u64, text: String },
    Close,
}

/// The window to GitCthulhu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromWindow {
    Hello { protocol: u32 },
    Request { seq: u64, hunk: usize, action: HunkAction },
    PickFile { seq: u64, path: String },
    Closed,
}

/// Finds and starts the window.
pub trait DiffWindowLauncher: Send + Sync {
    /// Whether the window is built and can be started.
    fn found(&self) -> bool;
    /// Starts the window and blocks until its `hello`. A protocol mismatch is an `Err`
    /// saying the copy is out of date.
    fn launch(&self) -> Result<(Box<dyn DiffWindowSender>, Box<dyn DiffWindowReceiver>), DomainError>;
}

/// Writes to the window. Dropping it closes the window's stdin, which closes the window.
pub trait DiffWindowSender: Send {
    fn send(&mut self, message: &ToWindow) -> Result<(), DomainError>;
}

/// Reads from the window.
pub trait DiffWindowReceiver: Send {
    /// Blocks for the next message; `None` at the end of the stream.
    fn receive(&mut self) -> Option<Result<FromWindow, DomainError>>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Hunk;

    fn show() -> ToWindow {
        ToWindow::Show {
            seq: 1,
            repository: "repo".into(),
            path: "a.txt".into(),
            left_label: "HEAD".into(),
            right_label: "Index".into(),
            left_text: "one\ntwo\n".into(),
            right_text: "one\n".into(),
            hunks: vec![WindowHunk {
                old_start: 1,
                old_lines: 2,
                new_start: 1,
                new_lines: 1,
                actions: vec![HunkAction::Unstage],
            }],
            files: vec!["a.txt".into()],
        }
    }

    #[test]
    fn show_serialises_to_one_snake_case_line() {
        let line = serde_json::to_string(&show()).expect("serialises");
        assert!(line.starts_with("{\"type\":\"show\",\"seq\":1,"), "{line}");
        assert!(!line.contains('\n'), "{line}");
        assert!(line.contains("\"actions\":[\"unstage\"]"), "{line}");
    }

    #[test]
    fn requests_parse_from_the_window() {
        let parsed: FromWindow =
            serde_json::from_str(r#"{"type":"request","seq":4,"hunk":2,"action":"discard"}"#).expect("parses");
        assert_eq!(parsed, FromWindow::Request { seq: 4, hunk: 2, action: HunkAction::Discard });
    }

    #[test]
    fn hunk_ranges_read_the_header() {
        let hunk = |header: &str| Hunk { header: header.into(), lines: vec![] };
        let ranges = |header: &str| {
            hunk(header).ranges().map(|r| (r.old_start, r.old_lines, r.new_start, r.new_lines))
        };
        assert_eq!(ranges("@@ -10,3 +12,4 @@ fn x"), Some((10, 3, 12, 4)));
        assert_eq!(ranges("@@ -5 +5,0 @@"), Some((5, 1, 5, 0)));
        assert_eq!(ranges("not a header"), None);
    }
}
