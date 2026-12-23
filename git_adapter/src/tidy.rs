//! Changing commits that are already made, with git's own interactive rebase.
//! Design: `docs/superpowers/specs/2026-12-23-interactive-rebase-design.md`.

use crate::command::{git_failure_text, git_program, run_git, run_git_stdout};
use crate::{operation_of, require_hex_commit, unknown, GitoxideAdapter};
use core_domain::{DomainError, TidyChoice, TidyCommit, TidyOutcome, TidyPlan, TidyRange};

/// More than anybody tidies at once.
const MOST: usize = 500;
/// Names the file with the steps to the editor below.
const PLAN_VARIABLE: &str = "GITCTHULHU_PLAN";
/// Git gives the "editor" its own list of steps, and this puts ours in its place.
const PLAN_EDITOR: &str = "cp \"$GITCTHULHU_PLAN\"";
const PLAN_FILE: &str = "gitcthulhu-plan";
const BRANCHES: &str = "refs/heads/";

impl GitoxideAdapter {
    pub(crate) fn read_tidy_range(&self, from: &str) -> Result<TidyRange, DomainError> {
        require_hex_commit(from)?;
        let head = self.commit_at("HEAD").ok_or_else(|| unknown("There is no commit yet."))?;
        let ancestor = crate::command::git_output(&self.repo_path, &["merge-base", "--is-ancestor", from, &head])?;
        if !ancestor.status.success() {
            return Err(unknown("This commit is not on the branch you are on."));
        }
        let base = self.commit_at(&format!("{from}~1"));
        let range = self.range(base.as_deref(), &head);
        let range: Vec<&str> = range.iter().map(String::as_str).collect();
        let listed = run_git_stdout(&self.repo_path, &[&["log", "--topo-order", "-z", "--format=%H%n%P%n%B"], &range[..]].concat())?;
        let mut commits = Vec::new();
        for entry in listed.split('\0') {
            let mut parts = entry.splitn(3, '\n');
            let (Some(id), Some(parents)) = (parts.next(), parts.next()) else { continue };
            if parents.contains(' ') {
                return Err(unknown("There is a merge commit between this one and the newest, and changing commits would flatten it."));
            }
            let message = parts.next().unwrap_or_default().trim_end().to_string();
            commits.push(TidyCommit { id: id.trim().to_string(), message, on_a_remote: true });
        }
        if commits.len() > MOST {
            return Err(unknown(format!("That is {} commits. At most {MOST} can be changed at once.", commits.len())));
        }
        let here_only = run_git_stdout(&self.repo_path, &[&["rev-list"], &range[..], &["--not", "--remotes"]].concat())?;
        let here_only: std::collections::HashSet<&str> = here_only.lines().collect();
        for commit in &mut commits {
            commit.on_a_remote = !here_only.contains(commit.id.as_str());
        }

        let current = run_git_stdout(&self.repo_path, &["rev-parse", "--symbolic-full-name", "HEAD"])?;
        let holders = run_git_stdout(&self.repo_path, &["for-each-ref", "--format=%(refname)", "--contains", from, BRANCHES])?;
        let other_branches =
            holders.lines().filter(|name| *name != current).filter_map(|name| name.strip_prefix(BRANCHES)).map(str::to_string).collect();
        let changes = run_git_stdout(
            &self.repo_path,
            &["status", "--porcelain", "--untracked-files=no", "--ignore-submodules"],
        )?;
        Ok(TidyRange { head, base, commits, other_branches, uncommitted: !changes.is_empty() })
    }

