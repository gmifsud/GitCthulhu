//! Publishing a repository that has no remote, and the upstream of a branch.
//! Design: `docs/superpowers/specs/2026-12-25-first-push-and-upstream-names-design.md`.
//! What the two dialogs hold and check. They are asked and run in `ref_admin`.

use core_domain::{creation_command, hosted_address, new_repository_page, read_hosted_address, Creation, DomainError, Host, Hosted, RepositoryHosts, Transport, Visibility};

/// The remote's name a first publish starts with, as `git clone` names it.
pub(crate) const DEFAULT_REMOTE: &str = "origin";

/// Used until the composition root hands over the real one, and in tests: nothing is made.
pub(crate) struct NoHosts;

impl RepositoryHosts for NoHosts {
    fn create(&self, _hosted: &Hosted, _visibility: Visibility) -> Result<Creation, DomainError> {
        Err(DomainError::Unknown("no repository can be made on a host".to_string()))
    }

    fn open_page(&self, _page: &str) -> Result<(), DomainError> {
        Err(DomainError::Unknown("no page can be opened".to_string()))
    }
}

/// What the dialog says about making the repository on the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HostNote {
    pub(crate) text: String,
    pub(crate) failed: bool,
}

/// The fields of the Publish dialog that are typed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PublishField {
    Owner,
    Project,
    Repository,
    /// The whole address, for [`Host::Other`].
    Address,
    Remote,
    /// The branch's name on the remote.
    Name,
}

/// "Publish repository": where the first push of a repository without a remote goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PublishPrompt {
    pub(crate) host: Host,
    pub(crate) transport: Transport,
    pub(crate) owner: String,
    pub(crate) project: String,
    pub(crate) repository: String,
    pub(crate) address: String,
    pub(crate) remote: String,
    /// The local branch that is pushed.
    pub(crate) branch: String,
    pub(crate) name: String,
    /// Who sees the repository, if it is made from here.
    pub(crate) visibility: Visibility,
    /// The host's tool is making the repository.
    pub(crate) creating: bool,
    pub(crate) note: Option<HostNote>,
}

impl PublishPrompt {
    /// For the repository in `folder`, with `branch` checked out.
    pub(crate) fn new(folder: &str, branch: &str) -> Self {
        let repository = folder.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or_default();
        Self {
            host: Host::GitHub,
            transport: Transport::Https,
            owner: String::new(),
            project: String::new(),
            repository: repository.to_string(),
            address: String::new(),
            remote: DEFAULT_REMOTE.to_string(),
            branch: branch.to_string(),
            name: branch.to_string(),
            visibility: Visibility::Private,
            creating: false,
            note: None,
        }
    }

    /// Whether the host's tool can be asked to make the repository now.
    pub(crate) fn can_create(&self) -> bool {
        !self.creating && creation_command(&self.hosted(), self.visibility).is_some()
    }

    /// Whether the host's tool takes a choice of who sees the repository. On Azure DevOps that
    /// is the project's setting.
    pub(crate) fn chooses_visibility(&self) -> bool {
        matches!(self.host, Host::GitHub | Host::GitLab)
    }

    /// Take down how asking for the repository ended. `true` when the tool is not installed, so
    /// the host's page is to be opened instead.
    pub(crate) fn created(&mut self, result: Result<Creation, String>) -> bool {
        self.creating = false;
        let host = self.host.label();
        let (text, failed, open) = match result {
            Ok(Creation::Made) => {
                let hosted = self.hosted();
                let place = if hosted.host.has_project() { hosted.project.trim() } else { hosted.owner.trim() };
                (format!("{place}/{} is on {host} now. Press Publish.", hosted.name.trim()), false, false)
            }
            Ok(Creation::NoTool(tool)) => {
                (format!("{tool} is not installed, so {host}'s page for a new repository was opened in the browser."), false, true)
            }
            Err(said) => (said, true, false),
        };
        self.note = Some(HostNote { text, failed });
        open
    }

    pub(crate) fn hosted(&self) -> Hosted {
        Hosted {
            host: self.host,
            owner: self.owner.clone(),
            project: self.project.clone(),
            name: self.repository.clone(),
        }
    }

