//! The diff window: a separate process (Cthulhu Resolve) that GitCthulhu feeds diffs to as
//! JSON lines, one object per line, `"type"` first. The window's stdout carries only
//! protocol lines; it exits when its stdin closes.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{ChangeKind, DomainError, LineChoice};

/// The protocol version both sides say in `hello`.
pub const DIFF_WINDOW_PROTOCOL: u32 = 4;

// The revision words a `Show` carries for versions that are not commits. The window chooses
// its lock tool tip from them (`resolver/src/Resolve.App/Shell/DiffWindow.Headers.cs`), so
// the two sides change together.
/// The last commit, the left of a staged file.
pub const REVISION_HEAD: &str = "HEAD";
/// The staging area.
pub const REVISION_INDEX: &str = "Index";
/// The file on disk.
pub const REVISION_WORKING_TREE: &str = "Working tree";
/// No version at all, the left of an untracked file.
pub const REVISION_NONE: &str = "(none)";

/// How a file in the window differs: git's status for a working-tree file, the patch's
/// headers for a file in a commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

impl From<ChangeKind> for FileStatus {
    fn from(kind: ChangeKind) -> Self {
        match kind {
            ChangeKind::Added => Self::Added,
            ChangeKind::Modified => Self::Modified,
            ChangeKind::Deleted => Self::Deleted,
            ChangeKind::Renamed => Self::Renamed,
            ChangeKind::Untracked => Self::Untracked,
            ChangeKind::Conflicted => Self::Conflicted,
        }
    }
}

/// One entry of the window's file list. `old_path` is where a renamed file was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowFile {
    pub path: String,
    pub status: FileStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
}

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

/// The colours of the code on both sides of a comparison, as GitCthulhu's own panes draw it.
/// A line is its runs flat, three numbers each: the first UTF-16 unit of the run in the line,
/// how many units it covers, and which of `inks` it is. A line with no colour is empty.
/// `inks` are the names of the syntax colours in a `Settings`' `colours` (`keyword`, `comment`).
/// The lines are those of the text split at `\n`, so a window can tell runs that are not for
/// the text it shows by their count.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeColours {
    pub inks: Vec<String>,
    pub left: Vec<Vec<u32>>,
    pub right: Vec<Vec<u32>>,
}

/// The user's choices for a window that shows code: the Diff window and the Outgoing window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowSettings {
    /// The size of code, as Settings has it. A file's own zoom is the window's, on top of it.
    pub font_size: u8,
    /// The size of everything that is not code: toolbar, lists, headers, status. Left out of
    /// the line by a GitCthulhu of before it, which a window takes as its own size.
    #[serde(default)]
    pub ui_size: u8,
    /// The font of everything that is not code: GitCthulhu's own interface font. Empty, and left
    /// out of the line: the window's own.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ui_font: String,
    /// An installed font for the text. Empty, and left out of the line: the window's own.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub font_family: String,
    /// The theme's colours, as `#rrggbb` by the window's name for each. Empty, and left out of
    /// the line: the window's own dark ones.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub colours: BTreeMap<String, String>,
    /// The code's scroll bars stay on show. Left out of the line while they do, which is
    /// what a window takes a line without it to mean.
    #[serde(default = "crate::look::yes", skip_serializing_if = "crate::look::is_yes")]
    pub static_scroll_bars: bool,
    /// Long lines of code wrap. Always said: a line without it is from a GitCthulhu that left
    /// the choice to the window.
    #[serde(default)]
    pub wrap: bool,
    /// The line under changed text. Left out of the line while it is the one of before it could
    /// be chosen, which is what a window takes a line without it to mean.
    #[serde(default, skip_serializing_if = "crate::WordLine::is_default")]
    pub word_line: crate::WordLine,
}

