//! GitHub's refusal of a push that changes a workflow file, when the sign-in git used lacks the
//! `workflow` scope (or, for a GitHub App, the `workflows` permission). Pure: git's words in,
//! what they mean out. No token is read, kept or shown anywhere here.

/// What kind of sign-in GitHub says it refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialKind {
    /// A program signed in through the browser, such as `gh` or Git Credential Manager.
    OAuthApp,
    PersonalAccessToken,
    GitHubApp,
    /// GitHub named something this program does not know.
    Other,
}

/// The program that hands git its GitHub sign-in, read from `credential.helper`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialSource {
    /// `gh auth git-credential`.
    GitHubCli,
    /// Git Credential Manager.
    CredentialManager,
    Unknown,
}

/// What the user can do about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkflowFix {
    /// Run [`GH_REFRESH`] in a terminal.
    GhRefresh,
    /// Remove GitHub's entry from the credential store and sign in again.
    ManagerSignInAgain,
    /// Give the token `workflow` access on [`TOKEN_SETTINGS`].
    TokenSettings,
    /// Nothing this program can safely suggest.
    ExplainOnly,
}

/// Adds the `workflow` scope to `gh`'s sign-in. It opens the browser and waits for an answer.
pub const GH_REFRESH: &str = "gh auth refresh -h github.com -s workflow";
/// Where a personal access token's scopes are set.
pub const TOKEN_SETTINGS: &str = "https://github.com/settings/tokens";
/// Read when git's words name no address.
pub const GITHUB: &str = "https://github.com";

/// A push GitHub refused over a workflow file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowRefusal {
    /// The branch on the remote that was refused, as git printed it.
    pub refname: String,
    /// The workflow file GitHub named; empty when it named none.
    pub workflow: String,
    pub credential: CredentialKind,
    pub source: CredentialSource,
    /// Everything git said, for "details".
    pub raw: String,
}

impl WorkflowRefusal {
    pub fn fix(&self) -> WorkflowFix {
        match (self.credential, self.source) {
            (CredentialKind::PersonalAccessToken, _) => WorkflowFix::TokenSettings,
            (CredentialKind::OAuthApp, CredentialSource::GitHubCli) => WorkflowFix::GhRefresh,
            (CredentialKind::OAuthApp, CredentialSource::CredentialManager) => WorkflowFix::ManagerSignInAgain,
            (CredentialKind::OAuthApp, CredentialSource::Unknown) | (CredentialKind::GitHubApp | CredentialKind::Other, _) => {
                WorkflowFix::ExplainOnly
            }
        }
    }

    /// What happened, in one paragraph.
    pub fn explanation(&self) -> String {
        let file = if self.workflow.is_empty() { "a workflow file".to_string() } else { format!("`{}`", self.workflow) };
        format!(
            "GitHub blocked this push because it changes {file} and your sign-in doesn't have the `workflow` permission. Your commits are safe locally."
        )
    }
}

/// Read git's words after a failed push. `None` unless GitHub refused it over a workflow file;
/// the source is [`CredentialSource::Unknown`] until [`credential_source`] has read the helper.
pub fn workflow_refusal(text: &str) -> Option<WorkflowRefusal> {
    let line = text.lines().find(|line| {
        let lower = line.to_ascii_lowercase();
        lower.contains("refusing to allow")
            && lower.contains("workflow")
            && lower.contains("without")
            && (lower.contains("scope") || lower.contains("permission"))
    })?;
    let lower = line.to_ascii_lowercase();
    // ASCII lower-casing keeps every byte where it was, so places found in `lower` hold in `line`.
    let reason = lower.find("refusing to allow")?;
    let credential = if lower[reason..].contains("oauth app") {
        CredentialKind::OAuthApp
    } else if lower[reason..].contains("personal access token") {
        CredentialKind::PersonalAccessToken
    } else if lower[reason..].contains("github app") {
        CredentialKind::GitHubApp
    } else {
        CredentialKind::Other
    };
    Some(WorkflowRefusal {
        refname: refused_ref(&line[..reason]),
        workflow: workflow_path(&line[reason..]),
        credential,
        source: CredentialSource::Unknown,
        raw: text.to_string(),
    })
}

