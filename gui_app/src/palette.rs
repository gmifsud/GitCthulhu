//! Quick-open palette (Ctrl+P) and the history search predicate.
//!
//! Pure: builds an index from what a session already loaded and ranks it against a
//! query. No adapter calls, so ranking is deterministic and tested without a window.

use crate::actions::{availability, ActionContext, ActionId, ACTIONS};
use crate::appearance::{Catalogue, FontRole};
use crate::compare::{self, CompareSide};
use crate::sidebar::Place;
use core_domain::{
    Branch, Commit, FileDisposition, OrgChoice, RepoKind, RepoStatus, Stash, Tag, WorkingSet,
    WorkingSetItem, Worktree, MAX_ORG_NAME,
};

/// Most rows the palette draws. Ranking still considers every item.
pub(crate) const PALETTE_LIMIT: usize = 60;

/// What a palette row names. Order is the tie-break order between kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum PaletteKind {
    /// The font a setting has until the user chooses one.
    DefaultFont,
    /// A font to put before the others, because its columns line up.
    MonoFont,
    Font,
    /// A Compare side that is no ref: the working tree, HEAD, a conflict stage.
    Side,
    Branch,
    Remote,
    Worktree,
    Tag,
    Stash,
    File,
    Commit,
    Repository,
    /// A workspace to file a row under.
    WorkingSet,
    /// A kind to give a repository.
    Kind,
    /// An organisation to give a repository.
    Organisation,
    Command,
}

impl PaletteKind {
    pub(crate) fn badge(self) -> &'static str {
        match self {
            Self::DefaultFont => "default",
            Self::MonoFont => "mono",
            Self::Font => "font",
            Self::Side => "side",
            Self::Branch => "branch",
            Self::Remote => "remote",
            Self::Worktree => "worktree",
            Self::Tag => "tag",
            Self::Stash => "stash",
            Self::File => "file",
            Self::Commit => "commit",
            Self::Repository => "repo",
            Self::WorkingSet => "workspace",
            Self::Kind => "kind",
            Self::Organisation => "org",
            Self::Command => "command",
        }
    }
}

/// What activating a row does. The window maps each to one existing message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PaletteTarget {
    Branch {
        name: String,
        current: bool,
    },
    Remote {
        name: String,
    },
    Worktree {
        path: String,
    },
    Tag {
        name: String,
        commit_id: String,
    },
    Stash(core_domain::Stash),
    File {
        path: String,
        place: FileDisposition,
    },
    Commit {
        id: String,
    },
    Repository {
        path: String,
    },
    Command(ActionId),
    /// Put this on the left or right of the open Compare.
    CompareSide {
        left: bool,
        side: CompareSide,
    },
    /// Compare this changed file.
    ComparePath {
        path: String,
    },
    /// Draw this part of the window in this font. An empty name is the part's default.
    Font {
        role: FontRole,
        name: String,
    },
    /// Put this row at the end of workspace `set`.
    AddItem {
        set: u32,
        item: WorkingSetItem,
    },
    /// Ask for a folder, open it, and add the repository to workspace `set`.
    OtherFolder {
        set: u32,
    },
    /// File `item` under workspace `set`, or under a new one when `None`.
    FileIn {
        set: Option<u32>,
        item: WorkingSetItem,
    },
    /// Switch to a workspace, or to All with `None`.
    PickSet(Option<u32>),
    /// Give `repository` this kind, or let its names decide again with `None` (Automatic).
    KindIs { repository: String, kind: Option<RepoKind> },
    /// Give `repository` this organisation: `None` is Automatic, `Some(None)` a deliberate "None".
    OrganisationIs { repository: String, choice: Option<Option<String>> },
    /// Put this in the New worktree dialog.
    WorktreeRepository(String),
    WorktreeBranch(core_domain::WorktreeBranch),
    WorktreeStart(String),
}

/// What the palette is open for: going somewhere (Ctrl+P), or picking for the Compare window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum PalettePurpose {
    #[default]
    Go,
    /// A side of the compare: the working tree, HEAD, a stage, a branch, tag or loaded commit.
    CompareSide { left: bool },
    /// A changed file to compare.
    CompareFile,
    /// An installed font for one part of the window.
    Font(FontRole),
    /// A repository or a worktree to add to the workspace with this identifier.
    AddToSet(u32),
    /// The workspace to file a row under. The row is `PaletteState::filing`.
    FileInSet,
    /// The kind to give a repository. The repository is `PaletteState::kind_of`.
    Kind,
    /// The organisation to give a repository. The repository is `PaletteState::kind_of`, as for the kind.
    Organisation,
    /// The repository, the branch and a new branch's start, for the New worktree dialog.
    WorktreeRepository,
    WorktreeBranch,
    WorktreeStart,
}

