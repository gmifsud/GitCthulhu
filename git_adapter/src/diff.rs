//! Parse unified diffs and turn one hunk back into a patch `git apply` accepts.

use core_domain::{ChangeKind, DiffLine, DiffLineKind, DomainError, Hunk, LineEnd, Patch};

/// How git marks, on a line of its own, that the line before has no newline after it.
const NO_NEWLINE: &str = "\\ No newline at end of file";

/// Parse `git diff` / `git show` output into one [`Patch`] per file.
pub(crate) fn parse_patches(text: &[u8]) -> Vec<Patch> {
    let mut patches = Vec::new();
    let mut current: Option<Draft> = None;

    for raw in text.split(|byte| *byte == b'\n') {
        let decoded = String::from_utf8_lossy(raw);
        let line = decoded.trim_end_matches('\r');
        if let Some(spec) = line.strip_prefix("diff --git ") {
            push_draft(&mut patches, current.take());
            current = Some(Draft {
                path: new_path_in(spec).unwrap_or_default(),
                ..Draft::default()
            });
            continue;
        }
        if line.starts_with("Binary files ") {
            if let Some(draft) = current.as_mut() {
                draft.binary = true;
            }
            continue;
        }
        // The extended headers say what happened to the file. A hunk's lines start with a
        // sign or a space, so none is mistaken for one.
        if let Some(draft) = current.as_mut() {
            if line.starts_with("new file mode ") {
                draft.kind = ChangeKind::Added;
                continue;
            }
            if line.starts_with("deleted file mode ") {
                draft.kind = ChangeKind::Deleted;
                continue;
            }
            if let Some(path) = line.strip_prefix("rename from ") {
                draft.kind = ChangeKind::Renamed;
                draft.renamed_from = Some(header_path(path));
                continue;
            }
            if let Some(path) = line.strip_prefix("rename to ") {
                draft.path = header_path(path);
                continue;
            }
        }
        // Only before the first hunk: inside one, `--- x` is the removed line `-- x`, and
        // `+++ x` the added line `++ x`. The next file starts with its own `diff --git`.
        let in_hunk = current.as_ref().is_some_and(|draft| draft.hunk.is_some());
        if let Some(path) = line.strip_prefix("--- ").filter(|_| !in_hunk) {
            if let Some(draft) = current.as_mut() {
                draft.old_path = Some(diff_path(path));
            }
            continue;
        }
        if let Some(path) = line.strip_prefix("+++ ").filter(|_| !in_hunk) {
            if let Some(draft) = current.as_mut() {
                let new_path = diff_path(path);
                draft.path = if new_path == "/dev/null" {
                    draft.old_path.clone().unwrap_or(new_path)
                } else {
                    new_path
                };
            }
            continue;
        }
        if line.starts_with("@@") {
            if let Some(draft) = current.as_mut() {
                draft.flush_hunk();
                draft.hunk = Some(Hunk {
                    header: line.to_string(),
                    lines: Vec::new(),
                });
            }
            continue;
        }
        let Some(draft) = current.as_mut() else {
            continue;
        };
        let Some(hunk) = draft.hunk.as_mut() else {
            continue;
        };
        // Known by its `\`: git may translate the words.
        if line.starts_with('\\') {
            if let Some(last) = hunk.lines.last_mut() {
                // The newline was the patch's, so a CR before it ends no line: it is text.
                if last.end == LineEnd::CrLf {
                    last.text.push('\r');
                    if let Some(raw) = last.raw.as_mut() {
                        raw.push(b'\r');
                    }
                }
                last.end = LineEnd::Missing;
            }
            continue;
        }
        let kind = match raw.first() {
            Some(b'+') => DiffLineKind::Added,
            Some(b'-') => DiffLineKind::Removed,
            Some(b' ') => DiffLineKind::Context,
            _ => continue,
        };
        hunk.lines.push(ended_line(kind, &raw[1..]));
    }
    push_draft(&mut patches, current);
    patches
}

/// A line of a file that a newline followed, its CR taken off.
fn ended_line(kind: DiffLineKind, bytes: &[u8]) -> DiffLine {
    match bytes.strip_suffix(b"\r") {
        Some(bytes) => line_of(kind, bytes, LineEnd::CrLf),
        None => line_of(kind, bytes, LineEnd::Lf),
    }
}

/// A line holding `bytes`, which are kept beside its text only where the text cannot say them.
fn line_of(kind: DiffLineKind, bytes: &[u8], end: LineEnd) -> DiffLine {
    let (text, raw) = match std::str::from_utf8(bytes) {
        Ok(text) => (text.to_string(), None),
        Err(_) => (String::from_utf8_lossy(bytes).into_owned(), Some(bytes.to_vec())),
    };
    DiffLine { kind, text, end, raw }
}

