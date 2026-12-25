//! Makes a repository on a host through the host's own command line tool, and opens a host's
//! page in the browser.
//!
//! The tool holds the sign-in: GitCthulhu sees no password and no token. Nothing goes through a
//! shell: the tool's arguments are handed over one by one.

use std::path::PathBuf;
use std::process::{Command, Stdio};

use core_domain::{creation_command, Creation, DomainError, Hosted, RepositoryHosts, Visibility};

/// What a page's address must start with: nothing else is handed to the system to open.
const WEB: &str = "https://";

/// Tells `gh` never to ask a question.
const GH_NO_PROMPT: &str = "GH_PROMPT_DISABLED";
/// The convention that turns a tool's colour codes off: its words are shown as text.
const NO_COLOUR: &str = "NO_COLOR";

/// Runs `gh`, `glab` or `az` from PATH.
pub struct ProcessHosts;

impl RepositoryHosts for ProcessHosts {
    fn create(&self, hosted: &Hosted, visibility: Visibility) -> Result<Creation, DomainError> {
        create_with(hosted, visibility, |program| crate::editor::find(program).ok())
    }

    fn open_page(&self, page: &str) -> Result<(), DomainError> {
        check_page(page)?;
        crate::editor::open_address(page)
    }
}

fn unknown(text: String) -> DomainError {
    DomainError::Unknown(text)
}

/// `page` is refused unless it is a plain web address: the system opens whatever it is given.
fn check_page(page: &str) -> Result<(), DomainError> {
    let plain = page.starts_with(WEB) && page.chars().all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '\'' | '<' | '>' | '\\' | '^' | '|'));
    if plain {
        Ok(())
    } else {
        Err(unknown(format!("{page} is not a web address")))
    }
}

/// [`RepositoryHosts::create`], with `find` giving the tool's full path.
fn create_with(hosted: &Hosted, visibility: Visibility, find: impl Fn(&str) -> Option<PathBuf>) -> Result<Creation, DomainError> {
    let Some((program, arguments)) = creation_command(hosted, visibility) else {
        return Err(unknown(format!("{} has no tool that makes a repository, or a field is not filled in", hosted.host.label())));
    };
    let Some(path) = find(program) else {
        return Ok(Creation::NoTool(program));
    };
    let mut command = Command::new(path);
    // No input: a tool that would ask a question fails instead of waiting for ever.
    command.args(arguments).stdin(Stdio::null()).env(GH_NO_PROMPT, "1").env(NO_COLOUR, "1");
    crate::editor::detach(&mut command);
    let output = command.output().map_err(|error| unknown(format!("{program}: {error}")))?;
    if output.status.success() {
        return Ok(Creation::Made);
    }
    let said = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_string();
    let said = Some(said(&output.stderr)).filter(|said| !said.is_empty()).unwrap_or_else(|| said(&output.stdout));
    Err(unknown(format!("{program}: {said}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::Host;
    use std::path::Path;

    fn shop(host: Host) -> Hosted {
        Hosted { host, owner: "acme".into(), project: "Web Shop".into(), name: "shop".into() }
    }

    /// A stand-in for a host's tool in `folder`: it writes down what it was given, says `says`
    /// and ends with `code`.
    fn tool(folder: &Path, says: &str, code: i32) -> PathBuf {
        #[cfg(windows)]
        {
            let path = folder.join("tool.cmd");
            let body = format!("@echo off\r\necho %*> \"%~dp0given.txt\"\r\necho {says} 1>&2\r\nexit /b {code}\r\n");
            std::fs::write(&path, body).expect("written");
            path
        }
        #[cfg(not(windows))]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = folder.join("tool");
            let body = format!("#!/bin/sh\necho \"$@\" > \"$(dirname \"$0\")/given.txt\"\necho {says} 1>&2\nexit {code}\n");
            std::fs::write(&path, body).expect("written");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("set");
            path
        }
    }

    #[test]
    fn a_missing_tool_is_named_and_nothing_runs() {
        let asked = std::cell::RefCell::new(Vec::new());
        let made = create_with(&shop(Host::GitHub), Visibility::Private, |program| {
            asked.borrow_mut().push(program.to_string());
            None
        });
        assert_eq!(made, Ok(Creation::NoTool("gh")));
        assert_eq!(*asked.borrow(), ["gh"]);
    }

    #[test]
    fn the_tool_is_given_the_repository_and_who_sees_it() {
        let folder = tempfile::tempdir().expect("a folder");
        let program = tool(folder.path(), "made", 0);
        let made = create_with(&shop(Host::GitHub), Visibility::Private, |_| Some(program.clone()));
        assert_eq!(made, Ok(Creation::Made));
        let given = std::fs::read_to_string(folder.path().join("given.txt")).expect("it ran");
        assert_eq!(given.trim(), "repo create acme/shop --private");
    }

    #[test]
    fn what_the_tool_says_when_it_refuses_is_the_error() {
        let folder = tempfile::tempdir().expect("a folder");
        let program = tool(folder.path(), "not signed in", 1);
        let made = create_with(&shop(Host::GitLab), Visibility::Public, |_| Some(program.clone()));
        assert_eq!(made, Err(unknown("glab: not signed in".to_string())));
    }

    #[test]
    fn a_host_without_a_tool_makes_nothing() {
        let made = create_with(&shop(Host::Bitbucket), Visibility::Private, |_| panic!("nothing is looked for"));
        assert!(matches!(made, Err(DomainError::Unknown(_))), "{made:?}");
    }

    #[test]
    fn only_a_plain_web_address_is_opened() {
        assert_eq!(check_page("https://github.com/new?owner=acme&name=shop"), Ok(()));
        for page in ["file:///C:/Windows/System32/calc.exe", "http://github.com/new", "calc.exe", "https://a b", "https://a\"&calc", ""] {
            assert!(check_page(page).is_err(), "{page:?}");
        }
    }
}
