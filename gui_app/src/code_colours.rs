//! The colours of the code in a diff: what each word of a line is, worked out in the background.
//!
//! A grammar reads a file from its first line, as a comment or a string can start anywhere above.
//! The lines of the patch are read on their own first, which is quick and nearly always right,
//! and then the whole file once it is at hand.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use core_domain::{DiffLineKind, Patch};
use iced::Task;
use syntect::parsing::{ParseState, ParsingError, Scope, ScopeStack, SyntaxReference, SyntaxSet};

use crate::app::{GitApp, Message};
use crate::diff_folds::FoldsOf;
use crate::diff_select::Surface;
use crate::diff_view::display_text;

/// A longer line is left plain: it is generated, and one alone can take seconds.
const LONG_LINE: usize = 2_000;
/// Lines coloured of a diff of several files. A file shown alone is coloured whole.
const MOST_LINES: usize = 10_000;
/// Files are handed over once this long has gone by, and the rest after them.
const HAND_OVER: Duration = Duration::from_millis(150);

/// Words of C# that its grammar is too old to know, and takes for the names of types.
const NEWER_CSHARP: [&str; 6] = ["record", "required", "file", "not", "and", "or"];

/// What a piece of code is. Anything else is plain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ink {
    Keyword,
    Text,
    Comment,
    Number,
    Directive,
    Call,
    Field,
    Tag,
    Attribute,
    /// The name of a class, a struct, an interface, a namespace.
    Type,
    /// A variable or a parameter, where the grammar tells one from other words.
    Variable,
    /// A named constant, and `true`, `false` and `null`.
    Constant,
    Operator,
    Punctuation,
}

impl Ink {
    pub(crate) const ALL: [Self; 14] = [
        Self::Keyword,
        Self::Text,
        Self::Comment,
        Self::Number,
        Self::Directive,
        Self::Call,
        Self::Field,
        Self::Tag,
        Self::Attribute,
        Self::Type,
        Self::Variable,
        Self::Constant,
        Self::Operator,
        Self::Punctuation,
    ];
}

/// Characters `from..to` of a line, as it is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Run {
    pub from: usize,
    pub to: usize,
    pub ink: Ink,
}

/// One file's colours, by the number of the line. A context line is under its new number only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FileColours {
    old: HashMap<u32, Vec<Run>>,
    new: HashMap<u32, Vec<Run>>,
}

/// The colours of one diff.
#[derive(Debug, Clone, Default)]
pub(crate) struct DiffColours {
    files: HashMap<String, Known>,
    running: Running,
}

#[derive(Debug, Clone, PartialEq)]
struct Known {
    colours: Arc<FileColours>,
    /// Read with the whole file, so better than from the patch alone.
    whole: bool,
    /// Of the diff before this one, shown until its own are here.
    stale: bool,
}

/// Held by the diff on show and any copy of it. Jobs for one that is gone stop.
#[derive(Debug, Clone, Default)]
struct Running(Arc<StopWhenGone>);

#[derive(Debug, Default)]
struct StopWhenGone(Arc<AtomicBool>);

impl Drop for StopWhenGone {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Which job is running says nothing about the colours.
impl PartialEq for DiffColours {
    fn eq(&self, other: &Self) -> bool {
        self.files == other.files
    }
}

impl DiffColours {
    fn stop(&self) -> Arc<AtomicBool> {
        self.running.0 .0.clone()
    }

    pub(crate) fn of(&self, path: &str) -> Option<&FileColours> {
        self.files.get(path).map(|known| &*known.colours)
    }

    /// The diff is read again: its colours stay until the new ones are here.
    pub(crate) fn read_again(&mut self) {
        self.running = Running::default();
        for known in self.files.values_mut() {
            known.stale = true;
        }
    }

    fn wants(&self, path: &str) -> bool {
        self.files.get(path).is_none_or(|known| known.stale)
    }