// Written out, not derived: a derived default would have no sizes and the scroll bars off.
impl Default for WindowSettings {
    fn default() -> Self {
        Self {
            font_size: crate::AppSettings::DEFAULT_UI_SIZE,
            ui_size: crate::AppSettings::DEFAULT_UI_SIZE,
            ui_font: String::new(),
            font_family: String::new(),
            colours: BTreeMap::new(),
            static_scroll_bars: true,
            wrap: false,
            word_line: crate::WordLine::default(),
        }
    }
}

/// GitCthulhu to the window. In a `Show`, an absent side (`left_absent`, `right_absent`) is a
/// version that does not exist, such as the left of an added file; its text is empty. A side's
/// branch is `None` when no branch is known to hold it; its revision is the version's short
/// name (`e810867^`, `Index`). `cannot_open_reason` says why `can_open` is false.
// A handful exist at a time, so `Show` being the large one costs nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToWindow {
    Show {
        seq: u64,
        repository: String,
        path: String,
        status: FileStatus,
        old_path: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        left_branch: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        right_branch: Option<String>,
        left_revision: String,
        right_revision: String,
        can_open: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cannot_open_reason: Option<String>,
        left_text: String,
        right_text: String,
        left_absent: bool,
        right_absent: bool,
        hunks: Vec<WindowHunk>,
        files: Vec<WindowFile>,
    },
    Placeholder { seq: u64, text: String },
    Status { seq: u64, text: String },
    /// The colours of the code of the `Show` numbered `seq`, sent after it once they are worked
    /// out. Until then, and for a window that does not know the message, the window colours the
    /// code itself.
    Colours {
        seq: u64,
        #[serde(flatten)]
        colours: CodeColours,
    },
    /// The user's choices for the window, sent after it starts and whenever one changes. It
    /// carries no `seq`: it is about the window, not the diff on show.
    Settings(WindowSettings),
    Close,
}

/// The window to GitCthulhu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromWindow {
    Hello { protocol: u32 },
    /// Act on a hunk, or only on `lines` of it.
    Request {
        seq: u64,
        hunk: usize,
        action: HunkAction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lines: Option<LineChoice>,
    },
    PickFile { seq: u64, path: String },
    /// Open the working copy of the file on show in the user's editor, at the 1-based `line`.
    OpenFile { seq: u64, path: String, line: u32 },
    /// From a window of before each file had its own zoom. Read so that its line is not an
    /// error, and not acted on: zooming no longer changes a setting.
    SetFontSize { size: u8 },
    /// The user flipped Wrap in the window (it already wraps, or not, as `wrap` says).
    SetWrap { wrap: bool },
    Closed,
}

/// Both ends of a started window: what writes to it and what reads from it.
pub type DiffWindowLink = (Box<dyn DiffWindowSender>, Box<dyn DiffWindowReceiver>);

/// Finds and starts the window.
pub trait DiffWindowLauncher: Send + Sync {
    /// Whether the window is built and can be started.
    fn found(&self) -> bool;
    /// Starts the window and blocks until its `hello`. A protocol mismatch is an `Err`
    /// saying the copy is out of date.
    fn launch(&self) -> Result<DiffWindowLink, DomainError>;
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

    #[test]
    fn the_codes_colours_are_a_line_of_their_own_after_the_show() {
        let colours = CodeColours {
            inks: vec!["keyword".into(), "comment".into()],
            left: vec![vec![0, 3, 0], vec![]],
            right: vec![vec![0, 3, 0, 4, 9, 1]],
        };
        let message = ToWindow::Colours { seq: 7, colours };
        let line = serde_json::to_string(&message).expect("a line");
        assert_eq!(
            line,
            r#"{"type":"colours","seq":7,"inks":["keyword","comment"],"left":[[0,3,0],[]],"right":[[0,3,0,4,9,1]]}"#
        );
        assert_eq!(serde_json::from_str::<ToWindow>(&line).expect("read back"), message);
    }

