//! Repositories by kind: a fixed set of kinds, a pure guess from names alone, and the user's own
//! corrections kept in `SidebarSettings`. Nothing here reads a disk; the closed-repository read
//! hands over the names.

use serde::{Deserialize, Serialize};

use crate::sidebar::folder_name;
use crate::{repository_key, same_repository_path, SidebarSettings};

/// What a repository is for. Fixed, and in this order wherever kinds are listed. Saved as its
/// snake_case name; an unknown name loads as `Other` (a saved choice of one is dropped by `tidy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum RepoKind {
    Backend,
    Frontend,
    Mobile,
    Integration,
    Infrastructure,
    Analytics,
    Harness,
    Tools,
    Vaults,
    #[default]
    Other,
}

impl RepoKind {
    pub const ALL: [RepoKind; 10] = [
        RepoKind::Backend,
        RepoKind::Frontend,
        RepoKind::Mobile,
        RepoKind::Integration,
        RepoKind::Infrastructure,
        RepoKind::Analytics,
        RepoKind::Harness,
        RepoKind::Tools,
        RepoKind::Vaults,
        RepoKind::Other,
    ];

    /// The name shown on screen.
    pub fn label(self) -> &'static str {
        match self {
            RepoKind::Backend => "Backend",
            RepoKind::Frontend => "Frontend",
            RepoKind::Mobile => "Mobile",
            RepoKind::Integration => "Integration",
            RepoKind::Infrastructure => "Infrastructure",
            RepoKind::Analytics => "Analytics",
            RepoKind::Harness => "Harness",
            RepoKind::Tools => "Tools",
            RepoKind::Vaults => "Vaults",
            RepoKind::Other => "Other",
        }
    }

    fn saved_name(self) -> &'static str {
        match self {
            RepoKind::Backend => "backend",
            RepoKind::Frontend => "frontend",
            RepoKind::Mobile => "mobile",
            RepoKind::Integration => "integration",
            RepoKind::Infrastructure => "infrastructure",
            RepoKind::Analytics => "analytics",
            RepoKind::Harness => "harness",
            RepoKind::Tools => "tools",
            RepoKind::Vaults => "vaults",
            RepoKind::Other => "other",
        }
    }

    /// The kind saved under `name`; `None` for a name this version does not know.
    pub fn parse(name: &str) -> Option<RepoKind> {
        RepoKind::ALL.into_iter().find(|kind| kind.saved_name() == name)
    }

    /// The words that name this kind; `Other` names none.
    fn keywords(self) -> &'static [&'static str] {
        match self {
            RepoKind::Backend => &["backend", "api", "server", "service", "services"],
            RepoKind::Frontend => &["frontend", "web", "ui", "portal"],
            RepoKind::Mobile => &["mobile", "android", "ios", "native"],
            RepoKind::Integration => &["integration", "integrations"],
            RepoKind::Infrastructure => &["infrastructure", "infra", "azure", "terraform", "bicep", "deploy", "ops"],
            RepoKind::Analytics => &["analytics", "bi", "reporting", "reports", "dundas"],
            RepoKind::Harness => &["harness"],
            RepoKind::Tools => &["tool", "tools", "cli", "editor", "ide", "prompt"],
            RepoKind::Vaults => &["vault", "obsidian", "notes", "knowledge"],
            RepoKind::Other => &[],
        }
    }
}

impl From<String> for RepoKind {
    fn from(name: String) -> Self {
        RepoKind::parse(&name).unwrap_or_default()
    }
}

impl From<RepoKind> for String {
    fn from(kind: RepoKind) -> Self {
        kind.saved_name().to_string()
    }
}

/// The words of a name, lower case: split at anything that is not a letter or digit, at a change
/// from lower to upper case, and before the last capital of a run of capitals that a small letter
/// follows (`SFAPlusReactNative` gives sfa, plus, react, native).
pub fn words(name: &str) -> Vec<String> {
    let chars: Vec<char> = name.chars().collect();
    let mut found: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut flush = |current: &mut String| {
        if !current.is_empty() {
            found.push(current.to_lowercase());
            current.clear();
        }
    };
    for (index, &letter) in chars.iter().enumerate() {
        if !letter.is_alphanumeric() {
            flush(&mut current);
            continue;
        }
        if let Some(previous) = current.chars().next_back() {
            let after_lower = previous.is_lowercase() && letter.is_uppercase();
            let ends_a_run = previous.is_uppercase()
                && letter.is_uppercase()
                && chars.get(index + 1).is_some_and(|next| next.is_lowercase());
            if after_lower || ends_a_run {
                flush(&mut current);
            }
        }
        current.push(letter);
    }
    flush(&mut current);
    found
}