    fn take(&mut self, path: String, colours: Arc<FileColours>, whole: bool) {
        if whole || self.files.get(&path).is_none_or(|known| known.stale || !known.whole) {
            self.files.insert(path, Known { colours, whole, stale: false });
        }
    }
}

impl FileColours {
    /// The colours of a row with these line numbers. `old_side` for a removed line.
    pub(crate) fn line(&self, number: Option<u32>, old_side: bool) -> &[Run] {
        let side = if old_side { &self.old } else { &self.new };
        number.and_then(|number| side.get(&number)).map_or(&[], Vec::as_slice)
    }
}

fn grammars() -> &'static SyntaxSet {
    static GRAMMARS: OnceLock<SyntaxSet> = OnceLock::new();
    GRAMMARS.get_or_init(two_face::syntax::extra_newlines)
}

/// The grammar for a file of this name.
fn grammar(path: &str) -> Option<&'static SyntaxReference> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let extension = name.rsplit_once('.').map_or(name, |(_, extension)| extension).to_ascii_lowercase();
    // Kinds of file the grammars do not list, by one that reads them.
    let extension = match extension.as_str() {
        "jsx" | "mjs" | "cjs" => "tsx",
        "mts" | "cts" => "ts",
        "csproj" | "fsproj" | "vbproj" | "props" | "targets" | "axaml" | "xaml" | "resx" | "slnx" | "nuspec" | "config" => "xml",
        "razor" | "cshtml" => "html",
        "jsonc" | "json5" => "json",
        "lock" if name == "Cargo.lock" => "toml",
        other => other,
    };
    grammars().find_syntax_by_extension(name).or_else(|| grammars().find_syntax_by_extension(extension))
}

/// What a scope a grammar gives means here, by its start; `None` ends the search with plain.
fn inks() -> &'static [(Scope, Option<Ink>)] {
    static INKS: OnceLock<Vec<(Scope, Option<Ink>)>> = OnceLock::new();
    INKS.get_or_init(|| {
        // The first that fits counts, so the narrower ones are first.
        let table = [
            ("constant.numeric", Some(Ink::Number)),
            ("constant.language", Some(Ink::Constant)),
            ("constant.character.escape", Some(Ink::Keyword)),
            ("constant.character", Some(Ink::Text)),
            ("constant.other", Some(Ink::Constant)),
            ("support.constant", Some(Ink::Constant)),
            ("entity.name.constant", Some(Ink::Constant)),
            ("variable.other.constant", Some(Ink::Constant)),
            ("variable.language", Some(Ink::Keyword)),
            ("storage", Some(Ink::Keyword)),
            ("keyword.operator", Some(Ink::Operator)),
            // A quote is part of its string, and the mark before a variable part of its name.
            ("punctuation.definition.string", Some(Ink::Text)),
            ("punctuation.definition.variable", Some(Ink::Variable)),
            ("punctuation.definition.keyword", Some(Ink::Keyword)),
            ("punctuation.definition.heading", Some(Ink::Keyword)),
            ("punctuation", Some(Ink::Punctuation)),
            ("meta.preprocessor", Some(Ink::Directive)),
            ("meta.annotation", Some(Ink::Directive)),
            ("variable.annotation", Some(Ink::Directive)),
            ("keyword", Some(Ink::Keyword)),
            ("support.type.primitive", Some(Ink::Keyword)),
            ("support.type.property-name", Some(Ink::Field)),
            ("variable.object.property", Some(Ink::Field)),
            ("variable.other.property", Some(Ink::Field)),
            ("variable.other.member", Some(Ink::Field)),
            ("variable.other.object.property", Some(Ink::Field)),
            ("meta.object-literal.key", Some(Ink::Field)),
            ("entity.name.function", Some(Ink::Call)),
            ("variable.function", Some(Ink::Call)),
            ("support.function", Some(Ink::Call)),
            ("variable.parameter", Some(Ink::Variable)),
            ("variable.other", Some(Ink::Variable)),
            ("entity.name.tag", Some(Ink::Tag)),
            ("support.class.component", Some(Ink::Tag)),
            ("entity.name.class", Some(Ink::Type)),
            ("entity.name.struct", Some(Ink::Type)),
            ("entity.name.enum", Some(Ink::Type)),
            ("entity.name.interface", Some(Ink::Type)),
            ("entity.name.trait", Some(Ink::Type)),
            ("entity.name.type", Some(Ink::Type)),
            ("entity.name.namespace", Some(Ink::Type)),
            ("entity.other.inherited-class", Some(Ink::Type)),
            ("support.type", Some(Ink::Type)),
            ("support.class", Some(Ink::Type)),
            ("entity.other.attribute-name", Some(Ink::Attribute)),
            ("markup.heading", Some(Ink::Keyword)),
            ("markup.raw", Some(Ink::Text)),
            ("string", Some(Ink::Text)),
            // Code inside a string or a tag is code again.
            ("meta.interpolation", None),
            ("meta.template.expression", None),
            ("meta.embedded", None),
            ("source", None),
        ];
        table.iter().filter_map(|(name, ink)| Some((Scope::new(name).ok()?, *ink))).collect()
    })
}

