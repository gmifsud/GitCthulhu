//! A push GitHub refused over a workflow file, and which program signs git in there.
//! GitHub makes the refusal on its own servers, so git's words are given here as they arrive.

use super::*;
use core_domain::{CredentialKind, CredentialSource};

const REFUSED: &str = " ! [remote rejected] HEAD -> dev (refusing to allow an OAuth App to create or update workflow `.github/workflows/ci.yml` without `workflow` scope)\nerror: failed to push some refs to 'https://github.com/acme/shop.git'";

fn failure(fixture: &TestRepo) -> DomainError {
    crate::remote::push_failure(fixture.workdir().to_str().expect("utf-8 path"), REFUSED.to_string())
}

fn source(fixture: &TestRepo) -> CredentialSource {
    match failure(fixture) {
        DomainError::WorkflowRefused(refusal) => {
            assert_eq!((refusal.refname.as_str(), refusal.credential), ("dev", CredentialKind::OAuthApp));
            assert_eq!(refusal.raw, REFUSED);
            refusal.source
        }
        other => panic!("not named: {other:?}"),
    }
}

#[test]
fn the_refusal_is_named_and_the_helper_for_that_address_is_read() {
    let fixture = TestRepo::new();
    assert_eq!(source(&fixture), CredentialSource::Unknown, "no helper is set");

    git_in(fixture.workdir(), &["config", "credential.helper", "manager"]);
    assert_eq!(source(&fixture), CredentialSource::CredentialManager);

    // As `gh auth setup-git` writes it: the list is emptied for GitHub, then `gh` is named.
    git_in(fixture.workdir(), &["config", "--add", "credential.https://github.com.helper", ""]);
    git_in(fixture.workdir(), &["config", "--add", "credential.https://github.com.helper", "!gh auth git-credential"]);
    assert_eq!(source(&fixture), CredentialSource::GitHubCli, "the one for github.com wins");
}

#[test]
fn any_other_failed_push_keeps_gits_words() {
    let fixture = TestRepo::new();
    let text = " ! [rejected]        main -> main (non-fast-forward)\nerror: failed to push some refs to 'https://github.com/acme/shop.git'";
    let failure = crate::remote::push_failure(fixture.workdir().to_str().expect("utf-8 path"), text.to_string());
    assert_eq!(failure, DomainError::Unknown(text.to_string()));
}
