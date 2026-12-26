//! Bisect on the dock: what its dialog holds and says. It is asked and run in `ref_admin`.
//! Design: `docs/superpowers/specs/2026-12-26-bisect-design.md`.

use crate::ref_admin::counted;
use crate::selection::short_hash;
use core_domain::{BisectCommit, BisectMark, BisectRun};

/// What is bisected from: where the working tree is now.
pub(crate) const BROKEN: &str = "HEAD";
pub(crate) const CHANGES_FIRST: &str = "Commit or stash your changes first. Bisect checks out other commits.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BisectMessage {
    /// The commit that still worked, as typed.
    Typed(String),
    Mark(BisectMark),
    Stop,
    /// Put the first bad commit's whole id on the clipboard.
    CopyFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BisectPrompt {
    /// The bisect under way, when there is one.
    pub(crate) run: Option<BisectRun>,
    /// A commit, tag or branch that still worked.
    pub(crate) good: String,
}

impl BisectPrompt {
    /// Why Start is off. `dirty` is whether there are changes or an operation waiting.
    pub(crate) fn fault(&self, dirty: bool) -> Option<String> {
        (self.run.is_none() && dirty).then(|| CHANGES_FIRST.to_string())
    }

    /// Whether Start does anything.
    pub(crate) fn ready(&self) -> bool {
        self.run.is_none() && !self.good.trim().is_empty()
    }
}

/// "abc1234 the subject".
pub(crate) fn commit_words(commit: &BisectCommit) -> String {
    format!("{} {}", short_hash(&commit.id), commit.subject)
}

/// "Roughly 2 more steps after this one."
pub(crate) fn steps_words(steps: Option<u64>) -> String {
    match steps {
        None => "Mark one commit good and one bad to begin.".to_string(),
        Some(0) => "This is the last commit to test.".to_string(),
        Some(steps) => format!("Roughly {} after this one.", counted(steps, "more step", "more steps")),
    }
}

/// What to do next, after a start or a mark. `None` when the bisect is gone.
pub(crate) fn next_note(run: Option<&BisectRun>) -> Option<String> {
    let run = run?;
    Some(match &run.first_bad {
        // The whole id: the note and the Activity log are where it is found again.
        Some(found) => format!(
            "First bad commit: {}.\n{} {}\nOpen Bisect and press Stop to go back to {}.",
            short_hash(&found.id),
            found.id,
            found.subject,
            run.started_on
        ),
        None => format!(
            "Bisect: test {} now.\n{}\nThen open Bisect and say whether it is good or bad.",
            commit_words(&run.testing),
            steps_words(run.steps_left)
        ),
    })
}

/// `run` is the bisect as it was before it was stopped; `kept` is where its log is.
pub(crate) fn stopped_note(run: Option<&BisectRun>, kept: &str) -> String {
    let back = run.map_or_else(String::new, |run| format!(" You are back on {}.", run.started_on));
    let found = run
        .and_then(|run| run.first_bad.as_ref())
        .map_or_else(String::new, |found| format!("\nFirst bad commit: {} {}", found.id, found.subject));
    format!("Bisect stopped.{back}\nIts log is kept in {kept}{found}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(id: &str, subject: &str) -> BisectCommit {
        BisectCommit { id: id.repeat(40), subject: subject.into() }
    }

    fn run() -> BisectRun {
        BisectRun { started_on: "main".into(), testing: commit("a", "add the cache"), steps_left: Some(2), ..BisectRun::default() }
    }

    #[test]
    fn start_needs_a_good_commit_no_changes_and_no_bisect_under_way() {
        let mut prompt = BisectPrompt { run: None, good: "  ".into() };
        assert!(!prompt.ready());
        prompt.good = "v1.0".into();
        assert!(prompt.ready());
        assert_eq!(prompt.fault(true).as_deref(), Some(CHANGES_FIRST));
        assert_eq!(prompt.fault(false), None);

        let under_way = BisectPrompt { run: Some(run()), good: "v1.0".into() };
        assert!(!under_way.ready(), "one at a time");
        assert_eq!(under_way.fault(true), None, "marking a commit you edited to test it is allowed");
    }

    #[test]
    fn the_note_says_which_commit_to_test_or_the_one_that_was_found() {
        assert_eq!(
            next_note(Some(&run())).as_deref(),
            Some("Bisect: test aaaaaaa add the cache now.\nRoughly 2 more steps after this one.\nThen open Bisect and say whether it is good or bad.")
        );
        let found = BisectRun { first_bad: Some(commit("b", "drop the lock")), ..run() };
        let note = next_note(Some(&found)).expect("note");
        assert!(note.starts_with("First bad commit: bbbbbbb.\n"), "{note}");
        assert!(note.contains(&"b".repeat(40)), "the whole id is kept: {note}");
        assert!(note.ends_with("press Stop to go back to main."), "{note}");
        assert_eq!(next_note(None), None);
        assert_eq!(steps_words(Some(1)), "Roughly 1 more step after this one.");
        assert_eq!(steps_words(Some(0)), "This is the last commit to test.");
    }

    #[test]
    fn the_note_after_stopping_names_the_branch_the_log_and_what_was_found() {
        let found = BisectRun { first_bad: Some(commit("b", "drop the lock")), ..run() };
        assert_eq!(
            stopped_note(Some(&found), ".git/kept.log"),
            format!("Bisect stopped. You are back on main.\nIts log is kept in .git/kept.log\nFirst bad commit: {} drop the lock", "b".repeat(40))
        );
        assert_eq!(stopped_note(Some(&run()), "k"), "Bisect stopped. You are back on main.\nIts log is kept in k");
    }
}
