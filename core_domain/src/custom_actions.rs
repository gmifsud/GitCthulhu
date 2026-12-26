//! Custom actions: a command the user saved under a name, to run from the dock.
//! Design: `docs/superpowers/specs/2026-12-26-custom-actions-design.md`.
//!
//! The rule that matters here: a placeholder's value never becomes part of the script. A branch
//! name may hold `;`, `$(`, quotes and more, so the values travel as environment variables of
//! the child process, and the script only refers to those variables.

/// The environment variable that carries the worktree's folder.
pub const ACTION_ENV_REPO: &str = "GITCTHULHU_REPO";
/// The environment variable that carries the branch checked out.
pub const ACTION_ENV_BRANCH: &str = "GITCTHULHU_BRANCH";
/// The environment variable that carries the commit selected.
pub const ACTION_ENV_COMMIT: &str = "GITCTHULHU_COMMIT";

/// A word in braces that a command may hold, standing for something about the worktree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionPlaceholder {
    Repo,
    Branch,
    Commit,
}

impl ActionPlaceholder {
    pub const ALL: [ActionPlaceholder; 3] = [ActionPlaceholder::Repo, ActionPlaceholder::Branch, ActionPlaceholder::Commit];

    /// As it is typed in a command.
    pub fn token(self) -> &'static str {
        match self {
            ActionPlaceholder::Repo => "{repo}",
            ActionPlaceholder::Branch => "{branch}",
            ActionPlaceholder::Commit => "{commit}",
        }
    }

    /// The environment variable its value is passed in.
    pub fn variable(self) -> &'static str {
        match self {
            ActionPlaceholder::Repo => ACTION_ENV_REPO,
            ActionPlaceholder::Branch => ACTION_ENV_BRANCH,
            ActionPlaceholder::Commit => ACTION_ENV_COMMIT,
        }
    }

    /// What it stands for, to finish "there is no …".
    pub fn stands_for(self) -> &'static str {
        match self {
            ActionPlaceholder::Repo => "worktree folder",
            ActionPlaceholder::Branch => "branch checked out",
            ActionPlaceholder::Commit => "commit selected",
        }
    }
}

/// The shell a custom action runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionShell {
    PowerShell,
    Sh,
}

impl ActionShell {
    /// The shell of the machine the program was built for.
    pub fn here() -> Self {
        if cfg!(windows) {
            ActionShell::PowerShell
        } else {
            ActionShell::Sh
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ActionShell::PowerShell => "PowerShell",
            ActionShell::Sh => "sh",
        }
    }

    /// How a script in this shell reads `placeholder`'s environment variable. Braces end the
    /// name in both shells, so a letter typed straight after the placeholder is not read as
    /// part of it. In `sh` the quotes keep a value with spaces as one word.
    fn reference(self, placeholder: ActionPlaceholder) -> String {
        match self {
            ActionShell::PowerShell => format!("${{env:{}}}", placeholder.variable()),
            ActionShell::Sh => format!("\"${{{}}}\"", placeholder.variable()),
        }
    }
}

/// One saved action.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CustomAction {
    pub name: String,
    /// The command line as typed, placeholders and all.
    pub command: String,
    /// The command as it stood when the user last agreed to run it. Empty until the first run.
    /// It is kept beside the command so that any change, one made outside the program
    /// included, is seen and asked about.
    pub accepted: String,
}

impl CustomAction {
    /// True until the user has agreed to run the command as it now stands.
    pub fn needs_confirmation(&self) -> bool {
        self.accepted != self.command
    }
}

/// What the placeholders stand for at the moment an action runs. An empty value means there is
/// none: no commit selected, or no branch checked out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActionValues {
    pub repo: String,
    pub branch: String,
    pub commit: String,
}

impl ActionValues {
    pub fn of(&self, placeholder: ActionPlaceholder) -> &str {
        match placeholder {
            ActionPlaceholder::Repo => &self.repo,
            ActionPlaceholder::Branch => &self.branch,
            ActionPlaceholder::Commit => &self.commit,
        }
    }
}

/// Everything needed to start an action and to say what was started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionRun {
    /// What the shell is given: the command with each placeholder turned into a reference to
    /// its environment variable. No value is in it.
    pub script: String,
    /// The command with the values written in. For reading and for the log only; never run.
    pub shown: String,
    /// The variables to set on the child process, all three every time.
    pub environment: Vec<(String, String)>,
}

/// Work out what to run for `command` with `values`, in `shell`.
pub fn action_run(command: &str, values: &ActionValues, shell: ActionShell) -> ActionRun {
    ActionRun {
        script: with_placeholders(command, |placeholder| shell.reference(placeholder)),
        shown: with_placeholders(command, |placeholder| values.of(placeholder).to_string()),
        environment: ActionPlaceholder::ALL
            .into_iter()
            .map(|placeholder| (placeholder.variable().to_string(), values.of(placeholder).to_string()))
            .collect(),
    }
}

/// The first placeholder `command` uses that has no value, if any: an action that names the
/// selected commit must not run with nothing in its place.
pub fn action_placeholder_without_value(command: &str, values: &ActionValues) -> Option<ActionPlaceholder> {
    ActionPlaceholder::ALL
        .into_iter()
        .find(|placeholder| command.contains(placeholder.token()) && values.of(*placeholder).trim().is_empty())
}

