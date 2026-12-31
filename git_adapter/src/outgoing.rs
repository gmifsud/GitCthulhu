//! The Outgoing window's reads: the commits a branch would push, each with the files it
//! changed, and two versions of one file with the hunks between them. Reads only.

use std::path::Path;

use core_domain::{CommitSpan, DiffTexts, DomainError, FileStatus, Incoming, IncomingBasis, Outgoing, OutgoingBasis, OutgoingCommit, OutgoingDiff, OutgoingFile, OutgoingOpener, OutgoingReads, OutgoingSide, OUTGOING_LIMIT, SPAN_LIMIT};

use crate::command::{git_output, run_git_patch, run_git_stdout};
use crate::diff::parse_patches;
use crate::{require_compare_revision, require_diff_commit_id, require_safe_path, CompareScratch, GitoxideAdapter, Side, BINARY_SNIFF, MAX_DIFF_SIDE};

/// Begins each commit, so that one without files is not read into the next.
const RECORD: char = '\u{1}';
/// Id, parents, author, date, subject; each ended by a NUL, as `-z` ends a file's name.
pub(crate) const FORMAT: &str = "--format=%x01%H%x00%P%x00%an%x00%at%x00%s%x00";
/// How a list of commits with their files is asked for, wherever one is read: what follows
/// is the revisions. [`parse_log`] reads the answer.
///
/// Porcelain `log`, not `diff-tree`, so that `diff.renames` pairs files as it does in the
/// rest of the app. A merge is compared with its first parent alone, and a commit without a
/// parent with nothing (`log.showRoot`, which a user may have turned off).
pub(crate) const LOG_WITH_FILES: [&str; 11] = [
    "-c", "log.showRoot=true", "log", "--topo-order", "-z", "--name-status", "--diff-merges=first-parent",
    "--no-show-signature", "--no-color", "--encoding=UTF-8", FORMAT,
];
/// The upstream's full name, its short name, and `[gone]` when its branch is no longer there.
const UPSTREAM_FORMAT: &str = "--format=%(upstream)%00%(upstream:short)%00%(upstream:track)";
/// What `%(upstream:track)` says of an upstream that is configured and has no such branch.
const UPSTREAM_GONE: &str = "[gone]";
const LOCAL_BRANCHES: &str = "refs/heads/";

/// Opens the reads for a worktree: an adapter of its own, so the window does not depend on
/// the tab that asked.
pub(crate) struct Opener;

impl OutgoingOpener for Opener {
    fn open(&self, worktree: &Path) -> Result<Box<dyn OutgoingReads>, DomainError> {
        let path = worktree.to_str().ok_or_else(|| crate::unknown(format!("{} is not a path git can be given", worktree.display())))?;
        // `Box<dyn …>`: the caller holds "something that reads", not this adapter by name.
        Ok(Box::new(GitoxideAdapter::discover(path)?))
    }
}

impl OutgoingReads for GitoxideAdapter {
    fn outgoing(&self, branch: Option<&str>) -> Result<Outgoing, DomainError> {
        self.outgoing_up_to(branch, OUTGOING_LIMIT)
    }

    fn incoming(&self, branch: Option<&str>) -> Result<Incoming, DomainError> {
        self.incoming_up_to(branch, OUTGOING_LIMIT)
    }

    fn outgoing_diff(&self, left: Option<&OutgoingSide>, right: Option<&OutgoingSide>) -> Result<OutgoingDiff, DomainError> {
        if left.is_none() && right.is_none() {
            return Err(crate::unknown("there is no version of the file to show"));
        }
        self.open_repo()?;
        let (left, right) = crate::at_once(|| self.outgoing_side(left), || self.outgoing_side(right))?;
        // From here on, what `diff_texts` does with its two sides.
        let too_large = |side: &Side| match side {
            Side::TooLarge => true,
            // The checkout filters can grow a blob past the limit its stored size was under.
            Side::Read(bytes) => bytes.len() > MAX_DIFF_SIDE,
            Side::Absent => false,
        };
        if too_large(&left) || too_large(&right) {
            return Ok(OutgoingDiff { texts: DiffTexts::TooLarge, hunks: Vec::new() });
        }
        let (left, right) = (left.read(), right.read());
        let binary = |bytes: &Option<Vec<u8>>| bytes.iter().flatten().take(BINARY_SNIFF).any(|byte| *byte == 0);
        if binary(&left) || binary(&right) {
            return Ok(OutgoingDiff { texts: DiffTexts::Binary, hunks: Vec::new() });
        }

        // The hunks are of the very bytes that are shown, so their line numbers fit the texts
        // whatever a filter or a rename did. An absent side is compared as an empty file.
        let scratch = CompareScratch::new()?;
        let left_file = scratch.write("left", left.as_deref().unwrap_or_default())?;
        let right_file = scratch.write("right", right.as_deref().unwrap_or_default())?;
        let output = git_output(&self.repo_path, &["diff", "--no-index", "--no-color", "--no-ext-diff", "--unified=3", "--", &left_file, &right_file])?;
        // 0: same, 1: different. Anything else is git refusing.
        if !matches!(output.status.code(), Some(0) | Some(1)) {
            return Err(DomainError::Unknown(String::from_utf8_lossy(&output.stderr).trim().to_string()));
        }
        let patch = parse_patches(&output.stdout).into_iter().next();
        if patch.as_ref().is_some_and(|patch| patch.binary) {
            return Ok(OutgoingDiff { texts: DiffTexts::Binary, hunks: Vec::new() });
        }
        let text = |bytes: Option<Vec<u8>>| bytes.map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        Ok(OutgoingDiff { texts: DiffTexts::Text { left: text(left), right: text(right) }, hunks: patch.map(|patch| patch.hunks).unwrap_or_default() })
    }

