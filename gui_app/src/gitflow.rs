//! Git flow on the dock: what its dialog holds and checks. It is asked and run in `ref_admin`.
//! Design: `docs/superpowers/specs/2026-12-25-git-flow-design.md`.

use core_domain::{FlowFinish, FlowKind, FlowSetup};

/// The names a repository that is not set up is offered for its main branch, best first.
const MAIN_NAMES: [&str; 2] = ["main", "master"];

/// The fields of the dialog that are typed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FlowField {
    Main,
    Develop,
    Feature,
    Release,
    Hotfix,
    Tag,
    /// The name of the branch to start, without its prefix.
    Name,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FlowMessage {
    Typed(FlowField, String),
    KindChosen(FlowKind),
    /// The box that deletes the branch once it is finished.
    DeleteToggled(bool),
    Finish,
}

/// What the dialog checks against: the repository as the window last read it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FlowHere {
    /// The local branches.
    pub(crate) branches: Vec<String>,
    pub(crate) tags: Vec<String>,
    pub(crate) current: Option<String>,
    /// There are staged or unstaged changes, or an operation waits.
    pub(crate) dirty: bool,
}

impl FlowHere {
    fn has_branch(&self, name: &str) -> bool {
        self.branches.iter().any(|branch| branch == name)
    }

    fn missing(&self, name: &str) -> Option<String> {
        (!self.has_branch(name)).then(|| format!("There is no branch named {name} here."))
    }
}

/// Starting a branch, and finishing the one that is checked out when it is one of Git flow's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FlowUse {
    pub(crate) setup: FlowSetup,
    pub(crate) kind: FlowKind,
    pub(crate) name: String,
    pub(crate) finish: Option<FlowFinish>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FlowPrompt {
    /// The repository is not set up yet: its names, as far as they are typed.
    SetUp(FlowSetup),
    Use(FlowUse),
}

impl FlowPrompt {
    /// What the dialog opens on, for the setup git has and the repository as it is.
    pub(crate) fn new(setup: Option<FlowSetup>, here: &FlowHere) -> Self {
        match setup {
            None => {
                let known = MAIN_NAMES.into_iter().find(|name| here.has_branch(name)).map(str::to_string);
                let main = known.or_else(|| here.current.clone()).unwrap_or_else(|| MAIN_NAMES[0].to_string());
                Self::SetUp(FlowSetup { main, ..FlowSetup::default() })
            }
            Some(setup) => {
                let finish = here.current.as_deref().and_then(|branch| {
                    let (kind, name) = setup.kind_of(branch)?;
                    // Kept unless the user asks: the least is lost.
                    Some(FlowFinish { kind, branch: branch.to_string(), name: name.to_string(), delete: false })
                });
                Self::Use(FlowUse { setup, kind: FlowKind::Feature, name: String::new(), finish })
            }
        }
    }

    pub(crate) fn type_in(&mut self, field: FlowField, typed: String) {
        match (self, field) {
            (Self::SetUp(setup), FlowField::Main) => setup.main = typed,
            (Self::SetUp(setup), FlowField::Develop) => setup.develop = typed,
            (Self::SetUp(setup), FlowField::Feature) => setup.feature = typed,
            (Self::SetUp(setup), FlowField::Release) => setup.release = typed,
            (Self::SetUp(setup), FlowField::Hotfix) => setup.hotfix = typed,
            (Self::SetUp(setup), FlowField::Tag) => setup.tag = typed,
            (Self::Use(used), FlowField::Name) => used.name = typed,
            _ => {}
        }
    }