/// `main` out of ` ! [remote rejected] HEAD -> main (`.
fn refused_ref(before_reason: &str) -> String {
    let after_arrow = before_reason.rsplit_once("->").map_or("", |(_, there)| there);
    after_arrow.trim().trim_end_matches('(').trim().to_string()
}

/// The first word under `.github/`, without the quotes or backticks around it.
fn workflow_path(reason: &str) -> String {
    reason
        .split(|c: char| c.is_whitespace() || matches!(c, '`' | '\'' | '"' | ')'))
        .find(|word| word.starts_with(".github/"))
        .unwrap_or_default()
        .to_string()
}

/// The address git says it pushed to (`failed to push some refs to '…'`), when it is a web one.
/// Any `user:password@` in it is left out: the address goes on to a command line.
pub fn pushed_to(text: &str) -> Option<String> {
    let (_, after) = text.split_once("failed to push some refs to '")?;
    let (address, _) = after.split_once('\'')?;
    let (scheme, rest) = address.split_once("://")?;
    if !matches!(scheme, "https" | "http") {
        return None;
    }
    let (authority, path) = rest.split_once('/').map_or((rest, ""), |(authority, path)| (authority, path));
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    Some(format!("{scheme}://{host}/{path}"))
}

/// Which program a `credential.helper` value names.
pub fn credential_source(helper: &str) -> CredentialSource {
    let lower = helper.to_ascii_lowercase();
    if lower.contains("auth git-credential") {
        CredentialSource::GitHubCli
    } else if lower.contains("manager") {
        CredentialSource::CredentialManager
    } else {
        CredentialSource::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OAUTH: &str = "To https://github.com/acme/shop.git\n ! [remote rejected] HEAD -> dev-fatih (refusing to allow an OAuth App to create or update workflow `.github/workflows/ci.yml` without `workflow` scope)\nerror: failed to push some refs to 'https://github.com/acme/shop.git'";

    fn refused(text: &str) -> WorkflowRefusal {
        workflow_refusal(text).expect("a workflow refusal")
    }

    #[test]
    fn an_oauth_app_without_the_scope_is_named_with_its_ref_and_file() {
        let found = refused(OAUTH);
        assert_eq!(
            (found.refname.as_str(), found.workflow.as_str(), found.credential, found.source),
            ("dev-fatih", ".github/workflows/ci.yml", CredentialKind::OAuthApp, CredentialSource::Unknown)
        );
        assert_eq!(found.raw, OAUTH, "git's own words are kept whole");
    }

    #[test]
    fn a_token_and_a_github_app_are_told_apart() {
        let token = refused(
            " ! [remote rejected] main -> main (refusing to allow a Personal Access Token to create or update workflow `.github/workflows/build.yml` without `workflow` scope)",
        );
        assert_eq!((token.credential, token.workflow.as_str()), (CredentialKind::PersonalAccessToken, ".github/workflows/build.yml"));
        let app = refused(
            " ! [remote rejected] main -> main (refusing to allow a GitHub App to create or update workflow `.github/workflows/build.yml` without `workflows` permission)",
        );
        assert_eq!((app.credential, app.refname.as_str()), (CredentialKind::GitHubApp, "main"));
    }

    #[test]
    fn small_changes_of_wording_are_still_read() {
        let plain = refused(
            "! [remote rejected] a -> b (Refusing to allow an OAuth app to update workflow '.github/workflows/x.yaml' without workflow scope)",
        );
        assert_eq!((plain.credential, plain.workflow.as_str(), plain.refname.as_str()), (CredentialKind::OAuthApp, ".github/workflows/x.yaml", "b"));
        let unnamed = refused("remote: refusing to allow an integration to create or update workflow without `workflows` permission");
        assert_eq!((unnamed.credential, unnamed.workflow.as_str(), unnamed.refname.as_str()), (CredentialKind::Other, "", ""));
        assert!(unnamed.explanation().contains("a workflow file"));
    }

    #[test]
    fn one_refusal_among_several_refs_is_found() {
        let text = "To https://github.com/acme/shop.git\n   1a2b3c4..5d6e7f8  main -> main\n ! [remote rejected] ci -> ci (refusing to allow an OAuth App to create or update workflow `.github/workflows/ci.yml` without `workflow` scope)\n * [new branch]      docs -> docs\nerror: failed to push some refs to 'https://github.com/acme/shop.git'";
        assert_eq!(refused(text).refname, "ci");
    }

    #[test]
    fn other_failures_are_not_this_one() {
        for text in [
            " ! [rejected]        main -> main (non-fast-forward)\nerror: failed to push some refs to 'https://github.com/acme/shop.git'",
            " ! [remote rejected] main -> main (protected branch hook declined)\nerror: failed to push some refs to 'https://github.com/acme/shop.git'",
            "remote: Permission to acme/shop.git denied to ada.\nfatal: unable to access 'https://github.com/acme/shop.git/': The requested URL returned error: 403",
            "fatal: unable to access 'https://github.com/acme/shop.git/': Could not resolve host: github.com",
            " ! [remote rejected] main -> main (refusing to delete the current branch: refs/heads/main)",
            "",
        ] {
            assert_eq!(workflow_refusal(text), None, "{text}");
        }
    }

    #[test]
    fn each_sign_in_gets_the_fix_that_fits_it() {
        let with = |credential, source| WorkflowRefusal { credential, source, ..refused(OAUTH) }.fix();
        use CredentialKind::{GitHubApp, OAuthApp, Other, PersonalAccessToken};
        use CredentialSource::{CredentialManager, GitHubCli, Unknown};
        assert_eq!(with(OAuthApp, GitHubCli), WorkflowFix::GhRefresh);
        assert_eq!(with(OAuthApp, CredentialManager), WorkflowFix::ManagerSignInAgain);
        assert_eq!(with(OAuthApp, Unknown), WorkflowFix::ExplainOnly);
        for source in [GitHubCli, CredentialManager, Unknown] {
            assert_eq!(with(PersonalAccessToken, source), WorkflowFix::TokenSettings, "a token, whoever keeps it");
            assert_eq!(with(GitHubApp, source), WorkflowFix::ExplainOnly);
            assert_eq!(with(Other, source), WorkflowFix::ExplainOnly);
        }
    }

    #[test]
    fn the_helper_names_the_program() {
        assert_eq!(credential_source(r"!'C:\Program Files\GitHub CLI\gh.exe' auth git-credential"), CredentialSource::GitHubCli);
        assert_eq!(credential_source("!gh auth git-credential"), CredentialSource::GitHubCli);
        assert_eq!(credential_source("manager"), CredentialSource::CredentialManager);
        assert_eq!(credential_source("manager-core"), CredentialSource::CredentialManager);
        assert_eq!(credential_source("/usr/local/bin/git-credential-manager"), CredentialSource::CredentialManager);
        for other in ["", "store", "cache --timeout=3600", "osxkeychain"] {
            assert_eq!(credential_source(other), CredentialSource::Unknown, "{other}");
        }
    }

    #[test]
    fn the_explanation_names_the_file_and_says_the_commits_are_safe() {
        assert_eq!(
            refused(OAUTH).explanation(),
            "GitHub blocked this push because it changes `.github/workflows/ci.yml` and your sign-in doesn't have the `workflow` permission. Your commits are safe locally."
        );
    }

    #[test]
    fn the_address_is_read_without_any_sign_in_in_it() {
        assert_eq!(pushed_to(OAUTH).as_deref(), Some("https://github.com/acme/shop.git"));
        let signed = "error: failed to push some refs to 'https://ada:secret@github.com/acme/shop.git'";
        assert_eq!(pushed_to(signed).as_deref(), Some("https://github.com/acme/shop.git"));
        assert_eq!(pushed_to("error: failed to push some refs to 'git@github.com:acme/shop.git'"), None);
        assert_eq!(pushed_to("fatal: nothing of the kind"), None);
    }
}
