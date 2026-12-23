//! The commits that changed one file: one `git log --follow`, read a page at a time while it runs.

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, ChildStdout, Stdio};

use core_domain::{Commit, DomainError, FileCommit, FileHistoryCursor};

use crate::command::{git_output, git_program, LITERAL};

/// Begins each commit, so that one without a file listing is not read into the next.
const RECORD: char = '\u{1}';
/// Id, parents, author, date, subject; each ended by the NUL that `-z` puts after a field.
const FORMAT: &str = "--format=%x01%H%x00%P%x00%an%x00%at%x00%s";

pub(crate) struct LogReader {
    git: Child,
    /// `None` once the history has ended.
    fields: Option<BufReader<ChildStdout>>,
    /// The start of the next commit, met while looking for the last one's listing.
    ahead: Option<String>,
    /// The name asked for: what a commit without a listing is given.
    path: String,
}

/// `path` and `from` have been checked by the caller. `None` when there is no commit yet.
pub(crate) fn open(repo_path: &str, path: &str, from: Option<&str>) -> Result<Option<LogReader>, DomainError> {
    if from.is_none() && !git_output(repo_path, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])?.status.success() {
        return Ok(None);
    }
    let args = [
        LITERAL, "log", "--follow", "-z", "--name-status", "--no-show-signature", "--no-color", "--encoding=UTF-8", FORMAT,
        from.unwrap_or("HEAD"), "--", path,
    ];
    let mut git = git_program(repo_path, &args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| DomainError::Unknown(format!("could not run git: {error}")))?;
    let fields = git.stdout.take().map(BufReader::new);
    Ok(Some(LogReader { git, fields, ahead: None, path: path.to_string() }))
}

impl LogReader {
    /// The next field, or `None` at the end of git's output.
    fn field(&mut self) -> Result<Option<String>, DomainError> {
        let Some(from) = self.fields.as_mut() else {
            return Ok(None);
        };
        let mut bytes = Vec::new();
        from.read_until(0, &mut bytes).map_err(|error| DomainError::Unknown(format!("could not read from git: {error}")))?;
        if bytes.is_empty() {
            return Ok(None);
        }
        if bytes.last() == Some(&0) {
            bytes.pop();
        }
        Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
    }

    fn needed(&mut self) -> Result<String, DomainError> {
        self.field()?.ok_or_else(|| DomainError::Unknown("git's history ended in the middle of a commit".to_string()))
    }

    fn next_commit(&mut self) -> Result<Option<FileCommit>, DomainError> {
        let first = match self.ahead.take() {
            Some(field) => field,
            None => match self.field()? {
                Some(field) => field,
                None => return Ok(None),
            },
        };
        let id = first.trim_start_matches(RECORD).to_string();
        let parent_ids = self.needed()?.split_whitespace().map(str::to_string).collect();
        let author = self.needed()?;
        let timestamp = self.needed()?.parse().unwrap_or_default();
        let message = self.needed()?;
        let commit = Commit { id, parent_ids, author, message, timestamp };

        // The listing: a status, then the file's name, or both its names when it was renamed.
        let status = match self.field()? {
            Some(field) if field.starts_with(RECORD) => {
                self.ahead = Some(field);
                None
            }
            status => status,
        };
        let Some(status) = status else {
            return Ok(Some(FileCommit { commit, path: self.path.clone(), renamed_from: None }));
        };
        let name = self.needed()?;
        let (path, renamed_from) = if status.trim_start().starts_with(['R', 'C']) {
            (self.needed()?, Some(name))
        } else {
            (name, None)
        };
        Ok(Some(FileCommit { commit, path, renamed_from }))
    }

    /// The output is over: whether that was the end of the history or git failing.
    fn finish(&mut self) -> Result<(), DomainError> {
        self.fields = None;
        let mut said = String::new();
        if let Some(mut errors) = self.git.stderr.take() {
            let _ = errors.read_to_string(&mut said);
        }
        match self.git.wait() {
            Ok(status) if status.success() => Ok(()),
            Ok(_) => Err(DomainError::Unknown(said.trim().to_string())),
            Err(error) => Err(DomainError::Unknown(format!("could not run git: {error}"))),
        }
    }
}

impl FileHistoryCursor for LogReader {
    fn next_page(&mut self, count: usize) -> Result<Vec<FileCommit>, DomainError> {
        let mut page = Vec::new();
        while page.len() < count && self.fields.is_some() {
            match self.next_commit()? {
                Some(commit) => page.push(commit),
                None => self.finish()?,
            }
        }
        Ok(page)
    }
}

/// Closing a file's history while git is still walking: git is stopped, not left to finish.
impl Drop for LogReader {
    fn drop(&mut self) {
        self.fields = None;
        let _ = self.git.kill();
        let _ = self.git.wait();
    }
}

/// The history of a repository without commits.
pub(crate) struct NoHistory;

impl FileHistoryCursor for NoHistory {
    fn next_page(&mut self, _count: usize) -> Result<Vec<FileCommit>, DomainError> {
        Ok(Vec::new())
    }
}
