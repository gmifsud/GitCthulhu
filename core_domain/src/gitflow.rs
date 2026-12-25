//! Git flow: the branches and prefixes a repository is set up with, as the `git flow` tool
//! keeps them in the repository's configuration.
//! Design: `docs/superpowers/specs/2026-12-25-git-flow-design.md`.

use crate::{DomainError, GitRepository};

/// The names Git flow works with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowSetup {
    /// The branch releases are on (`gitflow.branch.master`).
    pub main: String,
    /// The branch the next release is put together on.
    pub develop: String,
    pub feature: String,
    pub release: String,
    pub hotfix: String,
    /// What goes before a version in a tag's name. Often nothing, or `v`.
    pub tag: String,
}

impl Default for FlowSetup {
    fn default() -> Self {
        Self {
            main: "main".to_string(),
            develop: "develop".to_string(),
            feature: "feature/".to_string(),
            release: "release/".to_string(),
            hotfix: "hotfix/".to_string(),
            tag: String::new(),
        }
    }
}

/// The three kinds of branch Git flow starts and finishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowKind {
    Feature,
    Release,
    Hotfix,
}

impl FlowKind {
    pub const ALL: [FlowKind; 3] = [FlowKind::Feature, FlowKind::Release, FlowKind::Hotfix];

    pub fn label(self) -> &'static str {
        match self {
            FlowKind::Feature => "Feature",
            FlowKind::Release => "Release",
            FlowKind::Hotfix => "Hotfix",
        }
    }

    /// Whether finishing one also goes to the main branch, with a tag.
    pub fn is_released(self) -> bool {
        self != FlowKind::Feature
    }
}

impl FlowSetup {
    pub fn prefix(&self, kind: FlowKind) -> &str {
        match kind {
            FlowKind::Feature => &self.feature,
            FlowKind::Release => &self.release,
            FlowKind::Hotfix => &self.hotfix,
        }
    }

    /// The branch one of `kind` starts from: a hotfix mends what is released.
    pub fn starts_from(&self, kind: FlowKind) -> &str {
        match kind {
            FlowKind::Feature | FlowKind::Release => &self.develop,
            FlowKind::Hotfix => &self.main,
        }
    }

    /// The whole name of the branch for `name`, such as `feature/login`.
    pub fn branch(&self, kind: FlowKind, name: &str) -> String {
        format!("{}{}", self.prefix(kind), name.trim())
    }

    /// What kind of Git flow branch `branch` is, and its own name without the prefix.
    pub fn kind_of<'a>(&self, branch: &'a str) -> Option<(FlowKind, &'a str)> {
        FlowKind::ALL.into_iter().find_map(|kind| {
            let prefix = self.prefix(kind);
            let name = branch.strip_prefix(prefix).filter(|name| !prefix.is_empty() && !name.is_empty())?;
            Some((kind, name))
        })
    }

    /// The tag a release or hotfix named `version` is given.
    pub fn tag_for(&self, version: &str) -> String {
        format!("{}{}", self.tag, version.trim())
    }
}

/// One thing Finish does, in the order it does them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlowStep {
    Switch(String),
    /// With a merge commit, so the branch stays visible in the history.
    Merge { branch: String, into: String },
    Tag { name: String, on: String, message: String },
    Delete(String),
}

impl FlowStep {
    /// What it does, to follow "Finish will" or "Not done:".
    pub fn words(&self) -> String {
        match self {
            FlowStep::Switch(branch) => format!("switch to {branch}"),
            FlowStep::Merge { branch, into } => format!("merge {branch} into {into} with a merge commit"),
            FlowStep::Tag { name, on, .. } => format!("tag {on} as {name}"),
            FlowStep::Delete(branch) => format!("delete {branch} here"),
        }
    }

    /// The git command it amounts to.
    pub fn command(&self) -> String {
        match self {
            FlowStep::Switch(branch) => format!("git switch {branch}"),
            FlowStep::Merge { branch, .. } => format!("git merge --no-ff {branch}"),
            FlowStep::Tag { name, .. } => format!("git tag -a {name}"),
            FlowStep::Delete(branch) => format!("git branch -d {branch}"),
        }
    }