    pub(crate) fn carry_out(&self, plan: &TidyPlan) -> Result<TidyOutcome, DomainError> {
        let repo = self.open_repo()?;
        if let Some(fault) = plan.fault() {
            return Err(unknown(fault));
        }
        for id in plan.steps.iter().map(|step| &step.id).chain(&plan.base) {
            require_hex_commit(id)?;
        }
        if let Some(operation) = operation_of(repo.state()) {
            return Err(unknown(format!("Finish or abort the {} first.", operation.noun())));
        }
        if self.commit_at("HEAD").as_deref() != Some(plan.head.as_str()) {
            return Ok(TidyOutcome::Moved);
        }
        // A commit that is not in the list would go without a word.
        let range = self.range(plan.base.as_deref(), &plan.head);
        let range: Vec<&str> = range.iter().map(String::as_str).collect();
        let there = run_git_stdout(&self.repo_path, &[&["rev-list"], &range[..]].concat())?;
        let mut there: Vec<&str> = there.lines().collect();
        let mut listed: Vec<&str> = plan.steps.iter().map(|step| step.id.as_str()).collect();
        there.sort_unstable();
        listed.sort_unstable();
        if there != listed {
            return Ok(TidyOutcome::Moved);
        }

        let mut steps = String::new();
        for step in &plan.steps {
            let (verb, id) = match (step.choice, &step.message) {
                (TidyChoice::Keep, Some(message)) => ("pick", self.with_message(&step.id, message)?),
                (TidyChoice::Keep, None) => ("pick", step.id.clone()),
                (TidyChoice::Combine, _) => ("fixup", step.id.clone()),
                (TidyChoice::Remove, _) => ("drop", step.id.clone()),
            };
            steps.push_str(&format!("{verb} {id}\n"));
        }
        let file = std::path::absolute(repo.git_dir().join(PLAN_FILE)).map_err(unknown)?;
        std::fs::write(&file, steps).map_err(unknown)?;
        let done = self.rebase_by(&file, plan.base.as_deref());
        let _ = std::fs::remove_file(&file);
        done.map(|()| TidyOutcome::Rewritten)
    }

    fn rebase_by(&self, steps: &std::path::Path, base: Option<&str>) -> Result<(), DomainError> {
        let args = [
            // A commit with another message is a new one, so its old one counts as missing.
            "-c",
            "rebase.missingCommitsCheck=ignore",
            "rebase",
            "--interactive",
            "--no-autosquash",
            "--no-autostash",
            "--no-update-refs",
            "--no-rebase-merges",
            "--empty=drop",
            base.unwrap_or("--root"),
        ];
        let output = git_program(&self.repo_path, &args)
            // The variables, as the user's own would win over the settings.
            .env("GIT_SEQUENCE_EDITOR", PLAN_EDITOR)
            .env("GIT_EDITOR", "true")
            .env(PLAN_VARIABLE, steps)
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(unknown)?;
        if output.status.success() { Ok(()) } else { Err(DomainError::Unknown(git_failure_text(&output))) }
    }

    /// A copy of commit `id` that says `message`: the same files, parent, author and date. Git
    /// then moves it like any other, so the message also outlives a stop for a conflict.
    fn with_message(&self, id: &str, message: &str) -> Result<String, DomainError> {
        let about = run_git_stdout(&self.repo_path, &["log", "-1", "--date=raw", "--format=%T%n%P%n%an%n%ae%n%ad", id, "--"])?;
        let about: Vec<&str> = about.split('\n').collect();
        let [tree, parent, name, address, date] = about[..] else {
            return Err(unknown(format!("git did not describe {id}")));
        };
        let signs = run_git_stdout(&self.repo_path, &["config", "--type=bool", "--default=false", "commit.gpgSign"])? == "true";
        let mut args = vec!["commit-tree", tree];
        if !parent.is_empty() {
            args.extend(["-p", parent]);
        }
        if signs {
            args.push("-S");
        }
        let message = format!("{}\n", message.trim_end());
        args.extend(["-m", &message]);
        let output = git_program(&self.repo_path, &args)
            .env("GIT_AUTHOR_NAME", name)
            .env("GIT_AUTHOR_EMAIL", address)
            .env("GIT_AUTHOR_DATE", format!("@{date}"))
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(unknown)?;
        if !output.status.success() {
            return Err(DomainError::Unknown(git_failure_text(&output)));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    pub(crate) fn back_to(&self, commit_id: &str, expected_head: &str) -> Result<(), DomainError> {
        let repo = self.open_repo()?;
        require_hex_commit(commit_id)?;
        self.require_head(expected_head)?;
        if let Some(operation) = operation_of(repo.state()) {
            return Err(unknown(format!("Finish or abort the {} first.", operation.noun())));
        }
        run_git(&self.repo_path, &["reset", "--quiet", "--keep", commit_id])
    }

    fn range(&self, base: Option<&str>, head: &str) -> Vec<String> {
        let mut range = vec![head.to_string()];
        range.extend(base.map(|base| format!("^{base}")));
        range
    }
}
