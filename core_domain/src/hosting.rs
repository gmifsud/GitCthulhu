//! The addresses of repositories on the hosts the Publish dialog names. Pure text: nothing here
//! talks to a host.

use crate::DomainError;

/// Where a repository is published.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Host {
    GitHub,
    AzureDevOps,
    GitLab,
    Bitbucket,
    /// Any other address, typed whole.
    Other,
}

impl Host {
    pub const ALL: [Host; 5] = [Host::GitHub, Host::AzureDevOps, Host::GitLab, Host::Bitbucket, Host::Other];

    pub fn label(self) -> &'static str {
        match self {
            Host::GitHub => "GitHub",
            Host::AzureDevOps => "Azure DevOps",
            Host::GitLab => "GitLab",
            Host::Bitbucket => "Bitbucket",
            Host::Other => "Another address",
        }
    }

    /// What the host calls the account a repository belongs to.
    pub fn owner_label(self) -> &'static str {
        match self {
            Host::GitHub => "Owner (user or organisation)",
            Host::AzureDevOps => "Organisation",
            Host::GitLab => "Group or user",
            Host::Bitbucket => "Workspace",
            Host::Other => "",
        }
    }

    /// The host's own command line tool that makes a repository, when it has one.
    pub fn tool(self) -> Option<&'static str> {
        match self {
            Host::GitHub => Some(GITHUB_TOOL),
            Host::GitLab => Some(GITLAB_TOOL),
            Host::AzureDevOps => Some(AZURE_TOOL),
            Host::Bitbucket | Host::Other => None,
        }
    }

    /// Whether a repository sits in a project inside the owner. Only Azure DevOps has these.
    pub fn has_project(self) -> bool {
        self == Host::AzureDevOps
    }
}

impl std::fmt::Display for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

/// How git reaches the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Transport {
    Https,
    Ssh,
}

impl Transport {
    pub const ALL: [Transport; 2] = [Transport::Https, Transport::Ssh];

    pub fn label(self) -> &'static str {
        match self {
            Transport::Https => "HTTPS",
            Transport::Ssh => "SSH",
        }
    }
}

impl std::fmt::Display for Transport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

/// Who can see a repository that is made on a host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Visibility {
    Private,
    Public,
}

impl Visibility {
    pub const ALL: [Visibility; 2] = [Visibility::Private, Visibility::Public];

    pub fn label(self) -> &'static str {
        match self {
            Visibility::Private => "Private",
            Visibility::Public => "Public",
        }
    }
}

/// How making a repository on a host ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Creation {
    Made,
    /// The host's command line tool, named here, is not installed.
    NoTool(&'static str),
}

/// Makes repositories on the hosts through their own command line tools, which hold the
/// sign-in, and opens a host's page in the browser. GitCthulhu holds no credential.
pub trait RepositoryHosts: Send + Sync {
    /// Make the empty repository `hosted`. Blocking, and it talks to the host: call it off the
    /// UI thread. `Err` carries what the tool said.
    fn create(&self, hosted: &Hosted, visibility: Visibility) -> Result<Creation, DomainError>;
    /// Open `page`, an `https://` address, in the browser.
    fn open_page(&self, page: &str) -> Result<(), DomainError>;
}

