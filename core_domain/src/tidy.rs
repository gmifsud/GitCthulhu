//! Changing commits that are already made: other messages, fewer commits, another order.

/// The newest commits of the branch, from HEAD down to the one asked about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TidyRange {
    /// HEAD's commit. Nothing is changed once it is another one.
    pub head: String,
    /// The commit under the oldest one here. `None` when that is the first of all.
    pub base: Option<String>,
    /// Newest first.
    pub commits: Vec<TidyCommit>,
    /// Other local branches with any of these commits. They keep the old ones.
    pub other_branches: Vec<String>,
    /// Tracked files have changes, so git refuses to start.
    pub uncommitted: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TidyCommit {
    pub id: String,
    /// The whole message.
    pub message: String,
    pub on_a_remote: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TidyChoice {
    #[default]
    Keep,
    /// Into the nearest older one that is kept.
    Combine,
    Remove,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TidyStep {
    pub id: String,
    pub choice: TidyChoice,
    /// Another message for a kept commit, with those combined into it.
    pub message: Option<String>,
}

/// What the commits of a [`TidyRange`] are to become.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TidyPlan {
    pub head: String,
    pub base: Option<String>,
    /// Oldest first, each commit of the range once.
    pub steps: Vec<TidyStep>,
}

impl TidyPlan {
    /// Why git could not carry it out.
    pub fn fault(&self) -> Option<&'static str> {
        let mut left = self.steps.iter().filter(|step| step.choice != TidyChoice::Remove);
        match left.next() {
            Some(first) if first.choice == TidyChoice::Combine => {
                return Some("The oldest commit has none before it here to be combined with.");
            }
            None if self.base.is_none() => return Some("A branch needs at least one commit."),
            _ => {}
        }
        let blank = |step: &TidyStep| {
            step.choice == TidyChoice::Keep && step.message.as_ref().is_some_and(|message| message.trim().is_empty())
        };
        self.steps.iter().any(blank).then_some("A commit needs a message.")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TidyOutcome {
    Rewritten,
    /// The branch is not where the user saw it, so nothing was changed.
    Moved,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_git_could_not_carry_out_says_why() {
        use TidyChoice::{Combine, Keep, Remove};
        let plan = |base: Option<&str>, steps: &[(TidyChoice, Option<&str>)]| TidyPlan {
            head: "h".into(),
            base: base.map(str::to_string),
            steps: steps
                .iter()
                .map(|(choice, message)| TidyStep { id: "a".into(), choice: *choice, message: message.map(str::to_string) })
                .collect(),
        };
        assert_eq!(plan(None, &[(Keep, None), (Combine, None), (Remove, None)]).fault(), None);
        assert_eq!(plan(Some("b"), &[(Remove, None)]).fault(), None);
        assert!(plan(None, &[(Remove, None)]).fault().is_some());
        assert!(plan(Some("b"), &[(Remove, None), (Combine, None)]).fault().is_some());
        assert!(plan(Some("b"), &[(Keep, Some(" \n"))]).fault().is_some());
        assert_eq!(plan(Some("b"), &[(Keep, None), (Remove, Some(""))]).fault(), None, "it goes anyway");
    }
}