/// The first kind, in the table's order, that one of `words` names.
fn kind_of_words<'a>(words: impl IntoIterator<Item = &'a String>) -> Option<RepoKind> {
    words
        .into_iter()
        .filter_map(|word| {
            RepoKind::ALL
                .into_iter()
                .find(|kind| kind.keywords().contains(&word.as_str()))
        })
        .min()
}

/// The folder an immediate parent of `path` is, by name; empty at a root.
fn parent_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches(['/', '\\']);
    match trimmed.rfind(['/', '\\']) {
        Some(at) => folder_name(&trimmed[..at]),
        None => "",
    }
}

/// What kind a repository looks like, from names alone. First the words of its folder name and of
/// the folder it sits in; else its top-level names (`.obsidian` is Vaults, `Cargo.toml` Tools,
/// any other by its words); else `Other`.
pub fn classify(repository: &str, top_names: &[String]) -> RepoKind {
    let mut own = words(folder_name(repository));
    own.extend(words(parent_name(repository)));
    if let Some(kind) = kind_of_words(&own) {
        return kind;
    }
    let from_names = top_names
        .iter()
        .filter_map(|name| match name.as_str() {
            ".obsidian" => Some(RepoKind::Vaults),
            "Cargo.toml" => Some(RepoKind::Tools),
            other => kind_of_words(&words(other)),
        })
        .min();
    from_names.unwrap_or(RepoKind::Other)
}

/// The kind the user chose for one repository, over what its names say.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SavedKindChoice")]
pub struct KindChoice {
    pub repository: String,
    pub kind: RepoKind,
    /// The saved kind was a name this version does not know: no choice at all; `tidy` drops it.
    #[serde(skip)]
    unknown: bool,
}

impl KindChoice {
    pub fn new(repository: impl Into<String>, kind: RepoKind) -> Self {
        KindChoice { repository: repository.into(), kind, unknown: false }
    }
}

/// How a choice is read from the file: the kind as text, so an unknown one stays unknown.
#[derive(Deserialize)]
struct SavedKindChoice {
    repository: String,
    kind: String,
}

impl From<SavedKindChoice> for KindChoice {
    fn from(saved: SavedKindChoice) -> Self {
        match RepoKind::parse(&saved.kind) {
            Some(kind) => KindChoice::new(saved.repository, kind),
            None => KindChoice { repository: saved.repository, kind: RepoKind::Other, unknown: true },
        }
    }
}

/// Saves the choices that are real ones: a choice whose kind this version did not know is left
/// out, so it can never be written back as a deliberate `other`.
pub(crate) fn save_known_choices<S: serde::Serializer>(kinds: &[KindChoice], out: S) -> Result<S::Ok, S::Error> {
    out.collect_seq(kinds.iter().filter(|choice| !choice.unknown))
}

/// Reads a list of kinds, leaving out every name this version does not know, so an unknown one
/// never stands for `Other` and is never written back as `other`.
pub(crate) fn load_known_kinds<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Vec<RepoKind>, D::Error> {
    let names = Vec::<String>::deserialize(input)?;
    Ok(names.iter().filter_map(|name| RepoKind::parse(name)).collect())
}

/// The most characters an organisation's name keeps.
pub const MAX_ORG_NAME: usize = 12;

/// The organisation a repository's own folder name starts with, only for Backend and Frontend
/// repositories: a leading run of two to five capitals (or digits after the first letter),
/// followed by `-` or `.` (`ISL-Backend` gives ISL). The folder it sits in is never read.
pub fn detect_organisation(repository: &str, kind: RepoKind) -> Option<String> {
    if !matches!(kind, RepoKind::Backend | RepoKind::Frontend) {
        return None;
    }
    let name = folder_name(repository);
    let mut chars = name.chars();
    if !chars.next()?.is_ascii_uppercase() {
        return None;
    }
    let run = 1 + chars.clone().take_while(|letter| letter.is_ascii_uppercase() || letter.is_ascii_digit()).count();
    let follows = name.chars().nth(run);
    ((2..=5).contains(&run) && matches!(follows, Some('-' | '.'))).then(|| name.chars().take(run).collect())
}