/// The one change in `git diff`'s answer about one file. A file that became a link, or the other
/// way about, comes as two patches, the old one deleted and the new one added: joined here, as
/// one hunk from all of the old text to all of the new.
pub(crate) fn single_patch(patches: Vec<Patch>) -> Option<Patch> {
    let mut patches = patches.into_iter();
    let (first, second) = (patches.next()?, patches.next());
    let Some(second) = second.filter(|second| {
        (first.kind, second.kind) == (ChangeKind::Deleted, ChangeKind::Added) && first.path == second.path
    }) else {
        return Some(first);
    };
    let lines: Vec<DiffLine> = first.hunks.into_iter().chain(second.hunks).flat_map(|hunk| hunk.lines).collect();
    // git numbers an empty side from 0, and any other from 1.
    let range = |kind| match lines.iter().filter(|line| line.kind == kind).count() {
        0 => "0,0".to_string(),
        count => format!("1,{count}"),
    };
    let header = format!("@@ -{} +{} @@", range(DiffLineKind::Removed), range(DiffLineKind::Added));
    let binary = first.binary || second.binary;
    Some(Patch {
        path: second.path,
        hunks: if binary || lines.is_empty() { Vec::new() } else { vec![Hunk { header, lines }] },
        binary,
        kind: ChangeKind::Modified,
        old_path: None,
    })
}

/// What a hunk's patch does to its file, with the file's mode as git writes it (`100644`). The
/// hunk alone cannot say: one that fills an empty file looks like a new file's, and one that
/// empties a file like a deleted one's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FileChange {
    Added(String),
    Deleted(String),
    Modified,
}

/// A one-hunk unified diff, with the headers that make git create or delete the file. A hunk that
/// leaves lines on the missing side was made before that side went, and stays an ordinary change.
pub(crate) fn render_hunk(path: &str, hunk: &Hunk, change: &FileChange) -> Result<Vec<u8>, DomainError> {
    if path.is_empty() || path.contains('\0') {
        return Err(DomainError::Unknown(
            "a path is empty or cannot be written into a patch".to_string(),
        ));
    }
    let (old, new) = (quoted(&format!("a/{path}")), quoted(&format!("b/{path}")));
    let mut patch = String::new();
    patch.push_str(&format!("diff --git {old} {new}\n"));
    let has_old = hunk.lines.iter().any(|line| line.kind != DiffLineKind::Added);
    let has_new = hunk.lines.iter().any(|line| line.kind != DiffLineKind::Removed);
    patch.push_str(&match change {
        FileChange::Added(mode) if !has_old => format!("new file mode {mode}\n--- /dev/null\n+++ {new}\n"),
        FileChange::Deleted(mode) if !has_new => format!("deleted file mode {mode}\n--- {old}\n+++ /dev/null\n"),
        _ => format!("--- {old}\n+++ {new}\n"),
    });
    patch.push_str(&hunk.header);
    patch.push('\n');
    let mut patch = patch.into_bytes();
    for line in &hunk.lines {
        let mark = match line.kind {
            DiffLineKind::Context => b' ',
            DiffLineKind::Added => b'+',
            DiffLineKind::Removed => b'-',
        };
        patch.push(mark);
        patch.extend_from_slice(line.bytes());
        match line.end {
            LineEnd::Lf => patch.push(b'\n'),
            LineEnd::CrLf => patch.extend_from_slice(b"\r\n"),
            LineEnd::Missing => {
                patch.push(b'\n');
                patch.extend_from_slice(NO_NEWLINE.as_bytes());
                patch.push(b'\n');
            }
        }
    }
    Ok(patch)
}

/// An untracked file that git stores as `bytes`, shown as one added hunk. A NUL byte marks it
/// binary.
pub(crate) fn patch_from_worktree(path: &str, bytes: &[u8]) -> Patch {
    if bytes.contains(&0) {
        return Patch {
            path: path.to_string(),
            hunks: Vec::new(),
            binary: true,
            kind: ChangeKind::Untracked,
            old_path: None,
        };
    }
    if bytes.is_empty() {
        return Patch {
            path: path.to_string(),
            hunks: Vec::new(),
            binary: false,
            kind: ChangeKind::Untracked,
            old_path: None,
        };
    }
    let lines: Vec<DiffLine> = bytes
        .split_inclusive(|byte| *byte == b'\n')
        .map(|line| match line.strip_suffix(b"\n") {
            Some(line) => ended_line(DiffLineKind::Added, line),
            None => line_of(DiffLineKind::Added, line, LineEnd::Missing),
        })
        .collect();
    let count = lines.len();
    Patch {
        path: path.to_string(),
        hunks: vec![Hunk {
            header: format!("@@ -0,0 +1,{count} @@"),
            lines,
        }],
        binary: false,
        kind: ChangeKind::Untracked,
        old_path: None,
    }
}