impl PalettePurpose {
    pub(crate) fn placeholder(self) -> &'static str {
        match self {
            Self::Go => "Go to branch, tag, stash, worktree, file, commit, repository… or > for commands",
            Self::CompareSide { left: true } => "Compare from: working tree, HEAD, branch, tag or commit",
            Self::CompareSide { left: false } => "Compare with: working tree, HEAD, branch, tag or commit",
            Self::CompareFile => "Compare which changed file?",
            Self::Font(FontRole::Ui) => "Find an installed font for menus, lists and messages",
            Self::Font(FontRole::Text) => "Find an installed font for hashes, paths and branch names",
            Self::Font(FontRole::Code) => "Find an installed font for diffs",
            Self::Font(FontRole::Graph) => "Find an installed font for the commit graph",
            Self::Font(FontRole::Terminal) => "Find an installed font for the terminal",
            Self::AddToSet(_) => "Add a repository or a worktree",
            Self::FileInSet => "Add to which workspace?",
            Self::Kind => "Which kind is it?",
            Self::Organisation => "Which organisation is it? Type a new name to add it",
            Self::WorktreeRepository => "A worktree of which repository?",
            Self::WorktreeBranch => "Find a branch, or type a new branch's name",
            Self::WorktreeStart => "Start the new branch from",
        }
    }

    /// The scope prefixes that mean something here.
    pub(crate) fn hint(self) -> &'static str {
        match self {
            Self::Go => SCOPE_HINT,
            Self::CompareSide { .. } => "b: branches · t: tags · c: commits",
            Self::CompareFile => "type any part of a path",
            Self::Font(FontRole::Ui | FontRole::Graph) => "",
            Self::Font(_) => "mono: columns line up",
            Self::AddToSet(_) => "r: repositories \u{b7} w: worktrees",
            Self::Organisation => "type a new name to add it",
            Self::WorktreeBranch => "b: branches \u{b7} type a new name to make a branch",
            Self::FileInSet | Self::Kind | Self::WorktreeRepository | Self::WorktreeStart => "",
        }
    }

    /// Whether this palette picks for the New worktree dialog, and so is drawn over it.
    pub(crate) fn for_worktree(self) -> bool {
        matches!(self, Self::WorktreeRepository | Self::WorktreeBranch | Self::WorktreeStart)
    }

    /// Whether this palette picks for the Compare window, and so closes with it.
    pub(crate) fn for_compare(self) -> bool {
        matches!(self, Self::CompareSide { .. } | Self::CompareFile)
    }
}