/// The program that makes `hosted` on its host, and its arguments, each one whole: no shell
/// reads them. `None` for a host without such a tool, and while a part is missing.
pub fn creation_command(hosted: &Hosted, visibility: Visibility) -> Option<(&'static str, Vec<String>)> {
    let owner = part(&hosted.owner, hosted.host == Host::GitLab)?;
    let name = part(hosted.name.trim().trim_end_matches(GIT_SUFFIX), false)?;
    let seen = match visibility {
        Visibility::Private => "--private",
        Visibility::Public => "--public",
    };
    let words = |words: &[&str]| words.iter().map(|word| word.to_string()).collect();
    match hosted.host {
        Host::GitHub => Some((GITHUB_TOOL, words(&["repo", "create", &format!("{owner}/{name}"), seen]))),
        Host::GitLab => Some((GITLAB_TOOL, words(&["repo", "create", &format!("{owner}/{name}"), seen]))),
        Host::AzureDevOps => {
            // Checked as an address would be, but passed as it is typed: spaces and all.
            azure_project(&hosted.project)?;
            let organisation = format!("https://{AZURE}/{owner}");
            // `--detect false`: the tool must not read the organisation from the folder it runs in.
            let arguments = ["repos", "create", "--name", name, "--organization", &organisation, "--project", hosted.project.trim(), "--detect", "false"];
            Some((AZURE_TOOL, words(&arguments)))
        }
        Host::Bitbucket | Host::Other => None,
    }
}

/// A repository on a named host. `project` is used by Azure DevOps alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hosted {
    pub host: Host,
    pub owner: String,
    pub project: String,
    pub name: String,
}

/// The address git is given for `hosted`. `None` for [`Host::Other`], and while a part is missing
/// or cannot be part of an address.
pub fn hosted_address(hosted: &Hosted, transport: Transport) -> Option<String> {
    let owner = part(&hosted.owner, hosted.host == Host::GitLab)?;
    let name = part(hosted.name.trim().trim_end_matches(GIT_SUFFIX), false)?;
    let https = transport == Transport::Https;
    Some(match hosted.host {
        Host::GitHub if https => format!("https://{GITHUB}/{owner}/{name}{GIT_SUFFIX}"),
        Host::GitHub => format!("git@{GITHUB}:{owner}/{name}{GIT_SUFFIX}"),
        Host::GitLab if https => format!("https://{GITLAB}/{owner}/{name}{GIT_SUFFIX}"),
        Host::GitLab => format!("git@{GITLAB}:{owner}/{name}{GIT_SUFFIX}"),
        Host::Bitbucket if https => format!("https://{BITBUCKET}/{owner}/{name}{GIT_SUFFIX}"),
        Host::Bitbucket => format!("git@{BITBUCKET}:{owner}/{name}{GIT_SUFFIX}"),
        Host::AzureDevOps => {
            let project = azure_project(&hosted.project)?;
            if https {
                format!("https://{AZURE}/{owner}/{project}/{AZURE_GIT}/{name}")
            } else {
                format!("git@{AZURE_SSH}:{AZURE_SSH_VERSION}/{owner}/{project}/{name}")
            }
        }
        Host::Other => return None,
    })
}

/// GitHub's command line tool.
const GITHUB_TOOL: &str = "gh";
/// GitLab's.
const GITLAB_TOOL: &str = "glab";
/// Azure's, with its `azure-devops` extension.
const AZURE_TOOL: &str = "az";
const GITHUB: &str = "github.com";
const GITLAB: &str = "gitlab.com";
const BITBUCKET: &str = "bitbucket.org";
const AZURE: &str = "dev.azure.com";
const AZURE_SSH: &str = "ssh.dev.azure.com";
/// The first part of the path of every Azure DevOps SSH address.
const AZURE_SSH_VERSION: &str = "v3";
/// The part of an Azure DevOps HTTPS address between the project and the repository.
const AZURE_GIT: &str = "_git";
/// Azure DevOps before it had its own address: `ORG.visualstudio.com`.
const AZURE_OLD_SUFFIX: &str = ".visualstudio.com";
const GIT_SUFFIX: &str = ".git";
const SPACE_IN_ADDRESS: &str = "%20";