    fn commit_span(&self, selected: &[String]) -> Result<CommitSpan, DomainError> {
        self.commit_span_up_to(selected, SPAN_LIMIT)
    }
}

impl GitoxideAdapter {
    /// [`OutgoingReads::outgoing`] with the most commits to list, which tests make small.
    pub(crate) fn outgoing_up_to(&self, branch: Option<&str>, limit: usize) -> Result<Outgoing, DomainError> {
        let repo = self.open_repo()?;
        // The branch's full name, so that a tag or a remote branch of the same name is not
        // read in its place. `None`: `HEAD` is on no branch.
        let reference = match branch {
            Some(name) => {
                // Checked before it is put on a command line: no option, range or `rev:path`.
                require_compare_revision(name)?;
                require_diff_commit_id(name)?;
                Some(format!("{LOCAL_BRANCHES}{name}"))
            }
            None => repo.head_name().map_err(crate::unknown)?.map(|name| name.as_bstr().to_string()),
        };
        let tip = reference.as_deref().unwrap_or("HEAD");
        let short = reference.as_deref().map(|name| name.strip_prefix(LOCAL_BRANCHES).unwrap_or(name).to_string());
        let born = git_output(&self.repo_path, &["rev-parse", "--verify", "--quiet", &format!("{tip}^{{commit}}")])?.status.success();
        if !born {
            return match branch {
                Some(name) => Err(crate::unknown(format!("there is no branch called {name}"))),
                // A new repository: `HEAD` names a branch that has no commit yet.
                None => Ok(Outgoing { branch: short, basis: OutgoingBasis::NoRemote, cut: false, commits: Vec::new() }),
            };
        }

        let upstream = match &reference {
            Some(reference) => self.upstream_of(reference)?,
            None => None,
        };
        // `--not` rather than `a..b`: no name, however odd, is then read as part of a range.
        let (basis, without) = match upstream {
            Some((full, name)) => (OutgoingBasis::Upstream { name }, full),
            None => (OutgoingBasis::NoRemote, "--remotes".to_string()),
        };
        let count = format!("--max-count={}", limit.saturating_add(1));
        // `concat` joins the shared beginning and this read's own end into one list.
        let listing = run_git_patch(&self.repo_path, &[LOG_WITH_FILES.as_slice(), &[&count, tip, "--not", &without, "--"]].concat())?;
        let mut commits = parse_log(&listing)?;
        // One more than the limit was asked for: its being there says the list goes on.
        let cut = commits.len() > limit;
        commits.truncate(limit);
        Ok(Outgoing { branch: short, basis, cut, commits })
    }

    /// [`OutgoingReads::incoming`] with the most commits to list, which tests make small.
    ///
    /// [`GitoxideAdapter::outgoing_up_to`] with its two ends swapped: what the upstream has
    /// and the branch lacks. Nothing is fetched, so this is as of the last fetch.
    pub(crate) fn incoming_up_to(&self, branch: Option<&str>, limit: usize) -> Result<Incoming, DomainError> {
        let repo = self.open_repo()?;
        let reference = match branch {
            Some(name) => {
                require_compare_revision(name)?;
                require_diff_commit_id(name)?;
                Some(format!("{LOCAL_BRANCHES}{name}"))
            }
            None => repo.head_name().map_err(crate::unknown)?.map(|name| name.as_bstr().to_string()),
        };
        let short = reference.as_deref().map(|name| name.strip_prefix(LOCAL_BRANCHES).unwrap_or(name).to_string());
        // A hint, as it is in the status bar: a failure reads as "not known".
        let fetched_at = core_domain::GitRepository::last_fetch(self).ok().flatten();
        let nothing = |basis| Incoming { branch: short.clone(), basis, cut: false, commits: Vec::new(), ahead: 0, fetched_at };
        // `HEAD` on no branch follows nothing.
        let Some(reference) = reference else {
            return Ok(nothing(IncomingBasis::NoUpstream));
        };
        let born = git_output(&self.repo_path, &["rev-parse", "--verify", "--quiet", &format!("{reference}^{{commit}}")])?.status.success();
        if !born {
            return match branch {
                Some(name) => Err(crate::unknown(format!("there is no branch called {name}"))),
                None => Ok(nothing(IncomingBasis::NoUpstream)),
            };
        }
        let (full, name) = match self.upstream_named(&reference)? {
            None => return Ok(nothing(IncomingBasis::NoUpstream)),
            Some((_, name, true)) => return Ok(nothing(IncomingBasis::Gone { name })),
            Some((full, name, false)) => (full, name),
        };
        let count = format!("--max-count={}", limit.saturating_add(1));
        let listing = run_git_patch(&self.repo_path, &[LOG_WITH_FILES.as_slice(), &[&count, &full, "--not", &reference, "--"]].concat())?;
        let mut commits = parse_log(&listing)?;
        let cut = commits.len() > limit;
        commits.truncate(limit);
        // What the branch has and its upstream lacks: above 0, the two have diverged.
        let ahead = run_git_stdout(&self.repo_path, &["rev-list", "--count", &reference, "--not", &full, "--"])?.trim().parse().unwrap_or_default();
        Ok(Incoming { branch: short, basis: IncomingBasis::Upstream { name }, cut, commits, ahead, fetched_at })
    }

