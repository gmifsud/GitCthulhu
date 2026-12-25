//! The workspace's layering rules, as tests.
//!
//! Who may depend on whom is read from `cargo metadata`, so the rules follow the manifests
//! and nothing has to be kept in step by hand. What a crate may call is a clippy rule in the
//! `clippy.toml` beside that crate.
//!
//! | Rule | Says | Source |
//! |---|---|---|
//! | D1 | the window and its tests reach no adapter and no library an adapter wraps, themselves or through another of our crates | ADR 0001 |
//! | D2 | the domain depends on serde and nothing else | ADR 0002 |
//! | D3 | an adapter knows the domain and no other crate of ours | ports and adapters (no ADR) |
//! | D4 | the test fakes are a dev-dependency only | ADR 0001 |
//! | D5 | only the composition root names the git and config adapters | ADR 0001 |

use std::fmt;

const WINDOW: &str = "gui_app";
const DOMAIN: &str = "core_domain";
const COMPOSITION_ROOT: &str = "app";
const TEST_FAKES: &str = "test_support";
const ADAPTER_SUFFIX: &str = "_adapter";
/// The domain's whole dependency list.
const DOMAIN_MAY_USE: [&str; 1] = ["serde"];
/// Libraries an adapter wraps. The window reaches them through a port.
const WRAPPED_BY_ADAPTERS: [&str; 5] = ["gix", "confy", "redb", "keyring", "ureq"];
/// The adapters the running program is built from.
const WIRED_ADAPTERS: [&str; 2] = ["git_adapter", "config_adapter"];

const ADR_WINDOW: &str = "ADR 0001";
const ADR_REDUCER: &str = "ADR 0002";
/// D3 comes from the hexagonal architecture itself; no ADR states it.
const PORTS_AND_ADAPTERS: &str = "ports and adapters";

/// One workspace member and the packages it declares, by real package name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub normal: Vec<String>,
    pub dev: Vec<String>,
    pub build: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    pub packages: Vec<Package>,
}

/// One broken rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub rule: &'static str,
    /// The ADR the rule comes from, or the principle when no ADR states it.
    pub source: &'static str,
    pub message: String,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({}): {}", self.rule, self.source, self.message)
    }
}

/// From the JSON `cargo metadata --format-version 1 --no-deps` prints.
pub fn parse(metadata_json: &str) -> Workspace {
    let metadata: serde_json::Value = serde_json::from_str(metadata_json).expect("cargo metadata is JSON");
    let packages = metadata["packages"].as_array().expect("cargo metadata lists packages");
    Workspace { packages: packages.iter().map(package_of).collect() }
}

fn package_of(entry: &serde_json::Value) -> Package {
    let mut package = Package {
        name: entry["name"].as_str().expect("a package has a name").to_string(),
        normal: vec![],
        dev: vec![],
        build: vec![],
    };
    for dependency in entry["dependencies"].as_array().into_iter().flatten() {
        // `name` is the package's own name even when the manifest renames it.
        let name = dependency["name"].as_str().expect("a dependency has a name").to_string();
        match dependency["kind"].as_str() {
            Some("dev") => package.dev.push(name),
            Some("build") => package.build.push(name),
            _ => package.normal.push(name),
        }
    }
    package
}

/// The workspace this crate is a member of. Runs cargo (the `CARGO` variable, else `cargo`)
/// in the workspace root.
pub fn load() -> Workspace {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("this crate sits in the workspace root");
    let output = std::process::Command::new(&cargo)
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .current_dir(root)
        .output()
        .unwrap_or_else(|error| panic!("could not run {cargo}: {error}"));
    assert!(output.status.success(), "cargo metadata failed: {}", String::from_utf8_lossy(&output.stderr));
    parse(&String::from_utf8_lossy(&output.stdout))
}

