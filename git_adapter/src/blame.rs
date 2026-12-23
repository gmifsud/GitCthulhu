//! Who wrote each line of a file: git's own `blame --porcelain`, read back.

use std::collections::HashMap;

use core_domain::{Blame, BlameCommit, BlameLine, DomainError, FileVersion};

use crate::command::{run_git_patch, LITERAL};
use crate::diff::unquoted;

/// The id git gives lines that are in no commit yet is this, as often as the id is long.
const NOT_COMMITTED: char = '0';

/// `path` and `at` have been checked by the caller, and the file is known to be text.
pub(crate) fn read(repo_path: &str, path: &str, at: Option<&str>) -> Result<Blame, DomainError> {
    let mut args = vec![LITERAL, "blame", "--porcelain", "--encoding=UTF-8"];
    args.extend(at);
    args.extend(["--", path]);
    Ok(parse(&run_git_patch(repo_path, &args)?))
}

/// `text` with every line not committed yet.
pub(crate) fn uncommitted(text: &[u8]) -> Blame {
    let text = text.strip_suffix(b"\n").unwrap_or(text);
    if text.is_empty() {
        return Blame::default();
    }
    let lines = text.split(|byte| *byte == b'\n').map(|line| BlameLine { commit: None, text: line_text(line) }).collect();
    Blame { commits: Vec::new(), lines }
}

/// A file's name, which git quotes when it holds an unusual character.
fn name(text: &str) -> String {
    unquoted(text).map_or_else(|| text.to_string(), |(name, _)| name)
}

fn line_text(line: &[u8]) -> String {
    String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(line)).into_owned()
}

/// Each line of the file is a header, `<id> <line then> <line now> ...`, the commit's facts the
/// first time it is met, and the line's text after a tab.
fn parse(output: &[u8]) -> Blame {
    let mut blame = Blame::default();
    let mut places: HashMap<String, usize> = HashMap::new();
    // The commit of the line being read.
    let mut current: Option<usize> = None;
    let mut in_header = false;
    for line in output.split(|byte| *byte == b'\n') {
        if let Some(text) = line.strip_prefix(b"\t") {
            blame.lines.push(BlameLine { commit: current, text: line_text(text) });
            in_header = false;
            continue;
        }
        let line = String::from_utf8_lossy(line);
        let (key, value) = line.split_once(' ').unwrap_or((&line, ""));
        if !in_header {
            // What follows the last line's text is nothing.
            if key.is_empty() {
                continue;
            }
            in_header = true;
            current = (!key.chars().all(|digit| digit == NOT_COMMITTED)).then(|| {
                *places.entry(key.to_string()).or_insert_with(|| {
                    blame.commits.push(BlameCommit {
                        id: key.to_string(),
                        author: String::new(),
                        timestamp: 0,
                        subject: String::new(),
                        path: String::new(),
                        before: None,
                    });
                    blame.commits.len() - 1
                })
            });
            continue;
        }
        let Some(commit) = current.and_then(|at| blame.commits.get_mut(at)) else {
            continue;
        };
        match key {
            "author" => commit.author = value.to_string(),
            "author-time" => commit.timestamp = value.parse().unwrap_or_default(),
            "summary" => commit.subject = value.to_string(),
            "previous" => {
                commit.before = value.split_once(' ').map(|(id, path)| FileVersion { commit: id.to_string(), path: name(path) });
            }
            "filename" => commit.path = name(value),
            _ => {}
        }
    }
    blame
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quoted_name_before_a_commit_is_read_back() {
        let id = "a".repeat(40);
        let parent = "b".repeat(40);
        let output = format!("{id} 1 1 1\nauthor A\nprevious {parent} \"a \\\"b\\\" \\303\\251.txt\"\nfilename n\n\tone\n");
        let blame = parse(output.as_bytes());
        assert_eq!(blame.commits[0].path, "n");
        assert_eq!(blame.commits[0].before, Some(FileVersion { commit: parent, path: "a \"b\" é.txt".into() }));
    }

    #[test]
    fn a_line_that_looks_like_a_header_is_text() {
        let id = "a".repeat(40);
        let blame = parse(format!("{id} 1 1 2\nauthor A\n\tauthor B\n{id} 2 2\n\t\n").as_bytes());
        assert_eq!(blame.commits[0].author, "A");
        let texts: Vec<_> = blame.lines.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(texts, ["author B", ""]);
    }
}