/// The ink of `text`, which has these scopes from the widest to the narrowest.
fn ink_of(scopes: &[Scope], text: &str) -> Option<Ink> {
    static COMMENT: OnceLock<Option<Scope>> = OnceLock::new();
    let comment = COMMENT.get_or_init(|| Scope::new("comment").ok());
    if comment.is_some_and(|comment| scopes.iter().any(|scope| comment.is_prefix_of(*scope))) {
        return Some(Ink::Comment);
    }
    if NEWER_CSHARP.contains(&text) && scopes.last().is_some_and(|scope| scope.build_string() == "support.type.cs") {
        return Some(Ink::Keyword);
    }
    let ink = scopes.iter().rev().find_map(|scope| inks().iter().find(|(start, _)| start.is_prefix_of(*scope)))?.1;
    // To a grammar `=>` and `+` are keywords as `new` and `is` are, and `[` is part of an attribute.
    if text.contains(char::is_alphanumeric) {
        // And `new`, `is` and `typeof` are operators to it: here they are keywords.
        return if ink == Some(Ink::Operator) { Some(Ink::Keyword) } else { ink };
    }
    match ink? {
        Ink::Keyword => Some(Ink::Operator),
        Ink::Directive => Some(Ink::Punctuation),
        other => Some(other),
    }
}

/// Reads code a line at a time. A copy goes on from the same place.
#[derive(Clone)]
struct Reader {
    state: ParseState,
    scopes: ScopeStack,
}

impl Reader {
    fn new(grammar: &SyntaxReference) -> Self {
        Self { state: ParseState::new(grammar), scopes: ScopeStack::new() }
    }

    fn line(&mut self, text: &str) -> Result<Vec<Run>, ParsingError> {
        let mut runs: Vec<Run> = Vec::new();
        if text.len() > LONG_LINE {
            return Ok(runs);
        }
        let line = format!("{text}\n");
        let (mut byte, mut column) = (0, 0);
        let changes = self.state.parse_line(&line, grammars())?;
        let end = (line.len(), None);
        for (at, change) in changes.iter().map(|(at, change)| (*at, Some(change))).chain([end]) {
            let piece = line[byte..at].trim_end_matches('\n');
            if !piece.is_empty() {
                let to = column + piece.chars().count();
                let ink = ink_of(self.scopes.as_slice(), piece);
                match (runs.last_mut(), ink) {
                    // A space has no colour of its own: it is taken along, for fewer pieces.
                    (Some(last), _) if last.to == column && (Some(last.ink) == ink || piece.trim().is_empty()) => last.to = to,
                    (_, Some(ink)) => runs.push(Run { from: column, to, ink }),
                    (_, None) => {}
                }
                column = to;
            }
            byte = at;
            if let Some(change) = change {
                // An unbalanced stack is the grammar's fault, and only makes for a wrong colour.
                let _ = self.scopes.apply(change);
            }
        }
        Ok(runs)
    }
}

