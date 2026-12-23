//! Finishing, skipping and settling a merge, rebase, cherry-pick or revert that stopped.

use core_domain::{ConflictSide, DomainError, RepoOperation};

use crate::command::{self, run_git, run_git_paths, run_git_stdout, LITERAL};
use crate::{operation_command, unknown};

/// Stands for `#` as the mark of a comment while git finishes: a line of the user's message that
/// starts with `#`, such as a ticket number, is then text. No message starts a line with it.
const COMMENT_MARK: &str = "\u{1}";

/// `git <operation> --continue`, or the commit that finishes a merge, with the message as it was.
pub(crate) fn finish(repo_path: &str, git_dir: &std::path::Path, operation: RepoOperation) -> Result<(), DomainError> {
    let args: &[&str] = match operation {
        RepoOperation::Merge => &["commit", "--no-edit"],
        other => &[operation_command(other), "--continue"],
    };
    keeping_the_message(repo_path, git_dir, args)
}

/// `git <operation> --skip`: the commit it is stopped at is left out.
pub(crate) fn skip(repo_path: &str, git_dir: &std::path::Path, operation: RepoOperation) -> Result<(), DomainError> {
    if operation == RepoOperation::Merge {
        return Err(unknown("a merge has no commit to skip"));
    }
    keeping_the_message(repo_path, git_dir, &[operation_command(operation), "--skip"])
}

fn keeping_the_message(repo_path: &str, git_dir: &std::path::Path, args: &[&str]) -> Result<(), DomainError> {
    // A rebase reads its own copy. Bytes, not text: a message need not be UTF-8.
    let rebase = git_dir.join("rebase-merge");
    let files = [git_dir.join("MERGE_MSG"), rebase.join("message"), rebase.join("message-squash")];
    let rewrite = |change: &dyn Fn(&[u8]) -> Vec<u8>| -> Result<(), DomainError> {
        for file in &files {
            let Ok(message) = std::fs::read(file) else { continue };
            let changed = change(&message);
            if changed != message {
                std::fs::write(file, changed).map_err(unknown)?;
            }
        }
        Ok(())
    };
    rewrite(&|message| marked_as_comments(without_conflict_list(message)))?;
    // `true` as the editor keeps git's prepared message without opening anything.
    let mark = format!("core.commentChar={COMMENT_MARK}");
    let mut all = vec!["-c", "core.editor=true", "-c", "sequence.editor=true", "-c", &mark];
    all.extend_from_slice(args);
    let done = run_git(repo_path, &all);
    // A rebase that stopped at its next commit wrote its list of conflicts with the mark. In a
    // terminal git would not know it for a comment.
    if done.is_err() {
        let mark = COMMENT_MARK.as_bytes()[0];
        rewrite(&|message| message.iter().map(|byte| if *byte == mark { b'#' } else { *byte }).collect())?;
    }
    done
}

/// `message` without the `# Conflicts:` list git ends it with. Only the last such line counts, and
/// only when nothing but its files follows, so the same words in the user's own text stay.
fn without_conflict_list(message: &[u8]) -> &[u8] {
    const HEADING: &[u8] = b"# Conflicts:";
    const FILE: &[u8] = b"#\t";
    let mut start = message.len();
    for line in message.split_inclusive(|byte| *byte == b'\n').rev() {
        start -= line.len();
        let line = line.trim_ascii_end();
        if line == HEADING {
            return &message[..start];
        }
        if !line.is_empty() && !line.starts_with(FILE) {
            break;
        }
    }
    message
}

/// `message` with [`COMMENT_MARK`] on the lines git adds while it combines commits: what each part
/// is, and the messages it leaves out. A `#` line of the user's own keeps its `#`.
fn marked_as_comments(message: &[u8]) -> Vec<u8> {
    const COMBINATION: &[u8] = b"# This is a combination of ";
    if !message.starts_with(COMBINATION) {
        return message.to_vec();
    }
    let mut marked = Vec::with_capacity(message.len());
    let mut left_out = false;
    for line in message.split_inclusive(|byte| *byte == b'\n') {
        let words = line.trim_ascii_end();
        let part = words.starts_with(b"# This is the ") && words.ends_with(b":");
        let skipped = words.starts_with(b"# The ") && words.ends_with(b" will be skipped:");
        let heading = part || skipped || words.starts_with(COMBINATION);
        if heading {
            left_out = skipped;
        }
        if (heading || left_out) && line.starts_with(b"#") {
            marked.extend_from_slice(COMMENT_MARK.as_bytes());
            marked.extend_from_slice(&line[1..]);
        } else {
            marked.extend_from_slice(line);
        }
    }
    marked
}

