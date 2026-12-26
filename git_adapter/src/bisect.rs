//! Bisect, read from what git keeps in the git folder and run with `git bisect`.
//! Design: `docs/superpowers/specs/2026-12-26-bisect-design.md`.
//!
//! Nothing here reads the sentences git prints ("Bisecting: 3 revisions left…"): they are in the
//! user's language. The log's comment lines and `rev-list --bisect-vars` are not.

use crate::command::{run_git, run_git_stdout};
use crate::{unknown, GitoxideAdapter};
use core_domain::{BisectCommit, BisectMark, BisectRun, DomainError};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Holds what was checked out when the bisect started. It is there exactly while one is under way.
const START_FILE: &str = "BISECT_START";
const LOG_FILE: &str = "BISECT_LOG";
/// The words in use for bad and good, one a line, when they are not the usual ones.
const TERMS_FILE: &str = "BISECT_TERMS";
const USUAL_TERMS: (&str, &str) = ("bad", "good");
const SKIP: &str = "skip";
/// Where the log of each bisect stopped from here is kept, one after the other.
const KEPT_LOG: &str = "gitcthulhu-bisect.log";
const REFS: &str = "refs/bisect/";
const STEPS_KEY: &str = "bisect_steps=";
const NOT_BISECTING: &str = "No bisect is under way here.";

impl GitoxideAdapter {
    /// A file of this working tree's own git folder.
    fn git_file(&self, name: &str) -> Result<PathBuf, DomainError> {
        let said = run_git_stdout(&self.repo_path, &["rev-parse", "--git-path", name])?;
        Ok(Path::new(&self.repo_path).join(said.trim()))
    }

    /// The words for bad and good in this bisect.
    fn bisect_terms(&self) -> (String, String) {
        let read = || {
            let text = std::fs::read_to_string(self.git_file(TERMS_FILE).ok()?).ok()?;
            let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
            Some((lines.next()?.to_string(), lines.next()?.to_string()))
        };
        read().unwrap_or((USUAL_TERMS.0.to_string(), USUAL_TERMS.1.to_string()))
    }

    pub(crate) fn read_bisect(&self) -> Result<Option<BisectRun>, DomainError> {
        let Ok(started_on) = std::fs::read_to_string(self.git_file(START_FILE)?) else {
            return Ok(None);
        };
        let (bad, good) = self.bisect_terms();
        let log = std::fs::read_to_string(self.git_file(LOG_FILE)?).unwrap_or_default();
        let mut run = BisectRun { started_on: started_on.trim().to_string(), ..BisectRun::default() };
        for line in log.lines() {
            // "# good: [id] subject", and at the end "# first 'bad' commit: [id] subject".
            let Some((what, commit)) = line.strip_prefix("# ").and_then(|rest| rest.split_once(": [")) else {
                continue;
            };
            let Some((id, subject)) = commit.split_once(']') else {
                continue;
            };
            let commit = BisectCommit { id: id.to_string(), subject: subject.trim().to_string() };
            let mark = match what {
                term if term == good => Some(BisectMark::Good),
                term if term == bad => Some(BisectMark::Bad),
                SKIP => Some(BisectMark::Skip),
                _ => None,
            };
            match mark {
                Some(mark) => run.marked.push((mark, commit)),
                None if what.starts_with("first ") && what.ends_with(" commit") => run.first_bad = Some(commit),
                None => {}
            }
        }
        let said = run_git_stdout(&self.repo_path, &["log", "-1", "--format=%H%n%s"])?;
        let (id, subject) = said.split_once('\n').unwrap_or((said.as_str(), ""));
        run.testing = BisectCommit { id: id.trim().to_string(), subject: subject.trim().to_string() };
        run.steps_left = self.bisect_steps_left(&bad, &good);
        Ok(Some(run))
    }