    /// Why the main button will not take what is typed.
    pub(crate) fn fault(&self, here: &FlowHere) -> Option<String> {
        let spaced = |text: &str| text.contains(char::is_whitespace);
        match self {
            Self::SetUp(setup) => {
                let (main, develop) = (setup.main.trim(), setup.develop.trim());
                if main.is_empty() || develop.is_empty() {
                    return None;
                }
                if main == develop {
                    return Some("The two branches need different names.".to_string());
                }
                if [&setup.develop, &setup.feature, &setup.release, &setup.hotfix, &setup.tag].into_iter().any(|text| spaced(text)) {
                    return Some("A branch or tag name cannot hold a space.".to_string());
                }
                here.missing(main)
            }
            Self::Use(used) => {
                let name = used.name.trim();
                if name.is_empty() {
                    return None;
                }
                if spaced(name) {
                    return Some("A branch name cannot hold a space.".to_string());
                }
                let branch = used.setup.branch(used.kind, name);
                if here.has_branch(&branch) {
                    return Some(format!("There is already a branch named {branch}."));
                }
                here.missing(used.setup.starts_from(used.kind))
            }
        }
    }

    /// Whether the main button does anything.
    pub(crate) fn ready(&self, here: &FlowHere) -> bool {
        let filled = match self {
            Self::SetUp(setup) => {
                [&setup.main, &setup.develop, &setup.feature, &setup.release, &setup.hotfix].into_iter().all(|text| !text.trim().is_empty())
            }
            Self::Use(used) => !used.name.trim().is_empty(),
        };
        filled && self.fault(here).is_none()
    }

    /// Why Finish cannot run now. `None` also when there is nothing to finish.
    pub(crate) fn finish_fault(&self, here: &FlowHere) -> Option<String> {
        let Self::Use(FlowUse { setup, finish: Some(finish), .. }) = self else {
            return None;
        };
        if here.dirty {
            return Some("Commit or stash your changes first.".to_string());
        }
        let main = finish.kind.is_released().then_some(setup.main.as_str());
        if let Some(missing) = [Some(setup.develop.as_str()), main].into_iter().flatten().find_map(|name| here.missing(name)) {
            return Some(missing);
        }
        finish.tag(setup).filter(|tag| here.tags.contains(tag)).map(|tag| format!("There is already a tag named {tag}."))
    }
}

/// The setup as it is written: names without the blanks round them.
pub(crate) fn trimmed(setup: &FlowSetup) -> FlowSetup {
    let trim = |text: &String| text.trim().to_string();
    FlowSetup {
        main: trim(&setup.main),
        develop: trim(&setup.develop),
        feature: trim(&setup.feature),
        release: trim(&setup.release),
        hotfix: trim(&setup.hotfix),
        tag: trim(&setup.tag),
    }
}