/// The colours of the lines of `patch`, or of its whole file when its new version is given as
/// `file`. The old version is not read for them: up to a change it is the same as the new one, so
/// removed lines are read from there. Counted in the characters drawn, with `tab` columns between
/// tab stops. `None` once `stop` says so.
fn colours(patch: &Patch, file: Option<&[String]>, tab: usize, stop: &AtomicBool) -> Option<FileColours> {
    let mut found = FileColours::default();
    let Some(grammar) = grammar(&patch.path) else {
        return Some(found);
    };
    let mut reader = Reader::new(grammar);
    // Lines of the new version, from the one numbered `next` on, up to and without `end`.
    let between = |reader: &mut Reader, found: &mut FileColours, next: u32, end: u32| -> Option<Result<(), ParsingError>> {
        let lines = file.unwrap_or_default().iter().enumerate().take(end as usize - 1).skip(next as usize - 1);
        for (at, text) in lines {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            match reader.line(&display_text(text, tab)) {
                Ok(runs) => found.new.insert(at as u32 + 1, runs),
                Err(error) => return Some(Err(error)),
            };
        }
        Some(Ok(()))
    };
    let mut next = 1;
    for hunk in &patch.hunks {
        let Some(ranges) = hunk.ranges() else {
            continue;
        };
        if file.is_none() {
            reader = Reader::new(grammar);
        } else if between(&mut reader, &mut found, next, ranges.first_new().max(next))?.is_err() {
            return Some(found);
        }
        let (mut old, mut new) = (ranges.first_old(), ranges.first_new());
        let mut before: Option<Reader> = None;
        for line in &hunk.lines {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            let text = display_text(&line.text, tab);
            let removed = line.kind == DiffLineKind::Removed;
            let read = if removed {
                before.get_or_insert_with(|| reader.clone()).line(&text)
            } else {
                before = None;
                reader.line(&text)
            };
            // The rest of the file cannot be read either: what there is will do.
            let Ok(runs) = read else {
                return Some(found);
            };
            if removed {
                found.old.insert(old, runs);
            } else {
                found.new.insert(new, runs);
            }
            old += u32::from(line.kind != DiffLineKind::Added);
            new += u32::from(!removed);
        }
        next = new;
    }
    if let Some(file) = file {
        let _ = between(&mut reader, &mut found, next, file.len() as u32 + 1)?;
    }
    Some(found)
}

/// The inks by the names the Diff and Outgoing windows know them by: those of the syntax
/// colours they are sent with their settings.
const WINDOW_INKS: [(Ink, &str); 14] = [
    (Ink::Keyword, "keyword"),
    (Ink::Text, "string_literal"),
    (Ink::Comment, "comment"),
    (Ink::Number, "number"),
    (Ink::Directive, "preprocessor"),
    (Ink::Call, "method_call"),
    (Ink::Field, "field_name"),
    (Ink::Tag, "tag_name"),
    (Ink::Attribute, "attribute_name"),
    (Ink::Type, "type_name"),
    (Ink::Variable, "variable"),
    (Ink::Constant, "constant"),
    (Ink::Operator, "operator"),
    (Ink::Punctuation, "punctuation"),
];

/// The colours of both whole versions of the file at `path`, for a window to draw: the same
/// words in the same inks as the panes here. Each version is read from its own first line.
/// `None` for a kind of file no grammar here reads: the window then colours it as it can.
/// Blocking.
pub(crate) fn window_colours(path: &str, left: &str, right: &str) -> Option<core_domain::CodeColours> {
    let grammar = grammar(path)?;
    Some(core_domain::CodeColours {
        inks: WINDOW_INKS.iter().map(|(_, name)| name.to_string()).collect(),
        left: text_runs(grammar, left),
        right: text_runs(grammar, right),
    })
}

/// The runs of each line of `text` as the windows count them: lines end at `\n` (a `\r` before
/// it is not part of the line), and a run is where it starts and how long it is in UTF-16
/// units, then its ink's place in [`WINDOW_INKS`].
fn text_runs(grammar: &SyntaxReference, text: &str) -> Vec<Vec<u32>> {
    let mut reader = Some(Reader::new(grammar));
    let mut lines: Vec<&str> = text.split('\n').collect();
    // What follows the last line end is a line only if there is something there.
    if lines.last().is_some_and(|last| last.is_empty()) {
        lines.pop();
    }
    lines
        .into_iter()
        .map(|line| {
            let line = line.strip_suffix('\r').unwrap_or(line);
            // Once the grammar gives up, the rest stays plain: the lines are still counted.
            let runs = match reader.as_mut().map(|reader| reader.line(line)) {
                Some(Ok(runs)) => runs,
                Some(Err(_)) => {
                    reader = None;
                    Vec::new()
                }
                None => Vec::new(),
            };
            flat(line, &runs)
        })
        .collect()
}