    /// Put `typed` in `field`. A whole address of a named host, pasted into any of the address's
    /// fields, fills them all in.
    pub(crate) fn type_in(&mut self, field: PublishField, typed: String) {
        let of_the_address = matches!(field, PublishField::Owner | PublishField::Repository | PublishField::Address);
        if let Some((hosted, transport)) = read_hosted_address(&typed).filter(|_| of_the_address) {
            self.host = hosted.host;
            self.transport = transport;
            self.owner = hosted.owner;
            self.project = hosted.project;
            self.repository = hosted.name;
            self.note = None;
            return;
        }
        // A note is about the repository that was typed when it was written.
        if of_the_address || field == PublishField::Project {
            self.note = None;
        }
        let held = match field {
            PublishField::Owner => &mut self.owner,
            PublishField::Project => &mut self.project,
            PublishField::Repository => &mut self.repository,
            PublishField::Address => &mut self.address,
            PublishField::Remote => &mut self.remote,
            PublishField::Name => &mut self.name,
        };
        *held = typed;
    }

    /// The address the remote is given, once the fields make one.
    pub(crate) fn built_address(&self) -> Option<String> {
        match self.host {
            Host::Other => Some(self.address.trim().to_string()).filter(|address| !address.is_empty()),
            _ => hosted_address(&self.hosted(), self.transport),
        }
    }

    /// The host's page for making the repository.
    pub(crate) fn page(&self) -> Option<String> {
        new_repository_page(&self.hosted())
    }

    /// Why Publish will not take what is typed.
    pub(crate) fn fault(&self) -> Option<String> {
        let remote = self.remote.trim();
        let plain = remote.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        if !plain || remote.starts_with('-') {
            return Some(REMOTE_NAME_FAULT.to_string());
        }
        branch_name_fault(&self.name)
    }

    pub(crate) fn ready(&self) -> bool {
        let filled = |text: &str| !text.trim().is_empty();
        self.built_address().is_some() && filled(&self.remote) && filled(&self.name) && self.fault().is_none()
    }
}

/// "Upstream": which branch on which remote a local branch tracks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UpstreamPrompt {
    pub(crate) branch: String,
    /// The upstream it has now, such as `origin/main`.
    pub(crate) had: Option<String>,
    pub(crate) remotes: Vec<String>,
    pub(crate) remote: String,
    /// The branch's name on the remote.
    pub(crate) name: String,
    /// Push the branch there now. Always done for a name the remote does not have yet.
    pub(crate) push: bool,
    /// It tracks a branch that is no longer on the remote.
    pub(crate) gone: bool,
}

impl UpstreamPrompt {
    pub(crate) fn new(branch: &str, had: Option<String>, remotes: Vec<String>) -> Self {
        // An upstream is `remote/name`, and a branch's name may itself hold `/`: the remote is
        // the one whose name it starts with.
        let tracked = had.as_deref().and_then(|had| {
            remotes.iter().find_map(|remote| Some((remote.clone(), had.strip_prefix(remote.as_str())?.strip_prefix('/')?.to_string())))
        });
        let (remote, name) = tracked.unwrap_or_else(|| {
            let first = remotes.iter().find(|remote| *remote == DEFAULT_REMOTE).or(remotes.first());
            (first.cloned().unwrap_or_default(), branch.to_string())
        });
        Self { branch: branch.to_string(), had, remotes, remote, name, push: false, gone: false }
    }

    /// Whether there is anything to stop tracking.
    pub(crate) fn tracks(&self) -> bool {
        self.had.is_some() || self.gone
    }

    /// `remote/name`, as git writes an upstream.
    pub(crate) fn upstream(&self) -> String {
        format!("{}/{}", self.remote, self.name.trim())
    }

    /// Whether the branch is pushed, given whether the remote `has` the name already.
    pub(crate) fn pushes(&self, has: bool) -> bool {
        self.push || !has
    }

    pub(crate) fn fault(&self) -> Option<String> {
        branch_name_fault(&self.name)
    }