/// Every broken rule; empty when the layering holds.
pub fn check(workspace: &Workspace) -> Vec<Violation> {
    let is_member = |name: &str| workspace.packages.iter().any(|package| package.name == name);
    let is_adapter = |name: &str| name.ends_with(ADAPTER_SUFFIX);
    let mut broken = vec![];

    // D1 follows the window's dependencies through our own crates, so a wrapped library cannot
    // arrive by way of a crate that is not called an adapter. It stops at an adapter: naming
    // one is the fault, and what the adapter wraps is its own business. The window's own
    // dev-dependencies count too: its tests use the fakes and open no repository (ADR 0001 §5).
    let mut seen = vec![WINDOW];
    let mut next = 0;
    while let Some(&via) = seen.get(next) {
        next += 1;
        let Some(package) = workspace.packages.iter().find(|package| package.name == via) else { continue };
        let for_tests = if via == WINDOW { package.dev.as_slice() } else { &[] };
        let reached = package.normal.iter().map(|dependency| (dependency, false)).chain(for_tests.iter().map(|dependency| (dependency, true)));
        for (dependency, by_tests) in reached {
            if is_adapter(dependency) || WRAPPED_BY_ADAPTERS.contains(&dependency.as_str()) {
                let how = if via != WINDOW {
                    format!("{WINDOW} reaches {dependency} through {via}")
                } else if by_tests {
                    format!("{WINDOW}'s tests depend on {dependency}")
                } else {
                    format!("{WINDOW} depends on {dependency}")
                };
                broken.push(Violation {
                    rule: "D1",
                    source: ADR_WINDOW,
                    message: format!("{how}. The window speaks to a port in {DOMAIN}; the {COMPOSITION_ROOT} crate wires the adapter."),
                });
            } else if is_member(dependency) && !seen.contains(&dependency.as_str()) {
                seen.push(dependency);
            }
        }
    }

    for package in workspace.packages.iter().filter(|package| package.name == DOMAIN) {
        if package.normal != DOMAIN_MAY_USE {
            broken.push(Violation {
                rule: "D2",
                source: ADR_REDUCER,
                message: format!(
                    "{DOMAIN} depends on {:?}, and may depend on {DOMAIN_MAY_USE:?} only. The domain is rules and ports; anything else belongs in an adapter.",
                    package.normal
                ),
            });
        }
    }

    for package in workspace.packages.iter().filter(|package| is_adapter(&package.name)) {
        for dependency in &package.normal {
            if is_member(dependency) && dependency != DOMAIN {
                broken.push(Violation {
                    rule: "D3",
                    source: PORTS_AND_ADAPTERS,
                    message: format!(
                        "{} depends on {dependency}. An adapter knows {DOMAIN} and no other crate of this workspace.",
                        package.name
                    ),
                });
            }
        }
    }

    for package in &workspace.packages {
        if package.normal.iter().chain(&package.build).any(|dependency| dependency == TEST_FAKES) {
            broken.push(Violation {
                rule: "D4",
                source: ADR_WINDOW,
                message: format!("{} depends on {TEST_FAKES} outside [dev-dependencies]. The fakes are for tests only.", package.name),
            });
        }
    }

    for package in workspace.packages.iter().filter(|package| package.name != COMPOSITION_ROOT) {
        for dependency in package.normal.iter().filter(|dependency| WIRED_ADAPTERS.contains(&dependency.as_str())) {
            broken.push(Violation {
                rule: "D5",
                source: ADR_WINDOW,
                message: format!(
                    "{} depends on {dependency}. Only the composition root, {COMPOSITION_ROOT}, constructs that adapter.",
                    package.name
                ),
            });
        }
    }

    broken
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(name: &str, normal: &[&str]) -> Package {
        Package {
            name: name.to_string(),
            normal: normal.iter().map(|dependency| dependency.to_string()).collect(),
            dev: vec![],
            build: vec![],
        }
    }

    /// The workspace as it stood on 2026-12-17, normal dependencies only.
    fn sound() -> Workspace {
        Workspace {
            packages: vec![
                package("core_domain", &["serde"]),
                package("git_adapter", &["core_domain", "gix", "serde_json", "windows-sys"]),
                package("gui_app", &["core_domain", "iced", "jiff", "rfd", "serde_json", "syntect", "terminal_widget", "two-face", "windows-sys"]),
                package("terminal_widget", &["alacritty_terminal", "anyhow", "iced", "iced_core", "iced_graphics", "open", "tokio"]),
                package("test_support", &["core_domain"]),
                package("keyring_adapter", &["core_domain", "keyring"]),
                package("ssh_adapter", &["core_domain", "dirs"]),
                package("auth_adapter", &["core_domain"]),
                package("config_adapter", &["confy", "core_domain", "notify", "serde", "serde_json"]),
                package("cache_adapter", &["bincode", "core_domain", "redb"]),
                package("app", &["config_adapter", "core_domain", "git_adapter", "gui_app", "iced", "keyring_adapter", "serde_json", "ureq", "windows-sys"]),
                package("design_sync", &["gui_app"]),
                package("architecture_tests", &["serde_json"]),
            ],
        }
    }

    /// [`sound`] after `change` has had its way with the member called `name`.
    fn with(name: &str, change: impl FnOnce(&mut Package)) -> Workspace {
        let mut workspace = sound();
        let member = workspace.packages.iter_mut().find(|package| package.name == name).expect("a member of that name");
        change(member);
        workspace
    }

    fn rules(workspace: &Workspace) -> Vec<&'static str> {
        check(workspace).iter().map(|violation| violation.rule).collect()
    }

    #[test]
    fn the_sound_workspace_has_no_violations() {
        assert_eq!(check(&sound()), vec![]);
    }

    #[test]
    fn the_window_naming_the_git_adapter_fails_d1() {
        let broken = with("gui_app", |window| window.normal.push("git_adapter".into()));
        assert_eq!(rules(&broken), ["D1", "D5"]);
    }

    #[test]
    fn the_window_naming_gix_fails_d1() {
        let broken = with("gui_app", |window| window.normal.push("gix".into()));
        assert_eq!(rules(&broken), ["D1"]);
    }

    #[test]
    fn a_crate_the_window_uses_naming_gix_fails_d1() {
        let broken = with("terminal_widget", |widget| widget.normal.push("gix".into()));
        assert_eq!(rules(&broken), ["D1"]);
        let violation = check(&broken).remove(0).to_string();
        assert!(violation.contains("gui_app reaches gix through terminal_widget"), "{violation}");
    }

    #[test]
    fn a_crate_the_window_uses_naming_an_adapter_fails_d1() {
        let broken = with("terminal_widget", |widget| widget.normal.push("keyring_adapter".into()));
        assert_eq!(rules(&broken), ["D1"]);
    }

    #[test]
    fn a_wrapper_under_another_name_fails_d1() {
        let mut broken = with("gui_app", |window| window.normal.push("git_backend".into()));
        broken.packages.push(package("git_backend", &["core_domain", "gix"]));
        assert_eq!(rules(&broken), ["D1"]);
    }

    #[test]
    fn an_adapter_is_reported_once_not_for_what_it_wraps() {
        let broken = with("gui_app", |window| window.normal.push("cache_adapter".into()));
        assert_eq!(rules(&broken), ["D1"]);
    }

    #[test]
    fn the_domain_gaining_a_dependency_fails_d2() {
        let broken = with("core_domain", |domain| domain.normal.push("gix".into()));
        // The window uses the domain, so it now reaches gix as well.
        assert_eq!(rules(&broken), ["D1", "D2"]);
        let harmless = with("core_domain", |domain| domain.normal.push("regex".into()));
        assert_eq!(rules(&harmless), ["D2"]);
    }

    #[test]
    fn the_domain_losing_serde_still_fails_d2() {
        let broken = with("core_domain", |domain| domain.normal.clear());
        assert_eq!(rules(&broken), ["D2"]);
    }

    #[test]
    fn an_adapter_naming_another_adapter_fails_d3() {
        let broken = with("git_adapter", |adapter| adapter.normal.push("config_adapter".into()));
        assert_eq!(rules(&broken), ["D3", "D5"]);
    }

    #[test]
    fn an_adapter_naming_the_window_fails_d3() {
        let broken = with("cache_adapter", |adapter| adapter.normal.push("gui_app".into()));
        assert_eq!(rules(&broken), ["D3"]);
    }

    #[test]
    fn test_support_as_a_normal_dependency_fails_d4() {
        let broken = with("app", |root| root.normal.push("test_support".into()));
        assert_eq!(rules(&broken), ["D4"]);
    }

    #[test]
    fn test_support_as_a_build_dependency_fails_d4() {
        let broken = with("app", |root| root.build.push("test_support".into()));
        assert_eq!(rules(&broken), ["D4"]);
    }

    #[test]
    fn the_window_s_tests_naming_the_git_adapter_fail_d1() {
        let broken = with("gui_app", |window| window.dev.push("git_adapter".into()));
        assert_eq!(rules(&broken), ["D1"]);
        let violation = check(&broken).remove(0).to_string();
        assert!(violation.contains("gui_app's tests depend on git_adapter"), "{violation}");
    }

    #[test]
    fn the_window_s_tests_naming_gix_fail_d1() {
        let broken = with("gui_app", |window| window.dev.push("gix".into()));
        assert_eq!(rules(&broken), ["D1"]);
    }

    #[test]
    fn the_window_s_tests_reaching_an_adapter_through_the_fakes_fail_d1() {
        let mut broken = with("gui_app", |window| window.dev.push("test_support".into()));
        let fakes = broken.packages.iter_mut().find(|package| package.name == "test_support").expect("the fakes");
        fakes.normal.push("git_adapter".into());
        assert_eq!(rules(&broken), ["D1", "D5"]);
    }

    #[test]
    fn d3_names_ports_and_adapters_as_its_source() {
        let broken = with("git_adapter", |adapter| adapter.normal.push("cache_adapter".into()));
        let violation = check(&broken).remove(0).to_string();
        assert!(violation.starts_with("D3 (ports and adapters): "), "{violation}");
    }

    #[test]
    fn test_support_as_a_dev_dependency_is_allowed() {
        let allowed = with("gui_app", |window| window.dev.push("test_support".into()));
        assert_eq!(check(&allowed), vec![]);
    }

    #[test]
    fn design_sync_naming_the_git_adapter_fails_d5() {
        let broken = with("design_sync", |tool| tool.normal.push("git_adapter".into()));
        assert_eq!(rules(&broken), ["D5"]);
    }

    #[test]
    fn a_violation_reads_with_its_rule_and_adr() {
        let broken = with("gui_app", |window| window.normal.push("gix".into()));
        let violation = check(&broken).remove(0).to_string();
        assert!(violation.starts_with("D1 (ADR 0001): "), "{violation}");
        assert!(violation.contains("gui_app") && violation.contains("gix"), "{violation}");
        assert!(violation.ends_with("The window speaks to a port in core_domain; the app crate wires the adapter."), "{violation}");
    }

    /// Metadata for one member, `member`, with the dependency entries given.
    fn metadata(dependencies: &str) -> String {
        format!(r#"{{"packages":[{{"name":"member","dependencies":[{dependencies}]}}],"version":1}}"#)
    }

    fn only_member(json: &str) -> Package {
        let mut workspace = parse(json);
        assert_eq!(workspace.packages.len(), 1);
        workspace.packages.remove(0)
    }

    #[test]
    fn kinds_are_sorted_into_normal_dev_and_build() {
        let member = only_member(&metadata(
            r#"{"name":"serde","kind":null},{"name":"tempfile","kind":"dev"},{"name":"winresource","kind":"build"}"#,
        ));
        assert_eq!(member.name, "member");
        assert_eq!(member.normal, ["serde"]);
        assert_eq!(member.dev, ["tempfile"]);
        assert_eq!(member.build, ["winresource"]);
    }

    #[test]
    fn a_target_specific_dependency_counts() {
        let member = only_member(&metadata(r#"{"name":"gix","kind":null,"target":"cfg(windows)"}"#));
        assert_eq!(member.normal, ["gix"]);
    }

    #[test]
    fn an_optional_dependency_counts() {
        let member = only_member(&metadata(r#"{"name":"gix","kind":null,"optional":true}"#));
        assert_eq!(member.normal, ["gix"]);
    }

    #[test]
    fn a_renamed_dependency_is_judged_by_its_package() {
        let member = only_member(&metadata(r#"{"name":"gix","kind":null,"rename":"g"}"#));
        assert_eq!(member.normal, ["gix"]);
    }
}