/// `runs`, counted in characters, as three numbers each counted in UTF-16 units.
fn flat(line: &str, runs: &[Run]) -> Vec<u32> {
    if runs.is_empty() {
        return Vec::new();
    }
    // Where each character starts in UTF-16 units, and one more for the end.
    let mut starts: Vec<u32> = Vec::with_capacity(line.len() + 1);
    let mut at = 0;
    for character in line.chars() {
        starts.push(at);
        at += character.len_utf16() as u32;
    }
    starts.push(at);
    let unit = |column: usize| starts[column.min(starts.len() - 1)];
    runs.iter()
        .flat_map(|run| {
            let ink = WINDOW_INKS.iter().position(|(ink, _)| *ink == run.ink).unwrap_or(0) as u32;
            [unit(run.from), unit(run.to) - unit(run.from), ink]
        })
        .collect()
}

/// Files coloured in the background, for the diff they were asked for.
#[derive(Debug, Clone)]
pub(crate) struct ColoursRead {
    pub of: FoldsOf,
    done: Vec<(String, Arc<FileColours>)>,
    whole: bool,
    /// Those still to do.
    rest: Vec<Patch>,
}

/// Colour the first of `patches`, for a while. Blocking.
fn colour_some(of: FoldsOf, patches: Vec<Patch>, tab: usize, stop: &AtomicBool) -> ColoursRead {
    let started = Instant::now();
    let mut done = Vec::new();
    let mut patches = patches.into_iter();
    while started.elapsed() < HAND_OVER {
        let Some(patch) = patches.next() else {
            break;
        };
        match colours(&patch, None, tab, stop) {
            Some(colours) => done.push((patch.path, Arc::new(colours))),
            None => return ColoursRead { of, done: Vec::new(), whole: false, rest: Vec::new() },
        }
    }
    ColoursRead { of, done, whole: false, rest: patches.collect() }
}

impl GitApp {
    fn code_colours_mut(&mut self, surface: Surface) -> Option<&mut DiffColours> {
        match surface {
            Surface::Pane => self.active_session_mut().map(|session| &mut session.diff_colours),
            Surface::Compare => self.compare.as_mut().map(|compare| &mut compare.colours),
        }
    }

    pub(crate) fn code_colours(&self, surface: Surface) -> Option<&DiffColours> {
        match surface {
            Surface::Pane => self.active_session().map(|session| &session.diff_colours),
            Surface::Compare => self.compare.as_ref().map(|compare| &compare.colours),
        }
    }

    /// Colour those of `patches` that are not yet, from their own lines.
    pub(crate) fn colour_patches(&self, surface: Surface, patches: Vec<Patch>) -> Task<Message> {
        let (Some(of), Some(held)) = (self.shown_diff(surface), self.code_colours(surface)) else {
            return Task::none();
        };
        let mut lines = 0;
        let wanted: Vec<Patch> = patches
            .into_iter()
            .filter(|patch| held.wants(&patch.path))
            .take_while(|patch| {
                lines += patch.hunks.iter().map(|hunk| hunk.lines.len()).sum::<usize>();
                lines <= MOST_LINES
            })
            .collect();
        if wanted.is_empty() {
            return Task::none();
        }
        let (stop, tab) = (held.stop(), self.settings.diffs.tab());
        let interrupted = of.clone();
        Task::perform(
            crate::jobs::in_background(
                move || colour_some(of, wanted, tab, &stop),
                || ColoursRead { of: interrupted, done: Vec::new(), whole: false, rest: Vec::new() },
            ),
            Message::DiffColoursRead,
        )
    }

    /// Colour all of the file of `patch`, whose new version is `file`.
    pub(crate) fn colour_file(&self, surface: Surface, patch: Patch, file: Arc<[String]>) -> Task<Message> {
        let (Some(of), Some(held)) = (self.shown_diff(surface), self.code_colours(surface)) else {
            return Task::none();
        };
        let (stop, tab) = (held.stop(), self.settings.diffs.tab());
        let read = move |done| ColoursRead { of: of.clone(), done, whole: true, rest: Vec::new() };
        let interrupted = read.clone();
        Task::perform(
            crate::jobs::in_background(
                move || {
                    let found = colours(&patch, Some(&file), tab, &stop);
                    read(found.map(|found| (patch.path, Arc::new(found))).into_iter().collect())
                },
                move || interrupted(Vec::new()),
            ),
            Message::DiffColoursRead,
        )
    }