/// `text` trimmed, when it can be one part of an address: letters, digits, `-`, `_` and `.`, not
/// starting with `-` (git would read it as an option). `nested` allows `/` between such parts.
fn part(text: &str, nested: bool) -> Option<&str> {
    let text = text.trim();
    let plain = |piece: &str| {
        !piece.is_empty()
            && !piece.starts_with('-')
            && piece.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    let fits = if nested { text.split('/').all(plain) } else { plain(text) };
    fits.then_some(text)
}

/// An Azure DevOps project's name as it stands in an address. Its names may hold spaces.
fn azure_project(text: &str) -> Option<String> {
    let text = text.trim();
    text.split(' ').all(|word| part(word, false).is_some()).then(|| text.replace(' ', SPACE_IN_ADDRESS))
}

/// The host's page for making a repository, to open in the browser. `None` for [`Host::Other`]
/// and while the owner (and for Azure DevOps the project) is missing.
pub fn new_repository_page(hosted: &Hosted) -> Option<String> {
    let owner = part(&hosted.owner, hosted.host == Host::GitLab);
    let name = part(hosted.name.trim().trim_end_matches(GIT_SUFFIX), false);
    match hosted.host {
        Host::GitHub => Some(match (owner, name) {
            (Some(owner), Some(name)) => format!("https://{GITHUB}/new?owner={owner}&name={name}"),
            (Some(owner), None) => format!("https://{GITHUB}/new?owner={owner}"),
            _ => format!("https://{GITHUB}/new"),
        }),
        Host::AzureDevOps => Some(format!("https://{AZURE}/{}/{}/{AZURE_GIT}", owner?, azure_project(&hosted.project)?)),
        Host::GitLab => Some(format!("https://{GITLAB}/projects/new")),
        Host::Bitbucket => Some(match owner {
            Some(owner) => format!("https://{BITBUCKET}/repo/create?workspace={owner}"),
            None => format!("https://{BITBUCKET}/repo/create"),
        }),
        Host::Other => None,
    }
}

/// Read a pasted address of one of the named hosts. `None` for anything else.
pub fn read_hosted_address(text: &str) -> Option<(Hosted, Transport)> {
    let text = text.trim();
    // `https://[user@]host/path`, `ssh://git@host/path` or `git@host:path`.
    let (transport, rest) = if let Some(rest) = text.strip_prefix("https://") {
        (Transport::Https, rest)
    } else if let Some(rest) = text.strip_prefix("ssh://") {
        (Transport::Ssh, rest)
    } else if text.starts_with("git@") {
        (Transport::Ssh, text)
    } else {
        return None;
    };
    let rest = rest.split_once('@').map_or(rest, |(_, after)| after);
    let (server, path) = rest.split_once(['/', ':'])?;
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(GIT_SUFFIX).unwrap_or(path);
    let pieces: Vec<&str> = path.split('/').collect();
    let hosted = |host, owner: &str, project: &str, name: &str| Hosted {
        host,
        owner: owner.to_string(),
        project: project.replace(SPACE_IN_ADDRESS, " "),
        name: name.to_string(),
    };
    let found = match (server, pieces.as_slice()) {
        (GITHUB, [owner, name]) => hosted(Host::GitHub, owner, "", name),
        (BITBUCKET, [owner, name]) => hosted(Host::Bitbucket, owner, "", name),
        (GITLAB, [groups @ .., name]) if !groups.is_empty() => hosted(Host::GitLab, &groups.join("/"), "", name),
        (AZURE, [owner, project, AZURE_GIT, name]) => hosted(Host::AzureDevOps, owner, project, name),
        (AZURE_SSH, [AZURE_SSH_VERSION, owner, project, name]) => hosted(Host::AzureDevOps, owner, project, name),
        (old, [project, AZURE_GIT, name]) if old.ends_with(AZURE_OLD_SUFFIX) => {
            hosted(Host::AzureDevOps, old.trim_end_matches(AZURE_OLD_SUFFIX), project, name)
        }
        _ => return None,
    };
    // Only what builds back into an address is taken.
    hosted_address(&found, transport).map(|_| (found, transport))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_host_with_a_tool_has_its_command_to_make_a_repository() {
        let words = |hosted: Hosted, visibility| {
            creation_command(&hosted, visibility).map(|(program, arguments)| format!("{program} {}", arguments.join(" ")))
        };
        assert_eq!(
            words(hosted(Host::GitHub, "acme", "", "shop"), Visibility::Private).as_deref(),
            Some("gh repo create acme/shop --private")
        );
        assert_eq!(
            words(hosted(Host::GitHub, "acme", "", "shop.git"), Visibility::Public).as_deref(),
            Some("gh repo create acme/shop --public")
        );
        assert_eq!(
            words(hosted(Host::GitLab, "team/sub", "", "shop"), Visibility::Private).as_deref(),
            Some("glab repo create team/sub/shop --private")
        );
        // A project's name is one argument, spaces and all. Who sees it is the project's setting.
        let (program, arguments) = creation_command(&hosted(Host::AzureDevOps, "acme", "Web Shop", "shop"), Visibility::Public).unwrap();
        assert_eq!(program, "az");
        assert_eq!(arguments, ["repos", "create", "--name", "shop", "--organization", "https://dev.azure.com/acme", "--project", "Web Shop", "--detect", "false"]);
        assert_eq!(words(hosted(Host::Bitbucket, "acme", "", "shop"), Visibility::Private), None, "no tool of its own");
        assert_eq!(words(hosted(Host::Other, "acme", "", "shop"), Visibility::Private), None);
        assert_eq!(words(hosted(Host::GitHub, "", "", "shop"), Visibility::Private), None);
        assert_eq!(words(hosted(Host::GitHub, "--help", "", "shop"), Visibility::Private), None, "never an option");
        assert_eq!(Host::GitHub.tool(), Some("gh"));
        assert_eq!(Host::Bitbucket.tool(), None);
    }

    fn hosted(host: Host, owner: &str, project: &str, name: &str) -> Hosted {
        Hosted { host, owner: owner.into(), project: project.into(), name: name.into() }
    }

    #[test]
    fn each_host_builds_its_own_two_addresses() {
        let cases = [
            (hosted(Host::GitHub, "acme", "", "shop"), "https://github.com/acme/shop.git", "git@github.com:acme/shop.git"),
            (
                hosted(Host::AzureDevOps, "acme", "Web Shop", "shop"),
                "https://dev.azure.com/acme/Web%20Shop/_git/shop",
                "git@ssh.dev.azure.com:v3/acme/Web%20Shop/shop",
            ),
            (hosted(Host::GitLab, "team/sub", "", "shop"), "https://gitlab.com/team/sub/shop.git", "git@gitlab.com:team/sub/shop.git"),
            (hosted(Host::Bitbucket, "acme", "", "shop"), "https://bitbucket.org/acme/shop.git", "git@bitbucket.org:acme/shop.git"),
        ];
        for (hosted, https, ssh) in cases {
            assert_eq!(hosted_address(&hosted, Transport::Https).as_deref(), Some(https));
            assert_eq!(hosted_address(&hosted, Transport::Ssh).as_deref(), Some(ssh));
        }
    }

    #[test]
    fn the_parts_are_trimmed_and_a_typed_dot_git_is_not_doubled() {
        let typed = hosted(Host::GitHub, " acme ", "", " shop.git ");
        assert_eq!(hosted_address(&typed, Transport::Https).as_deref(), Some("https://github.com/acme/shop.git"));
    }

    #[test]
    fn there_is_no_address_while_a_part_is_missing_or_wrong() {
        let none = |hosted: Hosted| assert_eq!(hosted_address(&hosted, Transport::Https), None, "{hosted:?}");
        none(hosted(Host::GitHub, "", "", "shop"));
        none(hosted(Host::GitHub, "acme", "", " "));
        none(hosted(Host::AzureDevOps, "acme", "", "shop"));
        none(hosted(Host::Other, "acme", "", "shop"));
        none(hosted(Host::GitHub, "ac me", "", "shop"));
        none(hosted(Host::GitHub, "acme/team", "", "shop"));
        none(hosted(Host::GitHub, "-acme", "", "shop"));
        none(hosted(Host::GitLab, "team//sub", "", "shop"));
        none(hosted(Host::GitHub, "acme", "", "shop?x=1"));
    }

    #[test]
    fn a_pasted_address_fills_the_fields_in() {
        let cases = [
            ("https://github.com/acme/shop.git", hosted(Host::GitHub, "acme", "", "shop"), Transport::Https),
            ("https://github.com/acme/shop/", hosted(Host::GitHub, "acme", "", "shop"), Transport::Https),
            (" git@github.com:acme/shop.git ", hosted(Host::GitHub, "acme", "", "shop"), Transport::Ssh),
            ("ssh://git@github.com/acme/shop.git", hosted(Host::GitHub, "acme", "", "shop"), Transport::Ssh),
            ("https://dev.azure.com/acme/Web%20Shop/_git/shop", hosted(Host::AzureDevOps, "acme", "Web Shop", "shop"), Transport::Https),
            ("https://acme@dev.azure.com/acme/web/_git/shop", hosted(Host::AzureDevOps, "acme", "web", "shop"), Transport::Https),
            ("https://acme.visualstudio.com/web/_git/shop", hosted(Host::AzureDevOps, "acme", "web", "shop"), Transport::Https),
            ("git@ssh.dev.azure.com:v3/acme/web/shop", hosted(Host::AzureDevOps, "acme", "web", "shop"), Transport::Ssh),
            ("https://gitlab.com/team/sub/shop.git", hosted(Host::GitLab, "team/sub", "", "shop"), Transport::Https),
            ("git@gitlab.com:team/shop.git", hosted(Host::GitLab, "team", "", "shop"), Transport::Ssh),
            ("https://someone@bitbucket.org/acme/shop.git", hosted(Host::Bitbucket, "acme", "", "shop"), Transport::Https),
            ("git@bitbucket.org:acme/shop.git", hosted(Host::Bitbucket, "acme", "", "shop"), Transport::Ssh),
        ];
        for (text, hosted, transport) in cases {
            assert_eq!(read_hosted_address(text), Some((hosted, transport)), "{text}");
        }
    }

    #[test]
    fn a_read_address_builds_back_to_a_working_one() {
        let (hosted, transport) = read_hosted_address("https://github.com/acme/shop").unwrap();
        assert_eq!(hosted_address(&hosted, transport).as_deref(), Some("https://github.com/acme/shop.git"));
    }

    #[test]
    fn other_text_is_not_read_as_a_hosted_address() {
        for text in ["", "shop", "https://example.com/acme/shop.git", "https://github.com/acme", "https://github.com/acme/shop/issues", "D:/Repos/shop", "git@github.com:shop.git"] {
            assert_eq!(read_hosted_address(text), None, "{text}");
        }
    }

    #[test]
    fn each_host_has_a_page_for_a_new_repository() {
        let page = |hosted: Hosted| new_repository_page(&hosted);
        assert_eq!(page(hosted(Host::GitHub, "acme", "", "shop")).as_deref(), Some("https://github.com/new?owner=acme&name=shop"));
        assert_eq!(page(hosted(Host::GitHub, "", "", "")).as_deref(), Some("https://github.com/new"));
        assert_eq!(page(hosted(Host::AzureDevOps, "acme", "Web Shop", "")).as_deref(), Some("https://dev.azure.com/acme/Web%20Shop/_git"));
        assert_eq!(page(hosted(Host::AzureDevOps, "acme", "", "shop")), None);
        assert_eq!(page(hosted(Host::GitLab, "team", "", "shop")).as_deref(), Some("https://gitlab.com/projects/new"));
        assert_eq!(page(hosted(Host::Bitbucket, "acme", "", "shop")).as_deref(), Some("https://bitbucket.org/repo/create?workspace=acme"));
        assert_eq!(page(hosted(Host::Bitbucket, "", "", "")).as_deref(), Some("https://bitbucket.org/repo/create"));
        assert_eq!(page(hosted(Host::Other, "acme", "", "shop")), None);
    }
}