/// Why `name` cannot be the name of an action, given the names of the others.
pub fn action_name_fault(name: &str, others: &[&str]) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        return Some("Give the action a name.".to_string());
    }
    let taken = others.iter().any(|other| other.trim().eq_ignore_ascii_case(name));
    taken.then(|| format!("Another action is already called {name}."))
}

/// `command` with each placeholder replaced by what `replacement` gives for it. It goes through
/// the text once, so a value that itself holds `{branch}` is left as it is.
fn with_placeholders(command: &str, replacement: impl Fn(ActionPlaceholder) -> String) -> String {
    let mut out = String::with_capacity(command.len());
    let mut rest = command;
    while !rest.is_empty() {
        let found = ActionPlaceholder::ALL.into_iter().find(|placeholder| rest.starts_with(placeholder.token()));
        match found {
            Some(placeholder) => {
                out.push_str(&replacement(placeholder));
                rest = &rest[placeholder.token().len()..];
            }
            None => {
                // One character at a time, so the next slice starts on a character boundary.
                let first = rest.chars().next().map_or(0, char::len_utf8);
                out.push_str(&rest[..first]);
                rest = &rest[first..];
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A branch name git accepts that would do harm if it were pasted into a script.
    const HOSTILE_BRANCH: &str = "x\";rm${IFS}-rf${IFS}~;$(curl${IFS}evil)'`whoami`";

    fn values() -> ActionValues {
        ActionValues { repo: r"D:\Repos\my app".into(), branch: HOSTILE_BRANCH.into(), commit: "abc1234".into() }
    }

    #[test]
    fn placeholders_become_references_to_environment_variables_never_the_values() {
        let command = "git push origin {branch}; echo {commit} in {repo}";
        let power = action_run(command, &values(), ActionShell::PowerShell);
        assert_eq!(
            power.script,
            "git push origin ${env:GITCTHULHU_BRANCH}; echo ${env:GITCTHULHU_COMMIT} in ${env:GITCTHULHU_REPO}"
        );
        let sh = action_run(command, &values(), ActionShell::Sh);
        assert_eq!(
            sh.script,
            "git push origin \"${GITCTHULHU_BRANCH}\"; echo \"${GITCTHULHU_COMMIT}\" in \"${GITCTHULHU_REPO}\""
        );
        for run in [&power, &sh] {
            assert!(!run.script.contains(HOSTILE_BRANCH), "the branch name is not in the script: {}", run.script);
            assert!(!run.script.contains("rm$"), "nor any part of it: {}", run.script);
            assert!(!run.script.contains("my app"), "nor the folder: {}", run.script);
        }
    }

    #[test]
    fn the_values_travel_in_the_environment_exactly_as_they_are() {
        let run = action_run("echo {branch}", &values(), ActionShell::here());
        assert_eq!(
            run.environment,
            vec![
                ("GITCTHULHU_REPO".to_string(), r"D:\Repos\my app".to_string()),
                ("GITCTHULHU_BRANCH".to_string(), HOSTILE_BRANCH.to_string()),
                ("GITCTHULHU_COMMIT".to_string(), "abc1234".to_string()),
            ],
            "all three are set even when the command names one"
        );
    }

    #[test]
    fn the_command_shown_has_the_values_written_in_and_is_gone_through_once() {
        let run = action_run("cd {repo} && git log {commit}", &values(), ActionShell::Sh);
        assert_eq!(run.shown, r"cd D:\Repos\my app && git log abc1234");

        let nested = ActionValues { repo: "/r/{branch}".into(), branch: "main".into(), commit: String::new() };
        assert_eq!(action_run("ls {repo} {branch}", &nested, ActionShell::Sh).shown, "ls /r/{branch} main");
    }

    #[test]
    fn a_command_with_no_placeholder_and_other_braces_is_left_alone() {
        let command = "Get-ChildItem | ForEach-Object { $_.Name } # {Branch} {repo } é";
        let run = action_run(command, &values(), ActionShell::PowerShell);
        assert_eq!((run.script.as_str(), run.shown.as_str()), (command, command));
    }

    #[test]
    fn a_placeholder_with_nothing_to_stand_for_is_named() {
        let none = ActionValues { repo: "/r".into(), branch: "main".into(), commit: String::new() };
        assert_eq!(action_placeholder_without_value("git show {commit}", &none), Some(ActionPlaceholder::Commit));
        assert_eq!(action_placeholder_without_value("git status", &none), None, "it is not used");
        assert_eq!(action_placeholder_without_value("git show {commit}", &values()), None);
    }

    #[test]
    fn an_action_asks_until_its_command_is_the_one_agreed_to() {
        let mut action = CustomAction { name: "Build".into(), command: "cargo build".into(), accepted: String::new() };
        assert!(action.needs_confirmation(), "never run");
        action.accepted = action.command.clone();
        assert!(!action.needs_confirmation(), "agreed to as it stands");
        action.command = "cargo build --release".into();
        assert!(action.needs_confirmation(), "edited since");
        action.name = "Build it".into();
        action.accepted = action.command.clone();
        assert!(!action.needs_confirmation(), "a new name alone asks nothing");
    }

    #[test]
    fn a_name_must_be_there_and_be_the_only_one() {
        assert_eq!(action_name_fault("  ", &[]).as_deref(), Some("Give the action a name."));
        assert_eq!(action_name_fault(" build ", &["Build", "Test"]).as_deref(), Some("Another action is already called build."));
        assert_eq!(action_name_fault("Lint", &["Build", "Test"]), None);
    }
}