    fn run(&self, repo: &dyn GitRepository) -> Result<(), DomainError> {
        match self {
            // The switch was made; only a hook of the user's complained afterwards.
            FlowStep::Switch(branch) => match repo.checkout_branch(branch) {
                Err(DomainError::SwitchedWithWarning(_)) => Ok(()),
                other => other,
            },
            FlowStep::Merge { branch, .. } => repo.merge_branch(branch, true),
            FlowStep::Tag { name, message, .. } => {
                let head = repo.log(Some(1))?.into_iter().next().ok_or_else(|| unknown("There is no commit to tag."))?;
                repo.create_tag(name, &head.id, message)
            }
            FlowStep::Delete(branch) => repo.delete_branch(branch),
        }
    }
}

/// A Git flow branch about to be finished.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowFinish {
    pub kind: FlowKind,
    /// The whole name, such as `release/1.2`.
    pub branch: String,
    /// Its own name without the prefix: a release's or a hotfix's version.
    pub name: String,
    /// Delete the branch once it is merged. Off unless the user asks: the branch is kept.
    pub delete: bool,
}

impl FlowFinish {
    /// The tag a release or hotfix is given; a feature has none.
    pub fn tag(&self, setup: &FlowSetup) -> Option<String> {
        self.kind.is_released().then(|| setup.tag_for(&self.name))
    }

    /// Everything Finish does. Nothing is pushed.
    pub fn steps(&self, setup: &FlowSetup) -> Vec<FlowStep> {
        let merge = |into: &str| [FlowStep::Switch(into.to_string()), FlowStep::Merge { branch: self.branch.clone(), into: into.to_string() }];
        let mut steps = Vec::new();
        if let Some(name) = self.tag(setup) {
            steps.extend(merge(&setup.main));
            let message = format!("{} {}", self.kind.label(), self.name);
            steps.push(FlowStep::Tag { name, on: setup.main.clone(), message });
        }
        steps.extend(merge(&setup.develop));
        if self.delete {
            steps.push(FlowStep::Delete(self.branch.clone()));
        }
        steps
    }
}

fn unknown(text: impl Into<String>) -> DomainError {
    DomainError::Unknown(text.into())
}

fn reason(error: &DomainError) -> String {
    match error {
        DomainError::Unknown(text) => text.clone(),
        other => format!("{other:?}"),
    }
}

/// Make the branch for `name` where its kind starts, and switch to it. Says its whole name.
pub fn start_flow(repo: &dyn GitRepository, setup: &FlowSetup, kind: FlowKind, name: &str) -> Result<String, DomainError> {
    let branch = setup.branch(kind, name);
    repo.create_branch(&branch, setup.starts_from(kind), false)?;
    match repo.checkout_branch(&branch) {
        Ok(()) | Err(DomainError::SwitchedWithWarning(_)) => Ok(branch),
        Err(error) => Err(unknown(format!("{branch} was made, but is not checked out.\n{}", reason(&error)))),
    }
}

/// Why Finish would not start, read from the repository as it is now.
fn finish_fault(repo: &dyn GitRepository, setup: &FlowSetup, finish: &FlowFinish) -> Result<Option<String>, DomainError> {
    let status = repo.status()?;
    if status.operation.is_some() || !status.conflicted_files.is_empty() {
        return Ok(Some("A merge or another operation is waiting to be settled.".to_string()));
    }
    if !status.staged_files.is_empty() || !status.unstaged_files.is_empty() {
        return Ok(Some("Commit or stash your changes first.".to_string()));
    }
    let branches = repo.branches()?;
    let has = |name: &str| branches.iter().any(|branch| !branch.is_remote && branch.name == name);
    let mut needed = vec![finish.branch.as_str(), setup.develop.as_str()];
    needed.extend(finish.kind.is_released().then_some(setup.main.as_str()));
    if let Some(missing) = needed.into_iter().find(|name| !has(name)) {
        return Ok(Some(format!("There is no branch named {missing} here.")));
    }
    if let Some(tag) = finish.tag(setup) {
        if repo.tags()?.iter().any(|known| known.name == tag) {
            return Ok(Some(format!("There is already a tag named {tag}.")));
        }
    }
    Ok(None)
}