    fn show() -> ToWindow {
        ToWindow::Show {
            seq: 1,
            repository: "repo".into(),
            path: "a.txt".into(),
            status: FileStatus::Modified,
            old_path: None,
            left_branch: None,
            right_branch: None,
            left_revision: "HEAD".into(),
            right_revision: "Index".into(),
            can_open: false,
            cannot_open_reason: None,
            left_text: "one\ntwo\n".into(),
            right_text: "one\n".into(),
            left_absent: false,
            right_absent: false,
            hunks: vec![WindowHunk {
                old_start: 1,
                old_lines: 2,
                new_start: 1,
                new_lines: 1,
                actions: vec![HunkAction::Unstage],
            }],
            files: vec![WindowFile { path: "a.txt".into(), status: FileStatus::Modified, old_path: None }],
        }
    }

    #[test]
    fn the_revision_words_are_the_ones_the_window_reads() {
        assert_eq!(
            (REVISION_HEAD, REVISION_INDEX, REVISION_WORKING_TREE, REVISION_NONE),
            ("HEAD", "Index", "Working tree", "(none)")
        );
    }

    #[test]
    fn show_serialises_files_as_objects() {
        let line = serde_json::to_string(&show()).expect("serialises");
        assert!(line.contains("\"path\":\"a.txt\",\"status\":\"modified\",\"old_path\":null,"), "{line}");
        assert!(line.contains("\"left_absent\":false,\"right_absent\":false,"), "{line}");
        assert!(line.ends_with("\"files\":[{\"path\":\"a.txt\",\"status\":\"modified\"}]}"), "{line}");
    }