/// Which sides of a conflicted `path` still have the file.
struct Sides {
    yours: bool,
    theirs: bool,
}

impl Sides {
    fn read(repo_path: &str, path: &str) -> Result<Self, DomainError> {
        let listed = run_git_stdout(repo_path, &[LITERAL, "ls-files", "--unmerged", "--format=%(stage)", "--", path])?;
        let has = |stage: &str| listed.lines().any(|line| line.trim() == stage);
        Ok(Self { yours: has("2"), theirs: has("3") })
    }

    /// One side changed the file and the other deleted it.
    fn one_deleted(&self) -> bool {
        self.yours != self.theirs
    }
}

/// Keep one side's version of `path` and stage it. The side that deleted it deletes it.
pub(crate) fn take_side(repo_path: &str, path: &str, side: ConflictSide) -> Result<(), DomainError> {
    let paths = [path.to_string()];
    let sides = Sides::read(repo_path, path)?;
    let (flag, there) = match side {
        ConflictSide::Yours => ("--ours", sides.yours),
        ConflictSide::Theirs => ("--theirs", sides.theirs),
    };
    if sides.one_deleted() && !there {
        return run_git_paths(repo_path, &["rm", "--quiet"], &paths);
    }
    run_git_paths(repo_path, &["checkout", flag], &paths)?;
    run_git_paths(repo_path, &["add"], &paths)
}

/// A merge tool needs both versions. git would ask at a prompt what to do, and there is none.
pub(crate) fn require_both_sides(repo_path: &str, path: &str) -> Result<(), DomainError> {
    if Sides::read(repo_path, path)?.one_deleted() {
        return Err(unknown(format!(
            "{path} was deleted on one side, so there is nothing to merge. Take one of the two sides under its name: the side that deleted it deletes the file."
        )));
    }
    Ok(())
}

/// Take `paths` out of the index. Before the first commit there is no version to go back to.
pub(crate) fn unstage(repo_path: &str, unborn: bool, paths: &[String]) -> Result<(), DomainError> {
    let command: &[&str] = if unborn { &["reset", "--quiet"] } else { &["restore", "--staged"] };
    run_git_paths(repo_path, command, paths)
}

/// Whether git tracks anything at or under one of `paths`.
pub(crate) fn tracks_any(repo_path: &str, paths: &[String]) -> Result<bool, DomainError> {
    // `ls-files` takes no list through its input, so a long one goes a part at a time.
    const PART: usize = 100;
    for part in paths.chunks(PART) {
        let mut args = vec![LITERAL, "ls-files", "-z", "--"];
        args.extend(part.iter().map(String::as_str));
        let listed = command::git_output(repo_path, &args)?;
        if !listed.status.success() {
            return Err(DomainError::Unknown(command::git_failure_text(&listed)));
        }
        if !listed.stdout.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::{marked_as_comments, without_conflict_list};

    #[test]
    fn only_gits_own_words_about_combining_become_comments() {
        let marked = |text: &str| String::from_utf8(marked_as_comments(text.as_bytes())).unwrap().replace('\u{1}', "~");
        let combined = "# This is a combination of 3 commits.\n# This is the 1st commit message:\n\none\n\n#1 mine\n\n\
            # This is the commit message #2:\n\n#2 mine\n\n# The commit message #3 will be skipped:\n\n# three\n# #3\n";
        assert_eq!(
            marked(combined),
            "~ This is a combination of 3 commits.\n~ This is the 1st commit message:\n\none\n\n#1 mine\n\n\
            ~ This is the commit message #2:\n\n#2 mine\n\n~ The commit message #3 will be skipped:\n\n~ three\n~ #3\n"
        );
        let own = "s\n\n# This is the plan:\n#12\n";
        assert_eq!(marked(own), own);
    }

    #[test]
    fn only_gits_own_list_at_the_end_is_dropped() {
        let cut = |text: &str| String::from_utf8(without_conflict_list(text.as_bytes()).to_vec()).unwrap();
        assert_eq!(cut("s\n\n#12 b\n\n# Conflicts:\n#\ta\n#\tb\n"), "s\n\n#12 b\n\n");
        assert_eq!(cut("s\n\n# Conflicts:\n#\ta\n\nmy words\n"), "s\n\n# Conflicts:\n#\ta\n\nmy words\n");
        assert_eq!(cut("s\n\n#12\n"), "s\n\n#12\n");
        assert_eq!(cut(""), "");
    }
}