struct Draft {
    path: String,
    /// The `---` line's path (`/dev/null` for an added file).
    old_path: Option<String>,
    hunks: Vec<Hunk>,
    hunk: Option<Hunk>,
    binary: bool,
    kind: ChangeKind,
    /// The `rename from` header's path.
    renamed_from: Option<String>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            path: String::new(),
            old_path: None,
            hunks: Vec::new(),
            hunk: None,
            binary: false,
            kind: ChangeKind::Modified,
            renamed_from: None,
        }
    }
}

impl Draft {
    fn flush_hunk(&mut self) {
        if let Some(hunk) = self.hunk.take() {
            self.hunks.push(hunk);
        }
    }
}

fn push_draft(patches: &mut Vec<Patch>, draft: Option<Draft>) {
    let Some(mut draft) = draft else {
        return;
    };
    draft.flush_hunk();
    if draft.path.is_empty() && draft.old_path.is_none() && !draft.binary {
        return;
    }
    let path = if draft.path.is_empty() {
        draft.old_path.unwrap_or_default()
    } else {
        draft.path
    };
    if path.is_empty() || path == "/dev/null" {
        return;
    }
    patches.push(Patch {
        path,
        hunks: draft.hunks,
        binary: draft.binary,
        kind: draft.kind,
        old_path: draft.renamed_from,
    });
}

/// The path on a `---` or `+++` line, without its `a/` or `b/`.
fn diff_path(raw: &str) -> String {
    let path = header_path(raw);
    path.strip_prefix("b/")
        .or_else(|| path.strip_prefix("a/"))
        .map(str::to_string)
        .unwrap_or(path)
}

/// The new path in a `diff --git <old> <new>` line. Git quotes each side on its own, so either,
/// both or neither may be quoted.
fn new_path_in(spec: &str) -> Option<String> {
    if let Some((_, rest)) = unquoted(spec) {
        return Some(diff_path(rest.strip_prefix(' ')?));
    }
    // An unquoted name holds no `"`, so the first one opens the new side.
    if let Some(start) = spec.find('"') {
        return Some(diff_path(&spec[start..]));
    }
    spec.rsplit_once(" b/").map(|(_, path)| path.to_string())
}

/// A header line's path as it is in the repository. Git ends an unquoted name that has a space
/// in it with a tab; a tab in the name itself is always quoted.
fn header_path(raw: &str) -> String {
    match unquoted(raw) {
        Some((path, _)) => path,
        None => raw.split('\t').next().unwrap_or(raw).to_string(),
    }
}

/// Git's short escapes in a quoted name; any other byte is `\` and three octal digits.
const ESCAPES: [(u8, u8); 9] = [
    (b'a', 0x07),
    (b'b', 0x08),
    (b't', b'\t'),
    (b'n', b'\n'),
    (b'v', 0x0b),
    (b'f', 0x0c),
    (b'r', b'\r'),
    (b'"', b'"'),
    (b'\\', b'\\'),
];

/// Decode the C-quoted name `text` starts with, and give what follows its closing quote.
/// `None` when `text` does not start with a whole quoted name.
pub(crate) fn unquoted(text: &str) -> Option<(String, &str)> {
    let body = text.strip_prefix('"')?;
    let bytes = body.as_bytes();
    // Octal escapes are single bytes of the name's UTF-8, so it is decoded as a whole.
    let mut name = Vec::new();
    let mut at = 0;
    loop {
        match *bytes.get(at)? {
            b'"' => return Some((String::from_utf8_lossy(&name).into_owned(), &body[at + 1..])),
            b'\\' => {
                let escape = *bytes.get(at + 1)?;
                if let Some((_, byte)) = ESCAPES.iter().find(|(letter, _)| *letter == escape) {
                    name.push(*byte);
                    at += 2;
                } else {
                    let octal = std::str::from_utf8(bytes.get(at + 1..at + 4)?).ok()?;
                    name.push(u8::from_str_radix(octal, 8).ok()?);
                    at += 4;
                }
            }
            byte => {
                name.push(byte);
                at += 1;
            }
        }
    }
}