    /// Whether Save does anything, given whether the remote `has` the name already.
    pub(crate) fn ready(&self, has: bool) -> bool {
        let named = !self.name.trim().is_empty() && !self.remote.is_empty() && self.fault().is_none();
        let changes = self.pushes(has) || self.had.as_deref() != Some(self.upstream().as_str());
        named && changes
    }
}

/// Why `name` cannot be a branch's name, in the words of the dialog. Git has the last word; this
/// catches what is typed by mistake.
pub(crate) fn branch_name_fault(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    if name.contains(char::is_whitespace) {
        return Some(BRANCH_NAME_SPACES.to_string());
    }
    let refused = name.starts_with('-')
        || name == "@"
        || name.contains("..")
        || name.contains("@{")
        || name.chars().any(|c| c.is_control() || FORBIDDEN_IN_A_NAME.contains(&c))
        || name.split('/').any(|piece| piece.is_empty() || piece.starts_with('.') || piece.ends_with('.') || piece.ends_with(LOCK_SUFFIX));
    refused.then(|| BRANCH_NAME_FAULT.to_string())
}

const BRANCH_NAME_SPACES: &str = "A branch's name has no spaces.";
const BRANCH_NAME_FAULT: &str = "Git does not take that as a branch's name.";
const REMOTE_NAME_FAULT: &str = "A remote's name is letters, digits, - _ and . only.";
/// What `git check-ref-format` refuses anywhere in a name.
const FORBIDDEN_IN_A_NAME: [char; 7] = ['~', '^', ':', '?', '*', '[', '\\'];
const LOCK_SUFFIX: &str = ".lock";

#[cfg(test)]
mod tests {
    use super::*;

    fn prompt() -> PublishPrompt {
        PublishPrompt::new("D:/Repos/web-shop", "main")
    }

    #[test]
    fn it_starts_on_github_with_the_folder_and_the_branch_filled_in() {
        let prompt = PublishPrompt::new("D:\\Repos\\web-shop\\", "main");
        assert_eq!((prompt.host, prompt.transport), (Host::GitHub, Transport::Https));
        assert_eq!(prompt.repository, "web-shop");
        assert_eq!((prompt.remote.as_str(), prompt.branch.as_str(), prompt.name.as_str()), ("origin", "main", "main"));
        assert_eq!(prompt.built_address(), None, "no owner yet");
        assert!(!prompt.ready());
        assert_eq!(prompt.fault(), None, "nothing typed is no fault");
    }

    #[test]
    fn the_address_follows_the_fields_and_publish_waits_for_all_of_them() {
        let mut prompt = prompt();
        prompt.type_in(PublishField::Owner, "acme".into());
        assert_eq!(prompt.built_address().as_deref(), Some("https://github.com/acme/web-shop.git"));
        assert!(prompt.ready());

        prompt.transport = Transport::Ssh;
        assert_eq!(prompt.built_address().as_deref(), Some("git@github.com:acme/web-shop.git"));

        prompt.host = Host::AzureDevOps;
        assert!(!prompt.ready(), "Azure DevOps needs a project");
        prompt.type_in(PublishField::Project, "Web Shop".into());
        assert_eq!(prompt.built_address().as_deref(), Some("git@ssh.dev.azure.com:v3/acme/Web%20Shop/web-shop"));

        prompt.host = Host::Other;
        assert!(!prompt.ready());
        prompt.type_in(PublishField::Address, " https://example.com/shop.git ".into());
        assert_eq!(prompt.built_address().as_deref(), Some("https://example.com/shop.git"));
        assert!(prompt.ready());
    }

    #[test]
    fn a_pasted_address_fills_the_fields_in_and_picks_the_host() {
        for field in [PublishField::Owner, PublishField::Repository, PublishField::Address] {
            let mut prompt = prompt();
            prompt.type_in(field, "git@gitlab.com:team/sub/shop.git".into());
            assert_eq!((prompt.host, prompt.transport), (Host::GitLab, Transport::Ssh), "{field:?}");
            assert_eq!((prompt.owner.as_str(), prompt.repository.as_str()), ("team/sub", "shop"));
            assert_eq!(prompt.built_address().as_deref(), Some("git@gitlab.com:team/sub/shop.git"));
        }
        // The remote's and the branch's name are only names.
        let mut prompt = prompt();
        prompt.type_in(PublishField::Remote, "https://github.com/acme/shop".into());
        assert_eq!(prompt.host, Host::GitHub);
        assert_eq!(prompt.owner, "");
    }