/// An organisation name as it is kept: trimmed and cut to `MAX_ORG_NAME` characters. `None` when
/// nothing is left.
fn clean_org_name(typed: &str) -> Option<String> {
    let cut: String = typed.trim().chars().take(MAX_ORG_NAME).collect();
    let cut = cut.trim_end();
    (!cut.is_empty()).then(|| cut.to_string())
}

/// The organisation the user chose for one repository, over what its name says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrgChoice {
    pub repository: String,
    /// `None` is a deliberate "None": no organisation, whatever the name says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org: Option<String>,
}

impl OrgChoice {
    pub fn new(repository: impl Into<String>, org: Option<String>) -> Self {
        OrgChoice { repository: repository.into(), org }
    }
}

/// One folded group of a Backend or Frontend kind that is split by organisation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OrgFold {
    pub kind: RepoKind,
    /// `None` is the group of repositories with no organisation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub org: Option<String>,
}

impl OrgFold {
    pub fn new(kind: RepoKind, org: Option<String>) -> Self {
        OrgFold { kind, org }
    }

    /// Whether this is the fold of `kind` and `org`, ignoring the organisation's case.
    pub fn is(&self, kind: RepoKind, org: Option<&str>) -> bool {
        self.kind == kind
            && match (&self.org, org) {
                (None, None) => true,
                (Some(own), Some(other)) => own.to_lowercase() == other.to_lowercase(),
                _ => false,
            }
    }
}

/// How a fold is read from the file: the kind as text, so an unknown one can be left out.
#[derive(Deserialize)]
struct SavedOrgFold {
    kind: String,
    #[serde(default)]
    org: Option<String>,
}

/// Reads the split folds, leaving out every kind this version does not know.
pub(crate) fn load_known_org_folds<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Vec<OrgFold>, D::Error> {
    let saved = Vec::<SavedOrgFold>::deserialize(input)?;
    Ok(saved
        .into_iter()
        .filter_map(|fold| RepoKind::parse(&fold.kind).map(|kind| OrgFold::new(kind, fold.org)))
        .collect())
}

impl SidebarSettings {
    /// The kind the user chose for `repository`; `None` is Automatic.
    pub fn chosen_kind(&self, repository: &str) -> Option<RepoKind> {
        self.kinds
            .iter()
            .find(|choice| !choice.unknown && same_repository_path(&choice.repository, repository))
            .map(|choice| choice.kind)
    }

    /// Choose a kind for `repository`, or `None` for Automatic. False when nothing changed.
    pub fn choose_kind(&mut self, repository: &str, kind: Option<RepoKind>) -> bool {
        if self.chosen_kind(repository) == kind && (kind.is_some() || self.kinds.is_empty()) {
            return false;
        }
        let before = self.kinds.len();
        self.kinds
            .retain(|choice| !same_repository_path(&choice.repository, repository));
        let removed = before != self.kinds.len();
        match kind {
            Some(kind) => {
                self.kinds.push(KindChoice::new(repository, kind));
                true
            }
            None => removed,
        }
    }

    /// The chosen kind, else what the names say.
    pub fn kind_of(&self, repository: &str, top_names: &[String]) -> RepoKind {
        self.chosen_kind(repository)
            .unwrap_or_else(|| classify(repository, top_names))
    }

    /// Fold a kind's group, or open it again. True when the kind is folded afterwards.
    pub fn toggle_kind_fold(&mut self, kind: RepoKind) -> bool {
        match self.folded_kinds.iter().position(|folded| *folded == kind) {
            Some(at) => {
                self.folded_kinds.remove(at);
                false
            }
            None => {
                self.folded_kinds.push(kind);
                true
            }
        }
    }

    /// The organisation choice for `repository`, if there is one.
    pub fn chosen_org(&self, repository: &str) -> Option<&OrgChoice> {
        self.orgs
            .iter()
            .find(|choice| same_repository_path(&choice.repository, repository))
    }