    pub(crate) fn diff_colours_read(&mut self, read: ColoursRead) -> Task<Message> {
        let Some(surface) = self.surface_showing(&read.of) else {
            return Task::none();
        };
        if let Some(held) = self.code_colours_mut(surface) {
            for (path, colours) in read.done {
                held.take(path, colours, read.whole);
            }
        }
        self.colour_patches(surface, read.rest)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// `patches` coloured, for the diff `of`.
    pub(crate) fn all_of(of: FoldsOf, patches: Vec<Patch>) -> ColoursRead {
        colour_some(of, patches, 4, &AtomicBool::new(false))
    }

    use core_domain::{ChangeKind, DiffLine, Hunk};
    use DiffLineKind::{Added as A, Context as C, Removed as R};

    fn patch(path: &str, hunks: &[(&str, &[(DiffLineKind, &str)])]) -> Patch {
        let hunks = hunks.iter().map(|(header, lines)| Hunk {
            header: header.to_string(),
            lines: lines.iter().map(|(kind, text)| DiffLine::new(*kind, *text)).collect(),
        });
        Patch { path: path.into(), hunks: hunks.collect(), binary: false, kind: ChangeKind::Modified, old_path: None }
    }

    /// The words of `text` that have a colour, read as line 1 of a file called `path`.
    fn words(path: &str, text: &str) -> Vec<(String, Ink)> {
        let found = colours(&patch(path, &[("@@ -0,0 +1 @@", &[(A, text)])]), None, 4, &AtomicBool::new(false)).expect("not stopped");
        inked(text, found.line(Some(1), false))
    }

    fn inked(text: &str, runs: &[Run]) -> Vec<(String, Ink)> {
        let cut = |run: &Run| text.chars().skip(run.from).take(run.to - run.from).collect::<String>().trim_end().to_string();
        runs.iter().map(|run| (cut(run), run.ink)).collect()
    }

    fn word(text: &str, ink: Ink) -> (String, Ink) {
        (text.to_string(), ink)
    }

    /// The words a window would colour in line `at` of `text`, with the names of their inks.
    fn window_words(colours: &core_domain::CodeColours, runs: &[Vec<u32>], text: &str, at: usize) -> Vec<(String, String)> {
        let line: Vec<u16> = text.split('\n').nth(at).expect("the line").trim_end_matches('\r').encode_utf16().collect();
        runs[at]
            .chunks(3)
            .map(|run| {
                let word = String::from_utf16(&line[run[0] as usize..(run[0] + run[1]) as usize]).expect("whole characters");
                (word.trim_end().to_string(), colours.inks[run[2] as usize].clone())
            })
            .collect()
    }

    #[test]
    fn a_window_is_given_the_panes_inks_for_both_whole_versions() {
        let left = "// old\r\nlet a = 1;\r\n";
        let right = "let s = \"\u{1F600}\"; // \u{e9}\nfn go() {}";
        let colours = window_colours("src/a.rs", left, right).expect("rust has a grammar");
        let said = |word: &str, ink: &str| (word.to_string(), ink.to_string());

        assert_eq!(colours.left.len(), 2, "a line for each line, the last line end making none");
        assert_eq!(colours.right.len(), 2, "and one for a last line that has no end");
        assert_eq!(window_words(&colours, &colours.left, left, 0), [said("// old", "comment")], "without the line's \\r");
        assert_eq!(
            window_words(&colours, &colours.left, left, 1),
            [said("let", "keyword"), said("=", "operator"), said("1", "number"), said(";", "punctuation")]
        );
        // The face is two UTF-16 units and one character: what follows it is still found.
        assert_eq!(
            window_words(&colours, &colours.right, right, 0),
            [said("let", "keyword"), said("=", "operator"), said("\"\u{1F600}\"", "string_literal"), said(";", "punctuation"), said("// \u{e9}", "comment")]
        );
        assert_eq!(
            window_words(&colours, &colours.right, right, 1),
            [said("fn", "keyword"), said("go", "method_call"), said("() {}", "punctuation")]
        );
        // The same words in the same inks as the pane gives the line.
        assert_eq!(words("src/a.rs", "fn go() {}"), [word("fn", Ink::Keyword), word("go", Ink::Call), word("() {}", Ink::Punctuation)]);
    }

    #[test]
    fn a_window_is_left_to_colour_what_no_grammar_here_reads() {
        assert_eq!(window_colours("notes.unknownkind", "a\n", "b\n"), None);
    }

    #[test]
    fn every_ink_has_a_name_the_windows_know() {
        let look = core_domain::LookChoices { theme: core_domain::ThemeChoice::Light, ..Default::default() };
        let sent = crate::theme::DesignTokens::for_look(&look, false).window_colours();
        for (_, name) in WINDOW_INKS {
            assert!(sent.contains_key(name), "{name} is not a colour the windows are sent");
        }
    }

    /// The words of `text` in `ink`, read as line 1 of a file called `path`.
    fn words_in(path: &str, text: &str, ink: Ink) -> Vec<String> {
        words(path, text).into_iter().filter(|(_, of)| *of == ink).map(|(word, _)| word).collect()
    }

    #[test]
    fn types_constants_operators_and_punctuation_have_inks_of_their_own() {
        let line = "public class OrderService : IOrderService { bool ok = a == null; }";
        assert_eq!(words_in("a.cs", line, Ink::Type), ["OrderService", "IOrderService"]);
        assert_eq!(words_in("a.cs", line, Ink::Constant), ["null"]);
        assert!(words_in("a.cs", line, Ink::Operator).iter().any(|word| word == "=="), "{:?}", words("a.cs", line));
        assert!(words_in("a.cs", line, Ink::Punctuation).iter().any(|word| word.contains('{')), "{:?}", words("a.cs", line));
        // A quote stays with its string.
        assert_eq!(words_in("a.cs", r#"var s = "a b";"#, Ink::Text), [r#""a b""#]);
        let rust = "fn take(path: String) -> Option<u32> { None }";
        assert!(words_in("a.rs", rust, Ink::Variable).contains(&"path".to_string()), "{:?}", words("a.rs", rust));
        assert!(!words_in("a.rs", rust, Ink::Type).is_empty(), "{:?}", words("a.rs", rust));
        for ink in Ink::ALL {
            assert!(WINDOW_INKS.iter().any(|(of, _)| *of == ink), "{ink:?} has no name for the windows");
        }
    }

    #[test]
    fn csharp_has_its_words_coloured() {
        assert_eq!(
            words("src/Order.cs", r#"public static int Count(string é) => Find("a b", 12); // all"#),
            [
                word("public static int", Ink::Keyword),
                word("Count", Ink::Call),
                word("(", Ink::Punctuation),
                word("string", Ink::Keyword),
                word("é", Ink::Variable),
                word(")", Ink::Punctuation),
                word("=>", Ink::Operator),
                word("Find", Ink::Call),
                word("(", Ink::Punctuation),
                word("\"a b\"", Ink::Text),
                word(",", Ink::Punctuation),
                word("12", Ink::Number),
                word(");", Ink::Punctuation),
                word("// all", Ink::Comment),
            ],
            "counted in characters, not bytes"
        );
        assert_eq!(
            words("a.cs", "var x = new Order();"),
            [word("var", Ink::Keyword), word("x", Ink::Variable), word("=", Ink::Operator), word("new", Ink::Keyword), word("Order", Ink::Type), word("();", Ink::Punctuation)]
        );
        assert_eq!(
            words("a.cs", "[Fact] class A : B { }"),
            [
                word("[", Ink::Punctuation),
                word("Fact", Ink::Directive),
                word("]", Ink::Punctuation),
                word("class", Ink::Keyword),
                word("A", Ink::Type),
                word(":", Ink::Punctuation),
                word("B", Ink::Type),
                word("{ }", Ink::Punctuation),
            ]
        );
        assert_eq!(words("a.cs", "public record Order(int Id);")[0], word("public record", Ink::Keyword));
    }

    #[test]
    fn tsx_has_its_words_coloured_and_code_in_a_string_is_code() {
        let found = words("a.tsx", "const a = <Button title={`n${count} b`}>don't</Button>;");
        assert!(found.contains(&word("const", Ink::Keyword)), "{found:?}");
        assert!(found.contains(&word("Button", Ink::Tag)), "{found:?}");
        assert!(found.contains(&word("title", Ink::Attribute)), "{found:?}");
        assert!(found.contains(&word("count", Ink::Variable)), "code inside a string is code: {found:?}");
        assert!(!found.iter().any(|(text, ink)| *ink == Ink::Text && text.contains("count") || text.contains("don")), "{found:?}");
    }

    #[test]
    fn kinds_of_file_without_a_grammar_of_their_own_use_a_near_one() {
        for path in ["a.csproj", "App.axaml", "a.jsx", "a.mjs", "Page.razor", "a.jsonc", "Cargo.lock", "Dockerfile", "deep/A.CS", "a.yml", "a.rs", "a.sql"] {
            assert!(grammar(path).is_some(), "{path}");
        }
        assert!(grammar("notes.unheard").is_none());
        assert_eq!(words("notes.unheard", "public int 1"), []);
    }

    /// Lines 1 to 6; the comment opened on line 2 ends on line 5.
    const FILE: [&str; 6] = ["int a = 1;", "/* one", "two", "three", "four */", "int b = 2;"];

    #[test]
    fn a_comment_opened_above_the_change_is_known_once_the_file_is_read() {
        let patch = patch("a.cs", &[("@@ -4 +4 @@", &[(R, "int old = 3;"), (A, "three")])]);
        let stop = AtomicBool::new(false);
        let part = colours(&patch, None, 4, &stop).expect("not stopped");
        assert_eq!(inked("int old = 3;", part.line(Some(4), true))[0], word("int", Ink::Keyword), "a guess");
        let file: Vec<String> = FILE.map(String::from).to_vec();
        let whole = colours(&patch, Some(&file), 4, &stop).expect("not stopped");
        assert_eq!(inked("int old = 3;", whole.line(Some(4), true)), [word("int old = 3;", Ink::Comment)]);
        assert_eq!(inked("three", whole.line(Some(4), false)), [word("three", Ink::Comment)]);
        assert_eq!(inked(FILE[5], whole.line(Some(6), false))[0], word("int", Ink::Keyword), "after the last change too");
    }

    #[test]
    fn a_removed_line_does_not_change_how_the_new_version_is_read() {
        let patch = patch("a.cs", &[("@@ -1,2 +1,2 @@", &[(R, "/* open"), (A, "int a;"), (C, "int b;")])]);
        let found = colours(&patch, None, 4, &AtomicBool::new(false)).expect("not stopped");
        assert_eq!(inked("/* open", found.line(Some(1), true)), [word("/* open", Ink::Comment)]);
        assert_eq!(inked("int b;", found.line(Some(2), false))[0], word("int", Ink::Keyword));
    }

    #[test]
    fn a_very_long_line_is_left_plain_and_a_stopped_job_ends() {
        let long = "int a; ".repeat(LONG_LINE / 7 + 1);
        assert_eq!(words("a.cs", &long), []);
        assert_eq!(colours(&patch("a.cs", &[("@@ -0,0 +1 @@", &[(A, "int a;")])]), None, 4, &AtomicBool::new(true)), None);
    }

    #[test]
    fn a_diff_that_is_left_stops_its_jobs() {
        let held = DiffColours::default();
        let stop = held.stop();
        drop(held.clone());
        assert!(!stop.load(Ordering::Relaxed), "a copy is gone, not the diff");
        drop(held);
        assert!(stop.load(Ordering::Relaxed));
    }

    #[test]
    fn colours_of_the_whole_file_are_not_replaced_by_a_guess() {
        let (guess, sure) = (Arc::new(FileColours::default()), Arc::new(FileColours { new: [(1, vec![])].into(), ..Default::default() }));
        let mut held = DiffColours::default();
        held.take("a.cs".into(), sure.clone(), true);
        held.take("a.cs".into(), guess.clone(), false);
        assert_eq!(held.of("a.cs"), Some(&*sure));
        // The diff read again: the old ones stay on show, and any new ones are better.
        held.read_again();
        assert_eq!(held.of("a.cs"), Some(&*sure));
        assert!(held.wants("a.cs"));
        held.take("a.cs".into(), guess.clone(), false);
        assert_eq!(held.of("a.cs"), Some(&*guess));
        assert!(!held.wants("a.cs"));
    }
}