    #[test]
    fn old_path_is_omitted_when_none() {
        let file = |old_path: Option<&str>| WindowFile {
            path: "b.txt".into(),
            status: FileStatus::Renamed,
            old_path: old_path.map(Into::into),
        };
        assert_eq!(serde_json::to_string(&file(None)).expect("serialises"), r#"{"path":"b.txt","status":"renamed"}"#);
        assert_eq!(
            serde_json::to_string(&file(Some("a.txt"))).expect("serialises"),
            r#"{"path":"b.txt","status":"renamed","old_path":"a.txt"}"#
        );
    }

    #[test]
    fn show_serialises_to_one_snake_case_line() {
        let line = serde_json::to_string(&show()).expect("serialises");
        assert!(line.starts_with("{\"type\":\"show\",\"seq\":1,"), "{line}");
        assert!(!line.contains('\n'), "{line}");
        assert!(line.contains("\"actions\":[\"unstage\"]"), "{line}");
    }

    #[test]
    fn a_show_omits_branches_that_are_none() {
        let line = serde_json::to_string(&show()).expect("serialises");
        assert!(!line.contains("_branch"), "{line}");
        assert!(!line.contains("cannot_open_reason"), "{line}");
        assert!(line.contains("\"left_revision\":\"HEAD\",\"right_revision\":\"Index\",\"can_open\":false,"), "{line}");
        assert_eq!(serde_json::from_str::<ToWindow>(&line).expect("parses"), show());
    }

    #[test]
    fn show_round_trips_with_branches() {
        let mut named = show();
        let ToWindow::Show { left_branch, right_branch, cannot_open_reason, .. } = &mut named else { panic!("a show") };
        *left_branch = Some("main".into());
        *right_branch = Some("feature/orders".into());
        *cannot_open_reason = Some("gone".into());
        let line = serde_json::to_string(&named).expect("serialises");
        assert!(line.contains("\"left_branch\":\"main\",\"right_branch\":\"feature/orders\","), "{line}");
        assert!(line.contains("\"cannot_open_reason\":\"gone\""), "{line}");
        assert_eq!(serde_json::from_str::<ToWindow>(&line).expect("parses"), named);
    }

    #[test]
    fn requests_parse_from_the_window() {
        let parsed: FromWindow =
            serde_json::from_str(r#"{"type":"request","seq":4,"hunk":2,"action":"discard"}"#).expect("parses");
        assert_eq!(parsed, FromWindow::Request { seq: 4, hunk: 2, action: HunkAction::Discard, lines: None });
        let parsed: FromWindow =
            serde_json::from_str(r#"{"type":"request","seq":4,"hunk":2,"action":"stage","lines":{"old":[3],"new":[3,4]}}"#)
                .expect("parses");
        let lines = Some(LineChoice { old: [3].into(), new: [3, 4].into() });
        assert_eq!(parsed, FromWindow::Request { seq: 4, hunk: 2, action: HunkAction::Stage, lines });
    }

    #[test]
    fn an_open_file_parses_from_the_window() {
        // The exact line the window writes.
        let parsed: FromWindow =
            serde_json::from_str(r#"{"type":"open_file","seq":6,"path":"src/a.rs","line":12}"#).expect("parses");
        assert_eq!(parsed, FromWindow::OpenFile { seq: 6, path: "src/a.rs".into(), line: 12 });
    }

    #[test]
    fn the_settings_are_one_line() {
        let line = |settings: WindowSettings| serde_json::to_string(&ToWindow::Settings(settings)).expect("serialises");
        let plain = WindowSettings { font_size: 13, ui_size: 14, ..Default::default() };
        assert_eq!(line(plain.clone()), r#"{"type":"settings","font_size":13,"ui_size":14,"wrap":false}"#);
        let themed =
            WindowSettings { colours: BTreeMap::from([("gutter".to_string(), "#f2f3f5".to_string())]), ..plain.clone() };
        assert_eq!(
            line(themed),
            r##"{"type":"settings","font_size":13,"ui_size":14,"colours":{"gutter":"#f2f3f5"},"wrap":false}"##
        );
        // The scroll bars are said only when they are to hide: an older window knows no such word.
        assert_eq!(
            line(WindowSettings { static_scroll_bars: false, ..plain.clone() }),
            r#"{"type":"settings","font_size":13,"ui_size":14,"static_scroll_bars":false,"wrap":false}"#
        );
        assert_eq!(
            line(WindowSettings { font_family: "Zed Mono".into(), wrap: true, ..plain.clone() }),
            r#"{"type":"settings","font_size":13,"ui_size":14,"font_family":"Zed Mono","wrap":true}"#
        );
        assert_eq!(
            line(WindowSettings { ui_font: "Segoe UI".into(), ..plain.clone() }),
            r#"{"type":"settings","font_size":13,"ui_size":14,"ui_font":"Segoe UI","wrap":false}"#
        );
        // The line under changed text is said only once it is another than the one of before.
        let dotted = crate::WordLine { width: 1, style: crate::WordLineStyle::Dotted, strength: 40 };
        assert_eq!(
            line(WindowSettings { word_line: dotted, ..plain.clone() }),
            r#"{"type":"settings","font_size":13,"ui_size":14,"wrap":false,"word_line":{"width":1,"style":"dotted","strength":40}}"#
        );
        let read: ToWindow = serde_json::from_str(&line(WindowSettings { word_line: dotted, ..plain.clone() })).expect("read back");
        assert_eq!(read, ToWindow::Settings(WindowSettings { word_line: dotted, ..plain.clone() }));
        let read: ToWindow = serde_json::from_str(&line(plain.clone())).expect("read back");
        assert_eq!(read, ToWindow::Settings(plain));
    }

    #[test]
    fn the_windows_choices_parse() {
        let parsed: FromWindow = serde_json::from_str(r#"{"type":"set_wrap","wrap":true}"#).expect("parses");
        assert_eq!(parsed, FromWindow::SetWrap { wrap: true });
        // A window of before each file had its own zoom still says this; it is read, not obeyed.
        let parsed: FromWindow = serde_json::from_str(r#"{"type":"set_font_size","size":15}"#).expect("parses");
        assert_eq!(parsed, FromWindow::SetFontSize { size: 15 });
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
