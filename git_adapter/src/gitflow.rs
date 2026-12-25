//! Git flow's setup, kept where the `git flow` tool keeps it: the repository's configuration.
//! Design: `docs/superpowers/specs/2026-12-25-git-flow-design.md`.

use crate::command::run_git;
use crate::{require_branch_name, unknown, GitoxideAdapter};
use core_domain::{DomainError, FlowSetup};

const MAIN: &str = "gitflow.branch.master";
const DEVELOP: &str = "gitflow.branch.develop";
const FEATURE: &str = "gitflow.prefix.feature";
const RELEASE: &str = "gitflow.prefix.release";
const HOTFIX: &str = "gitflow.prefix.hotfix";
const TAG: &str = "gitflow.prefix.versiontag";
/// The prefixes this app has no use for. The `git flow` tool takes a repository for set up only
/// when it finds them too, so they are written when they are missing.
const UNUSED: [(&str, &str); 2] = [("gitflow.prefix.bugfix", "bugfix/"), ("gitflow.prefix.support", "support/")];

impl GitoxideAdapter {
    /// `None` until both branches are named.
    pub(crate) fn read_flow_setup(&self) -> Option<FlowSetup> {
        let usual = FlowSetup::default();
        let or = |key: &str, usual: String| self.config(key).unwrap_or(usual);
        Some(FlowSetup {
            main: self.config(MAIN)?,
            develop: self.config(DEVELOP)?,
            feature: or(FEATURE, usual.feature),
            release: or(RELEASE, usual.release),
            hotfix: or(HOTFIX, usual.hotfix),
            tag: or(TAG, usual.tag),
        })
    }

    /// Everything is checked before anything is written. The develop branch is made from the
    /// main one when it is not there; no branch is moved or checked out.
    pub(crate) fn write_flow_setup(&self, setup: &FlowSetup) -> Result<(), DomainError> {
        require_branch_name(&setup.main)?;
        require_branch_name(&setup.develop)?;
        if setup.main == setup.develop {
            return Err(unknown("The two branches need different names."));
        }
        for prefix in [&setup.feature, &setup.release, &setup.hotfix] {
            // A name under the prefix must be a branch name.
let fits = !prefix.is_empty() && require_branch_name(&format!("{prefix}x")).is_ok();
            if !fits {
                return Err(unknown(format!("{prefix:?} cannot start a branch name.")));
            }
        }
        if !setup.tag.is_empty() {
            require_branch_name(&format!("{}1", setup.tag)).map_err(|_| unknown(format!("{:?} cannot start a tag name.", setup.tag)))?;
        }
        let local = |name: &str| format!("refs/heads/{name}");
        if self.commit_at(&local(&setup.main)).is_none() {
            return Err(unknown(format!("There is no branch named {} here.", setup.main)));
        }
        if self.commit_at(&local(&setup.develop)).is_none() {
            run_git(&self.repo_path, &["branch", "--no-track", "--", &setup.develop, &setup.main])?;
        }
        let pairs = [
            (MAIN, &setup.main),
            (DEVELOP, &setup.develop),
            (FEATURE, &setup.feature),
            (RELEASE, &setup.release),
            (HOTFIX, &setup.hotfix),
            (TAG, &setup.tag),
        ];
        for (key, value) in pairs {
            run_git(&self.repo_path, &["config", "--local", key, value])?;
        }
        for (key, value) in UNUSED {
            if self.config(key).is_none() {
                run_git(&self.repo_path, &["config", "--local", key, value])?;
            }
        }
        Ok(())
    }
}