    /// Choose an organisation for `repository`: `None` is Automatic (the choice is dropped),
    /// `Some(None)` a deliberate "None", `Some(Some(name))` a name, trimmed and cut to
    /// `MAX_ORG_NAME` characters (an empty one counts as "None"). False when nothing changed.
    pub fn choose_org(&mut self, repository: &str, choice: Option<Option<String>>) -> bool {
        let wanted = choice.map(|name| name.as_deref().and_then(clean_org_name));
        if self.chosen_org(repository).map(|chosen| &chosen.org) == wanted.as_ref() {
            return false;
        }
        self.orgs
            .retain(|chosen| !same_repository_path(&chosen.repository, repository));
        if let Some(org) = wanted {
            self.orgs.push(OrgChoice::new(repository, org));
        }
        true
    }

    /// The organisation shown for a repository of `kind`: the chosen one, else what its name says;
    /// none for any kind but Backend and Frontend (a choice is kept for when it is one again).
    pub fn org_of(&self, repository: &str, kind: RepoKind) -> Option<String> {
        if !matches!(kind, RepoKind::Backend | RepoKind::Frontend) {
            return None;
        }
        match self.chosen_org(repository) {
            Some(choice) => choice.org.clone(),
            None => detect_organisation(repository, kind),
        }
    }