/// What the kind and organisation lists ask, naming the repository `name` they ask about; `None`
/// for the other lists. The organisation list shows only names already in use, so it says a new
/// one can be typed; the kinds are a fixed list.
pub(crate) fn asking_for(purpose: PalettePurpose, name: &str) -> Option<String> {
    match purpose {
        PalettePurpose::Kind => Some(format!("Which kind is {name}?")),
        PalettePurpose::Organisation => Some(format!("Which organisation is {name}? Type a new name to add it")),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PaletteItem {
    pub kind: PaletteKind,
    /// Matched first and drawn bold.
    pub label: String,
    /// Matched as a fallback (hash, author, path) and drawn muted.
    pub detail: String,
    pub target: PaletteTarget,
}

/// Scope prefixes. `b:` local and remote branches, `r:` recent repositories, and so on.
const SCOPES: [(&str, &[PaletteKind]); 8] = [
    ("b:", &[PaletteKind::Branch, PaletteKind::Remote]),
    ("t:", &[PaletteKind::Tag]),
    ("s:", &[PaletteKind::Stash]),
    ("w:", &[PaletteKind::Worktree]),
    ("c:", &[PaletteKind::Commit]),
    ("f:", &[PaletteKind::File]),
    ("r:", &[PaletteKind::Repository]),
    (COMMAND_SCOPE, &[PaletteKind::Command]),
];

/// Footer hint listing the scope prefixes.
pub(crate) const SCOPE_HINT: &str =
    "b: branches · t: tags · s: stashes · w: worktrees · c: commits · f: files · r: repositories · >: commands";

/// Prefix that opens the palette on the recent-repository list.
pub(crate) const REPOSITORY_SCOPE: &str = "r:";

/// Prefix that lists the catalogue actions instead of repository things.
pub(crate) const COMMAND_SCOPE: &str = ">";

/// Everything a session has loaded, plus the recent repositories.
pub(crate) struct PaletteSource<'a> {
    pub branches: &'a [Branch],
    pub tags: &'a [Tag],
    pub stashes: &'a [Stash],
    pub worktrees: &'a [Worktree],
    pub commits: &'a [Commit],
    pub status: Option<&'a RepoStatus>,
    pub recent_repositories: &'a [String],
    /// Path of the session on screen; left out of the repository list.
    pub current_path: &'a str,
    /// `Some` lists the catalogue actions (the `>` scope), each judged against this context.
    pub commands: Option<&'a ActionContext>,
    /// The keys of each action as the user has them, shown beside its command.
    pub keys: &'a crate::actions::KeyMap,
    /// The workspaces, in order: with `commands`, one "Switch to workspace" command for each and one
    /// for All.
    pub sets: &'a [WorkingSet],
    /// The names he gave repositories: a repository is listed by his name for it.
    pub names: &'a [core_domain::RepositoryName],
    /// Unversioned Files are listed only while the changes list shows them.
    pub show_untracked: bool,
}

pub(crate) fn palette_items(source: &PaletteSource<'_>) -> Vec<PaletteItem> {
    let mut items = Vec::new();
    for branch in source.branches {
        let short_tip: String = branch.tip.chars().take(8).collect();
        if branch.is_remote {
            items.push(PaletteItem {
                kind: PaletteKind::Remote,
                label: branch.name.clone(),
                detail: short_tip,
                target: PaletteTarget::Remote {
                    name: branch.name.clone(),
                },
            });
        } else {
            items.push(PaletteItem {
                kind: PaletteKind::Branch,
                label: branch.name.clone(),
                detail: if branch.is_head {
                    format!("current · {short_tip}")
                } else {
                    short_tip
                },
                target: PaletteTarget::Branch {
                    name: branch.name.clone(),
                    current: branch.is_head,
                },
            });
        }
    }
    for worktree in source.worktrees {
        items.push(PaletteItem {
            kind: PaletteKind::Worktree,
            label: if worktree.branch.is_empty() {
                crate::session::shown_path(&worktree.path)
            } else {
                worktree.branch.clone()
            },
            detail: crate::session::shown_path(&worktree.path),
            target: PaletteTarget::Worktree {
                path: worktree.path.clone(),
            },
        });
    }
    for tag in source.tags {
        items.push(PaletteItem {
            kind: PaletteKind::Tag,
            label: tag.name.clone(),
            detail: tag.commit_id.chars().take(8).collect(),
            target: PaletteTarget::Tag {
                name: tag.name.clone(),
                commit_id: tag.commit_id.clone(),
            },
        });
    }
    for stash in source.stashes {
        items.push(PaletteItem {
            kind: PaletteKind::Stash,
            label: stash.message.clone(),
            detail: format!("stash@{{{}}}", stash.index),
            target: PaletteTarget::Stash(stash.clone()),
        });
    }
    if let Some(status) = source.status {
        let places = [
            (&status.staged_files, FileDisposition::Staged, "staged"),
            (
                &status.unstaged_files,
                FileDisposition::Unstaged,
                "unstaged",
            ),
            (
                &status.untracked_files,
                FileDisposition::Untracked,
                "untracked",
            ),
        ];
        for (paths, place, word) in places {
            if place == FileDisposition::Untracked && !source.show_untracked {
                continue;
            }
            for path in paths {
                items.push(PaletteItem {
                    kind: PaletteKind::File,
                    label: path.clone(),
                    detail: word.to_string(),
                    target: PaletteTarget::File {
                        path: path.clone(),
                        place,
                    },
                });
            }
        }
    }
    for commit in source.commits {
        let subject = commit
            .message
            .lines()
            .next()
            .unwrap_or_default()
            .to_string();
        let short: String = commit.id.chars().take(8).collect();
        items.push(PaletteItem {
            kind: PaletteKind::Commit,
            label: subject,
            detail: format!("{short} · {}", commit.author),
            target: PaletteTarget::Commit {
                id: commit.id.clone(),
            },
        });
    }
    for path in source.recent_repositories {
        if core_domain::same_repository_path(path, source.current_path) {
            continue;
        }
        items.push(PaletteItem {
            kind: PaletteKind::Repository,
            label: source
                .names
                .iter()
                .find(|named| core_domain::same_repository_path(&named.repository, path))
                .map_or_else(|| repository_name(path), |named| named.name.as_str())
                .to_string(),
            detail: crate::session::shown_path(path),
            target: PaletteTarget::Repository { path: path.clone() },
        });
    }
    if source.commands.is_some() && !source.sets.is_empty() {
        let switch = |label: String, target| PaletteItem {
            kind: PaletteKind::Command,
            label: format!("Switch to workspace: {label}"),
            detail: String::new(),
            target: PaletteTarget::PickSet(target),
        };
        items.push(switch("All".to_string(), None));
        items.extend(source.sets.iter().map(|set| switch(set.name.clone(), Some(set.id))));
    }
    if let Some(context) = source.commands {
        for spec in ACTIONS {
            let chord = source.keys.chord_of(spec.id).map(|chord| chord.label());
            let detail = match (chord, availability(spec.id, context)) {
                (Some(chord), Err(reason)) => format!("{chord} · {reason}"),
                (Some(chord), Ok(())) => chord,
                (None, Err(reason)) => reason.to_string(),
                (None, Ok(())) => String::new(),
            };
            items.push(PaletteItem {
                kind: PaletteKind::Command,
                label: spec.label.to_string(),
                detail,
                target: PaletteTarget::Command(spec.id),
            });
        }
    }
    items
}

/// What the Compare window's side picker lists: the working tree, HEAD and (for a conflicted
/// file) the three stages, then local branches, remote branches, tags and the loaded commits.
/// A branch named like one of the first few is not listed twice.
pub(crate) fn compare_side_items(
    left: bool,
    branches: &[Branch],
    tags: &[Tag],
    commits: &[Commit],
    conflicted: bool,
    rebase: Option<&core_domain::RebaseSides>,
) -> Vec<PaletteItem> {
    let pick = |side: CompareSide| PaletteTarget::CompareSide { left, side };
    let mut specials = vec![
        (CompareSide::WorkingTree, "the file on disk"),
        (CompareSide::Revision(compare::HEAD.to_string()), "the current commit"),
    ];
    if conflicted {
        specials.push((CompareSide::Revision(compare::STAGE_YOURS.to_string()), compare::STAGE_YOURS));
        specials.push((CompareSide::Revision(compare::STAGE_THEIRS.to_string()), compare::STAGE_THEIRS));
        specials.push((CompareSide::Revision(compare::STAGE_BASE.to_string()), compare::STAGE_BASE));
    }
    let mut items: Vec<PaletteItem> = specials
        .into_iter()
        .map(|(side, detail)| PaletteItem {
            kind: PaletteKind::Side,
            label: side.title(rebase),
            detail: detail.to_string(),
            target: pick(side),
        })
        .collect();
    let locals = branches.iter().filter(|branch| !branch.is_remote);
    let remotes = branches.iter().filter(|branch| branch.is_remote);
    for branch in locals.chain(remotes) {
        let side = CompareSide::Revision(branch.name.clone());
        if items.iter().any(|item| item.target == pick(side.clone())) {
            continue;
        }
        items.push(PaletteItem {
            kind: if branch.is_remote { PaletteKind::Remote } else { PaletteKind::Branch },
            label: branch.name.clone(),
            detail: branch.tip.chars().take(8).collect(),
            target: pick(side),
        });
    }
    for tag in tags {
        items.push(PaletteItem {
            kind: PaletteKind::Tag,
            label: tag.name.clone(),
            detail: tag.commit_id.chars().take(8).collect(),
            target: pick(CompareSide::Revision(tag.name.clone())),
        });
    }
    for commit in commits {
        let short: String = commit.id.chars().take(8).collect();
        items.push(PaletteItem {
            kind: PaletteKind::Commit,
            label: commit.message.lines().next().unwrap_or_default().to_string(),
            detail: format!("{short} · {}", commit.author),
            target: pick(CompareSide::Revision(commit.id.clone())),
        });
    }
    items
}

/// A remote branch a local branch can track: not `<remote>/HEAD`, which only points at one.
pub(crate) fn is_upstream_candidate(branch: &Branch) -> bool {
    branch.is_remote && !branch.name.ends_with("/HEAD")
}

/// What a font setting's lookup lists: its default, then every installed font by name. For text
/// and the terminal the monospaced ones come first. `chosen` is marked as the current one.
pub(crate) fn font_items(catalogue: &Catalogue, role: FontRole, chosen: &str) -> Vec<PaletteItem> {
    let item = |kind, label: &str, name: &str| PaletteItem {
        kind,
        label: label.to_string(),
        detail: if name.eq_ignore_ascii_case(chosen) { "current".to_string() } else { String::new() },
        target: PaletteTarget::Font { role, name: name.to_string() },
    };
    let default = item(PaletteKind::DefaultFont, role.default_label(), role.default_name());
    let installed = catalogue.fonts().iter().map(|font| {
        let first = font.monospaced && !matches!(role, FontRole::Ui | FontRole::Graph);
        item(if first { PaletteKind::MonoFont } else { PaletteKind::Font }, font.name, font.name)
    });
    std::iter::once(default).chain(installed).collect()
}

/// [`rank_all`] for fonts: a name that has what was typed as it stands comes before one that only
/// has its letters in order, so "casc" finds Cascadia before CaskaydiaCove.
pub(crate) fn rank_fonts(items: &[PaletteItem], query: &str) -> Vec<usize> {
    let typed = query.trim().to_lowercase();
    let mut ranked = rank_all(items, query);
    ranked.sort_by_key(|&index| !items[index].label.to_lowercase().contains(&typed));
    ranked
}

/// What the Compare window's file picker lists: the changed files, conflicts first.
pub(crate) fn compare_file_items(status: Option<&RepoStatus>) -> Vec<PaletteItem> {
    let Some(found) = status else {
        return Vec::new();
    };
    compare::changed_paths(status)
        .into_iter()
        .map(|path| {
            let word = if found.conflicted_files.contains(&path) {
                "conflicted"
            } else if found.staged_files.contains(&path) || found.unstaged_files.contains(&path) {
                "changed"
            } else {
                "untracked"
            };
            PaletteItem {
                kind: PaletteKind::File,
                label: path.clone(),
                detail: word.to_string(),
                target: PaletteTarget::ComparePath { path },
            }
        })
        .collect()
}

/// The label of the last entry of the Add window.
pub(crate) const OTHER_FOLDER: &str = "Open another folder\u{2026}";

/// The label of the last entry of the window that files a row under a workspace.
pub(crate) const NEW_WORKSPACE: &str = "New workspace\u{2026}";

/// What the Add window lists for workspace `set`: the places not already in it, then "Open another
/// folder\u{2026}". `have` is the workspace's own rows. A repository is called by his name for it in
/// `names`, else by its folder's; a worktree by its folder's.
pub(crate) fn add_items(set: u32, places: &[Place], have: Option<&WorkingSet>, names: &core_domain::SidebarSettings) -> Vec<PaletteItem> {
    let mut items: Vec<PaletteItem> = places
        .iter()
        .filter(|place| have.is_none_or(|have| have.item(place.item.folder()).is_none()))
        .map(|place| {
            // Under his name a repository's own row says its whole folder; any other row says whose it is.
            let own_named = place.item.worktree.is_none() && names.chosen_name(&place.item.repository).is_some();
            let folder = crate::session::shown_path(&place.item.repository);
            let repository = if own_named { folder.as_str() } else { names.name_of(&place.item.repository) };
            PaletteItem {
                kind: if place.item.worktree.is_some() { PaletteKind::Worktree } else { PaletteKind::Repository },
                label: names.name_of(place.item.folder()).to_string(),
                detail: if place.branch.is_empty() {
                    repository.to_string()
                } else {
                    format!("{repository} \u{b7} {}", place.branch)
                },
                target: PaletteTarget::AddItem { set, item: place.item.clone() },
            }
        })
        .collect();
    items.push(PaletteItem {
        kind: PaletteKind::Command,
        label: OTHER_FOLDER.to_string(),
        detail: String::new(),
        target: PaletteTarget::OtherFolder { set },
    });
    items
}

/// What the window that files `item` lists: the workspaces without it, then "New workspace\u{2026}".
pub(crate) fn file_items(item: &WorkingSetItem, sets: &[WorkingSet]) -> Vec<PaletteItem> {
    let mut items: Vec<PaletteItem> = sets
        .iter()
        .filter(|set| set.item(item.folder()).is_none())
        .map(|set| PaletteItem {
            kind: PaletteKind::WorkingSet,
            label: set.name.clone(),
            detail: match set.items.len() {
                0 => "empty".to_string(),
                1 => "1 row".to_string(),
                rows => format!("{rows} rows"),
            },
            target: PaletteTarget::FileIn { set: Some(set.id), item: item.clone() },
        })
        .collect();
    items.push(PaletteItem {
        kind: PaletteKind::WorkingSet,
        label: NEW_WORKSPACE.to_string(),
        detail: String::new(),
        target: PaletteTarget::FileIn { set: None, item: item.clone() },
    });
    items
}

/// What the window that gives `repository` a kind lists: "Automatic (the kind its names give)", then
/// the ten kinds in order. The one in force is marked "current": his choice, else Automatic.
pub(crate) fn kind_items(repository: &str, classified: RepoKind, chosen: Option<RepoKind>) -> Vec<PaletteItem> {
    let row = |label: String, kind: Option<RepoKind>| PaletteItem {
        kind: PaletteKind::Kind,
        label,
        detail: if chosen == kind { "current".to_string() } else { String::new() },
        target: PaletteTarget::KindIs { repository: repository.to_string(), kind },
    };
    std::iter::once(row(format!("Automatic ({})", classified.label()), None))
        .chain(RepoKind::ALL.into_iter().map(|kind| row(kind.label().to_string(), Some(kind))))
        .collect()
}

/// The label of the row that offers the name he typed, ahead of its name.
const NEW_ORGANISATION: &str = "New: ";

/// What the window that gives `repository` an organisation lists: "Automatic (the name its folder
/// gives)" when one is detected, then every organisation already in use, then "None", then "New:
/// ‹typed›" when what he typed is none of those. The one in force is marked "current": his choice,
/// else Automatic.
pub(crate) fn organisation_items(
    repository: &str,
    detected: Option<&str>,
    known: &[String],
    chosen: Option<&OrgChoice>,
    typed: &str,
) -> Vec<PaletteItem> {
    let row = |label: String, choice: Option<Option<String>>| {
        let current = match (&choice, chosen) {
            (None, None) => true,
            (Some(None), Some(chosen)) => chosen.org.is_none(),
            (Some(Some(name)), Some(chosen)) => {
                chosen.org.as_ref().is_some_and(|org| org.to_lowercase() == name.to_lowercase())
            }
            _ => false,
        };
        PaletteItem {
            kind: PaletteKind::Organisation,
            label,
            detail: if current { "current".to_string() } else { String::new() },
            target: PaletteTarget::OrganisationIs { repository: repository.to_string(), choice },
        }
    };
    let mut items: Vec<PaletteItem> = detected
        .map(|name| row(format!("Automatic ({name})"), None))
        .into_iter()
        .chain(known.iter().map(|name| row(name.clone(), Some(Some(name.clone())))))
        .chain(std::iter::once(row("None".to_string(), Some(None))))
        .collect();
    let new: String = typed.trim().chars().take(MAX_ORG_NAME).collect::<String>().trim_end().to_string();
    let listed = |label: &str| items.iter().any(|item| item.label.to_lowercase() == label.to_lowercase());
    if !new.is_empty() && !listed(&new) {
        items.push(row(format!("{NEW_ORGANISATION}{new}"), Some(Some(new))));
    }
    items
}

/// [`rank`] for the organisation list: the "New: …" row, when there is one, comes last whatever is
/// typed, as the way out of the others.
pub(crate) fn rank_organisations(items: &[PaletteItem], query: &str) -> Vec<usize> {
    if items.last().is_some_and(|item| item.label.starts_with(NEW_ORGANISATION)) {
        rank_with_last(items, query)
    } else {
        rank_all(items, query)
    }
}

/// Last path segment, or the whole path when it has none.
pub(crate) fn repository_name(path: &str) -> &str {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(path)
}

/// Split a leading scope prefix off `query`.
fn scoped(query: &str) -> (Option<&'static [PaletteKind]>, &str) {
    let trimmed = query.trim_start();
    for (prefix, kinds) in SCOPES {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return (Some(kinds), rest.trim());
        }
    }
    (None, trimmed.trim())
}