/// What a finished branch leaves the user to know: where it went, and that nothing is pushed.
pub(crate) fn finished_note(setup: &FlowSetup, finish: &FlowFinish) -> String {
    let went = match finish.tag(setup) {
        Some(tag) => format!("merged into {} and {}, and tagged {tag}", setup.main, setup.develop),
        None => format!("merged into {}", setup.develop),
    };
    let branch = &finish.branch;
    let left = if finish.delete { format!("{branch} was deleted here") } else { format!("{branch} is kept") };
    format!("Finished {branch}: {went}. Nothing is pushed yet, and {left}.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here(branches: &[&str], current: Option<&str>) -> FlowHere {
        FlowHere {
            branches: branches.iter().map(|name| name.to_string()).collect(),
            current: current.map(str::to_string),
            ..FlowHere::default()
        }
    }

    fn used(here: &FlowHere) -> FlowUse {
        match FlowPrompt::new(Some(FlowSetup { tag: "v".into(), ..FlowSetup::default() }), here) {
            FlowPrompt::Use(used) => used,
            other => panic!("set up, so not {other:?}"),
        }
    }

    #[test]
    fn a_repository_that_is_not_set_up_is_offered_the_main_branch_it_has() {
        for (branches, current, main) in [
            (vec!["main", "master"], Some("x"), "main"),
            (vec!["master", "x"], Some("x"), "master"),
            (vec!["trunk"], Some("trunk"), "trunk"),
            (vec![], None, "main"),
        ] {
            let prompt = FlowPrompt::new(None, &here(&branches, current));
            assert_eq!(prompt, FlowPrompt::SetUp(FlowSetup { main: main.into(), ..FlowSetup::default() }));
        }
    }

    #[test]
    fn set_up_needs_a_main_branch_that_is_there_and_another_name_for_develop() {
        let here = here(&["main"], Some("main"));
        let mut prompt = FlowPrompt::new(None, &here);
        assert!(prompt.ready(&here));
        prompt.type_in(FlowField::Develop, "main".into());
        assert_eq!(prompt.fault(&here).as_deref(), Some("The two branches need different names."));
        prompt.type_in(FlowField::Develop, "develop".into());
        prompt.type_in(FlowField::Main, "trunk".into());
        assert_eq!(prompt.fault(&here).as_deref(), Some("There is no branch named trunk here."));
        prompt.type_in(FlowField::Main, "main".into());
        prompt.type_in(FlowField::Feature, " ".into());
        assert!(!prompt.ready(&here), "a prefix is needed");
        prompt.type_in(FlowField::Feature, "my feature/".into());
        assert_eq!(prompt.fault(&here).as_deref(), Some("A branch or tag name cannot hold a space."));
        prompt.type_in(FlowField::Feature, "feat/".into());
        prompt.type_in(FlowField::Tag, String::new());
        assert!(prompt.ready(&here), "no tag prefix is fine");
    }

    #[test]
    fn start_needs_a_free_name_and_the_branch_it_starts_from() {
        let here = here(&["main", "develop", "feature/login"], Some("develop"));
        let mut prompt = FlowPrompt::Use(used(&here));
        assert!(!prompt.ready(&here) && prompt.fault(&here).is_none(), "nothing typed yet");
        prompt.type_in(FlowField::Name, "login".into());
        assert_eq!(prompt.fault(&here).as_deref(), Some("There is already a branch named feature/login."));
        prompt.type_in(FlowField::Name, "sign up".into());
        assert_eq!(prompt.fault(&here).as_deref(), Some("A branch name cannot hold a space."));
        prompt.type_in(FlowField::Name, " signup ".into());
        assert!(prompt.ready(&here));
        let gone = self::here(&["main"], Some("main"));
        assert_eq!(prompt.fault(&gone).as_deref(), Some("There is no branch named develop here."));
    }

    #[test]
    fn finish_is_offered_on_a_git_flow_branch_and_keeps_it_unless_asked() {
        assert_eq!(used(&here(&["main", "develop"], Some("develop"))).finish, None);
        let on_release = here(&["main", "develop", "release/1.2"], Some("release/1.2"));
        let used = used(&on_release);
        let finish = used.finish.clone().expect("a release");
        assert_eq!((finish.kind, finish.name.as_str(), finish.delete), (FlowKind::Release, "1.2", false));
        let prompt = FlowPrompt::Use(used);
        assert_eq!(prompt.finish_fault(&on_release), None);
        let dirty = FlowHere { dirty: true, ..on_release.clone() };
        assert_eq!(prompt.finish_fault(&dirty).as_deref(), Some("Commit or stash your changes first."));
        let tagged = FlowHere { tags: vec!["v1.2".into()], ..on_release.clone() };
        assert_eq!(prompt.finish_fault(&tagged).as_deref(), Some("There is already a tag named v1.2."));
        let no_main = here(&["develop", "release/1.2"], Some("release/1.2"));
        assert_eq!(prompt.finish_fault(&no_main).as_deref(), Some("There is no branch named main here."));
    }

    #[test]
    fn the_note_says_where_it_went_and_what_became_of_the_branch() {
        let setup = FlowSetup { tag: "v".into(), ..FlowSetup::default() };
        let release = FlowFinish { kind: FlowKind::Release, branch: "release/1.2".into(), name: "1.2".into(), delete: true };
        assert_eq!(
            finished_note(&setup, &release),
            "Finished release/1.2: merged into main and develop, and tagged v1.2. Nothing is pushed yet, and release/1.2 was deleted here."
        );
        let feature = FlowFinish { kind: FlowKind::Feature, branch: "feature/x".into(), name: "x".into(), delete: false };
        assert_eq!(finished_note(&setup, &feature), "Finished feature/x: merged into develop. Nothing is pushed yet, and feature/x is kept.");
    }
}