    /// As `git bisect` itself counts them. `None` until both ends are marked.
    fn bisect_steps_left(&self, bad: &str, good: &str) -> Option<u64> {
        let refs = run_git_stdout(&self.repo_path, &["for-each-ref", "--format=%(refname)", REFS]).ok()?;
        let bad_ref = format!("{REFS}{bad}");
        let good_prefix = format!("{REFS}{good}-");
        let goods: Vec<&str> = refs.lines().filter(|name| name.starts_with(&good_prefix)).collect();
        if goods.is_empty() || !refs.lines().any(|name| name == bad_ref) {
            return None;
        }
        let mut args = vec!["rev-list", "--bisect-vars", bad_ref.as_str(), "--not"];
        args.extend(goods);
        let vars = run_git_stdout(&self.repo_path, &args).ok()?;
        vars.lines().find_map(|line| line.strip_prefix(STEPS_KEY)).and_then(|steps| steps.trim().parse().ok())
    }

    pub(crate) fn start_bisect(&self, bad: &str, good: &str) -> Result<(), DomainError> {
        if self.read_bisect()?.is_some() {
            return Err(unknown("A bisect is already under way here. Stop it first."));
        }
        let commit = |name: &str| {
            let name = name.trim();
            let found = (!name.is_empty() && !name.starts_with('-'))
                .then(|| run_git_stdout(&self.repo_path, &["rev-parse", "--verify", "--quiet", &format!("{name}^{{commit}}")]).ok())
                .flatten();
            found.map(|id| id.trim().to_string()).ok_or_else(|| unknown(format!("{name:?} is not a commit here. Nothing was done.")))
        };
        let (bad, good) = (commit(bad)?, commit(good)?);
        if bad == good {
            return Err(unknown("The commit that worked and the broken one are the same. Nothing was done."));
        }
        // Untracked files do not count: git itself refuses if one would be overwritten.
        let changed = run_git_stdout(&self.repo_path, &["status", "--porcelain", "--untracked-files=no"])?;
        if !changed.trim().is_empty() {
            return Err(unknown("Commit or stash your changes first. Nothing was done."));
        }
        run_git(&self.repo_path, &["bisect", "start", &bad, &good, "--"]).inspect_err(|_| {
            // git may have begun before it refused, as when the good commit is not behind the
            // bad one. Nothing was marked by hand yet, so taking it back loses nothing.
            if self.git_file(START_FILE).is_ok_and(|file| file.exists()) {
                let _ = run_git(&self.repo_path, &["bisect", "reset"]);
            }
        })
    }

    pub(crate) fn mark_bisect(&self, mark: BisectMark) -> Result<(), DomainError> {
        let run = self.read_bisect()?.ok_or_else(|| unknown(NOT_BISECTING))?;
        if let Some(found) = run.first_bad {
            // git would take another mark and spoil its own answer.
            return Err(unknown(format!("The first bad commit is already found: {}. Stop the bisect to go back.", found.id)));
        }
        let (bad, good) = self.bisect_terms();
        let word = match mark {
            BisectMark::Good => good.as_str(),
            BisectMark::Bad => bad.as_str(),
            BisectMark::Skip => SKIP,
        };
        run_git(&self.repo_path, &["bisect", word])
    }

    pub(crate) fn stop_bisect(&self) -> Result<String, DomainError> {
        let run = self.read_bisect()?.ok_or_else(|| unknown(NOT_BISECTING))?;
        // `git bisect reset` deletes the log, so it is kept first, after any kept before it.
        let log = std::fs::read_to_string(self.git_file(LOG_FILE)?).unwrap_or_default();
        let kept = self.git_file(KEPT_LOG)?;
        let keep = || -> std::io::Result<()> {
            let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&kept)?;
            writeln!(file, "# ---- a bisect that started on {} and was stopped at {}", run.started_on, run.testing.id)?;
            file.write_all(log.as_bytes())
        };
        keep().map_err(|error| unknown(format!("The bisect's log could not be kept, so the bisect was not stopped.\n{error}")))?;
        run_git(&self.repo_path, &["bisect", "reset"])?;
        Ok(kept.display().to_string())
    }
}