/// Indices into `items`, best match first, at most [`PALETTE_LIMIT`].
///
/// Ties break on kind order, then original position, so the result is stable.
pub(crate) fn rank(items: &[PaletteItem], query: &str) -> Vec<usize> {
    let mut ranked = rank_all(items, query);
    ranked.truncate(PALETTE_LIMIT);
    ranked
}

/// [`rank`] for a list whose last entry is the way out of it ("Open another folder\u{2026}"): that entry
/// comes last whatever is typed, even when nothing else matches, and the others keep their order
/// among equals rather than going by kind.
pub(crate) fn rank_with_last(items: &[PaletteItem], query: &str) -> Vec<usize> {
    let Some(last) = items.len().checked_sub(1) else {
        return Vec::new();
    };
    let mut ranked = rank_ordered(&items[..last], query, false);
    ranked.truncate(PALETTE_LIMIT - 1);
    ranked.push(last);
    ranked
}

/// [`rank`] with no limit, for a list that is there to be looked through, such as the fonts.
pub(crate) fn rank_all(items: &[PaletteItem], query: &str) -> Vec<usize> {
    rank_ordered(items, query, true)
}

/// Indices into `items`, best match first. Ties go by kind first when `by_kind`, then by position.
fn rank_ordered(items: &[PaletteItem], query: &str, by_kind: bool) -> Vec<usize> {
    let (kinds, needle) = scoped(query);
    let mut scored: Vec<(i64, PaletteKind, usize)> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| kinds.is_none_or(|kinds| kinds.contains(&item.kind)))
        .filter_map(|(index, item)| {
            if needle.is_empty() {
                return Some((0, item.kind, index));
            }
            let label = fuzzy_score(&item.label, needle).map(|score| score * 2);
            let detail = fuzzy_score(&item.detail, needle);
            label.max(detail).map(|score| (score, item.kind, index))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| if by_kind { a.1.cmp(&b.1) } else { std::cmp::Ordering::Equal }).then(a.2.cmp(&b.2)));
    scored.into_iter().map(|(_, _, index)| index).collect()
}