    #[test]
    fn the_remote_and_the_branch_need_names_git_takes() {
        let mut prompt = prompt();
        prompt.type_in(PublishField::Owner, "acme".into());
        prompt.type_in(PublishField::Name, "my branch".into());
        assert_eq!(prompt.fault().as_deref(), Some("A branch's name has no spaces."));
        assert!(!prompt.ready());
        prompt.type_in(PublishField::Name, "feature/shop".into());
        assert!(prompt.ready());

        prompt.type_in(PublishField::Remote, "my remote".into());
        assert_eq!(prompt.fault().as_deref(), Some("A remote's name is letters, digits, - _ and . only."));
        prompt.type_in(PublishField::Remote, "".into());
        assert_eq!(prompt.fault(), None);
        assert!(!prompt.ready(), "empty is not ready, and no fault either");
    }

    #[test]
    fn each_named_host_has_a_page_to_make_the_repository_on() {
        let mut prompt = prompt();
        prompt.type_in(PublishField::Owner, "acme".into());
        assert_eq!(prompt.page().as_deref(), Some("https://github.com/new?owner=acme&name=web-shop"));
        prompt.host = Host::Other;
        assert_eq!(prompt.page(), None);
    }

    #[test]
    fn branch_names_that_git_refuses_are_caught_as_they_are_typed() {
        for good in ["main", "feature/x", "v1.2", "a-b_c"] {
            assert_eq!(branch_name_fault(good), None, "{good}");
        }
        assert_eq!(branch_name_fault(""), None, "nothing typed yet");
        for bad in ["-x", "a..b", "a b", "x/", "/x", "a//b", "x.lock", "a~1", "a^", "a:b", "a?", "a*", "a[", "a\\b", "x.", "@", "a@{b"] {
            assert!(branch_name_fault(bad).is_some(), "{bad}");
        }
    }

    fn upstream(had: Option<&str>) -> UpstreamPrompt {
        UpstreamPrompt::new("topic", had.map(str::to_string), vec!["fork".into(), "origin".into()])
    }

    #[test]
    fn the_upstream_dialog_starts_from_what_the_branch_tracks_now() {
        let tracked = upstream(Some("fork/feature/topic"));
        assert_eq!((tracked.remote.as_str(), tracked.name.as_str()), ("fork", "feature/topic"));
        assert_eq!(tracked.upstream(), "fork/feature/topic");
        assert!(!tracked.ready(true), "nothing changed yet");

        let fresh = upstream(None);
        assert_eq!((fresh.remote.as_str(), fresh.name.as_str()), ("origin", "topic"), "origin first, under its own name");
        let only = UpstreamPrompt::new("topic", None, vec!["fork".into()]);
        assert_eq!(only.remote, "fork");
    }

    #[test]
    fn a_name_the_remote_lacks_is_always_pushed_and_one_it_has_only_when_ticked() {
        let mut prompt = upstream(None);
        assert!(prompt.pushes(false), "git cannot track a branch that is not there");
        assert!(!prompt.pushes(true));
        assert!(prompt.ready(false) && prompt.ready(true));
        prompt.push = true;
        assert!(prompt.pushes(true));
    }

    #[test]
    fn the_same_upstream_again_is_only_worth_saving_with_a_push() {
        let mut prompt = upstream(Some("origin/topic"));
        assert!(!prompt.ready(true));
        prompt.push = true;
        assert!(prompt.ready(true));
        prompt.push = false;
        prompt.name = "other".into();
        assert!(prompt.ready(true));
        prompt.name = "a b".into();
        assert_eq!(prompt.fault().as_deref(), Some("A branch's name has no spaces."));
        assert!(!prompt.ready(true));
        prompt.name = " ".into();
        assert!(!prompt.ready(false));
    }
}