/// `path` as git writes it in a patch: quoted only when it holds a character that would end or
/// change the name. Other characters, accented ones included, are read back as they are.
fn quoted(path: &str) -> String {
    if !path.contains(|ch: char| ch.is_ascii_control() || ch == '"' || ch == '\\') {
        return path.to_string();
    }
    let mut out = String::from('"');
    for ch in path.chars() {
        match ESCAPES.iter().find(|(_, byte)| char::from(*byte) == ch) {
            Some((letter, _)) => out.extend(['\\', char::from(*letter)]),
            None if ch.is_ascii_control() => out.push_str(&format!("\\{:03o}", u32::from(ch))),
            None => out.push(ch),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_unified_diff_keeps_each_hunk_and_its_path() {
        let text = "\
diff --git a/src/a.rs b/src/a.rs
index 111..222 100644
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,2 +1,3 @@
 keep
-old
+new
+extra
@@ -8 +9 @@ fn tail
 context
-drop
";
        let patches = parse_patches(text.as_bytes());
        assert_eq!(patches.len(), 1);
        assert_eq!(patches[0].path, "src/a.rs");
        assert!(!patches[0].binary);
        assert_eq!(patches[0].hunks.len(), 2);
        assert_eq!(patches[0].hunks[0].header, "@@ -1,2 +1,3 @@");
        assert_eq!(
            patches[0].hunks[0].lines,
            vec![
                DiffLine::new(DiffLineKind::Context, "keep"),
                DiffLine::new(DiffLineKind::Removed, "old"),
                DiffLine::new(DiffLineKind::Added, "new"),
                DiffLine::new(DiffLineKind::Added, "extra"),
            ]
        );
        assert_eq!(patches[0].hunks[1].lines.len(), 2);
    }

    #[test]
    fn a_deleted_file_keeps_the_old_path() {
        let text = "\
diff --git a/gone.txt b/gone.txt
--- a/gone.txt
+++ /dev/null
@@ -1 +0,0 @@
-gone
";
        let patches = parse_patches(text.as_bytes());
        assert_eq!(patches[0].path, "gone.txt");
        assert_eq!(patches[0].hunks[0].lines[0].kind, DiffLineKind::Removed);
    }

    #[test]
    fn the_extended_headers_give_the_kind() {
        let text = "\
diff --git a/new.txt b/new.txt
new file mode 100644
index 0000000..3e75765
--- /dev/null
+++ b/new.txt
@@ -0,0 +1 @@
+new
diff --git a/gone.txt b/gone.txt
deleted file mode 100644
index 3e75765..0000000
--- a/gone.txt
+++ /dev/null
@@ -1 +0,0 @@
-gone
diff --git a/old name.txt b/new name.txt
similarity index 100%
rename from old name.txt
rename to new name.txt
diff --git a/same.txt b/same.txt
index 111..222 100644
--- a/same.txt
+++ b/same.txt
@@ -1 +1 @@
-new file mode 100644
+deleted file mode 100644
";
        let kinds: Vec<_> = parse_patches(text.as_bytes())
            .into_iter()
            .map(|patch| (patch.path, patch.kind, patch.old_path))
            .collect();
        assert_eq!(
            kinds,
            vec![
                ("new.txt".to_string(), ChangeKind::Added, None),
                ("gone.txt".to_string(), ChangeKind::Deleted, None),
                ("new name.txt".to_string(), ChangeKind::Renamed, Some("old name.txt".to_string())),
                ("same.txt".to_string(), ChangeKind::Modified, None),
            ]
        );
    }

    #[test]
    fn a_rename_with_changes_keeps_its_old_path_and_hunk() {
        let text = "\
diff --git a/old.txt b/new.txt
similarity index 80%
rename from old.txt
rename to new.txt
index 111..222 100644
--- a/old.txt
+++ b/new.txt
@@ -1,2 +1,2 @@
 keep
-before
+after
";
        let patches = parse_patches(text.as_bytes());
        assert_eq!(patches.len(), 1);
        let patch = &patches[0];
        assert_eq!(patch.path, "new.txt");
        assert_eq!(patch.kind, ChangeKind::Renamed);
        assert_eq!(patch.old_path.as_deref(), Some("old.txt"));
        assert_eq!(patch.hunks.len(), 1);
        assert_eq!(patch.hunks[0].header, "@@ -1,2 +1,2 @@");
        let kinds: Vec<_> = patch.hunks[0].lines.iter().map(|line| (line.kind, line.text.as_str())).collect();
        assert_eq!(
            kinds,
            vec![(DiffLineKind::Context, "keep"), (DiffLineKind::Removed, "before"), (DiffLineKind::Added, "after")]
        );
    }

    #[test]
    fn a_binary_file_has_no_hunks() {
        let text = "\
diff --git a/pic.bin b/pic.bin
Binary files a/pic.bin and b/pic.bin differ
";
        let patches = parse_patches(text.as_bytes());
        assert_eq!(patches.len(), 1);
        assert!(patches[0].binary);
        assert!(patches[0].hunks.is_empty());
    }

    #[test]
    fn rendering_a_hunk_round_trips_through_the_parser() {
        let hunk = Hunk {
            header: "@@ -1 +1,2 @@".into(),
            lines: vec![
                DiffLine::new(DiffLineKind::Removed, "old"),
                DiffLine::new(DiffLineKind::Added, "new"),
            ],
        };
        let rendered = render_hunk("a.txt", &hunk, &FileChange::Modified).expect("render");
        let patches = parse_patches(&rendered);
        assert_eq!(patches[0].path, "a.txt");
        assert_eq!(patches[0].hunks[0], hunk);
    }

    #[test]
    fn every_line_end_round_trips_and_none_is_text() {
        let body = "@@ -1,3 +1,2 @@\n lf\n-crlf\r\n-none\n\\ No newline at end of file\n+lone\r\n\\ No newline at end of file\n";
        let text = format!("diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n{body}");
        let hunk = parse_patches(text.as_bytes()).remove(0).hunks.remove(0);
        let ends: Vec<_> = hunk.lines.iter().map(|line| (line.text.as_str(), line.end)).collect();
        assert_eq!(
            ends,
            vec![
                ("lf", LineEnd::Lf),
                ("crlf", LineEnd::CrLf),
                ("none", LineEnd::Missing),
                // A CR with no newline after it ends no line.
                ("lone\r", LineEnd::Missing),
            ]
        );
        assert_eq!(render_hunk("a.txt", &hunk, &FileChange::Modified).expect("render"), text.as_bytes());
    }

    #[test]
    fn bytes_that_are_not_utf_8_round_trip_beside_the_text_shown_for_them() {
        let text = b"diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-caf\xe9\r\n+\xe8\r\n\\ No newline at end of file\n";
        let hunk = parse_patches(text).remove(0).hunks.remove(0);
        let shown: Vec<_> = hunk.lines.iter().map(|line| (line.text.as_str(), line.end)).collect();
        assert_eq!(shown, vec![("caf\u{fffd}", LineEnd::CrLf), ("\u{fffd}\r", LineEnd::Missing)]);
        assert_eq!(render_hunk("a.txt", &hunk, &FileChange::Modified).expect("render"), text);
    }

    #[test]
    fn a_links_text_keeps_its_line_ends_out_of_what_is_shown() {
        let lines = patch_from_worktree("link", b"one\r\ntwo").hunks.remove(0).lines;
        let ends: Vec<_> = lines.iter().map(|line| (line.text.as_str(), line.end)).collect();
        assert_eq!(ends, vec![("one", LineEnd::CrLf), ("two", LineEnd::Missing)]);
    }

    #[test]
    fn each_side_of_a_diff_header_may_be_quoted_on_its_own() {
        let new_path = |spec: &str| new_path_in(spec);
        assert_eq!(new_path(r#"a/plain.txt "b/caf\303\251.txt""#).as_deref(), Some("caf\u{e9}.txt"));
        assert_eq!(new_path(r#""a/caf\303\251.txt" b/plain name.txt"#).as_deref(), Some("plain name.txt"));
        assert_eq!(new_path(r#""a/x\" b/y" "b/x\" b/y""#).as_deref(), Some("x\" b/y"));
    }

    #[test]
    fn a_quoted_name_reads_back_as_it_was() {
        for name in ["a\u{7}\u{8}\t\n\u{b}\u{c}\r\"\\z", "\u{1}\u{7f}", "\t caf\u{e9}", "plain name"] {
            assert_eq!(header_path(&quoted(name)), name);
        }
        assert_eq!(quoted("caf\u{e9} \u{1}"), "\"caf\u{e9} \\001\"");
    }

    #[test]
    fn a_name_that_is_not_wholly_quoted_is_taken_as_it_is() {
        for raw in [r#""open"#, r#""bad\q""#, r#""cut\30""#, r#""over\777""#] {
            assert_eq!(header_path(raw), raw);
        }
    }

    #[test]
    fn an_untracked_file_is_one_added_hunk() {
        let patch = patch_from_worktree("note.txt", b"one\ntwo\n");
        assert_eq!(patch.hunks.len(), 1);
        assert_eq!(patch.hunks[0].lines.len(), 2);
        assert_eq!(patch.hunks[0].lines[0].text, "one");
        assert!(!patch.binary);
        assert!(patch_from_worktree("blob", b"a\0b").binary);
    }
}