/// Case-insensitive subsequence score, or `None` when `needle` is not a subsequence.
/// Rewards consecutive runs, word starts (after `/ - _ . space` or a lower→upper step),
/// and an early start. Every position of the first character is tried, so `ext` finds
/// the `Ext` in `feature/…-ExternalServices` rather than stopping at `featur(e)`.
/// O(n·m) for haystack length n and needle length m.
pub(crate) fn fuzzy_score(haystack: &str, needle: &str) -> Option<i64> {
    // Paths are shown with backslashes on Windows and typed with either separator.
    let plain = |c: char| if c == '\\' { '/' } else { c };
    let original: Vec<char> = haystack.chars().map(plain).collect();
    let hay: Vec<char> = original.iter().copied().flat_map(char::to_lowercase).collect();
    // Lower-casing can change length (rare non-ASCII); then camel-case starts are skipped.
    let camel = original.len() == hay.len();
    let wanted: Vec<char> = needle
        .chars()
        .map(plain)
        .flat_map(char::to_lowercase)
        .filter(|c| !c.is_whitespace())
        .collect();
    let first = *wanted.first()?;
    (0..hay.len())
        .filter(|&start| hay[start] == first)
        .filter_map(|start| score_from(&hay, &original, camel, &wanted, start))
        .max()
}