    /// The full and short names of the upstream of the branch `reference` (a full name), if
    /// it has one and that branch is still there.
    fn upstream_of(&self, reference: &str) -> Result<Option<(String, String)>, DomainError> {
        Ok(self.upstream_named(reference)?.and_then(|(full, short, gone)| (!gone).then_some((full, short))))
    }

    /// The full and short names of the upstream the branch `reference` (a full name) is set
    /// to follow, and whether that remote branch is gone. `None`: it follows nothing.
    fn upstream_named(&self, reference: &str) -> Result<Option<(String, String, bool)>, DomainError> {
        let text = run_git_stdout(&self.repo_path, &["for-each-ref", UPSTREAM_FORMAT, "--", reference])?;
        // `for-each-ref` also lists what is under a name (`refs/heads/a/b` for `refs/heads/a`),
        // but git lets no branch be both a name and a folder, so there is one line or none.
        let mut fields = text.lines().next().unwrap_or_default().split('\0').map(str::trim);
        let (full, short, track) = (fields.next().unwrap_or_default(), fields.next().unwrap_or_default(), fields.next().unwrap_or_default());
        if full.is_empty() || short.is_empty() {
            return Ok(None);
        }
        Ok(Some((full.to_string(), short.to_string(), track.eq_ignore_ascii_case(UPSTREAM_GONE))))
    }

    /// One side as [`GitoxideAdapter::side`] reads it; no side asked for is an absent one.
    fn outgoing_side(&self, side: Option<&OutgoingSide>) -> Result<Side, DomainError> {
        let Some(side) = side else {
            return Ok(Side::Absent);
        };
        require_diff_commit_id(&side.revision)?;
        require_safe_path(&side.path)?;
        self.side(Some(&side.revision), &side.path)
    }
}

/// The commits of one `git log -z --name-status` in [`FORMAT`], in git's order.
pub(crate) fn parse_log(listing: &[u8]) -> Result<Vec<OutgoingCommit>, DomainError> {
    let cut_short = || crate::unknown("git's list of commits ended in the middle of a commit");
    // Not UTF-8 is shown as U+FFFD, as it is everywhere else a name or a subject is read.
    let listing = String::from_utf8_lossy(listing);
    let mut commits = Vec::new();
    // `skip(1)`: what is before the first record mark is empty.
    for record in listing.split(RECORD).skip(1) {
        let mut fields = record.split('\0');
        let mut needed = || fields.next().ok_or_else(cut_short);
        let id = needed()?.to_string();
        let parent_ids = needed()?.split_whitespace().map(str::to_string).collect();
        let author = needed()?.to_string();
        let time = needed()?.trim().parse().unwrap_or_default();
        let summary = needed()?.to_string();

        // The files: a status, then the file's name, or both its names when it was renamed
        // or copied. Git puts a line end before the first, and a commit without files has none.
        let mut files = Vec::new();
        let mut rest = fields;
        while let Some(status) = rest.next() {
            // Only a status is trimmed: a file's name is its own, whatever it begins with.
            let status = status.trim_start();
            if status.is_empty() {
                continue;
            }
            let name = rest.next().ok_or_else(cut_short)?.to_string();
            files.push(match status.chars().next() {
                Some('A') => OutgoingFile { path: name, old_path: None, status: FileStatus::Added },
                Some('D') => OutgoingFile { path: name, old_path: None, status: FileStatus::Deleted },
                Some('R') => OutgoingFile { path: rest.next().ok_or_else(cut_short)?.to_string(), old_path: Some(name), status: FileStatus::Renamed },
                // A copy: the new file is added, and the one it was copied from is not changed.
                Some('C') => OutgoingFile { path: rest.next().ok_or_else(cut_short)?.to_string(), old_path: None, status: FileStatus::Added },
                // `M`, and `T` for a change of type (a file that became a link).
                _ => OutgoingFile { path: name, old_path: None, status: FileStatus::Modified },
            });
        }
        commits.push(OutgoingCommit { id, parent_ids, summary, author, time, files });
    }
    Ok(commits)
}