/// Run [`FlowFinish::steps`] one after the other. The first that fails ends it, and the error
/// says what was done before it and what is left. Nothing is pushed, and nothing is undone.
pub fn finish_flow(repo: &dyn GitRepository, setup: &FlowSetup, finish: &FlowFinish) -> Result<(), DomainError> {
    if let Some(fault) = finish_fault(repo, setup, finish)? {
        return Err(unknown(format!("{fault} Nothing was done.")));
    }
    let steps = finish.steps(setup);
    for (index, step) in steps.iter().enumerate() {
        let Err(error) = step.run(repo) else { continue };
        let listed = |steps: &[FlowStep]| match steps {
            [] => "nothing".to_string(),
            steps => steps.iter().map(FlowStep::words).collect::<Vec<_>>().join("; "),
        };
        let waiting = repo.status().is_ok_and(|status| status.operation.is_some());
        let next = if waiting {
            "\nThe merge is waiting in the changes list: settle it and commit, then do the rest yourself."
        } else {
            ""
        };
        return Err(unknown(format!(
            "Finish stopped: it could not {}.\nDone: {}.\nNot done: {}.{next}\n{}",
            step.words(),
            listed(&steps[..index]),
            listed(&steps[index..]),
            reason(&error)
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_is_known_by_its_prefix_and_starts_where_its_kind_does() {
        let setup = FlowSetup { tag: "v".into(), ..FlowSetup::default() };
        assert_eq!(setup.branch(FlowKind::Feature, " login "), "feature/login");
        assert_eq!(setup.kind_of("feature/login"), Some((FlowKind::Feature, "login")));
        assert_eq!(setup.kind_of("release/1.2"), Some((FlowKind::Release, "1.2")));
        assert_eq!(setup.kind_of("hotfix/1.2.1"), Some((FlowKind::Hotfix, "1.2.1")));
        for other in ["main", "develop", "feature/", "features/x"] {
            assert_eq!(setup.kind_of(other), None, "{other}");
        }
        assert_eq!(
            FlowKind::ALL.map(|kind| setup.starts_from(kind)),
            ["develop", "develop", "main"],
            "only a hotfix starts from what is released"
        );
        assert_eq!(setup.tag_for("1.2"), "v1.2");
        assert_eq!(FlowKind::ALL.map(FlowKind::is_released), [false, true, true]);
    }

    #[test]
    fn finish_goes_to_main_with_a_tag_only_for_what_is_released_and_keeps_the_branch_unless_asked() {
        let setup = FlowSetup { tag: "v".into(), ..FlowSetup::default() };
        let words = |finish: &FlowFinish| finish.steps(&setup).iter().map(FlowStep::words).collect::<Vec<_>>();
        let feature = FlowFinish { kind: FlowKind::Feature, branch: "feature/login".into(), name: "login".into(), delete: false };
        assert_eq!(words(&feature), ["switch to develop", "merge feature/login into develop with a merge commit"]);
        assert_eq!(feature.tag(&setup), None);
        let release = FlowFinish { kind: FlowKind::Release, branch: "release/1.2".into(), name: "1.2".into(), delete: true };
        assert_eq!(
            words(&release),
            [
                "switch to main",
                "merge release/1.2 into main with a merge commit",
                "tag main as v1.2",
                "switch to develop",
                "merge release/1.2 into develop with a merge commit",
                "delete release/1.2 here",
            ]
        );
        let commands: Vec<String> = release.steps(&setup).iter().map(FlowStep::command).collect();
        assert_eq!(commands.join(" && "), "git switch main && git merge --no-ff release/1.2 && git tag -a v1.2 && git switch develop && git merge --no-ff release/1.2 && git branch -d release/1.2");
    }

    #[test]
    fn an_empty_prefix_claims_no_branch() {
        let setup = FlowSetup { feature: String::new(), ..FlowSetup::default() };
        assert_eq!(setup.kind_of("anything"), None);
    }
}
