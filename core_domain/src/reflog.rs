//! Where a branch, or the checkout, has pointed to.

use crate::Commit;

const BRANCHES: &str = "refs/heads/";

/// One move of a branch or of the checkout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReflogEntry {
    /// The commit it moved to.
    pub commit: Commit,
    /// Git's own line about it, such as "reset: moving to HEAD~1".
    pub git_line: String,
    /// When it moved, in seconds since 1970. The commit may be much older.
    pub moved_at: i64,
    /// No branch, remote branch or tag holds the commit.
    pub on_no_branch: bool,
}

const ID_LENGTH: usize = 40;
const SHORT_ID: usize = 7;

impl ReflogEntry {
    /// What happened, for someone who does not know git's own words for it.
    pub fn in_words(&self) -> String {
        let (command, rest) = self.git_line.split_once(": ").unwrap_or((&self.git_line, ""));
        let (verb, detail) = command.split_once(' ').unwrap_or((command, ""));
        let verb = verb.to_lowercase();
        match (verb.as_str(), detail) {
            ("", _) => "Moved".to_string(),
            ("commit", "(amend)") => "Amend".to_string(),
            ("commit", "(initial)") => "First commit".to_string(),
            ("commit", "(merge)") => "Merge commit".to_string(),
            ("commit", "(cherry-pick)") => "Cherry-pick".to_string(),
            ("checkout", _) => match rest.strip_prefix("moving from ").and_then(|moved| moved.split_once(" to ")) {
                Some((from, to)) => format!("Checkout from {} to {}", readable(from), readable(to)),
                None => "Checkout".to_string(),
            },
            ("reset", _) => match rest.strip_prefix("moving to ") {
                Some(to) => format!("Reset to {}", readable(to)),
                None => "Reset".to_string(),
            },
            ("merge", from) if !from.is_empty() => format!("Merge {}", readable(from)),
            ("rebase", step) => match step.rsplit_once('(').and_then(|(_, step)| step.strip_suffix(')')) {
                Some(step) => format!("Rebase, {step}"),
                None => "Rebase".to_string(),
            },
            ("branch", _) => match (rest.strip_prefix("Created from "), rest.strip_prefix("renamed ")) {
                (Some(start), _) => format!("Created from {}", readable(start)),
                (_, Some(names)) => match names.split_once(" to ") {
                    Some((from, to)) => format!("Renamed from {} to {}", readable(from), readable(to)),
                    None => "Renamed".to_string(),
                },
                _ => "Branch moved".to_string(),
            },
            // Not what follows: for a clone, a pull or a fetch it may be an address with a password.
            _ => {
                let mut letters = verb.chars();
                letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
            }
        }
    }
}

/// A branch without `refs/heads/`, and a whole commit id cut short.
fn readable(name: &str) -> &str {
    if name.len() == ID_LENGTH && name.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return &name[..SHORT_ID];
    }
    name.strip_prefix(BRANCHES).unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(git_line: &str) -> String {
        let commit =
            Commit { id: String::new(), parent_ids: vec![], author: String::new(), message: String::new(), timestamp: 0 };
        ReflogEntry { commit, git_line: git_line.into(), moved_at: 0, on_no_branch: false }.in_words()
    }

    #[test]
    fn git_s_lines_are_put_in_plain_words() {
        let id = "c71b75f2e52ba0b5acb80cbc9ce7addc9d9ca7fd";
        for (line, said) in [
            ("commit: Fix: the parser", "Commit"),
            ("commit (amend): two", "Amend"),
            ("commit (initial): one", "First commit"),
            ("commit (merge): Merge x", "Merge commit"),
            ("checkout: moving from main to feature/x", "Checkout from main to feature/x"),
            (&format!("checkout: moving from {id} to main"), "Checkout from c71b75f to main"),
            ("reset: moving to HEAD~1", "Reset to HEAD~1"),
            (&format!("reset: moving to {id}"), "Reset to c71b75f"),
            ("merge origin/main: Fast-forward", "Merge origin/main"),
            ("pull: Fast-forward", "Pull"),
            ("rebase (start): checkout main", "Rebase, start"),
            ("rebase (finish): returning to refs/heads/x", "Rebase, finish"),
            ("rebase -i (pick): four", "Rebase, pick"),
            ("rebase finished: refs/heads/x onto 123", "Rebase"),
            ("branch: Created from HEAD", "Created from HEAD"),
            ("Branch: renamed refs/heads/x to refs/heads/y", "Renamed from x to y"),
            ("cherry-pick: three", "Cherry-pick"),
            ("", "Moved"),
        ] {
            assert_eq!(words(line), said, "{line}");
        }
    }

    #[test]
    fn an_address_is_never_repeated() {
        for line in ["clone: from https://me:secret@host/r.git", "pull https://me:secret@host/r.git main: Fast-forward"] {
            assert!(!words(line).contains("secret"), "{line}");
        }
    }
}