    /// Every organisation saved as a choice, once each ignoring case (the first spelling kept),
    /// sorted ignoring case.
    pub fn known_orgs(&self) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        for name in self.orgs.iter().filter_map(|choice| choice.org.as_ref()) {
            if !found.iter().any(|known| known.to_lowercase() == name.to_lowercase()) {
                found.push(name.clone());
            }
        }
        found.sort_by_key(|name| name.to_lowercase());
        found
    }

    /// Fold the split group of `kind` and `org` (`None`: no organisation), or open it again. True
    /// when it is folded afterwards.
    pub fn toggle_org_fold(&mut self, kind: RepoKind, org: Option<&str>) -> bool {
        match self.folded_orgs.iter().position(|fold| fold.is(kind, org)) {
            Some(at) => {
                self.folded_orgs.remove(at);
                false
            }
            None => {
                self.folded_orgs.push(OrgFold::new(kind, org.map(str::to_string)));
                true
            }
        }
    }

    /// Drop a choice for a repository that is gone and repeats; each split group folded once.
    /// Called by `tidy`.
    pub(crate) fn tidy_orgs(&mut self, listed: impl Fn(&str) -> bool) {
        self.orgs.retain(|choice| listed(&choice.repository));
        let mut seen: Vec<String> = Vec::new();
        self.orgs.retain(|choice| {
            let key = repository_key(&choice.repository);
            if seen.contains(&key) {
                false
            } else {
                seen.push(key);
                true
            }
        });
        let mut folded: Vec<OrgFold> = Vec::new();
        for fold in std::mem::take(&mut self.folded_orgs) {
            if !folded.iter().any(|known| known.is(fold.kind, fold.org.as_deref())) {
                folded.push(fold);
            }
        }
        self.folded_orgs = folded;
    }

    /// Drop a choice for a repository that is gone, an unknown one, and repeats; each kind
    /// folded once. Called by `forget` and `tidy`.
    pub(crate) fn tidy_kinds(&mut self, listed: impl Fn(&str) -> bool) {
        self.kinds.retain(|choice| !choice.unknown && listed(&choice.repository));
        let mut seen: Vec<String> = Vec::new();
        self.kinds.retain(|choice| {
            let key = repository_key(&choice.repository);
            if seen.contains(&key) {
                false
            } else {
                seen.push(key);
                true
            }
        });
        let mut folded: Vec<RepoKind> = Vec::new();
        self.folded_kinds.retain(|kind| {
            if folded.contains(kind) {
                false
            } else {
                folded.push(*kind);
                true
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn words_split_as_the_spec_says() {
        assert_eq!(words("SFAPlusReactNative"), names(&["sfa", "plus", "react", "native"]));
        assert_eq!(words("ISL.Azure.Infrastructure"), names(&["isl", "azure", "infrastructure"]));
        assert_eq!(words("gd-azurecloudide"), names(&["gd", "azurecloudide"]));
        assert_eq!(words("Dundas.BI.slnx"), names(&["dundas", "bi", "slnx"]));
    }

    #[test]
    fn his_fifteen_repositories() {
        let none: &[&str] = &[];
        let table: [(&str, &[&str], RepoKind); 15] = [
            (r"D:\Repos\Backend", none, RepoKind::Backend),
            (r"D:\Repos\GitCthulhu", &["Cargo.toml", "AGENTS.md"], RepoKind::Tools),
            (r"D:\Repos\ISL\ISL-Frontend", none, RepoKind::Frontend),
            (r"D:\Users\grego\Documents\Obsidian\Knowledge", &[".obsidian"], RepoKind::Vaults),
            (r"D:\Repos\Dundas", none, RepoKind::Analytics),
            (r"D:\Repos\ISL\ISL-Backend", none, RepoKind::Backend),
            (r"D:\Repos\SFAPlusReactNative", none, RepoKind::Mobile),
            (r"D:\Repos\ISL\ISL.Azure.Infrastructure", none, RepoKind::Infrastructure),
            (r"D:\Repos\Frontend", none, RepoKind::Frontend),
            (r"D:\Repos\LLM\llm-agentforge-cli", none, RepoKind::Tools),
            (r"D:\Repos\gd-obsidian-agentic-vault", none, RepoKind::Vaults),
            (r"D:\Repos\Tools\gd-azurecloudide", none, RepoKind::Tools),
            (r"D:\Repos\Tools\gd-sql-prompt", none, RepoKind::Tools),
            (r"D:\Repos\Editors\kuana-editor", none, RepoKind::Tools),
            (r"D:\Repos\Integration", none, RepoKind::Integration),
        ];
        for (path, top, expected) in table {
            assert_eq!(classify(path, &names(top)), expected, "{path}");
        }
    }

    #[test]
    fn the_parent_folder_counts() {
        assert_eq!(classify(r"D:\Repos\Tools\gd-azurecloudide", &[]), RepoKind::Tools);
        assert_eq!(classify(r"D:\Repos\gd-azurecloudide", &[]), RepoKind::Other);
        assert_eq!(classify("/home/me/tools/gd-azurecloudide/", &[]), RepoKind::Tools);
    }

    #[test]
    fn the_parent_is_the_immediate_one_only() {
        assert_eq!(classify(r"D:\Repos\Tools\nested\plain", &[]), RepoKind::Other);
    }

    #[test]
    fn top_level_names_only_when_the_name_gives_nothing() {
        assert_eq!(classify(r"D:\Repos\Backend", &names(&[".obsidian"])), RepoKind::Backend);
        assert_eq!(classify(r"D:\Repos\plain", &names(&["Dundas.BI.slnx"])), RepoKind::Analytics);
        assert_eq!(classify(r"D:\Repos\plain", &names(&["README.md", "src"])), RepoKind::Other);
        assert_eq!(
            classify(r"D:\Repos\plain", &names(&["Cargo.toml", ".obsidian"])),
            RepoKind::Tools,
            "the first kind in the table's order"
        );
    }

    #[test]
    fn odd_names_classify_without_panic() {
        assert_eq!(classify(r"D:\", &[]), RepoKind::Other);
        assert_eq!(classify(r"D:\123", &[]), RepoKind::Other);
        assert_eq!(classify(r"D:\Repos\Проект", &[]), RepoKind::Other);
        assert_eq!(classify("", &[]), RepoKind::Other);
        assert_eq!(classify(r"D:\api-tools", &[]), RepoKind::Backend);
        assert_eq!(classify("/", &names(&["", "..", "Проект"])), RepoKind::Other);
    }

    #[test]
    fn a_choice_wins_and_automatic_drops_it() {
        let mut settings = SidebarSettings::default();
        let repository = r"D:\Repos\Backend";
        assert_eq!(settings.kind_of(repository, &[]), RepoKind::Backend);
        assert_eq!(settings.chosen_kind(repository), None);

        assert!(settings.choose_kind(repository, Some(RepoKind::Vaults)));
        assert!(!settings.choose_kind("d:/repos/backend/", Some(RepoKind::Vaults)), "the same choice");
        assert_eq!(settings.chosen_kind("d:/repos/backend/"), Some(RepoKind::Vaults));
        assert_eq!(settings.kind_of(repository, &[]), RepoKind::Vaults);

        assert!(settings.choose_kind(repository, Some(RepoKind::Harness)));
        assert_eq!(settings.kinds.len(), 1, "one choice per repository");

        assert!(settings.choose_kind(repository, None));
        assert!(!settings.choose_kind(repository, None), "already automatic");
        assert_eq!(settings.kind_of(repository, &[]), RepoKind::Backend);
        assert!(settings.kinds.is_empty());
    }

    #[test]
    fn an_unknown_saved_kind_is_dropped_by_tidy() {
        let text = r#"{"kinds":[
            {"repository":"/r/a","kind":"quantum"},
            {"repository":"/r/b","kind":"other"},
            {"repository":"/r/c","kind":"tools"}]}"#;
        let mut settings: SidebarSettings = serde_json::from_str(text).expect("read");
        assert_eq!(settings.kinds.len(), 3);
        assert_eq!(settings.chosen_kind("/r/a"), None, "an unknown kind is no choice");
        assert_eq!(settings.chosen_kind("/r/b"), Some(RepoKind::Other), "a deliberate other is a choice");

        let listed = names(&["/r/a", "/r/b", "/r/c"]);
        assert!(settings.tidy(&listed));
        assert_eq!(settings.kinds, vec![KindChoice::new("/r/b", RepoKind::Other), KindChoice::new("/r/c", RepoKind::Tools)]);
        assert!(!settings.tidy(&listed), "already tidy");

        let saved = serde_json::to_string(&settings).expect("write");
        let again: SidebarSettings = serde_json::from_str(&saved).expect("read back");
        assert_eq!(again, settings);
    }

    #[test]
    fn an_unknown_kind_is_never_saved_as_other() {
        let text = r#"{"kinds":[{"repository":"/r/a","kind":"quantum"},{"repository":"/r/b","kind":"tools"}]}"#;
        let loaded: SidebarSettings = serde_json::from_str(text).expect("read");
        let saved = serde_json::to_string(&loaded).expect("write without tidy");
        let again: SidebarSettings = serde_json::from_str(&saved).expect("read back");
        assert_eq!(again.chosen_kind("/r/a"), None);
        assert_eq!(again.kinds, vec![KindChoice::new("/r/b", RepoKind::Tools)]);
    }

    #[test]
    fn tidy_keeps_one_choice_for_each_listed_repository() {
        let mut settings = SidebarSettings {
            kinds: vec![
                KindChoice::new("/r/a", RepoKind::Tools),
                KindChoice::new("/r/a/", RepoKind::Vaults),
                KindChoice::new("/r/gone", RepoKind::Mobile),
            ],
            folded_kinds: vec![RepoKind::Tools, RepoKind::Tools, RepoKind::Vaults],
            ..SidebarSettings::default()
        };
        assert!(settings.tidy(&names(&["/r/a"])));
        assert_eq!(settings.kinds, vec![KindChoice::new("/r/a", RepoKind::Tools)], "the first stays");
        assert_eq!(settings.folded_kinds, vec![RepoKind::Tools, RepoKind::Vaults]);
    }

    #[test]
    fn forgetting_drops_the_choice() {
        let mut settings = SidebarSettings::default();
        settings.choose_kind("/r/a", Some(RepoKind::Tools));
        settings.choose_kind("/r/b", Some(RepoKind::Vaults));
        assert!(settings.forget("/r/a/"));
        assert_eq!(settings.chosen_kind("/r/a"), None);
        assert_eq!(settings.chosen_kind("/r/b"), Some(RepoKind::Vaults));
        assert!(!settings.forget("/r/a"));
    }

    #[test]
    fn folds_toggle() {
        let mut settings = SidebarSettings::default();
        assert!(settings.toggle_kind_fold(RepoKind::Tools), "folded now");
        assert!(settings.toggle_kind_fold(RepoKind::Vaults));
        assert_eq!(settings.folded_kinds, vec![RepoKind::Tools, RepoKind::Vaults]);
        assert!(!settings.toggle_kind_fold(RepoKind::Tools), "open again");
        assert_eq!(settings.folded_kinds, vec![RepoKind::Vaults]);
    }

    #[test]
    fn grouping_starts_on_and_the_kinds_are_in_the_tables_order() {
        assert!(!SidebarSettings::default().group_by_kind_off);
        assert!(RepoKind::ALL.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(RepoKind::Infrastructure.label(), "Infrastructure");
        assert_eq!(RepoKind::from("quantum".to_string()), RepoKind::Other);
        assert_eq!(String::from(RepoKind::Vaults), "vaults");
    }

    #[test]
    fn detection_reads_the_name_prefix() {
        let backend = RepoKind::Backend;
        assert_eq!(detect_organisation(r"D:\Repos\ISL\ISL-Backend", backend), Some("ISL".to_string()));
        assert_eq!(detect_organisation(r"D:\Repos\ISL\ISL-Frontend", RepoKind::Frontend), Some("ISL".to_string()));
        assert_eq!(detect_organisation(r"D:\Repos\Backend", backend), None);
        assert_eq!(detect_organisation(r"D:\Repos\LLM\x-backend", backend), None, "never from the parent");
        assert_eq!(detect_organisation(r"D:\Repos\isl-backend", backend), None);
        assert_eq!(detect_organisation(r"D:\Repos\3D-backend", backend), None);
        assert_eq!(detect_organisation(r"D:\Repos\A-backend", backend), None, "two capitals at least");
        assert_eq!(detect_organisation(r"D:\Repos\ABCDEF-backend", backend), None, "five at most");
        assert_eq!(detect_organisation(r"D:\Repos\AB1C2.Api", backend), Some("AB1C2".to_string()));
        assert_eq!(detect_organisation("/r/ISL-Backend/", backend), Some("ISL".to_string()));
        assert_eq!(
            detect_organisation(r"D:\Repos\ISL\ISL.Azure.Infrastructure", RepoKind::Infrastructure),
            None,
            "only backend and frontend"
        );
    }

    #[test]
    fn organisation_names_are_checked() {
        let mut settings = SidebarSettings::default();
        assert!(settings.choose_org("/r/a", Some(Some("  qwk ".to_string()))));
        assert_eq!(settings.chosen_org("/r/a").map(|choice| choice.org.as_deref()), Some(Some("qwk")));

        assert!(settings.choose_org("/r/b", Some(Some("isl".to_string()))));
        assert!(settings.choose_org("/r/c", Some(Some("ISL".to_string()))));
        assert_eq!(settings.known_orgs(), vec!["isl".to_string(), "qwk".to_string()], "one ISL, the first spelling");

        let long = "abcdefghijklmnopqrstuvwxyzabcd".to_string();
        assert!(settings.choose_org("/r/d", Some(Some(long))));
        assert_eq!(settings.chosen_org("/r/d").and_then(|choice| choice.org.as_deref()), Some("abcdefghijkl"));
        assert!(settings.choose_org("/r/e", Some(Some("ééééééééééééééé".to_string()))));
        assert_eq!(
            settings.chosen_org("/r/e").and_then(|choice| choice.org.as_deref()).map(|name| name.chars().count()),
            Some(MAX_ORG_NAME),
            "characters, not bytes"
        );

        assert!(settings.choose_org("/r/f", Some(Some("   ".to_string()))));
        assert_eq!(settings.chosen_org("/r/f").map(|choice| choice.org.clone()), Some(None), "empty is none");
    }

    #[test]
    fn an_organisation_only_shows_for_backend_and_frontend() {
        let mut settings = SidebarSettings::default();
        let repository = r"D:\Repos\Backend";
        assert_eq!(settings.org_of(repository, RepoKind::Backend), None);
        settings.choose_org(repository, Some(Some("QWK".to_string())));
        assert_eq!(settings.org_of(repository, RepoKind::Backend), Some("QWK".to_string()));
        assert_eq!(settings.org_of(repository, RepoKind::Frontend), Some("QWK".to_string()));
        assert_eq!(settings.org_of(repository, RepoKind::Tools), None, "not for tools");
        assert_eq!(settings.chosen_org(repository).map(|choice| choice.org.as_deref()), Some(Some("QWK")), "kept");
        assert_eq!(settings.org_of(repository, RepoKind::Backend), Some("QWK".to_string()), "and back again");
    }

    #[test]
    fn a_choice_wins_none_is_kept_automatic_drops_it() {
        let mut settings = SidebarSettings::default();
        let repository = r"D:\Repos\ISL\ISL-Backend";
        assert_eq!(settings.org_of(repository, RepoKind::Backend), Some("ISL".to_string()), "detected");

        assert!(settings.choose_org(repository, Some(Some("QWK".to_string()))));
        assert_eq!(settings.org_of(repository, RepoKind::Backend), Some("QWK".to_string()), "a choice wins");
        assert!(!settings.choose_org(r"D:\Repos\ISL\ISL-Backend\", Some(Some("QWK".to_string()))), "the same choice");

        assert!(settings.choose_org(repository, Some(None)));
        assert_eq!(settings.org_of(repository, RepoKind::Backend), None, "a deliberate none beats detection");
        assert_eq!(settings.chosen_org(repository).map(|choice| choice.org.clone()), Some(None));
        assert_eq!(settings.orgs.len(), 1, "one choice per repository");
        assert!(!settings.choose_org(repository, Some(None)), "already none");

        assert!(settings.choose_org(repository, None));
        assert!(!settings.choose_org(repository, None), "already automatic");
        assert_eq!(settings.org_of(repository, RepoKind::Backend), Some("ISL".to_string()));
        assert!(settings.orgs.is_empty());
    }

    #[test]
    fn forgetting_drops_the_organisation() {
        let mut settings = SidebarSettings::default();
        settings.choose_org("/r/a", Some(Some("ISL".to_string())));
        settings.choose_org("/r/b", Some(None));
        assert!(settings.forget("/r/a/"));
        assert!(settings.chosen_org("/r/a").is_none());
        assert!(settings.chosen_org("/r/b").is_some());
        assert!(!settings.forget("/r/a"));
    }

    #[test]
    fn tidy_keeps_one_organisation_for_each_listed_repository() {
        let mut settings = SidebarSettings {
            orgs: vec![
                OrgChoice::new("/r/a", Some("ISL".to_string())),
                OrgChoice::new("/r/a/", Some("QWK".to_string())),
                OrgChoice::new("/r/gone", None),
            ],
            folded_orgs: vec![
                OrgFold::new(RepoKind::Backend, Some("ISL".to_string())),
                OrgFold::new(RepoKind::Backend, Some("isl".to_string())),
                OrgFold::new(RepoKind::Backend, None),
            ],
            ..SidebarSettings::default()
        };
        assert!(settings.tidy(&names(&["/r/a"])));
        assert_eq!(settings.orgs, vec![OrgChoice::new("/r/a", Some("ISL".to_string()))]);
        assert_eq!(settings.folded_orgs.len(), 2, "ISL once, and none");
    }

    #[test]
    fn split_folds_toggle() {
        let mut settings = SidebarSettings::default();
        assert!(settings.toggle_org_fold(RepoKind::Backend, Some("ISL")), "folded now");
        assert!(settings.toggle_org_fold(RepoKind::Backend, None));
        assert!(settings.toggle_org_fold(RepoKind::Frontend, Some("ISL")));
        assert_eq!(settings.folded_orgs.len(), 3);
        assert!(!settings.toggle_org_fold(RepoKind::Backend, Some("isl")), "open again, ignoring case");
        assert_eq!(
            settings.folded_orgs,
            vec![OrgFold::new(RepoKind::Backend, None), OrgFold::new(RepoKind::Frontend, Some("ISL".to_string()))]
        );
    }

    #[test]
    fn an_unknown_kind_in_a_split_fold_is_dropped_on_load() {
        let text = r#"{"folded_orgs":[{"kind":"backend","org":"ISL"},{"kind":"quantum","org":"X"},{"kind":"frontend"}],
            "orgs":[{"repository":"/r/a","org":"QWK"},{"repository":"/r/b"}]}"#;
        let settings: SidebarSettings = serde_json::from_str(text).expect("read");
        assert_eq!(
            settings.folded_orgs,
            vec![OrgFold::new(RepoKind::Backend, Some("ISL".to_string())), OrgFold::new(RepoKind::Frontend, None)]
        );
        assert_eq!(settings.orgs, vec![OrgChoice::new("/r/a", Some("QWK".to_string())), OrgChoice::new("/r/b", None)]);
        let again: SidebarSettings = serde_json::from_str(&serde_json::to_string(&settings).expect("write")).expect("back");
        assert_eq!(again, settings);
    }
}