fn is_word_start(hay: &[char], original: &[char], camel: bool, at: usize) -> bool {
    at == 0
        || matches!(hay[at - 1], '/' | '-' | '_' | '.' | ' ' | '\\')
        || (camel && original[at].is_uppercase() && original[at - 1].is_lowercase())
}

/// Greedy match of `wanted` starting with its first character at `start`.
fn score_from(
    hay: &[char],
    original: &[char],
    camel: bool,
    wanted: &[char],
    start: usize,
) -> Option<i64> {
    let mut score = 0i64;
    let mut cursor = start;
    let mut previous: Option<usize> = None;
    let mut first: Option<usize> = None;
    for &wanted in wanted {
        let found = (cursor..hay.len()).find(|&at| hay[at] == wanted)?;
        score += 1;
        if previous.is_some_and(|before| before + 1 == found) {
            score += 5;
        }
        if is_word_start(hay, original, camel, found) {
            score += 8;
        }
        first.get_or_insert(found);
        previous = Some(found);
        cursor = found + 1;
    }
    let lead = first.unwrap_or(0).min(20) as i64;
    Some(score * 4 - lead)
}

/// History search: a commit matches when every whitespace-separated term appears
/// (case-insensitive) in its message, author, id prefix, or one of its ref names.
pub(crate) fn commit_matches(commit: &Commit, ref_names: &[&str], query: &str) -> bool {
    let message = commit.message.to_lowercase();
    let author = commit.author.to_lowercase();
    let id = commit.id.to_lowercase();
    query.split_whitespace().all(|term| {
        let term = term.to_lowercase();
        message.contains(&term)
            || author.contains(&term)
            || id.starts_with(&term)
            || ref_names
                .iter()
                .any(|name| name.to_lowercase().contains(&term))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_add_list_calls_a_repository_by_his_name_for_it() {
        use core_domain::WorkingSetItem;
        let mut names = core_domain::SidebarSettings::default();
        names.name_repository("/r/rea", "amp-rea");
        let places = [
            Place { item: WorkingSetItem::new("/r/rea", "/r/rea"), branch: "main".into() },
            Place { item: WorkingSetItem::new("/r/rea", "/r/wt/spike"), branch: String::new() },
            Place { item: WorkingSetItem::new("/r/other", "/r/other"), branch: String::new() },
        ];
        let items = add_items(1, &places, None, &names);
        let seen: Vec<(&str, &str)> = items.iter().take(3).map(|item| (item.label.as_str(), item.detail.as_str())).collect();
        let folder = format!("{} \u{b7} main", crate::session::shown_path("/r/rea"));
        assert_eq!(seen, [("amp-rea", folder.as_str()), ("spike", "amp-rea"), ("other", "other")], "the folder is beside his name");
    }

    fn branch(name: &str, remote: bool, head: bool) -> Branch {
        Branch {
            name: name.to_string(),
            is_remote: remote,
            is_head: head,
            tip: "abcdef0123".to_string(),
            ahead: 0,
            behind: 0,
        }
    }

    fn commit(id: &str, message: &str, author: &str) -> Commit {
        Commit {
            id: id.to_string(),
            parent_ids: Vec::new(),
            author: author.to_string(),
            message: message.to_string(),
            timestamp: 0,
        }
    }

    fn items() -> Vec<PaletteItem> {
        let branches = [
            branch("development", false, true),
            branch("feature/23542-Eyesel-SL-ExternalServices", false, false),
            branch(
                "origin/feature/23542-Eyesel-BuildOnboardingSetupScreen",
                true,
                false,
            ),
        ];
        let commits = [commit(
            "d9c2046aa",
            "chore(fork): clean entity module",
            "Gregory",
        )];
        let tags = [Tag {
            name: "v1.0".to_string(),
            commit_id: "d9c2046aa".to_string(),
        }];
        let recent = [
            r"D:\Repos\ISL\ISL-Backend".to_string(),
            r"D:\Repos\Backend".to_string(),
        ];
        palette_items(&PaletteSource {
            branches: &branches,
            tags: &tags,
            stashes: &[],
            worktrees: &[],
            commits: &commits,
            status: None,
            recent_repositories: &recent,
            commands: None,
            keys: &crate::actions::KeyMap::new(&std::collections::BTreeMap::new()),
            current_path: r"D:\Repos\ISL\ISL-Backend",
            show_untracked: true,
            sets: &[],
            names: &[],
        })
    }

    #[test]
    fn a_font_is_found_by_its_name_as_typed_before_its_letters_in_order() {
        let items: Vec<PaletteItem> = ["CaskaydiaCove Nerd Font", "Cascadia Code", "Arial"]
            .map(|name| PaletteItem {
                kind: PaletteKind::Font,
                label: name.to_string(),
                detail: String::new(),
                target: PaletteTarget::Font { role: FontRole::Ui, name: name.to_string() },
            })
            .to_vec();
        assert_eq!(rank_fonts(&items, " casc "), [1, 0]);
        assert_eq!(rank_fonts(&items, ""), [0, 1, 2]);
    }

    #[test]
    fn the_current_repository_is_not_offered_again() {
        let items = items();
        let repos: Vec<&str> = items
            .iter()
            .filter(|item| item.kind == PaletteKind::Repository)
            .map(|item| item.label.as_str())
            .collect();
        assert_eq!(repos, vec!["Backend"]);
    }

    #[test]
    fn word_starts_beat_scattered_letters() {
        let items = items();
        let ranked = rank(&items, "ext");
        assert_eq!(
            items[ranked[0]].label,
            "feature/23542-Eyesel-SL-ExternalServices"
        );
    }

    #[test]
    fn a_word_start_later_in_the_label_beats_an_early_scattered_match() {
        let branch = fuzzy_score("feature/23542-Eyesel-SL-ExternalServices", "ext").unwrap();
        let commit = fuzzy_score(
            "#24275-EYC-Sales Source Code config empty exception replaced",
            "ext",
        )
        .unwrap();
        assert!(branch > commit, "{branch} <= {commit}");
    }

    #[test]
    fn camel_case_humps_count_as_word_starts() {
        let hump = fuzzy_score("QiSLFriendlyException", "ex").unwrap();
        let flat = fuzzy_score("qislfriendlyexception", "ex").unwrap();
        assert!(hump > flat);
    }

    #[test]
    fn a_scope_prefix_limits_kinds() {
        let items = items();
        let ranked = rank(&items, "b: 23542");
        assert!(ranked
            .iter()
            .all(|&index| matches!(items[index].kind, PaletteKind::Branch | PaletteKind::Remote)));
        assert_eq!(ranked.len(), 2);
        let repos = rank(&items, "r:");
        assert_eq!(repos.len(), 1);
    }

    #[test]
    fn a_path_matches_with_either_separator() {
        for path in [r"D:\Repos\wt\docs", "D:/Repos/wt/docs"] {
            let found = fuzzy_score(path, "repos/wt");
            assert!(found.is_some(), "{path}");
            assert_eq!(found, fuzzy_score(path, r"repos\wt"), "{path}");
        }
    }

    #[test]
    fn a_hash_matches_through_the_detail() {
        let items = items();
        let ranked = rank(&items, "d9c20");
        assert!(ranked
            .iter()
            .any(|&index| items[index].kind == PaletteKind::Commit));
    }

    #[test]
    fn an_empty_query_keeps_index_order() {
        let items = items();
        let ranked = rank(&items, "");
        let mut sorted = ranked.clone();
        sorted.sort_by_key(|&index| (items[index].kind, index));
        assert_eq!(ranked, sorted);
    }

    #[test]
    fn non_subsequences_do_not_match() {
        assert_eq!(fuzzy_score("development", "zz"), None);
        assert!(fuzzy_score("development", "dvl").is_some());
    }

    #[test]
    fn repository_name_is_the_last_segment() {
        assert_eq!(repository_name(r"D:\Repos\ISL\ISL-Backend\"), "ISL-Backend");
        assert_eq!(repository_name("/home/me/GitCthulhu"), "GitCthulhu");
    }

    #[test]
    fn history_search_needs_every_term() {
        let commit = commit(
            "d9c2046aa",
            "chore(fork): clean entity module",
            "Gregory Mifsud",
        );
        assert!(commit_matches(&commit, &[], "fork gregory"));
        assert!(commit_matches(&commit, &[], "D9C2"));
        assert!(commit_matches(&commit, &["development"], "devel"));
        assert!(!commit_matches(&commit, &[], "fork fatih"));
        assert!(
            !commit_matches(&commit, &[], "2046"),
            "hash matches by prefix only"
        );
    }

    #[test]
    fn a_branch_can_track_any_remote_branch_but_a_head_pointer() {
        let tracked: Vec<bool> = [branch("main", false, true), branch("origin/main", true, false), branch("origin/HEAD", true, false)]
            .iter()
            .map(is_upstream_candidate)
            .collect();
        assert_eq!(tracked, [false, true, false]);
    }

    #[test]
    fn the_last_entry_stays_last() {
        let item = |label: &str| PaletteItem {
            kind: PaletteKind::Repository,
            label: label.to_string(),
            detail: String::new(),
            target: PaletteTarget::Repository { path: label.to_string() },
        };
        let items = [item("open"), item("other"), item("Open another folder…")];
        assert_eq!(rank_with_last(&items, "zzz"), [2], "nothing matches: the last entry alone");
        assert_eq!(rank_with_last(&items, ""), [0, 1, 2], "in the order given, not by kind");
        assert_eq!(rank_with_last(&items, "o"), [0, 1, 2]);
        assert_eq!(rank_with_last(&items, "open"), [0, 2], "it matches best here, and is still last");
        assert!(rank_with_last(&[], "x").is_empty());
    }

    #[test]
    fn switching_is_offered_under_commands_once_there_is_a_set() {
        let context = ActionContext::default();
        let sets = [
            WorkingSet { id: 4, name: "CIM Wolt".to_string(), ..WorkingSet::default() },
            WorkingSet { id: 9, name: "Core".to_string(), ..WorkingSet::default() },
        ];
        let items = |commands: Option<&ActionContext>, sets: &[WorkingSet]| {
            palette_items(&PaletteSource {
                branches: &[],
                tags: &[],
                stashes: &[],
                worktrees: &[],
                commits: &[],
                status: None,
                recent_repositories: &[],
                commands,
                keys: &crate::actions::KeyMap::new(&std::collections::BTreeMap::new()),
                current_path: "",
                show_untracked: true,
                sets,
                names: &[],
            })
        };
        let switching = |items: &[PaletteItem]| -> Vec<(String, PaletteTarget)> {
            items
                .iter()
                .filter(|item| item.label.starts_with("Switch to workspace"))
                .map(|item| (item.label.clone(), item.target.clone()))
                .collect()
        };

        assert!(switching(&items(Some(&context), &[])).is_empty(), "no set, no switching");
        assert!(switching(&items(None, &sets)).is_empty(), "plain quick-open lists no commands");
        let listed = items(Some(&context), &sets);
        assert_eq!(
            switching(&listed),
            [
                ("Switch to workspace: All".to_string(), PaletteTarget::PickSet(None)),
                ("Switch to workspace: CIM Wolt".to_string(), PaletteTarget::PickSet(Some(4))),
                ("Switch to workspace: Core".to_string(), PaletteTarget::PickSet(Some(9))),
            ]
        );
        assert!(listed.iter().filter(|item| matches!(item.target, PaletteTarget::PickSet(_))).all(|item| item.kind == PaletteKind::Command));
        let ranked = rank(&listed, ">switch to workspace: co");
        assert_eq!(listed[ranked[0]].label, "Switch to workspace: Core");
    }

    fn org_rows(items: &[PaletteItem]) -> Vec<(&str, &str)> {
        items.iter().map(|item| (item.label.as_str(), item.detail.as_str())).collect()
    }

    #[test]
    fn the_organisation_list() {
        let known = ["ISL".to_string(), "QWK".to_string()];
        let repository = r"D:\Repos\ISL\ISL-Backend";

        // Automatic first when a name gives one, then the used names, then None.
        let items = organisation_items(repository, Some("ISL"), &known, None, "");
        assert_eq!(
            org_rows(&items),
            [("Automatic (ISL)", "current"), ("ISL", ""), ("QWK", ""), ("None", "")],
            "no choice of his: Automatic is the current one"
        );
        assert_eq!(items[0].target, PaletteTarget::OrganisationIs { repository: repository.to_string(), choice: None });
        assert_eq!(
            items[3].target,
            PaletteTarget::OrganisationIs { repository: repository.to_string(), choice: Some(None) }
        );
        assert!(items.iter().all(|item| item.kind == PaletteKind::Organisation));

        // Nothing detected: no Automatic row.
        let items = organisation_items(r"D:\Repos\Backend", None, &known, None, "");
        assert_eq!(org_rows(&items), [("ISL", ""), ("QWK", ""), ("None", "")]);

        // His choices are marked, a deliberate None too, ignoring case.
        let chosen = OrgChoice::new(repository, Some("qwk".to_string()));
        let items = organisation_items(repository, Some("ISL"), &known, Some(&chosen), "");
        assert_eq!(org_rows(&items), [("Automatic (ISL)", ""), ("ISL", ""), ("QWK", "current"), ("None", "")]);
        let none = OrgChoice::new(repository, None);
        let items = organisation_items(repository, None, &known, Some(&none), "");
        assert_eq!(org_rows(&items), [("ISL", ""), ("QWK", ""), ("None", "current")]);

        // A typed name that is not listed is offered last; a listed one, in any case, is not.
        let items = organisation_items(repository, Some("ISL"), &known, None, " qwk2 ");
        assert_eq!(items.last().map(|item| item.label.as_str()), Some("New: qwk2"));
        assert_eq!(
            items.last().map(|item| item.target.clone()),
            Some(PaletteTarget::OrganisationIs { repository: repository.to_string(), choice: Some(Some("qwk2".to_string())) })
        );
        for typed in ["qwk", "ISL", "none", "", "   "] {
            let items = organisation_items(repository, Some("ISL"), &known, None, typed);
            assert!(items.iter().all(|item| !item.label.starts_with("New: ")), "{typed:?} is listed or empty");
        }
        let long = organisation_items(repository, None, &known, None, "Quarterwatch Holdings");
        assert_eq!(long.last().map(|item| item.label.as_str()), Some("New: Quarterwatch"), "cut to what is kept");

        // It stays last whatever is typed, even when nothing else matches.
        let items = organisation_items(repository, Some("ISL"), &known, None, "zzz");
        let ranked = rank_organisations(&items, "zzz");
        assert_eq!(ranked.len(), 1);
        assert_eq!(items[ranked[0]].label, "New: zzz");
        let items = organisation_items(repository, Some("ISL"), &known, None, "q");
        let ranked = rank_organisations(&items, "q");
        assert_eq!(items[*ranked.first().expect("a row")].label, "QWK");
        assert_eq!(items[*ranked.last().expect("a row")].label, "New: q");
    }

    #[test]
    fn the_organisation_list_says_a_new_name_can_be_typed() {
        // The list shows only the names already in use, so it says how to add one.
        assert_eq!(
            asking_for(PalettePurpose::Organisation, "Frontend").as_deref(),
            Some("Which organisation is Frontend? Type a new name to add it")
        );
        assert_eq!(PalettePurpose::Organisation.placeholder(), "Which organisation is it? Type a new name to add it");
        assert_eq!(PalettePurpose::Organisation.hint(), "type a new name to add it");
        // The kind list is fixed, so it asks plainly.
        assert_eq!(asking_for(PalettePurpose::Kind, "Frontend").as_deref(), Some("Which kind is Frontend?"));
        assert_eq!(PalettePurpose::Kind.hint(), "");
        assert_eq!(asking_for(PalettePurpose::Go, "Frontend"), None);
    }
}
