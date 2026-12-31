//! What the sidebar, the tab strip, the `+` list and the Explorer's Worktrees group show, worked
//! out once after every message. A view draws these rows and scans nothing: no row walks
//! `sessions` or `worktree_catalogue` to learn about itself, and the worktree colours are
//! built here, never inside `view` (ADR 0007).

use core_domain::{
    folder_name, repository_key, same_repository_path, Branch, GlanceHead, KindChoice, ListSort, OrgChoice, OrgFold,
    PinnedWorktree, RepoKind, RepositoryGlance, SetColour, SidebarSettings, Worktree, WorktreeArrangement, WorkingSet,
    WorkingSetItem, WorktreeGlance,
};
use iced::Color;
use std::collections::{HashMap, HashSet};

use crate::icons::{set_icon, Icon};
use crate::session::{branch_counts_with, same_path, WorktreeSession};
use crate::worktree_ink::WorktreeInks;

/// Used until the composition root hands over the real glancer, and in tests: nothing is readable.
pub(crate) struct NoGlancer;

impl core_domain::RepositoryGlancer for NoGlancer {
    fn glance(&self, _repository: &str) -> Option<core_domain::RepositoryGlance> {
        None
    }
}

/// The lists that can be reordered by a drag. A drag never leaves the list it began in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListId {
    Repositories,
    /// The pinned worktrees.
    Pinned,
    /// The open repository's worktrees: sidebar rows, tabs and Explorer rows alike.
    Worktrees,
    /// The rows of the working set with this identifier.
    Set(u32),
}

/// What a press that never left its row does: the same drag serves rows that click differently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ListClick {
    /// A repository row.
    OpenRepository,
    /// A sidebar worktree row (`Message::SidebarWorktreeClicked`).
    OpenWorktree { repository: String },
    /// A tab.
    SelectTab,
    /// An Explorer worktree row (`Message::WorktreeClicked`).
    InspectWorktree,
    /// A row of the picked workspace (`Message::SetRowClicked`).
    OpenSetRow,
    /// A tab of the strip that is a row of the picked workspace: a click opens it as the row does
    /// (`Message::SetRowClicked`); a drag stays in its group.
    OpenRowTab,
}

/// A part of the sidebar that folds. The choice is saved with the sidebar settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SidebarFold {
    Repositories,
    Worktrees,
    Pinned,
    Open,
    Other,
    Hidden,
}

/// A row held by the pointer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ListDrag {
    pub list: ListId,
    /// What is being moved: a repository's or a worktree's folder.
    pub item: String,
    pub click: ListClick,
    /// The row under the pointer: where the item lands when let go.
    pub over: Option<String>,
    /// The pointer reached another row or left the list. Let go without that, it was a click.
    pub moved: bool,
}

/// Which side of a row the carried item will land on, when that row is the one under the
/// pointer: before it when coming from below, after it when coming from above.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Landing {
    Before,
    After,
}

pub(crate) fn landing_side(order: &[&str], drag: &ListDrag, row: &str) -> Option<Landing> {
    let over = drag.over.as_deref()?;
    if !same_path(over, row) || same_path(&drag.item, row) {
        return None;
    }
    let from = order.iter().position(|path| same_path(path, &drag.item))?;
    let onto = order.iter().position(|path| same_path(path, row))?;
    Some(if from < onto { Landing::After } else { Landing::Before })
}

/// What a worktree on a detached HEAD reads as.
pub(crate) const DETACHED: &str = "(detached)";
/// What a tab on a folder nothing lists any more reads as.
pub(crate) const MISSING: &str = "missing";
/// How many characters of a commit's id a detached tab shows.
const SHORT_ID: usize = 7;

/// One worktree as a row shows it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct WorktreeRow {
    pub path: String,
    /// `GitApp::worktree_folder`'s label for the open repository; `folder_name` otherwise.
    pub name: String,
    /// `(detached)` when there is none; empty when unknown.
    pub branch: String,
    /// `None` for a worktree of another repository.
    pub colour: Option<Color>,
    /// The repository it belongs to.
    pub repository: String,
    /// That repository's badge letters.
    pub badge: String,
    /// `Worktree::is_main`.
    pub is_default: bool,
    pub locked: Option<String>,
    pub has_tab: bool,
    pub in_front: bool,
    /// A row of the picked workspace, so the strip shows it already.
    pub in_set: bool,
    pub pinned: bool,
    /// Belongs to a repository that is not open.
    pub foreign: bool,
    pub missing: bool,
    /// Commits ahead of and behind its upstream, as the Explorer's badges show them.
    pub ahead: usize,
    pub behind: usize,
}

/// One repository of the Repositories list as a row shows it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RepositoryRow {
    /// The row's folder: a worktree's for a worktree row.
    pub path: String,
    pub name: String,
    /// Two letters that stand for it.
    pub badge: String,
    /// The branch, `(detached)`, or the parent folder when nothing is known of its branch.
    pub second_line: String,
    /// The whole path and, when it is known, the whole branch: the row may cut either line.
    pub tip: String,
    /// `0` when unknown; drawn only above 1.
    pub worktrees: usize,
    /// Outlined: under All, the repository the window has open; in a set, the one row it is on.
    pub current: bool,
    /// The repository it belongs to; equal to `path` on a repository's own row.
    pub repository: String,
    /// A worktree of `repository` rather than the whole of it.
    pub is_worktree: bool,
    /// A worktree that git no longer lists.
    pub missing: bool,
    /// The kind of the repository it belongs to: his choice, else what its names say.
    pub kind: RepoKind,
}

/// One group of the Repositories list, or of a grouped workspace's rows: the rows of one kind, which are the `rows` range of
/// `SidebarModel::repositories` (that list is in kind order, so each group is one run of it). A
/// Backend or Frontend kind whose repositories do not share one organisation is split: one group per
/// organisation, by name, and the one with none last.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KindGroup {
    pub kind: RepoKind,
    /// The organisation of a split group; `None` for a whole kind and for a split one's last group.
    pub org: Option<String>,
    /// One of the groups of a split kind: its fold is a split fold, not the kind's.
    pub split: bool,
    /// `BACKEND · ISL`, or the kind alone, in capitals.
    pub label: String,
    pub rows: std::ops::Range<usize>,
    pub folded: bool,
}

/// The rows of one repository in a picked workspace, under its name: they are the `rows` range of
/// `SidebarModel::repositories`, and inside one kind's range when the workspace is grouped by kind.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RepositoryBlock {
    pub repository: String,
    /// The name the strip's box of it has.
    pub label: String,
    pub rows: std::ops::Range<usize>,
    pub folded: bool,
}

/// One chip of the title row: All, or a working set.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ChipRow {
    /// `None` for All.
    pub id: Option<u32>,
    pub name: String,
    pub icon: Icon,
    /// `None` for All.
    pub colour: Option<SetColour>,
    /// The rows it lists: every listed repository for All.
    pub rows: usize,
    pub picked: bool,
}

/// What a tab shows besides its folder name.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TabFacts {
    /// The two letters of the repository the tab belongs to.
    pub badge: String,
    pub branch: String,
    pub colour: Color,
    pub is_default: bool,
    /// Its worktree is pinned; the tab's menu offers "Unpin".
    pub pinned: bool,
    /// Its worktree is hidden from the lists; the tab's menu offers "Show".
    pub hidden: bool,
}

/// The Forget question for the repository called `name`: its title and what goes with it. Only
/// the parts that exist are named, singular for one.
pub(crate) fn forget_question(name: &str, arranged: core_domain::Arranged) -> (String, String) {
    let plural = |count: usize, one: &str, many: &str| format!("{count} {}", if count == 1 { one } else { many });
    let mut parts = Vec::new();
    if arranged.named {
        parts.push("name".to_string());
    }
    if arranged.ordered {
        parts.push("worktree order".to_string());
    }
    if arranged.hidden > 0 {
        parts.push(plural(arranged.hidden, "hidden mark", "hidden marks"));
    }
    if arranged.pinned > 0 {
        parts.push(plural(arranged.pinned, "pin", "pins"));
    }
    if arranged.rows > 0 {
        parts.push(plural(arranged.rows, "workspace row", "workspace rows"));
    }
    let named = match parts.as_slice() {
        [] => String::new(),
        [only] => only.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    };
    // One singular thing "goes"; anything else "go". The count of the one part says which it is.
    let counts = [usize::from(arranged.named), usize::from(arranged.ordered), arranged.hidden, arranged.pinned, arranged.rows];
    let lone_singular = parts.len() == 1 && counts.contains(&1);
    let verb = if lone_singular { "goes" } else { "go" };
    (format!("Forget {name}?"), format!("Its {named} {verb} with it. Nothing on disk changes."))
}

/// What the tab strip holds: the pinned row, then the other tabs in groups.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Strip {
    /// One tab per pin, any repository, in pin order. A pinned worktree is drawn here only.
    pub pinned: Vec<StripTab>,
    /// One per repository, by kind (then organisation, then name) in the kinds' order; in the order
    /// the repositories first appear with "Group by kind" off.
    pub groups: Vec<TabGroup>,
    /// The groups' labels are drawn: whenever there is a group.
    pub labels: bool,
    /// Where the tab in front sits in the strip, 0.0 at the first tab to 1.0 at the last; `None`
    /// when none of its tabs is in front. The scroll that keeps it in view uses it.
    pub front_share: Option<f32>,
}

/// Where the front tab is among the strip's tabs in the order they are drawn (the pinned row, then
/// the groups): its place over the last place. The strip wraps to its width, which the model does
/// not know, so lines are not counted: a tab's place among the tabs follows its place among the
/// lines closely enough, and as a scroll's relative offset it puts the tab in the middle of the
/// view, or at an edge at either end, the same as its share of the content does.
pub(crate) fn front_share_of(pinned: &[StripTab], groups: &[TabGroup]) -> Option<f32> {
    let drawn = || pinned.iter().chain(groups.iter().flat_map(|group| &group.tabs));
    let at = drawn().position(|tab| tab.in_front)?;
    let last = drawn().count().saturating_sub(1);
    Some(if last == 0 { 0.0 } else { at as f32 / last as f32 })
}

impl Strip {
    /// Where the tab on `folder` is drawn: `Some(None)` in the pinned row, `Some(Some(at))` in group
    /// `at`, `None` when the strip does not draw it.
    pub(crate) fn place_of(&self, folder: &str) -> Option<Option<usize>> {
        if self.pinned.iter().any(|tab| same_path(&tab.folder, folder)) {
            return Some(None);
        }
        self.groups.iter().position(|group| group.tabs.iter().any(|tab| same_path(&tab.folder, folder))).map(Some)
    }
}

/// One group of the strip.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TabGroup {
    /// The repository's folder, as its first tab spells it: the group is this repository's tabs.
    pub repository: String,
    /// Its kind: the sort key, with the organisation.
    pub kind: RepoKind,
    /// For Backend and Frontend only, as first spelt.
    pub org: Option<String>,
    /// The repository's name as he gave it to its own row, else its folder's: drawn as it is.
    pub label: String,
    pub tabs: Vec<StripTab>,
}

/// One tab of the strip: a pin, a row of the picked workspace, or an open tab of the open repository.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StripTab {
    /// The tab's own folder: a worktree's, or the repository's.
    pub folder: String,
    /// The repository it belongs to.
    pub repository: String,
    /// The repository's two letters.
    pub badge: String,
    /// The branch, `(detached)`, `(detached) abc1234` or `missing`; the folder's name while nothing
    /// is known of its branch.
    pub label: String,
    /// His name for the row if he gave one, the folder's name, the whole path and the branch.
    pub tip: String,
    /// The worktree's colour: for a folder of the open repository only.
    pub colour: Option<Color>,
    /// The open tab on this folder; only the open repository has any.
    pub session: Option<usize>,
    pub in_front: bool,
    /// Nothing lists the folder any more.
    pub missing: bool,
    /// The repository's folder name, in the pinned row only (it has no group labels); the view cuts it.
    pub repository_prefix: Option<String>,
    /// It has a `×`: an open tab that is no workspace row, or a pin whose worktree has one.
    pub closable: bool,
    /// The list a drag of it reorders.
    pub drag: ListId,
    /// What its menu copies: the branch checked out; empty when detached or not known.
    pub branch: String,
    /// The repository's own folder (`Worktree::is_main`).
    pub is_default: bool,
    /// Belongs to a repository that is not open.
    pub foreign: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct SidebarModel {
    /// Every listed repository in the drawn order (the saved one, or by name), not filtered.
    pub repositories: Vec<RepositoryRow>,
    /// Under All with grouping on: the kinds that have a repository, in the table's order, each over
    /// its run of `repositories`. Empty when grouping is off or a workspace is picked.
    pub kind_groups: Vec<KindGroup>,
    /// Under a workspace, its rows by repository; empty under All, where each row is a repository.
    pub repository_blocks: Vec<RepositoryBlock>,
    /// Every pin, any repository, in pin order.
    pub pinned: Vec<WorktreeRow>,
    /// The open repository's worktrees that are not hidden, in order.
    pub shown: Vec<WorktreeRow>,
    /// The open repository's hidden worktrees, in order.
    pub hidden: Vec<WorktreeRow>,
    /// One per session, at the same index.
    pub tabs: Vec<TabFacts>,
    pub inks: WorktreeInks,
    /// The picked working set's identifier and name; `None` under All.
    pub picked_set: Option<(u32, String)>,
    /// Empty when there is no set; else All first, then the sets in order.
    pub chips: Vec<ChipRow>,
    /// The window's title.
    pub title: String,
    /// What the tab strip holds.
    pub strip: Strip,
    /// The open repository's folder name, for the branch row; empty on the welcome screen.
    pub repository_name: String,
}

impl SidebarModel {
    /// Shown, with a tab, not pinned. The sidebar's Open group draws it.
    pub(crate) fn open(&self) -> impl Iterator<Item = &WorktreeRow> {
        self.shown.iter().filter(|row| row.has_tab && !row.pinned)
    }

    /// Shown, without a tab, not pinned. The sidebar's Other group draws it.
    pub(crate) fn other(&self) -> impl Iterator<Item = &WorktreeRow> {
        self.shown.iter().filter(|row| !row.has_tab && !row.pinned)
    }

    /// Shown, without a tab, and not a row of the picked workspace: the `+` list.
    pub(crate) fn unopened(&self) -> impl Iterator<Item = &WorktreeRow> {
        self.shown.iter().filter(|row| !row.has_tab && !row.in_set)
    }

    /// Open, and not drawn by the strip: the app's own tabs under a picked workspace. The `+` list
    /// offers them, marked "open".
    pub(crate) fn hidden_tabs(&self) -> impl Iterator<Item = &WorktreeRow> {
        self.shown
            .iter()
            .chain(&self.hidden)
            .filter(|row| row.has_tab && self.strip.place_of(&row.path).is_none())
    }
}

/// Everything the model is worked out from, so the rules need no `GitApp`.
pub(crate) struct ModelSource<'a> {
    /// The folder of the open repository; `None` on the welcome screen.
    pub repository: Option<&'a str>,
    pub settings: &'a SidebarSettings,
    /// The open repository's worktrees, in order.
    pub catalogue: &'a [Worktree],
    pub sessions: Sessions<'a>,
    pub active: usize,
    /// The label that tells two worktrees in same-named folders apart.
    pub folder: &'a dyn Fn(&str) -> String,
    /// The Repositories list, in the saved order.
    pub repositories: &'a [String],
    /// What was read of the closed repositories, by `repository_key`.
    pub glances: &'a [(String, Option<RepositoryGlance>)],
    /// The worktrees' colours as the theme shows them.
    pub worktree_colours: [iced::Color; crate::worktree_ink::SLOTS],
}

/// What [`build`] and [`fingerprint`] may know of a tab: its folder and its branches. They can
/// reach nothing else of a session, so an input the hash does not see cannot slip into `build`.
/// Borrowed from the session: making one costs nothing.
pub(crate) struct SessionFacts<'a> {
    pub path: &'a str,
    /// Every branch of the tab; the local ones are read.
    pub branches: &'a [Branch],
    /// The status header's counts for the checked-out branch, when it has them.
    pub tracking: Option<(usize, usize)>,
    /// The commit its status read for `HEAD`: a detached tab names it.
    pub head_commit: Option<&'a str>,
    /// He opened it himself: shown in a workspace.
    pub opened_by_hand: bool,
    /// A job he started holds it (a pull, a push, a checkout): shown in a workspace while it runs.
    /// An automatic fetch, which he did not ask for, is not one.
    pub busy: bool,
}

impl<'a> SessionFacts<'a> {
    fn of(session: &'a WorktreeSession) -> Self {
        SessionFacts {
            path: &session.path,
            branches: &session.state.branches,
            tracking: session.tracking_counts(),
            head_commit: session.state.current_status.as_ref().and_then(|status| status.head_commit_id.as_deref()),
            opened_by_hand: session.opened_by_hand,
            busy: session.state.loading && !session.quiet_load,
        }
    }

    /// The local branch that is checked out.
    fn head(&self) -> Option<&'a Branch> {
        self.branches.iter().find(|branch| !branch.is_remote && branch.is_head)
    }

    /// Outgoing and incoming counts for one of its branches, as the Explorer's badges read them.
    fn counts(&self, branch: &Branch) -> (usize, usize) {
        branch_counts_with(self.tracking, branch)
    }
}

/// The tabs, seen only through [`SessionFacts`].
#[derive(Clone, Copy)]
pub(crate) struct Sessions<'a>(&'a [WorktreeSession]);

impl<'a> Sessions<'a> {
    pub(crate) fn new(sessions: &'a [WorktreeSession]) -> Self {
        Sessions(sessions)
    }

    fn len(&self) -> usize {
        self.0.len()
    }

    fn get(&self, index: usize) -> Option<SessionFacts<'a>> {
        self.0.get(index).map(SessionFacts::of)
    }

    fn iter(&self) -> impl Iterator<Item = SessionFacts<'a>> {
        self.0.iter().map(SessionFacts::of)
    }
}

/// The folder a repository sits in, as it is shown on the second line of its row.
pub(crate) fn parent_folder(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    match trimmed.rfind(['/', '\\']) {
        Some(at) => crate::session::shown_path(&trimmed[..at]),
        None => String::new(),
    }
}

/// Two letters that stand for a repository: the first letters of the first two parts of its
/// name (split at anything that is not a letter or digit), or the first two letters of a
/// one-part name.
pub(crate) fn badge_letters(name: &str) -> String {
    let parts: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|part| !part.is_empty()).collect();
    let letters: String = match parts.as_slice() {
        [] => String::new(),
        [only] => only.chars().take(2).collect(),
        [first, second, ..] => first.chars().take(1).chain(second.chars().take(1)).collect(),
    };
    letters.to_uppercase()
}

/// A number that changes whenever anything [`build`] reads changes, and costs a single pass
/// over those inputs with no allocation: the window asks it after every message and rebuilds
/// the model only when it moved. Hashing what the model is built from, rather than a flag set
/// wherever those inputs might change, means a new way to change them cannot leave it stale.
pub(crate) fn fingerprint(source: &ModelSource) -> u64 {
    struct Fnv(u64);
    impl Fnv {
        fn bytes(&mut self, bytes: &[u8]) {
            for byte in bytes {
                self.0 ^= u64::from(*byte);
                self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        /// A separator follows, so `["ab", "c"]` and `["a", "bc"]` differ.
        fn text(&mut self, text: &str) {
            self.bytes(text.as_bytes());
            self.bytes(&[0xff]);
        }
        fn number(&mut self, number: usize) {
            self.bytes(&number.to_le_bytes());
        }
        fn optional(&mut self, text: Option<&str>) {
            match text {
                None => self.number(0),
                Some(text) => {
                    self.number(1);
                    self.text(text);
                }
            }
        }
        fn head(&mut self, head: &GlanceHead) {
            match head {
                GlanceHead::Branch(name) => {
                    self.number(1);
                    self.text(name);
                }
                GlanceHead::Detached => self.number(2),
                GlanceHead::Unknown => self.number(3),
            }
        }
    }
    // Every type walked is destructured with no `..`: a field added to any of them stops this
    // compiling until the hash has decided about it. A field is named `_` only with the reason
    // it is not an input of `build`.
    let ModelSource {
        repository,
        settings,
        catalogue,
        sessions,
        active,
        // Derived from paths that are all hashed below, and costly to work out.
        folder: _,
        repositories,
        glances,
        worktree_colours,
    } = source;
    let SidebarSettings {
        repository_sort,
        worktree_sort,
        pinned,
        arrangements,
        sets,
        picked,
        group_by_kind_off,
        kinds,
        folded_kinds,
        orgs,
        names,
        folded_orgs,
        // Which parts are folded: the views read it, `build` does not.
        folds: _,
    } = settings;
    let mut hash = Fnv(0xcbf2_9ce4_8422_2325);
    hash.text(repository.unwrap_or_default());
    hash.number(*active);
    for colour in worktree_colours {
        hash.bytes(&colour.into_rgba8());
    }
    hash.number(*repository_sort as usize);
    hash.number(*worktree_sort as usize);
    hash.number(usize::from(*group_by_kind_off));
    hash.number(kinds.len());
    for KindChoice { repository, kind, .. } in kinds {
        hash.text(repository);
        hash.number(*kind as usize);
    }
    hash.number(folded_kinds.len());
    for kind in folded_kinds {
        hash.number(*kind as usize);
    }
    hash.number(orgs.len());
    for OrgChoice { repository, org } in orgs {
        hash.text(repository);
        hash.optional(org.as_deref());
    }
    hash.number(names.len());
    for core_domain::RepositoryName { repository, name } in names {
        hash.text(repository);
        hash.text(name);
    }
    hash.number(folded_orgs.len());
    for OrgFold { kind, org } in folded_orgs {
        hash.number(*kind as usize);
        hash.optional(org.as_deref());
    }
    for PinnedWorktree { repository, path } in pinned {
        hash.text(repository);
        hash.text(path);
    }
    for WorktreeArrangement { repository, order, hidden } in arrangements {
        hash.text(repository);
        hash.number(order.len());
        for path in order {
            hash.text(path);
        }
        hash.number(hidden.len());
        for path in hidden {
            hash.text(path);
        }
    }
    hash.number(sets.len());
    for WorkingSet {
        id,
        name,
        colour,
        icon,
        // Decides what a pick opens, drawn nowhere.
        last: _,
        grouped,
        items,
        folded,
        folded_repositories,
    } in sets
    {
        hash.number(*id as usize);
        hash.text(name);
        hash.number(*colour as usize);
        hash.number(*icon as usize);
        hash.number(usize::from(*grouped));
        hash.number(folded.len());
        for OrgFold { kind, org } in folded {
            hash.number(*kind as usize);
            hash.optional(org.as_deref());
        }
        hash.number(folded_repositories.len());
        for repository in folded_repositories {
            hash.text(repository);
        }
        hash.number(items.len());
        for WorkingSetItem { repository, worktree, name } in items {
            hash.text(repository);
            hash.optional(worktree.as_deref());
            hash.optional(name.as_deref());
        }
    }
    match picked {
        None => hash.number(0),
        Some(id) => {
            hash.number(1);
            hash.number(*id as usize);
        }
    }
    hash.number(repositories.len());
    for path in *repositories {
        hash.text(path);
    }
    hash.number(glances.len());
    for (key, glance) in *glances {
        hash.text(key);
        match glance {
            None => hash.number(0),
            Some(RepositoryGlance { head, linked, top_names }) => {
                hash.head(head);
                hash.number(top_names.len());
                for name in top_names {
                    hash.text(name);
                }
                hash.number(linked.len());
                for WorktreeGlance { path, head } in linked {
                    hash.text(path);
                    hash.head(head);
                }
            }
        }
    }
    hash.number(catalogue.len());
    for Worktree { path, branch, is_main, locked } in *catalogue {
        hash.text(path);
        hash.text(branch);
        hash.number(usize::from(*is_main));
        hash.optional(locked.as_deref());
    }
    hash.number(sessions.len());
    for SessionFacts { path, branches, tracking, head_commit, opened_by_hand, busy } in sessions.iter() {
        hash.text(path);
        hash.number(usize::from(opened_by_hand) + 2 * usize::from(busy));
        // Read only for a tab with no branch checked out: a commit on a branch rebuilds nothing.
        let on_branch = branches.iter().any(|branch| !branch.is_remote && branch.is_head);
        hash.optional(if on_branch { None } else { head_commit });
        match tracking {
            None => hash.number(0),
            Some((ahead, behind)) => {
                hash.number(1);
                hash.number(ahead);
                hash.number(behind);
            }
        }
        for Branch {
            name,
            is_remote,
            is_head,
            // Which commit it points at: no row shows it.
            tip: _,
            ahead,
            behind,
        } in branches
        {
            // Remote branches are never read.
            if *is_remote {
                continue;
            }
            hash.text(name);
            hash.number(usize::from(*is_head));
            hash.number(*ahead);
            hash.number(*behind);
        }
    }
    // 64 bits could in theory collide, leaving the model stale until the next change.
    hash.0
}

pub(crate) fn build(source: &ModelSource) -> SidebarModel {
    let inks = WorktreeInks::for_catalogue(source.catalogue, source.worktree_colours);
    let own_badge = source.repository.map(|repository| badge_letters(source.settings.name_of(repository))).unwrap_or_default();
    let tabs: Vec<TabFacts> = source
        .sessions
        .iter()
        .map(|session| {
            let entry = source.catalogue.iter().find(|entry| same_path(&entry.path, session.path));
            let branch = session
                .head()
                .map(|branch| branch.name.clone())
                .or_else(|| entry.map(|entry| entry.branch.clone()))
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| DETACHED.to_string());
            TabFacts {
                badge: own_badge.clone(),
                branch,
                colour: inks.colour(session.path),
                is_default: entry.is_some_and(|entry| entry.is_main),
                pinned: source.settings.is_pinned(session.path),
                hidden: source.repository.is_some_and(|repository| source.settings.is_hidden(repository, session.path)),
            }
        })
        .collect();

    let front = source.sessions.get(source.active).map(|session| session.path);
    let has_tab = |path: &str| source.sessions.iter().any(|session| same_path(session.path, path));
    let in_front = |path: &str| front.is_some_and(|front| same_path(front, path));
    // What a row with no tab of its own shows: the counts of the first tab that has its branch.
    let mut counts_by_branch: std::collections::HashMap<&str, (usize, usize)> = std::collections::HashMap::new();
    for session in source.sessions.iter() {
        for branch in session.branches.iter().filter(|branch| !branch.is_remote) {
            counts_by_branch.entry(branch.name.as_str()).or_insert_with(|| session.counts(branch));
        }
    }
    let counts_of = |entry: &Worktree| -> (usize, usize) {
        let own = source.sessions.iter().find(|session| same_path(session.path, &entry.path)).and_then(|session| {
            let head = session.head()?;
            Some(session.counts(head))
        });
        match own {
            Some(counts) => counts,
            None if entry.branch.is_empty() => (0, 0),
            None => counts_by_branch.get(entry.branch.as_str()).copied().unwrap_or((0, 0)),
        }
    };
    let in_set = |path: &str| source.settings.picked_set().is_some_and(|set| set.item(path).is_some());

    let listed = |entry: &Worktree, pinned: bool| {
        let (ahead, behind) = counts_of(entry);
        WorktreeRow {
        path: entry.path.clone(),
        name: (source.folder)(&entry.path),
        branch: if entry.branch.is_empty() { DETACHED.to_string() } else { entry.branch.clone() },
        colour: Some(inks.colour(&entry.path)),
        repository: source.repository.unwrap_or_default().to_string(),
        badge: own_badge.clone(),
        is_default: entry.is_main,
        locked: entry.locked.clone(),
        has_tab: has_tab(&entry.path),
        in_front: in_front(&entry.path),
        in_set: in_set(&entry.path),
        pinned,
        foreign: false,
        missing: false,
        ahead,
        behind,
        }
    };

    let pinned = source
        .settings
        .pinned
        .iter()
        .map(|pin| {
            let own = source.repository.is_some_and(|repository| same_repository_path(&pin.repository, repository));
            if !own {
                return foreign_pin(source, pin);
            }
            match source.catalogue.iter().find(|entry| same_path(&entry.path, &pin.path)) {
                Some(entry) => WorktreeRow { repository: pin.repository.clone(), ..listed(entry, true) },
                None => WorktreeRow {
                    path: pin.path.clone(),
                    name: folder_name(&pin.path).to_string(),
                    branch: String::new(),
                    colour: None,
                    repository: pin.repository.clone(),
                    badge: own_badge.clone(),
                    is_default: false,
                    locked: None,
                    has_tab: has_tab(&pin.path),
                    in_front: in_front(&pin.path),
                    in_set: in_set(&pin.path),
                    pinned: true,
                    foreign: false,
                    // Only once the list is here: before that nothing is known to be gone.
                    missing: !source.catalogue.is_empty(),
                    ahead: 0,
                    behind: 0,
                },
            }
        })
        .collect();

    let mut shown = Vec::with_capacity(source.catalogue.len());
    let mut hidden = Vec::new();
    for entry in source.catalogue {
        let hide = source.repository.is_some_and(|repository| source.settings.is_hidden(repository, &entry.path));
        let row = listed(entry, source.settings.is_pinned(&entry.path));
        if hide {
            hidden.push(row);
        } else {
            shown.push(row);
        }
    }

    let picked = source.settings.picked_set();
    let (repositories, kind_groups) = match picked {
        Some(set) => set_rows(source, set),
        None => repository_rows(source),
    };
    let repository_blocks = picked.map(|set| repository_blocks(source, set, &repositories)).unwrap_or_default();
    let strip = strip_of(source, &tabs, &inks);
    SidebarModel {
        repositories,
        kind_groups,
        repository_blocks,
        pinned,
        shown,
        hidden,
        tabs,
        inks,
        picked_set: picked.map(|set| (set.id, set.name.clone())),
        chips: chip_rows(source),
        title: window_title(source, picked),
        strip,
        repository_name: source.repository.map(|repository| source.settings.name_of(repository).to_string()).unwrap_or_default(),
    }
}

/// The kind of a repository, his choice else what its names say, and its organisation (for
/// Backend and Frontend only).
fn kind_and_org(source: &ModelSource, repository: &str) -> (RepoKind, Option<String>) {
    let top_names = glance_in(source.glances, repository).map_or(&[][..], |glance| glance.top_names.as_slice());
    let kind = source.settings.kind_of(repository, top_names);
    (kind, source.settings.org_of(repository, kind))
}

/// Two organisations are one ignoring case; no organisation is a value of its own.
fn same_org(one: Option<&str>, other: Option<&str>) -> bool {
    match (one, other) {
        (None, None) => true,
        (Some(one), Some(other)) => one.to_lowercase() == other.to_lowercase(),
        _ => false,
    }
}

/// A group's label: `BACKEND · ISL`, or the kind alone, in capitals.
fn group_label(kind: RepoKind, org: Option<&str>) -> String {
    match org {
        Some(org) => format!("{} \u{b7} {org}", kind.label()).to_uppercase(),
        None => kind.label().to_uppercase(),
    }
}

/// A repository group's label: the name he gave the repository's own row in the picked workspace,
/// else his name for the repository, else its folder's name. A worktree row's name is that tab's own and never names the group.
fn group_name(source: &ModelSource, repository: &str) -> String {
    source
        .settings
        .picked_set()
        .and_then(|set| {
            set.items.iter().find(|item| {
                item.worktree.is_none() && same_repository_path(&item.repository, repository) && item.name.as_deref().is_some_and(|name| !name.is_empty())
            })
        })
        .and_then(|item| item.name.clone())
        .unwrap_or_else(|| source.settings.name_of(repository).to_string())
}

/// The strip: the pinned row, then the groups. Under All the groups hold the open repository's
/// tabs. With a workspace picked (option A) they hold its rows, then the open repository's tabs he
/// opened himself, and the tab in front whoever opened it: the panes never show a tab the strip
/// does not draw. A pinned worktree is drawn in the pinned row only, so no tab is drawn twice.
fn strip_of(source: &ModelSource, tabs: &[TabFacts], inks: &WorktreeInks) -> Strip {
    let settings = source.settings;
    let open = source.repository.unwrap_or_default();
    let is_open = |repository: &str| source.repository.is_some_and(|open| same_repository_path(open, repository));
    // Only the open repository has tabs, so a tab is found by its folder alone: a pin or row kept
    // under another root (its linked worktree opened as a repository of its own) still takes it.
    let tab_of = |repository: &str, folder: &str, name: Option<&str>, drag: ListId| -> StripTab {
        let session = source.sessions.iter().position(|session| same_path(session.path, folder));
        let facts = folder_facts(source, repository, folder);
        let missing = session.is_none() && facts.missing;
        // What the menus copy: the branch checked out, never `(detached)`.
        let checked_out = match session {
            Some(index) => Some(tabs[index].branch.clone()),
            None if missing => None,
            None => facts.branch.clone(),
        };
        // The branch, when anything is known of it.
        let branch = match session {
            Some(index) => {
                let head = source.sessions.get(index).and_then(|session| session.head_commit);
                Some(match head {
                    Some(id) if tabs[index].branch == DETACHED => {
                        format!("{DETACHED} {}", id.chars().take(SHORT_ID).collect::<String>())
                    }
                    _ => tabs[index].branch.clone(),
                })
            }
            None if missing => Some(MISSING.to_string()),
            None => facts.branch,
        };
        // His name for a repository's own folder; a worktree's folder has only its own.
        let folder_label = settings.name_of(folder).to_string();
        let mut tip: Vec<String> = name.map(str::to_string).into_iter().collect();
        tip.push(folder_label.clone());
        tip.push(crate::session::shown_path(folder));
        tip.extend(branch.clone());
        StripTab {
            folder: folder.to_string(),
            repository: repository.to_string(),
            badge: badge_letters(settings.name_of(repository)),
            label: branch.unwrap_or(folder_label),
            tip: tip.join("\n"),
            colour: (session.is_some() || is_open(repository)).then(|| inks.colour(folder)),
            session,
            in_front: session == Some(source.active),
            missing,
            repository_prefix: None,
            closable: false,
            drag,
            branch: checked_out.filter(|branch| branch != DETACHED).unwrap_or_default(),
            is_default: session.map_or(facts.is_main, |index| tabs[index].is_default),
            foreign: session.is_none() && !is_open(repository),
        }
    };

    let pinned: Vec<StripTab> = settings
        .pinned
        .iter()
        .map(|pin| {
            let tab = tab_of(&pin.repository, &pin.path, None, ListId::Pinned);
            StripTab { repository_prefix: Some(settings.name_of(&pin.repository).to_string()), closable: tab.session.is_some(), ..tab }
        })
        .collect();

    // The tabs below the pinned row, in the order they are drawn within a group. A session is left
    // out below only when a pinned tab or a row's tab took it, so every tab is drawn somewhere.
    let mut taken = vec![false; source.sessions.len()];
    let mut take = |tab: &StripTab| {
        if let Some(index) = tab.session {
            taken[index] = true;
        }
    };
    pinned.iter().for_each(&mut take);
    let session_tab = |path: &str| StripTab { closable: true, ..tab_of(open, path, None, ListId::Worktrees) };
    let mut below: Vec<StripTab> = Vec::new();
    let picked = settings.picked_set();
    if let Some(set) = picked {
        // A pinned row is drawn in the pinned row only.
        for item in set.items.iter().filter(|item| !settings.is_pinned(item.folder())) {
            let tab = tab_of(&item.repository, item.folder(), item.name.as_deref(), ListId::Set(set.id));
            take(&tab);
            below.push(tab);
        }
    }
    for (index, session) in source.sessions.iter().enumerate() {
        // Option A: in a workspace, only what he opened himself, the tab in front, and a tab with
        // a job running (it would otherwise vanish while the busy chip names the job).
        let shown = picked.is_none() || session.opened_by_hand || session.busy || index == source.active;
        if shown && !taken[index] {
            below.push(session_tab(session.path));
        }
    }

    // One group per repository, a tab matched to it by its repository's folder, in the order the
    // repositories first appear.
    let mut groups: Vec<TabGroup> = Vec::new();
    for tab in below {
        match groups.iter_mut().find(|group| same_repository_path(&group.repository, &tab.repository)) {
            Some(group) => group.tabs.push(tab),
            None => {
                let (kind, org) = kind_and_org(source, &tab.repository);
                let label = group_name(source, &tab.repository);
                groups.push(TabGroup { repository: tab.repository.clone(), kind, org, label, tabs: vec![tab] });
            }
        }
    }
    if !settings.group_by_kind_off {
        // Stable: the kinds' order, organisations by name ignoring case with none last in its kind,
        // then the label ignoring case, so Backend repositories sit together.
        groups.sort_by_cached_key(|group| {
            (group.kind, group.org.is_none(), group.org.as_deref().map(str::to_lowercase), group.label.to_lowercase())
        });
    }
    let labels = !groups.is_empty();
    let front_share = front_share_of(&pinned, &groups);
    Strip { pinned, groups, labels, front_share }
}

/// The title row's chips: none while there is no set, else All and then the sets in order.
fn chip_rows(source: &ModelSource) -> Vec<ChipRow> {
    let sets = &source.settings.sets;
    if sets.is_empty() {
        return Vec::new();
    }
    let picked = source.settings.picked_set().map(|set| set.id);
    let all = ChipRow {
        id: None,
        name: "All".to_string(),
        icon: Icon::ListFlat,
        colour: None,
        rows: source.repositories.len(),
        picked: picked.is_none(),
    };
    let sets = sets.iter().map(|set| ChipRow {
        id: Some(set.id),
        name: set.name.clone(),
        icon: set_icon(set.icon),
        colour: Some(set.colour),
        rows: set.items.len(),
        picked: picked == Some(set.id),
    });
    std::iter::once(all).chain(sets).collect()
}

/// The window's title: `GitCthulhu | ‹workspace› | ‹repository› › ‹place›`, without the workspace
/// under All. The place is his name for the row when the tab in front is one, else the folder's
/// name; it is left out for the repository's own folder with no name of his, which the repository
/// says already.
fn window_title(source: &ModelSource, picked: Option<&WorkingSet>) -> String {
    const APP: &str = "GitCthulhu";
    let Some(front) = source.sessions.get(source.active).map(|session| session.path) else {
        return APP.to_string();
    };
    let own_folder = source.repository.is_none_or(|repository| same_repository_path(repository, front));
    let named = picked.and_then(|set| set.item(front)).and_then(|item| item.name.as_deref());
    let place = match (named, own_folder) {
        (Some(name), _) => Some(name),
        (None, true) => None,
        (None, false) => Some(folder_name(front)),
    };
    let repository = source.settings.name_of(source.repository.unwrap_or(front));
    let tab = match place {
        Some(place) => format!("{repository} \u{203a} {place}"),
        None => repository.to_string(),
    };
    match picked {
        Some(set) => format!("{APP} | {} | {tab}", set.name),
        None => format!("{APP} | {tab}"),
    }
}

/// What was read of the repository at `repository`, if a read has found anything.
pub(crate) fn glance_in<'a>(
    glances: &'a [(String, Option<RepositoryGlance>)],
    repository: &str,
) -> Option<&'a RepositoryGlance> {
    let key = repository_key(repository);
    glances.iter().find(|(kept, _)| *kept == key).and_then(|(_, glance)| glance.as_ref())
}

/// A repository or a worktree the Add window offers: the row it would become, and its branch (empty
/// when nothing has been read of it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    pub item: WorkingSetItem,
    pub branch: String,
}

/// Every listed repository, in order, each followed by its worktrees: the open one's from what is
/// loaded, a closed one's from its glance, and one not read yet by itself. A folder shows once:
/// - the open repository may itself be a linked worktree whose main worktree is also listed: its
///   whole list is then offered as that main repository's;
/// - a folder that is a linked worktree of a listed repository is offered only as that, even when
///   it is listed itself; otherwise the first mention wins.
pub(crate) fn places(source: &ModelSource) -> Vec<Place> {
    let listed = source.repositories;
    let is_open = |repository: &str| source.repository.is_some_and(|open| same_repository_path(open, repository));
    // The listed repository the loaded worktrees are offered under.
    let owner_of_loaded = source.repository.map(|open| {
        let main = source.catalogue.iter().find(|entry| entry.is_main);
        match main {
            Some(main) if !same_repository_path(&main.path, open) => listed
                .iter()
                .find(|repository| same_repository_path(repository, &main.path))
                .map_or(open, String::as_str),
            _ => open,
        }
    });
    let loaded_branch =
        |entry: &Worktree| if entry.branch.is_empty() { DETACHED.to_string() } else { entry.branch.clone() };
    // The worktrees to offer after a repository's own folder.
    let worktrees = |repository: &str| -> Vec<(String, String)> {
        if owner_of_loaded.is_some_and(|owner| same_repository_path(owner, repository)) {
            return source
                .catalogue
                .iter()
                .filter(|entry| !same_repository_path(&entry.path, repository))
                .map(|entry| (entry.path.clone(), loaded_branch(entry)))
                .collect();
        }
        if is_open(repository) {
            // Offered as its main repository's.
            return Vec::new();
        }
        glance_in(source.glances, repository).map_or_else(Vec::new, |glance| {
            glance
                .linked
                .iter()
                .filter(|entry| !same_repository_path(&entry.path, repository))
                .map(|entry| (entry.path.clone(), head_branch(&entry.head).unwrap_or_default()))
                .collect()
        })
    };
    // Each listed repository's worktrees, once; and which folders are some repository's worktree, by
    // key, with the keys of the repositories that claim them: no scan of one list per entry of another.
    let own_worktrees: Vec<Vec<(String, String)>> = listed.iter().map(|repository| worktrees(repository)).collect();
    let mut claimed: HashMap<String, Vec<String>> = HashMap::new();
    for (repository, linked) in listed.iter().zip(&own_worktrees) {
        let owner = repository_key(repository);
        for (path, _) in linked {
            claimed.entry(repository_key(path)).or_default().push(owner.clone());
        }
    }
    // The first loaded worktree of a folder is the one read.
    let mut loaded_at: HashMap<String, &Worktree> = HashMap::new();
    for entry in source.catalogue {
        loaded_at.entry(repository_key(&entry.path)).or_insert(entry);
    }

    let mut offered: Vec<Place> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut push = |item: WorkingSetItem, branch: String| {
        if seen.insert(repository_key(item.folder())) {
            offered.push(Place { item, branch });
        }
    };
    for (repository, linked) in listed.iter().zip(own_worktrees) {
        let key = repository_key(repository);
        let linked_elsewhere = claimed.get(&key).is_some_and(|owners| owners.iter().any(|owner| *owner != key));
        if !linked_elsewhere {
            let branch = match loaded_at.get(&key) {
                Some(entry) if !is_open(repository) => loaded_branch(entry),
                _ => folder_facts(source, repository, repository).branch.unwrap_or_default(),
            };
            push(WorkingSetItem::new(repository, repository), branch);
        }
        for (path, branch) in linked {
            push(WorkingSetItem::new(repository, &path), branch);
        }
    }
    offered
}

/// The branch a read found, `(detached)`, or nothing when the read could not tell.
fn head_branch(head: &GlanceHead) -> Option<String> {
    match head {
        GlanceHead::Branch(name) => Some(name.clone()),
        GlanceHead::Detached => Some(DETACHED.to_string()),
        GlanceHead::Unknown => None,
    }
}

/// What is known of one folder of a repository, without asking git: a pin and a row of the
/// Repositories list or of a working set read it the same way, so they cannot disagree.
struct FolderFacts {
    /// `None` when it is not known.
    branch: Option<String>,
    /// Of the repository's own folder; `0` for a worktree, and when unknown.
    worktrees: usize,
    /// The repository's own folder, once a read has shown it.
    is_main: bool,
    /// Nothing lists it any more.
    missing: bool,
}

/// The open repository is read from what is loaded; a closed one from its glance, if one has come.
/// A worktree is missing when the loaded list (or the glance) is there and lacks it: before that
/// nothing is known to be gone.
fn folder_facts(source: &ModelSource, repository: &str, folder: &str) -> FolderFacts {
    let unknown = FolderFacts { branch: None, worktrees: 0, is_main: false, missing: false };
    let whole = same_repository_path(repository, folder);
    if source.repository.is_some_and(|open| same_repository_path(open, repository)) {
        if whole {
            return FolderFacts {
                branch: open_repository_branch(source),
                worktrees: source.catalogue.len(),
                is_main: true,
                missing: false,
            };
        }
        return match source.catalogue.iter().find(|entry| same_path(&entry.path, folder)) {
            Some(entry) => FolderFacts {
                branch: Some(if entry.branch.is_empty() { DETACHED.to_string() } else { entry.branch.clone() }),
                is_main: entry.is_main,
                ..unknown
            },
            None => FolderFacts { missing: !source.catalogue.is_empty(), ..unknown },
        };
    }
    let Some(glance) = glance_in(source.glances, repository) else {
        return unknown;
    };
    if whole {
        FolderFacts { branch: head_branch(&glance.head), worktrees: glance.worktrees(), is_main: true, ..unknown }
    } else if let Some(entry) = glance.linked.iter().find(|entry| same_repository_path(&entry.path, folder)) {
        FolderFacts { branch: head_branch(&entry.head), ..unknown }
    } else {
        FolderFacts { missing: true, ..unknown }
    }
}

/// A pin of a repository that is not open, as far as a read of its `.git` folder tells: nothing
/// is known before a read, the folder is missing when a read lists neither it nor a linked
/// worktree there, and the branch comes from that read.
fn foreign_pin(source: &ModelSource, pin: &core_domain::PinnedWorktree) -> WorktreeRow {
    let mut row = WorktreeRow {
        path: pin.path.clone(),
        name: folder_name(&pin.path).to_string(),
        branch: String::new(),
        colour: None,
        repository: pin.repository.clone(),
        badge: badge_letters(source.settings.name_of(&pin.repository)),
        is_default: false,
        locked: None,
        has_tab: false,
        in_front: false,
        in_set: false,
        pinned: true,
        foreign: true,
        missing: false,
        ahead: 0,
        behind: 0,
    };
    let facts = folder_facts(source, &pin.repository, &pin.path);
    row.branch = facts.branch.unwrap_or_default();
    row.is_default = facts.is_main;
    row.missing = facts.missing;
    row
}

/// The Repositories list as rows: the saved order, or by name ignoring case; with grouping on, in
/// the kinds' order and that order inside each kind, and the groups over them. The open repository
/// is read from what is loaded; a closed one from its glance, if one has come.
fn repository_rows(source: &ModelSource) -> (Vec<RepositoryRow>, Vec<KindGroup>) {
    let rows = source
        .repositories
        .iter()
        .map(|path| {
            let name = source.settings.name_of(path).to_string();
            let current = source.repository.is_some_and(|open| same_repository_path(open, path));
            let facts = folder_facts(source, path, path);
            let has_branch = facts.branch.is_some();
            let top_names = glance_in(source.glances, path).map_or(&[][..], |glance| glance.top_names.as_slice());
            let mut row = row_of(path, path, name, facts, current);
            row.kind = source.settings.kind_of(path, top_names);
            row.badge = badge_letters(&row.name);
            // A row under his name with no branch to show says its whole folder, not only the one above it.
            if !has_branch && source.settings.chosen_name(path).is_some() {
                row.second_line = crate::session::shown_path(path);
            }
            row
        })
        .collect();
    let rows = sorted_by_name_if_asked(source, rows);
    if source.settings.group_by_kind_off {
        return (rows, Vec::new());
    }
    let settings = source.settings;
    in_groups(settings, rows, |kind, org, split| {
        if split {
            settings.folded_orgs.iter().any(|fold| fold.is(kind, org))
        } else {
            settings.folded_kinds.contains(&kind)
        }
    })
}

/// `rows` in the kinds' order, each kind's in the order given, and the groups over them. `is_folded`
/// is asked of each group: its kind, its organisation, and whether the kind is split.
fn in_groups(
    settings: &SidebarSettings,
    rows: Vec<RepositoryRow>,
    is_folded: impl Fn(RepoKind, Option<&str>, bool) -> bool,
) -> (Vec<RepositoryRow>, Vec<KindGroup>) {
    let mut rows: Vec<(RepositoryRow, Option<String>)> = rows
        .into_iter()
        .map(|row| {
            let org = settings.org_of(&row.repository, row.kind);
            (row, org)
        })
        .collect();
    // A kind is split when its repositories do not share one organisation (none counts as one);
    // only Backend and Frontend have any.
    let split: Vec<RepoKind> = RepoKind::ALL
        .into_iter()
        .filter(|kind| {
            let mut orgs = rows.iter().filter(|(row, _)| row.kind == *kind).map(|(_, org)| org.as_deref());
            orgs.next().is_some_and(|first| orgs.any(|org| !same_org(org, first)))
        })
        .collect();
    let shown_org = |kind: RepoKind, org: &Option<String>| if split.contains(&kind) { org.clone() } else { None };
    // Stable: inside a group the order just made stands.
    rows.sort_by_cached_key(|(row, org)| {
        let org = shown_org(row.kind, org);
        (row.kind, split.contains(&row.kind) && org.is_none(), org.map(|org| org.to_lowercase()))
    });
    let mut groups: Vec<KindGroup> = Vec::new();
    for (at, (row, org)) in rows.iter().enumerate() {
        let org = shown_org(row.kind, org);
        match groups.last_mut() {
            Some(group) if group.kind == row.kind && same_org(group.org.as_deref(), org.as_deref()) => group.rows.end = at + 1,
            _ => {
                let is_split = split.contains(&row.kind);
                let folded = is_folded(row.kind, org.as_deref(), is_split);
                groups.push(KindGroup {
                    kind: row.kind,
                    label: group_label(row.kind, org.as_deref()),
                    org,
                    split: is_split,
                    rows: at..at + 1,
                    folded,
                });
            }
        }
    }
    (rows.into_iter().map(|(row, _)| row).collect(), groups)
}

/// The runs of one repository in `rows`, which [`set_rows`] keeps together.
fn repository_blocks(source: &ModelSource, set: &WorkingSet, rows: &[RepositoryRow]) -> Vec<RepositoryBlock> {
    let mut blocks: Vec<RepositoryBlock> = Vec::new();
    for (at, row) in rows.iter().enumerate() {
        match blocks.last_mut() {
            Some(block) if same_repository_path(&block.repository, &row.repository) => block.rows.end = at + 1,
            _ => blocks.push(RepositoryBlock {
                repository: row.repository.clone(),
                label: group_name(source, &row.repository),
                rows: at..at + 1,
                folded: set.folded_repositories.iter().any(|folded| same_repository_path(folded, &row.repository)),
            }),
        }
    }
    blocks
}

/// A working set's rows, in its own order or by the names shown but each repository's together, and
/// when it is grouped the kinds' groups over them, as under All. Only the row the window is on is outlined.
fn set_rows(source: &ModelSource, set: &WorkingSet) -> (Vec<RepositoryRow>, Vec<KindGroup>) {
    let front = source.sessions.get(source.active).map(|session| session.path);
    let outlined = set.outlined(front).map(WorkingSetItem::folder);
    let rows = set
        .items
        .iter()
        .map(|item| {
            let folder = item.folder();
            let facts = folder_facts(source, &item.repository, folder);
            let current = outlined.is_some_and(|outlined| same_repository_path(outlined, folder));
            let top_names = glance_in(source.glances, &item.repository).map_or(&[][..], |glance| glance.top_names.as_slice());
            // His name for the row here, else his name for the repository (on its own row), else the folder's.
            let name = item.name.clone().unwrap_or_else(|| source.settings.name_of(folder).to_string());
            let mut row = row_of(&item.repository, folder, name, facts, current);
            row.kind = source.settings.kind_of(&item.repository, top_names);
            row.badge = badge_letters(source.settings.name_of(&item.repository));
            row
        })
        .collect();
    let rows = sorted_by_name_if_asked(source, rows);
    let rows: Vec<RepositoryRow> = core_domain::by_repository(rows, |row| &row.repository).into_iter().flatten().collect();
    if !set.grouped {
        return (rows, Vec::new());
    }
    in_groups(source.settings, rows, |kind, org, _| set.folded.iter().any(|fold| fold.is(kind, org)))
}

/// One row, for a repository (`folder` is its own) or for one of its worktrees.
fn row_of(repository: &str, folder: &str, name: String, facts: FolderFacts, current: bool) -> RepositoryRow {
    let is_worktree = !same_repository_path(repository, folder);
    let shown = crate::session::shown_path(folder);
    let FolderFacts { branch, worktrees, is_main: _, missing } = facts;
    // A worktree has no folder worth showing in place of a branch: its own is in the tip.
    let second_line = match (&branch, is_worktree) {
        (Some(branch), _) => branch.clone(),
        (None, false) => parent_folder(folder),
        (None, true) => String::new(),
    };
    RepositoryRow {
        path: folder.to_string(),
        tip: match (&branch, missing) {
            (_, true) => format!("{shown}\nmissing"),
            (Some(branch), false) => format!("{shown}\n{branch}"),
            (None, false) => shown.clone(),
        },
        badge: badge_letters(folder_name(repository)),
        name,
        second_line,
        worktrees,
        current,
        repository: repository.to_string(),
        is_worktree,
        missing,
        // Set by the caller that knows the glance's names.
        kind: RepoKind::default(),
    }
}

fn sorted_by_name_if_asked(source: &ModelSource, mut rows: Vec<RepositoryRow>) -> Vec<RepositoryRow> {
    if source.settings.repository_sort == ListSort::Name {
        // Stable: two with the same name keep their saved places.
        rows.sort_by_cached_key(|row| row.name.to_lowercase());
    }
    rows
}

/// The branch the open repository's own folder has checked out: from its tab when it has one,
/// else from the worktree list. `None` while neither is loaded.
fn open_repository_branch(source: &ModelSource) -> Option<String> {
    let root = source.repository?;
    let from_tab = source
        .sessions
        .iter()
        .find(|session| same_repository_path(session.path, root))
        .and_then(|session| session.head())
        .map(|branch| branch.name.clone());
    from_tab.or_else(|| {
        source
            .catalogue
            .iter()
            .find(|entry| same_repository_path(&entry.path, root))
            .map(|entry| if entry.branch.is_empty() { DETACHED.to_string() } else { entry.branch.clone() })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{
        all_three, app_opened_from, app_opened_with, app_remembering, catalogued_app, land, linked,
        load_catalogue_list, push_session, FIRST, SECOND, THIRD,
    };
    use crate::app::{GitApp, Message};
    use core_domain::{AppSettings, PinnedWorktree, WorktreeArrangement};

    const FOURTH: &str = r"D:\fourth";

    fn arrange(app: &mut GitApp, order: &[&str]) {
        app.settings.sidebar.arrangements.push(WorktreeArrangement {
            repository: FIRST.to_string(),
            order: order.iter().map(|path| path.to_string()).collect(),
            hidden: Vec::new(),
        });
    }

    fn paths(app: &GitApp) -> Vec<&str> {
        app.sessions.iter().map(|session| session.path.as_str()).collect()
    }

    fn row_paths<'a>(rows: impl Iterator<Item = &'a WorktreeRow>) -> Vec<&'a str> {
        rows.map(|row| row.path.as_str()).collect()
    }

    #[test]
    fn badges_take_two_letters_from_the_names_parts() {
        assert_eq!(badge_letters("ISL-Backend"), "IB");
        assert_eq!(badge_letters("gd-forkbridge"), "GF");
        assert_eq!(badge_letters("ISL.Azure.Infrastructure"), "IA");
        assert_eq!(badge_letters("Backend"), "BA");
        assert_eq!(badge_letters("t3code"), "T3");
        assert_eq!(badge_letters("gd-obsidian-codespace"), "GO");
        assert_eq!(badge_letters("x"), "X");
        assert_eq!(badge_letters(""), "");
        assert_eq!(badge_letters("--"), "");
    }

    #[test]
    fn the_worktree_list_arrives_in_his_order() {
        let mut app = catalogued_app();
        arrange(&mut app, &[THIRD, FIRST]);

        load_catalogue_list(&mut app, all_three());

        let listed: Vec<&str> = app.worktree_catalogue.iter().map(|entry| entry.path.as_str()).collect();
        assert_eq!(listed, vec![THIRD, FIRST, SECOND]);
    }

    #[test]
    fn tabs_follow_the_order_and_the_front_tab_stays_in_front() {
        let mut app = app_opened_from(FIRST);
        push_session(&mut app, SECOND);
        app.active = 1;
        arrange(&mut app, &[SECOND, FIRST]);

        load_catalogue_list(&mut app, all_three());

        assert_eq!(paths(&app), vec![SECOND, FIRST]);
        assert_eq!(app.active, 0, "SECOND was in front and still is");
        assert_eq!(app.repository_root().as_deref(), Some(FIRST));
    }

    #[test]
    fn tabs_for_folders_git_does_not_list_keep_their_order_after_the_listed_ones() {
        let mut app = app_opened_from(FIRST);
        push_session(&mut app, FOURTH);
        push_session(&mut app, SECOND);
        push_session(&mut app, r"D:\fifth");
        arrange(&mut app, &[SECOND, FIRST]);

        load_catalogue_list(&mut app, all_three());

        assert_eq!(paths(&app), vec![SECOND, FIRST, FOURTH, r"D:\fifth"]);
    }

    #[test]
    fn a_newly_opened_tab_lands_at_its_worktrees_place() {
        let mut app = app_opened_from(FIRST);
        push_session(&mut app, SECOND);
        arrange(&mut app, &[THIRD, FIRST, SECOND]);
        load_catalogue_list(&mut app, all_three());

        let _ = app.update(Message::OpenWorktree(THIRD.to_string()));
        land(&mut app, THIRD);

        assert_eq!(paths(&app), vec![THIRD, FIRST, SECOND]);
        assert_eq!(app.sessions[app.active].path, THIRD, "the new tab is in front");
    }

    #[test]
    fn restored_tabs_end_in_the_order_not_the_order_saved_with_them() {
        let mut app = app_remembering(&[FIRST, THIRD, SECOND], SECOND);
        arrange(&mut app, &[SECOND, THIRD, FIRST]);

        load_catalogue_list(&mut app, all_three());
        land(&mut app, THIRD);
        land(&mut app, SECOND);

        assert_eq!(paths(&app), vec![SECOND, THIRD, FIRST]);
        assert_eq!(app.sessions[app.active].path, SECOND, "the remembered tab is in front");
    }

    #[test]
    fn the_model_sorts_worktrees_into_groups() {
        let mut app = catalogued_app();
        app.worktree_catalogue.push(linked(FOURTH, "spare", false));
        app.settings.sidebar.pin(FIRST, THIRD);
        app.settings.sidebar.hide(FIRST, FOURTH);

        app.rebuild_sidebar();

        let model = &app.sidebar;
        assert_eq!(row_paths(model.pinned.iter()), vec![THIRD]);
        let pin = &model.pinned[0];
        assert!(pin.pinned && !pin.has_tab && !pin.foreign && !pin.missing);
        assert_eq!(row_paths(model.open()), vec![FIRST, SECOND]);
        assert_eq!(row_paths(model.other()), Vec::<&str>::new());
        assert_eq!(row_paths(model.unopened()), vec![THIRD]);
        assert_eq!(row_paths(model.hidden.iter()), vec![FOURTH]);
        assert!(!model.shown.iter().any(|row| row.path == FOURTH));
        let first = &model.shown[0];
        assert!(first.is_default && first.in_front && first.has_tab);
        assert_eq!(first.name, "first");
        assert_eq!(first.branch, "main");
        assert_eq!(first.badge, "FI");
        assert_eq!(first.repository, FIRST);
        assert_eq!(model.tabs.len(), app.sessions.len());
        assert!(model.tabs[0].is_default);
        assert!(!model.tabs[1].is_default);
    }

    #[test]
    fn a_pin_of_another_repository_is_a_row_without_a_read() {
        let mut app = catalogued_app();
        app.settings.sidebar.pinned.push(PinnedWorktree {
            repository: r"D:\elsewhere".to_string(),
            path: r"D:\elsewhere\wt".to_string(),
        });

        app.rebuild_sidebar();

        let pin = &app.sidebar.pinned[0];
        assert!(pin.foreign && pin.pinned && !pin.missing && !pin.has_tab && !pin.in_front && !pin.is_default);
        assert_eq!(pin.branch, "");
        assert_eq!(pin.colour, None);
        assert_eq!(pin.repository, r"D:\elsewhere");
        assert_eq!(pin.badge, "EL");
        assert_eq!(pin.name, "wt");
    }

    #[test]
    fn a_worktree_git_no_longer_lists_is_pruned_but_its_pin_stays() {
        let mut app = catalogued_app();
        let gone = r"D:\gone";
        arrange(&mut app, &[gone, THIRD]);
        app.settings.sidebar.arrangements[0].hidden.push(gone.to_string());
        app.settings.sidebar.pinned.push(PinnedWorktree {
            repository: FIRST.to_string(),
            path: gone.to_string(),
        });

        load_catalogue_list(&mut app, all_three());

        let arrangement = &app.settings.sidebar.arrangements[0];
        assert_eq!(arrangement.order, vec![THIRD]);
        assert!(arrangement.hidden.is_empty());
        let pin = &app.sidebar.pinned[0];
        assert_eq!(pin.path, gone);
        assert!(pin.missing && pin.pinned && !pin.foreign);
    }

    #[test]
    fn the_model_is_rebuilt_only_when_what_it_is_built_from_changes() {
        let mut app = catalogued_app();
        app.rebuild_sidebar();
        let built = app.sidebar.clone();

        // Nothing changed: the model is left as it stands (the marker would be rebuilt away).
        app.sidebar.shown.clear();
        app.rebuild_sidebar();
        assert!(app.sidebar.shown.is_empty(), "no input moved, so nothing was built again");
        app.sidebar = built;

        let mut seen = vec![app.sidebar.clone()];
        let mut moved = |app: &mut GitApp, what: &str| {
            app.rebuild_sidebar();
            assert!(!seen.contains(&app.sidebar), "{what} did not reach the model");
            seen.push(app.sidebar.clone());
        };
        app.settings.sidebar.pin(FIRST, SECOND);
        moved(&mut app, "a pin");
        app.settings.sidebar.hide(FIRST, THIRD);
        moved(&mut app, "a hidden worktree");
        app.worktree_catalogue[0].branch = "renamed".to_string();
        moved(&mut app, "a branch in the list");
        app.active = 1;
        moved(&mut app, "the front tab");
        push_session(&mut app, THIRD);
        moved(&mut app, "a new tab");
    }

    fn branch(name: &str, head: bool, ahead: usize, behind: usize) -> core_domain::Branch {
        core_domain::Branch {
            name: name.to_string(),
            is_remote: false,
            is_head: head,
            tip: String::new(),
            ahead,
            behind,
        }
    }

    fn row<'a>(app: &'a GitApp, path: &str) -> &'a WorktreeRow {
        app.sidebar.shown.iter().find(|row| row.path == path).expect("listed")
    }

    #[test]
    fn a_worktree_row_carries_its_ahead_and_behind() {
        let mut app = catalogued_app();
        app.worktree_catalogue.push(linked(r"D:\detached", "", false));
        app.sessions[0].state.branches = vec![branch("main", true, 2, 1)];
        // SECOND's tab has "other" as a local branch that is not its head; THIRD has no tab.
        app.sessions[1].state.branches = vec![branch("feature", true, 0, 0), branch("other", false, 4, 3)];

        app.rebuild_sidebar();

        assert_eq!((row(&app, FIRST).ahead, row(&app, FIRST).behind), (2, 1), "its own tab's head");
        assert_eq!((row(&app, THIRD).ahead, row(&app, THIRD).behind), (4, 3), "another tab's branch of its name");
        assert_eq!((row(&app, r"D:\detached").ahead, row(&app, r"D:\detached").behind), (0, 0));
        app.worktree_catalogue.push(linked(r"D:\unknown", "nowhere", false));
        app.rebuild_sidebar();
        assert_eq!((row(&app, r"D:\unknown").ahead, row(&app, r"D:\unknown").behind), (0, 0));
    }

    #[test]
    fn the_model_rebuilds_when_ahead_or_behind_change() {
        let mut app = catalogued_app();
        let key = app.active_key();
        let _ = app.update(Message::RepositoryLoaded(
            key.clone(),
            vec![core_domain::ViewEvent::BranchesUpdated(vec![branch("main", true, 0, 0)])],
        ));
        assert_eq!(row(&app, FIRST).ahead, 0);

        let _ = app.update(Message::RepositoryLoaded(
            key,
            vec![core_domain::ViewEvent::BranchesUpdated(vec![branch("main", true, 3, 5)])],
        ));

        assert_eq!((row(&app, FIRST).ahead, row(&app, FIRST).behind), (3, 5));
    }

    #[test]
    fn a_hand_edited_sidebar_is_tidy_in_the_window() {
        let mut settings = AppSettings { recent_repositories: vec![FIRST.to_string()], ..AppSettings::default() };
        settings.sidebar.pinned = vec![
            PinnedWorktree { repository: FIRST.to_string(), path: SECOND.to_string() },
            PinnedWorktree { repository: r"D:\unlisted".to_string(), path: r"D:\unlisted\wt".to_string() },
        ];

        let app = app_opened_with(FIRST, settings);

        assert_eq!(
            app.settings.sidebar.pinned,
            vec![PinnedWorktree { repository: FIRST.to_string(), path: SECOND.to_string() }]
        );
    }

    #[test]
    fn the_open_repositorys_arrangement_survives_even_if_it_is_not_listed() {
        // The open folder is missing from the saved list; its pins and order must still stand.
        let mut settings = AppSettings::default();
        settings.sidebar.pinned = vec![PinnedWorktree { repository: FIRST.to_string(), path: SECOND.to_string() }];
        settings.sidebar.arrangements = vec![WorktreeArrangement {
            repository: FIRST.to_string(),
            order: vec![THIRD.to_string(), SECOND.to_string()],
            hidden: vec![],
        }];
        let before = settings.sidebar.clone();
        assert!(settings.recent_repositories.is_empty());

        let app = app_opened_with(FIRST, settings);

        assert_eq!(app.settings.sidebar, before, "nothing of the open repository was tidied away");
        assert!(
            app.settings.recent_repositories.is_empty(),
            "tidying must not list the repository: {:?}",
            app.settings.recent_repositories
        );
    }

    // ---- The Repositories section's rows ----

    #[test]
    fn the_parent_folder_drops_the_last_name() {
        assert_eq!(parent_folder(r"D:\Repos\ISL\ISL-Backend\"), r"D:\Repos\ISL");
        assert_eq!(parent_folder("/home/me/repo"), crate::session::shown_path("/home/me"));
        assert_eq!(parent_folder("repo"), "");
        let mixed = parent_folder("C:/Users/me\\wt/docs");
        assert_eq!(mixed, if cfg!(windows) { r"C:\Users\me\wt" } else { "C:/Users/me\\wt" }, "as paths are shown");
    }

    fn glanced(app: &mut GitApp, repository: &str, glance: Option<core_domain::RepositoryGlance>) {
        let _ = app.update(Message::SidebarGlanced(vec![(core_domain::repository_key(repository), glance)]));
    }

    fn glance_of_branch(head: core_domain::GlanceHead, linked: usize) -> core_domain::RepositoryGlance {
        core_domain::RepositoryGlance {
            head,
            linked: (0..linked)
                .map(|n| core_domain::WorktreeGlance { path: format!(r"D:\wt\{n}"), head: core_domain::GlanceHead::Unknown })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn the_open_repositorys_row_comes_from_what_is_loaded() {
        let mut app = catalogued_app();
        app.settings.recent_repositories = vec![FIRST.to_string()];
        app.sessions[0].state.branches = vec![branch("trunk", true, 0, 0)];

        app.rebuild_sidebar();

        assert_eq!(
            app.sidebar.repositories,
            vec![RepositoryRow {
                path: FIRST.to_string(),
                name: "first".to_string(),
                badge: "FI".to_string(),
                second_line: "trunk".to_string(),
                tip: format!("{}\ntrunk", crate::session::shown_path(FIRST)),
                worktrees: 3,
                current: true,
                repository: FIRST.to_string(),
                is_worktree: false,
                missing: false,
                kind: RepoKind::Other,
            }]
        );
        assert!(app.glances.is_empty(), "no glance was needed");
    }

    #[test]
    fn a_closed_repositorys_row_comes_from_its_glance() {
        use core_domain::GlanceHead::{Branch, Detached};
        let mut app = catalogued_app();
        app.settings.recent_repositories =
            [FIRST, r"D:\closed\one", r"D:\closed\two", r"D:\closed\three"].map(str::to_string).to_vec();
        glanced(&mut app, r"D:\closed\one", Some(glance_of_branch(Branch("feature-ui".to_string()), 2)));
        glanced(&mut app, r"D:\closed\two", Some(glance_of_branch(Detached, 0)));

        app.rebuild_sidebar();

        let rows = &app.sidebar.repositories;
        assert_eq!((rows[1].second_line.as_str(), rows[1].worktrees, rows[1].current), ("feature-ui", 3, false));
        assert_eq!((rows[1].name.as_str(), rows[1].badge.as_str()), ("one", "ON"));
        assert_eq!((rows[2].second_line.as_str(), rows[2].worktrees), ("(detached)", 1));
        assert_eq!((rows[3].second_line.as_str(), rows[3].worktrees), (r"D:\closed", 0), "no glance: where it lives");
        // The tip has the whole of both lines: the row may cut either.
        assert_eq!(rows[1].tip, "D:\\closed\\one\nfeature-ui");
        assert_eq!(rows[3].tip, r"D:\closed\three", "the folder is in the path already");
    }

    #[test]
    fn a_glance_arriving_redraws_the_repository_rows() {
        let mut app = catalogued_app();
        app.settings.recent_repositories = vec![FIRST.to_string(), r"D:\closed\one".to_string()];
        app.rebuild_sidebar();
        assert_eq!(app.sidebar.repositories[1].second_line, r"D:\closed");

        glanced(&mut app, r"D:\closed\one", Some(glance_of_branch(core_domain::GlanceHead::Branch("dev".to_string()), 1)));
        assert_eq!(app.sidebar.repositories[1].second_line, "dev");
        assert_eq!(app.sidebar.repositories[1].worktrees, 2);

        glanced(&mut app, r"D:\closed\one", Some(glance_of_branch(core_domain::GlanceHead::Branch("dev".to_string()), 3)));
        assert_eq!(app.sidebar.repositories[1].worktrees, 4, "the same branch with more worktrees");

        glanced(&mut app, r"D:\closed\one", None);
        assert_eq!(app.sidebar.repositories[1].second_line, r"D:\closed");
    }

    #[test]
    fn repositories_sorted_by_name_ignore_case_and_keep_the_saved_order() {
        let mut app = catalogued_app();
        let saved = [r"D:\x\charlie", r"D:\x\Alpha", r"D:\x\bravo"].map(str::to_string).to_vec();
        app.settings.recent_repositories = saved.clone();
        let names = |app: &GitApp| -> Vec<String> { app.sidebar.repositories.iter().map(|row| row.name.clone()).collect() };

        app.rebuild_sidebar();
        assert_eq!(names(&app), vec!["charlie", "Alpha", "bravo"], "the saved order");

        let _ = app.update(Message::RepositorySortChosen(core_domain::ListSort::Name));
        assert_eq!(names(&app), vec!["Alpha", "bravo", "charlie"]);
        assert_eq!(app.settings.recent_repositories, saved, "the saved order is not rewritten by sorting");

        let _ = app.update(Message::RepositorySortChosen(core_domain::ListSort::Manual));
        assert_eq!(names(&app), vec!["charlie", "Alpha", "bravo"]);
    }

    /// An app whose sidebar edge is held, and where the pointer took hold of it.
    fn holding_the_edge(width: f32) -> (GitApp, f32) {
        let mut app = catalogued_app();
        let _ = app.update(Message::WindowResized(iced::Size::new(width, 900.0)));
        let _ = app.update(Message::SidebarEdgePressed);
        let from = app.sidebar_drag.expect("held").from_x;
        (app, from)
    }

    #[test]
    fn the_sidebar_drags_wider_and_the_graph_gives_the_room() {
        let (mut app, from) = holding_the_edge(1_400.0);
        let saved = counting_saves(&mut app);
        let (explorer, grid) = (app.explorer_width(), app.grid_width());

        let _ = app.update(Message::SidebarEdgeMoved { x: from + 60.0 });
        let _ = app.update(Message::SidebarEdgeMoved { x: from + 100.0 });
        assert_eq!(app.shown_sidebar_width(), 336.0);
        assert_eq!(app.grid_width(), grid - 100.0);
        assert!((app.explorer_width() - explorer).abs() < 1.0, "the Explorer keeps its width");
        assert_eq!(saves(&saved, 0), 0, "nothing is saved while it moves");

        let _ = app.update(Message::PointerReleased);
        assert!(app.sidebar_drag.is_none());
        assert_eq!(app.settings.window_layout.sidebar_px, Some(336));
        assert_eq!(saves(&saved, 1), 1);

        let again = app_opened_with(FIRST, app.settings.clone());
        assert_eq!(again.shown_sidebar_width(), 336.0, "it is as it was left");
    }

    #[test]
    fn the_sidebars_width_stays_in_bounds_and_a_narrow_window_only_borrows_from_it() {
        let (mut app, from) = holding_the_edge(1_400.0);
        let _ = app.update(Message::SidebarEdgeMoved { x: from - 5_000.0 });
        assert_eq!(app.shown_sidebar_width(), 200.0);
        let _ = app.update(Message::SidebarEdgeMoved { x: from + 5_000.0 });
        assert_eq!(app.shown_sidebar_width(), 480.0);
        let _ = app.update(Message::PointerReleased);

        let _ = app.update(Message::WindowResized(iced::Size::new(1_000.0, 900.0)));
        assert_eq!(app.shown_sidebar_width(), 400.0, "two fifths of the window at most");
        let _ = app.update(Message::WindowResized(iced::Size::new(300.0, 900.0)));
        assert_eq!(app.shown_sidebar_width(), 200.0, "but never below the least");
        let _ = app.update(Message::WindowResized(iced::Size::new(1_400.0, 900.0)));
        assert_eq!(app.shown_sidebar_width(), 480.0, "the choice was kept");
    }

    #[test]
    fn dragging_a_borrowed_width_starts_from_where_the_edge_is() {
        let (mut app, from) = holding_the_edge(1_400.0);
        let _ = app.update(Message::SidebarEdgeMoved { x: from + 5_000.0 });
        let _ = app.update(Message::PointerReleased);
        let _ = app.update(Message::WindowResized(iced::Size::new(1_000.0, 900.0)));

        let _ = app.update(Message::SidebarEdgePressed);
        let from = app.sidebar_drag.expect("held").from_x;
        let _ = app.update(Message::SidebarEdgeMoved { x: from - 50.0 });
        assert_eq!(app.shown_sidebar_width(), 350.0, "50 less than the 400 it was drawn at");
    }

    #[test]
    fn pulling_a_borrowed_width_outward_keeps_the_choice() {
        let (mut app, from) = holding_the_edge(1_400.0);
        let _ = app.update(Message::SidebarEdgeMoved { x: from + 5_000.0 });
        let _ = app.update(Message::PointerReleased);
        // Two fifths of this one is not a whole number.
        let _ = app.update(Message::WindowResized(iced::Size::new(1_001.0, 900.0)));

        let _ = app.update(Message::SidebarEdgePressed);
        let from = app.sidebar_drag.expect("held").from_x;
        let _ = app.update(Message::SidebarEdgeMoved { x: from + 10.0 });
        let _ = app.update(Message::PointerReleased);
        assert_eq!(app.shown_sidebar_width(), 400.0, "there is no more room to give");
        let _ = app.update(Message::WindowResized(iced::Size::new(1_400.0, 900.0)));
        assert_eq!(app.shown_sidebar_width(), 480.0, "nothing moved, so nothing was chosen");
    }

    #[test]
    fn the_explorers_own_bounds_come_before_its_width() {
        let (mut app, from) = holding_the_edge(1_200.0);
        let _ = app.update(Message::SidebarEdgeMoved { x: from + 5_000.0 });
        assert!((app.explorer_width() - app.grid_width() * 0.36).abs() < 1.0, "it gives way before the graph is squeezed out");
        let _ = app.update(Message::SidebarEdgeMoved { x: from });
        assert!((app.explorer_width() - 280.0).abs() < 1.0, "and has its width back with the room");
    }

    #[test]
    fn a_repository_opening_while_the_edge_is_held_keeps_the_drag() {
        let (mut app, from) = holding_the_edge(1_400.0);
        let _ = app.update(Message::SidebarEdgeMoved { x: from + 60.0 });
        let _ = app.update(Message::RepositoryOpened(ELSEWHERE.to_string(), Ok(opened(Arc::new(populated_repo())))));
        assert_eq!(app.shown_sidebar_width(), 296.0);
        let _ = app.update(Message::SidebarEdgeMoved { x: from + 100.0 });
        let _ = app.update(Message::PointerReleased);
        assert_eq!(app.settings.window_layout.sidebar_px, Some(336));
    }

    #[test]
    fn a_click_on_the_sidebars_edge_moves_nothing_and_a_double_click_resets_it() {
        let (mut app, from) = holding_the_edge(1_400.0);
        let _ = app.update(Message::SidebarEdgeMoved { x: from + 3.0 });
        assert_eq!(app.shown_sidebar_width(), 236.0, "a jitter is not a drag");
        let _ = app.update(Message::SidebarEdgeMoved { x: from + 80.0 });
        let _ = app.update(Message::PointerReleased);
        assert_eq!(app.settings.window_layout.sidebar_px, Some(316));

        // The drag was not the first click of a double one.
        let _ = app.update(Message::SidebarEdgePressed);
        let _ = app.update(Message::PointerReleased);
        assert_eq!(app.shown_sidebar_width(), 316.0);
        let _ = app.update(Message::SidebarEdgePressed);
        let _ = app.update(Message::PointerReleased);
        assert_eq!(app.shown_sidebar_width(), 236.0);
        assert!((app.explorer_width() - 280.0).abs() < 1.0, "the Explorer keeps its width here too");
        assert_eq!(app.settings.window_layout.sidebar_px, None, "the standard width is not written down");
    }

    #[test]
    fn losing_the_window_lets_go_of_the_sidebars_edge() {
        let (mut app, from) = holding_the_edge(1_400.0);
        let _ = app.update(Message::SidebarEdgeMoved { x: from + 100.0 });
        let _ = app.update(Message::ListDragCancelled);
        let _ = app.update(Message::SidebarEdgeMoved { x: from + 200.0 });
        assert_eq!(app.shown_sidebar_width(), 336.0, "it stays where it was let go");
        assert_eq!(app.settings.window_layout.sidebar_px, Some(336));
    }

    #[test]
    fn the_rail_is_not_resized_by_the_columns_width() {
        let (mut app, from) = holding_the_edge(1_400.0);
        let _ = app.update(Message::SidebarEdgeMoved { x: from + 100.0 });
        let _ = app.update(Message::PointerReleased);
        let _ = app.update(Message::ToggleRepositoriesPinned);
        assert_eq!(app.grid_width(), 1_400.0 - 40.0, "a rail and no edge to drag");
    }

    #[test]
    fn the_layout_holds_still_until_the_pointer_leaves_the_worktrees_header() {
        let mut app = catalogued_app();
        assert!(!app.worktrees_make_room());

        // Folded and opened again without moving: nothing above the header has moved, so the
        // second press landed on the header and not on a repository.
        let _ = app.update(Message::SidebarFoldToggled(SidebarFold::Worktrees));
        assert!(app.settings.sidebar.folds.worktrees_folded && !app.worktrees_make_room());
        let _ = app.update(Message::SidebarFoldToggled(SidebarFold::Worktrees));
        assert!(!app.settings.sidebar.folds.worktrees_folded && !app.worktrees_make_room());

        let _ = app.update(Message::SidebarFoldToggled(SidebarFold::Worktrees));
        let _ = app.update(Message::WorktreesHeaderLeft);
        assert!(app.worktrees_make_room(), "the pointer is away: the repositories take the room");

        // The rail's flyout takes the header away with it, so closing it ends the wait.
        let _ = app.update(Message::SidebarFoldToggled(SidebarFold::Worktrees));
        assert!(app.worktrees_header_held());
        let _ = app.update(Message::ToggleRepositoriesFlyout);
        assert!(!app.worktrees_header_held());
        let _ = app.update(Message::SidebarFoldToggled(SidebarFold::Worktrees));
        let _ = app.update(Message::WorktreesHeaderLeft);

        // The same on the way back.
        let _ = app.update(Message::SidebarFoldToggled(SidebarFold::Worktrees));
        assert!(app.worktrees_make_room());
        let _ = app.update(Message::WorktreesHeaderLeft);
        assert!(!app.worktrees_make_room());
    }

    #[test]
    fn folding_a_section_is_saved() {
        let mut app = catalogued_app();
        let saved = counting_saves(&mut app);
        assert!(!app.settings.sidebar.folds.repositories_folded);

        let _ = app.update(Message::SidebarFoldToggled(SidebarFold::Repositories));
        assert!(app.settings.sidebar.folds.repositories_folded);
        assert_eq!(saves(&saved, 1), 1);

        let _ = app.update(Message::SidebarFoldToggled(SidebarFold::Repositories));
        assert!(!app.settings.sidebar.folds.repositories_folded);
        assert_eq!(saves(&saved, 2), 2);

        for fold in [
            SidebarFold::Worktrees,
            SidebarFold::Pinned,
            SidebarFold::Open,
            SidebarFold::Other,
            SidebarFold::Hidden,
        ] {
            let _ = app.update(Message::SidebarFoldToggled(fold));
        }
        let folds = app.settings.sidebar.folds;
        assert!(folds.worktrees_folded && folds.pinned_folded && folds.open_folded && folds.other_open && folds.hidden_open);
        assert!(!folds.repositories_folded);
    }

    // ---- One drag for every list ----

    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// Count the saves the window asks for.
    fn counting_saves(app: &mut GitApp) -> Arc<AtomicUsize> {
        let count = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&count);
        app.save_settings = Arc::new(move |_| {
            seen.fetch_add(1, Ordering::SeqCst);
        });
        count
    }

    /// Saves run off the window's thread: wait for `expected`, then give a stray extra one time to show.
    fn saves(count: &AtomicUsize, expected: usize) -> usize {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while count.load(Ordering::SeqCst) < expected && std::time::Instant::now() < deadline {
            std::thread::yield_now();
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        count.load(Ordering::SeqCst)
    }

    fn press(app: &mut GitApp, list: ListId, item: &str, click: ListClick) {
        let _ = app.update(Message::ListPressed { list, item: item.to_string(), click });
    }

    fn over(app: &mut GitApp, item: &str) {
        let _ = app.update(Message::ListDragOver(item.to_string()));
    }

    fn release(app: &mut GitApp) {
        let _ = app.update(Message::PointerReleased);
    }

    fn repositories_app() -> GitApp {
        let mut app = catalogued_app();
        app.settings.recent_repositories = vec![r"D:\a".to_string(), r"D:\b".to_string(), r"D:\c".to_string()];
        app
    }

    fn listed(app: &GitApp) -> Vec<&str> {
        app.settings.recent_repositories.iter().map(String::as_str).collect()
    }

    fn catalogue_paths(app: &GitApp) -> Vec<&str> {
        app.worktree_catalogue.iter().map(|entry| entry.path.as_str()).collect()
    }

    fn pin_paths(app: &GitApp) -> Vec<&str> {
        app.settings.sidebar.pinned.iter().map(|pin| pin.path.as_str()).collect()
    }

    /// Three tabs and the three worktrees, the second tab in front.
    fn three_tabs() -> GitApp {
        let mut app = catalogued_app();
        push_session(&mut app, THIRD);
        app.active = 1;
        app
    }

    fn with_pins(app: &mut GitApp) {
        for path in [SECOND, THIRD, FOURTH] {
            app.settings.sidebar.pin(FIRST, path);
        }
    }

    #[test]
    fn losing_the_window_mid_drag_drops_nothing_and_clicks_nothing() {
        let mut app = repositories_app();
        let order = app.settings.recent_repositories.clone();
        let tabs = app.sessions.len();
        press(&mut app, ListId::Repositories, r"D:\a", ListClick::OpenRepository);
        over(&mut app, r"D:\c");
        assert!(app.list_drag.is_some());

        let _ = app.update(Message::ListDragCancelled);
        assert!(app.list_drag.is_none());

        // The release that was never heard arrives with the next one, anywhere.
        release(&mut app);
        assert_eq!(app.settings.recent_repositories, order, "nothing was dropped");
        assert_eq!(app.sessions.len(), tabs, "nothing was opened");
        assert!(app.list_drag.is_none());
    }

    #[test]
    fn dragging_a_repository_onto_another_row_moves_it_there() {
        let mut app = repositories_app();
        press(&mut app, ListId::Repositories, r"D:\a", ListClick::OpenRepository);
        over(&mut app, r"D:\b");
        over(&mut app, r"D:\c");
        release(&mut app);
        assert_eq!(listed(&app), vec![r"D:\b", r"D:\c", r"D:\a"]);
        assert!(app.list_drag.is_none());
    }

    #[test]
    fn letting_go_outside_the_list_or_back_on_its_own_row_moves_nothing() {
        let mut app = repositories_app();
        let order = app.settings.recent_repositories.clone();

        press(&mut app, ListId::Repositories, r"D:\a", ListClick::OpenRepository);
        over(&mut app, r"D:\b");
        let _ = app.update(Message::ListDragLeft);
        release(&mut app);
        assert_eq!(app.settings.recent_repositories, order);
        assert!(!app.opening, "a drag that went somewhere is not a click");

        press(&mut app, ListId::Repositories, r"D:\a", ListClick::OpenRepository);
        over(&mut app, r"D:\b");
        over(&mut app, r"D:\a");
        release(&mut app);
        assert_eq!(app.settings.recent_repositories, order);
        assert!(!app.opening);
    }

    #[test]
    fn leaving_the_list_drops_nothing() {
        for (list, item, target) in [(ListId::Pinned, SECOND, THIRD), (ListId::Worktrees, FIRST, THIRD)] {
            let mut app = three_tabs();
            with_pins(&mut app);
            let (catalogue, pins) = (app.worktree_catalogue.clone(), app.settings.sidebar.pinned.clone());
            press(&mut app, list, item, ListClick::InspectWorktree);
            over(&mut app, target);
            let _ = app.update(Message::ListDragLeft);
            release(&mut app);
            assert_eq!(app.worktree_catalogue, catalogue);
            assert_eq!(app.settings.sidebar.pinned, pins);
            assert!(app.list_drag.is_none());
        }
    }

    #[test]
    fn a_worktree_dragged_onto_another_takes_its_place_everywhere() {
        let mut app = three_tabs();
        let saved = counting_saves(&mut app);

        press(&mut app, ListId::Worktrees, FIRST, ListClick::SelectTab);
        over(&mut app, SECOND);
        over(&mut app, THIRD);
        release(&mut app);

        assert_eq!(catalogue_paths(&app), vec![SECOND, THIRD, FIRST]);
        assert_eq!(paths(&app), vec![SECOND, THIRD, FIRST]);
        assert_eq!(row_paths(app.sidebar.shown.iter()), vec![SECOND, THIRD, FIRST]);
        assert_eq!(app.sessions[app.active].path, SECOND, "the tab that was in front is still in front");
        assert_eq!(saves(&saved, 1), 1, "saved once");
        assert!(app.list_drag.is_none());
    }

    #[test]
    fn a_tab_dragged_onto_another_moves_the_worktree() {
        let mut app = three_tabs();
        press(&mut app, ListId::Worktrees, THIRD, ListClick::SelectTab);
        over(&mut app, FIRST);
        release(&mut app);

        assert_eq!(catalogue_paths(&app), vec![THIRD, FIRST, SECOND]);
        assert_eq!(paths(&app), vec![THIRD, FIRST, SECOND], "the tabs follow the order");
        assert_eq!(row_paths(app.sidebar.shown.iter()), vec![THIRD, FIRST, SECOND]);
        assert_eq!(app.sessions[app.active].path, SECOND, "the tab in front stays in front");
        assert_eq!(app.sidebar.tabs.len(), app.sessions.len());
    }

    #[test]
    fn a_click_on_a_tab_selects_it() {
        let mut app = three_tabs();
        app.active = 0;
        press(&mut app, ListId::Worktrees, THIRD, ListClick::SelectTab);
        assert!(app.list_drag.is_some(), "the press holds the tab until it is let go");
        assert_eq!(app.active, 0);
        release(&mut app);
        assert_eq!(app.sessions[app.active].path, THIRD);
        assert!(app.list_drag.is_none());
        assert_eq!(paths(&app), vec![FIRST, SECOND, THIRD], "nothing moved");
    }

    #[test]
    fn a_click_on_an_explorer_row_inspects_and_a_second_opens() {
        let mut app = catalogued_app();
        press(&mut app, ListId::Worktrees, SECOND, ListClick::InspectWorktree);
        release(&mut app);
        assert_eq!(app.inspected_path(), Some(SECOND));
        assert_eq!(app.active, 0, "a single click does not change tabs");

        // The second click, within the double-click time, opens it.
        press(&mut app, ListId::Worktrees, SECOND, ListClick::InspectWorktree);
        release(&mut app);
        assert_eq!(app.active, 1);
        assert_eq!(app.inspected_path(), None, "opening ends the inspection");
    }

    #[test]
    fn a_pin_dragged_onto_another_moves_only_the_pins() {
        let mut app = three_tabs();
        with_pins(&mut app);
        arrange(&mut app, &[THIRD, FIRST, SECOND]);
        let arrangements = app.settings.sidebar.arrangements.clone();
        let catalogue = app.worktree_catalogue.clone();
        let saved = counting_saves(&mut app);
        assert_eq!(pin_paths(&app), vec![SECOND, THIRD, FOURTH]);

        press(&mut app, ListId::Pinned, FOURTH, ListClick::OpenWorktree { repository: FIRST.to_string() });
        over(&mut app, THIRD);
        over(&mut app, SECOND);
        release(&mut app);

        assert_eq!(pin_paths(&app), vec![FOURTH, SECOND, THIRD]);
        assert_eq!(app.settings.sidebar.arrangements, arrangements, "the repository's own order is untouched");
        assert_eq!(app.worktree_catalogue, catalogue);
        assert_eq!(saves(&saved, 1), 1);
    }

    #[test]
    fn a_drag_never_crosses_lists() {
        let mut app = three_tabs();
        app.settings.sidebar.pin(FIRST, SECOND);
        app.settings.sidebar.pin(FIRST, FOURTH);
        let (pins, catalogue) = (app.settings.sidebar.pinned.clone(), app.worktree_catalogue.clone());
        let saved = counting_saves(&mut app);

        // THIRD is a worktree, not a pin.
        press(&mut app, ListId::Pinned, SECOND, ListClick::InspectWorktree);
        over(&mut app, THIRD);
        release(&mut app);
        assert_eq!(app.settings.sidebar.pinned, pins);

        // FOURTH is a pin, not one of the repository's listed worktrees.
        press(&mut app, ListId::Worktrees, FIRST, ListClick::InspectWorktree);
        over(&mut app, FOURTH);
        release(&mut app);
        assert_eq!(app.worktree_catalogue, catalogue);
        assert_eq!(saves(&saved, 0), 0);
    }

    #[test]
    fn a_press_and_release_on_one_row_is_a_click() {
        // A repository row opens the repository.
        let mut app = repositories_app();
        app.settings.recent_repositories = vec![r"D:\elsewhere".to_string()];
        press(&mut app, ListId::Repositories, r"D:\elsewhere", ListClick::OpenRepository);
        release(&mut app);
        assert!(app.opening, "the open started");

        // The open repository's own row does nothing.
        let mut app = catalogued_app();
        app.settings.recent_repositories = vec![FIRST.to_string()];
        press(&mut app, ListId::Repositories, FIRST, ListClick::OpenRepository);
        release(&mut app);
        assert!(!app.opening);

        // A tab comes to the front.
        let mut app = three_tabs();
        app.active = 0;
        let catalogue = app.worktree_catalogue.clone();
        press(&mut app, ListId::Worktrees, SECOND, ListClick::SelectTab);
        release(&mut app);
        assert_eq!(app.active, 1);
        assert_eq!(app.worktree_catalogue, catalogue, "nothing moved");

        // An Explorer row is inspected.
        let mut app = catalogued_app();
        press(&mut app, ListId::Worktrees, SECOND, ListClick::InspectWorktree);
        release(&mut app);
        assert_eq!(app.inspected_path(), Some(SECOND));

        // A sidebar row opens its worktree (Task 8 gives a pin of another repository its own path).
        let mut app = catalogued_app();
        press(&mut app, ListId::Worktrees, THIRD, ListClick::OpenWorktree { repository: FIRST.to_string() });
        release(&mut app);
        assert_eq!(app.worktree_opening.as_deref(), Some(THIRD));
    }

    #[test]
    fn no_drag_while_sorted_or_filtered() {
        let mut app = repositories_app();
        assert!(app.can_drag(ListId::Repositories));
        assert!(app.can_drag(ListId::Pinned));
        assert!(app.can_drag(ListId::Worktrees));

        app.settings.sidebar.repository_sort = core_domain::ListSort::Name;
        assert!(!app.can_drag(ListId::Repositories));
        let order = app.settings.recent_repositories.clone();
        press(&mut app, ListId::Repositories, r"D:\a", ListClick::OpenRepository);
        over(&mut app, r"D:\b");
        release(&mut app);
        assert_eq!(app.settings.recent_repositories, order);
        assert!(app.opening, "a press and a release is a click, whatever the pointer crossed");

        let mut app = repositories_app();
        app.repository_filter = "a".to_string();
        assert!(!app.can_drag(ListId::Repositories));
        press(&mut app, ListId::Repositories, r"D:\a", ListClick::OpenRepository);
        over(&mut app, r"D:\b");
        let _ = app.update(Message::ListDragLeft);
        release(&mut app);
        assert_eq!(app.settings.recent_repositories, order);
        assert!(app.opening);

        let mut app = three_tabs();
        app.active = 0;
        app.settings.sidebar.worktree_sort = core_domain::ListSort::Name;
        assert!(!app.can_drag(ListId::Worktrees));
        assert!(app.can_drag(ListId::Pinned));
        let saved = counting_saves(&mut app);
        press(&mut app, ListId::Worktrees, SECOND, ListClick::SelectTab);
        over(&mut app, THIRD);
        release(&mut app);
        assert_eq!(catalogue_paths(&app), vec![FIRST, SECOND, THIRD]);
        assert_eq!(app.active, 1, "it only clicked");
        assert_eq!(saves(&saved, 0), 0);
    }

    #[test]
    fn the_menus_moves_do_what_a_drag_would() {
        use core_domain::ListMove::{Down, Top, Up};
        let moved = |app: &mut GitApp, list: ListId, item: &str, to| {
            let _ = app.update(Message::ListMoved { list, item: item.to_string(), to });
        };

        let mut app = repositories_app();
        moved(&mut app, ListId::Repositories, r"D:\c", Up);
        assert_eq!(listed(&app), vec![r"D:\a", r"D:\c", r"D:\b"]);
        moved(&mut app, ListId::Repositories, r"D:\a", Down);
        assert_eq!(listed(&app), vec![r"D:\c", r"D:\a", r"D:\b"]);
        moved(&mut app, ListId::Repositories, r"D:\b", Top);
        assert_eq!(listed(&app), vec![r"D:\b", r"D:\c", r"D:\a"]);
        // A filter is no obstacle to a menu: the row moves one place whatever is shown.
        app.repository_filter = "a".to_string();
        moved(&mut app, ListId::Repositories, r"D:\a", Up);
        assert_eq!(listed(&app), vec![r"D:\b", r"D:\a", r"D:\c"]);
        app.settings.sidebar.repository_sort = core_domain::ListSort::Name;
        moved(&mut app, ListId::Repositories, r"D:\c", Top);
        assert_eq!(listed(&app), vec![r"D:\b", r"D:\a", r"D:\c"], "sorted A–Z, nothing moves");

        let mut app = three_tabs();
        with_pins(&mut app);
        moved(&mut app, ListId::Pinned, FOURTH, Up);
        assert_eq!(pin_paths(&app), vec![SECOND, FOURTH, THIRD]);
        moved(&mut app, ListId::Pinned, SECOND, Down);
        assert_eq!(pin_paths(&app), vec![FOURTH, SECOND, THIRD]);
        moved(&mut app, ListId::Pinned, THIRD, Top);
        assert_eq!(pin_paths(&app), vec![THIRD, FOURTH, SECOND]);

        let mut app = three_tabs();
        moved(&mut app, ListId::Worktrees, THIRD, Up);
        assert_eq!(catalogue_paths(&app), vec![FIRST, THIRD, SECOND]);
        assert_eq!(paths(&app), vec![FIRST, THIRD, SECOND], "the tabs follow");
        moved(&mut app, ListId::Worktrees, FIRST, Down);
        assert_eq!(catalogue_paths(&app), vec![THIRD, FIRST, SECOND]);
        moved(&mut app, ListId::Worktrees, SECOND, Top);
        assert_eq!(catalogue_paths(&app), vec![SECOND, THIRD, FIRST]);
        assert_eq!(app.sessions[app.active].path, SECOND, "the front tab stays in front");
        app.settings.sidebar.worktree_sort = core_domain::ListSort::Name;
        moved(&mut app, ListId::Worktrees, FIRST, Top);
        assert_eq!(catalogue_paths(&app), vec![SECOND, THIRD, FIRST], "sorted A–Z, nothing moves");
    }

    #[test]
    fn toggling_the_sort_redraws_in_name_order_and_back() {
        let mut app = three_tabs();
        arrange(&mut app, &[THIRD, FIRST, SECOND]);
        app.arrange_worktrees();
        assert_eq!(catalogue_paths(&app), vec![THIRD, FIRST, SECOND]);
        let saved = counting_saves(&mut app);

        let _ = app.update(Message::WorktreeSortToggled);
        assert_eq!(app.settings.sidebar.worktree_sort, core_domain::ListSort::Name);
        assert_eq!(catalogue_paths(&app), vec![FIRST, SECOND, THIRD]);
        assert_eq!(paths(&app), vec![FIRST, SECOND, THIRD]);
        assert_eq!(row_paths(app.sidebar.shown.iter()), vec![FIRST, SECOND, THIRD]);
        assert_eq!(saves(&saved, 1), 1);

        let _ = app.update(Message::WorktreeSortToggled);
        assert_eq!(app.settings.sidebar.worktree_sort, core_domain::ListSort::Manual);
        assert_eq!(catalogue_paths(&app), vec![THIRD, FIRST, SECOND]);
        assert_eq!(paths(&app), vec![THIRD, FIRST, SECOND]);
        assert_eq!(saves(&saved, 2), 2);
    }

    #[test]
    fn choosing_the_repository_sort_sets_it_and_saves() {
        let mut app = repositories_app();
        let saved = counting_saves(&mut app);
        let _ = app.update(Message::RepositorySortChosen(core_domain::ListSort::Name));
        assert_eq!(app.settings.sidebar.repository_sort, core_domain::ListSort::Name);
        let _ = app.update(Message::RepositorySortChosen(core_domain::ListSort::Manual));
        assert_eq!(app.settings.sidebar.repository_sort, core_domain::ListSort::Manual);
        assert_eq!(listed(&app), vec![r"D:\a", r"D:\b", r"D:\c"], "the saved order is never touched");
        assert_eq!(saves(&saved, 2), 2);
    }

    #[test]
    fn a_drop_on_a_row_that_has_gone_moves_nothing() {
        let mut app = three_tabs();
        press(&mut app, ListId::Worktrees, SECOND, ListClick::SelectTab);
        over(&mut app, THIRD);
        // An auto-fetch reloads the list, and THIRD is no longer in it.
        load_catalogue_list(&mut app, vec![linked(FIRST, "main", true), linked(SECOND, "feature", false)]);
        let before = (app.worktree_catalogue.clone(), app.settings.sidebar.clone(), paths(&app).len());
        let saved = counting_saves(&mut app);

        release(&mut app);

        assert_eq!(app.worktree_catalogue, before.0);
        assert_eq!(app.settings.sidebar, before.1);
        assert_eq!(paths(&app).len(), before.2);
        assert!(app.list_drag.is_none());
        assert_eq!(saves(&saved, 0), 0);

        // The carried repository is forgotten between the press and the release.
        let mut app = repositories_app();
        press(&mut app, ListId::Repositories, r"D:\a", ListClick::OpenRepository);
        over(&mut app, r"D:\b");
        let _ = app.update(Message::ForgetRepository(r"D:\a".to_string()));
        let saved = counting_saves(&mut app);
        release(&mut app);
        assert_eq!(listed(&app), vec![r"D:\b", r"D:\c"]);
        assert!(app.list_drag.is_none());
        assert!(!app.opening);
        assert_eq!(saves(&saved, 0), 0);
    }

    #[test]
    fn the_landing_line_goes_on_the_side_the_row_will_land() {
        let order = ["a", "b", "c"];
        let drag = |item: &str, at: Option<&str>| ListDrag {
            list: ListId::Repositories,
            item: item.to_string(),
            click: ListClick::OpenRepository,
            over: at.map(str::to_string),
            moved: true,
        };
        assert!(matches!(landing_side(&order, &drag("a", Some("c")), "c"), Some(Landing::After)));
        assert!(matches!(landing_side(&order, &drag("c", Some("a")), "a"), Some(Landing::Before)));
        assert!(landing_side(&order, &drag("a", Some("c")), "b").is_none(), "only the row under the pointer");
        assert!(landing_side(&order, &drag("a", Some("a")), "a").is_none(), "not on its own row");
        assert!(landing_side(&order, &drag("a", None), "c").is_none());
    }

    // ---- The Worktrees section ----

    use crate::app::tests::{open_failure, opened, populated_repo};
    use core_domain::{GlanceHead, WorktreeGlance};

    const ELSEWHERE: &str = r"D:\elsewhere";
    const ELSEWHERE_WT: &str = r"D:\elsewhere\wt";

    fn pin_toggled(app: &mut GitApp, repository: &str, path: &str) {
        let _ = app.update(Message::WorktreePinToggled { repository: repository.to_string(), path: path.to_string() });
    }

    fn hidden_toggled(app: &mut GitApp, path: &str) {
        let _ = app.update(Message::WorktreeHiddenToggled { path: path.to_string() });
    }

    fn clicked(app: &mut GitApp, repository: &str, path: &str) {
        let _ = app.update(Message::SidebarWorktreeClicked { repository: repository.to_string(), path: path.to_string() });
    }

    #[test]
    fn pinning_moves_a_row_to_pinned_and_unpinning_puts_it_back() {
        let mut app = catalogued_app();
        let saved = counting_saves(&mut app);
        app.rebuild_sidebar();
        assert_eq!(row_paths(app.sidebar.other()), vec![THIRD]);

        pin_toggled(&mut app, FIRST, THIRD);
        assert_eq!(row_paths(app.sidebar.pinned.iter()), vec![THIRD]);
        assert_eq!(row_paths(app.sidebar.other()), Vec::<&str>::new(), "a pin leaves Other");
        assert!(row(&app, THIRD).pinned);
        assert_eq!(saves(&saved, 1), 1);

        pin_toggled(&mut app, FIRST, THIRD);
        assert!(app.sidebar.pinned.is_empty());
        assert_eq!(row_paths(app.sidebar.other()), vec![THIRD]);
        assert_eq!(saves(&saved, 2), 2);

        // A tab's row moves from Open to Pinned the same way.
        pin_toggled(&mut app, FIRST, SECOND);
        assert_eq!(row_paths(app.sidebar.open()), vec![FIRST]);
        assert_eq!(row_paths(app.sidebar.pinned.iter()), vec![SECOND]);
    }

    #[test]
    fn hiding_moves_a_row_to_hidden_and_closes_no_tab() {
        let mut app = catalogued_app();
        let saved = counting_saves(&mut app);
        app.rebuild_sidebar();
        let tabs = paths(&app).len();

        hidden_toggled(&mut app, SECOND);
        assert_eq!(row_paths(app.sidebar.hidden.iter()), vec![SECOND]);
        assert!(!app.sidebar.shown.iter().any(|row| row.path == SECOND));
        assert_eq!(paths(&app).len(), tabs, "the tab stays open");
        assert!(app.sidebar.hidden[0].has_tab);
        assert_eq!(saves(&saved, 1), 1);

        hidden_toggled(&mut app, THIRD);
        assert_eq!(row_paths(app.sidebar.hidden.iter()), vec![SECOND, THIRD]);

        hidden_toggled(&mut app, SECOND);
        assert_eq!(row_paths(app.sidebar.hidden.iter()), vec![THIRD]);
        assert_eq!(row_paths(app.sidebar.open()), vec![FIRST, SECOND]);
        assert_eq!(saves(&saved, 3), 3);
    }

    #[test]
    fn hiding_a_pinned_worktree_unpins_it() {
        let mut app = catalogued_app();
        pin_toggled(&mut app, FIRST, THIRD);
        let saved = counting_saves(&mut app);

        hidden_toggled(&mut app, THIRD);

        assert!(app.sidebar.pinned.is_empty());
        assert_eq!(row_paths(app.sidebar.hidden.iter()), vec![THIRD]);
        assert!(!app.settings.sidebar.is_pinned(THIRD));
        assert_eq!(saves(&saved, 1), 1);
    }

    #[test]
    fn a_click_on_a_worktree_of_this_repository_opens_or_fronts_its_tab() {
        let mut app = app_opened_from(FIRST);
        push_session(&mut app, SECOND);
        arrange(&mut app, &[THIRD, FIRST, SECOND]);
        load_catalogue_list(&mut app, all_three());
        assert_eq!(app.active, 0);

        // A tab behind: it comes to the front and nothing else changes.
        let catalogue = app.worktree_catalogue.clone();
        clicked(&mut app, FIRST, SECOND);
        assert_eq!(app.sessions[app.active].path, SECOND);
        assert_eq!(paths(&app), vec![FIRST, SECOND]);
        assert!(app.worktree_opening.is_none());
        assert_eq!(app.worktree_catalogue, catalogue);

        // No tab: one opens at its worktree's place, in front.
        clicked(&mut app, FIRST, THIRD);
        assert_eq!(app.worktree_opening.as_deref(), Some(THIRD));
        land(&mut app, THIRD);
        assert_eq!(paths(&app), vec![THIRD, FIRST, SECOND]);
        assert_eq!(app.sessions[app.active].path, THIRD);
        assert!(app.front_after_open.is_none());

        // A row git does not list does nothing.
        clicked(&mut app, FIRST, r"D:\gone");
        assert!(app.worktree_opening.is_none());
        assert_eq!(app.sessions.len(), 3);
    }

    /// `FIRST` open with its three worktrees and a tab on `SECOND` behind, as when another
    /// repository's pin is about to be clicked.
    fn first_open_with_a_pin_of_elsewhere() -> GitApp {
        let mut app = app_opened_from(FIRST);
        push_session(&mut app, SECOND);
        load_catalogue_list(&mut app, all_three());
        app.settings.recent_repositories = vec![FIRST.to_string(), ELSEWHERE.to_string()];
        app.settings.sidebar.pin(ELSEWHERE, ELSEWHERE_WT);
        app
    }

    fn elsewhere_list() -> Vec<core_domain::Worktree> {
        vec![linked(ELSEWHERE, "trunk", true), linked(ELSEWHERE_WT, "topic", false)]
    }

    fn open_elsewhere(app: &mut GitApp) {
        let _ = app.update(Message::RepositoryOpened(ELSEWHERE.to_string(), Ok(opened(Arc::new(populated_repo())))));
    }

    #[test]
    fn a_click_on_a_pin_of_another_repository_opens_it_with_that_tab_in_front() {
        // A repository never opened this run, whose remembered tabs lack the pin's.
        let mut app = first_open_with_a_pin_of_elsewhere();
        app.settings.remember_tabs(ELSEWHERE, &[ELSEWHERE.to_string()], ELSEWHERE);

        clicked(&mut app, ELSEWHERE, ELSEWHERE_WT);
        assert!(app.opening);
        assert_eq!(app.front_after_open, Some((ELSEWHERE.to_string(), ELSEWHERE_WT.to_string(), true)));
        open_elsewhere(&mut app);
        assert!(app.is_current_repository(ELSEWHERE));
        load_catalogue_list(&mut app, elsewhere_list());
        assert_eq!(app.worktree_opening.as_deref(), Some(ELSEWHERE_WT), "added to the tabs to restore");
        assert!(app.front_after_open.is_none(), "consumed");
        land(&mut app, ELSEWHERE_WT);
        assert_eq!(app.sessions[app.active].path, ELSEWHERE_WT);
        assert_eq!(app.sessions.len(), 2);

        // The same with no tabs remembered for it at all.
        let mut app = first_open_with_a_pin_of_elsewhere();
        clicked(&mut app, ELSEWHERE, ELSEWHERE_WT);
        open_elsewhere(&mut app);
        load_catalogue_list(&mut app, elsewhere_list());
        land(&mut app, ELSEWHERE_WT);
        assert_eq!(app.sessions[app.active].path, ELSEWHERE_WT);

        // A repository parked earlier comes back with the pin's tab in front.
        let mut app = first_open_with_a_pin_of_elsewhere();
        open_elsewhere(&mut app);
        load_catalogue_list(&mut app, elsewhere_list());
        land(&mut app, ELSEWHERE_WT);
        let _ = app.update(Message::SelectWorktreeTab(0));
        app.settings.sidebar.pin(ELSEWHERE, ELSEWHERE_WT);
        // Back to FIRST: its tabs are parked, with SECOND behind.
        let _ = app.update(Message::RepositoryOpened(FIRST.to_string(), Ok(opened(Arc::new(populated_repo())))));
        load_catalogue_list(&mut app, all_three());
        assert!(app.is_current_repository(FIRST));
        let front = app.sessions[app.active].path.clone();
        app.settings.sidebar.pin(FIRST, SECOND);
        app.settings.sidebar.pin(FIRST, THIRD);
        assert_ne!(front, SECOND, "SECOND is behind");

        // Park FIRST again (its catalogue is kept with it) and click its pin from ELSEWHERE.
        open_elsewhere(&mut app);
        assert!(app.is_current_repository(ELSEWHERE));
        // A warm return: no open to wait for.
        clicked(&mut app, FIRST, SECOND);
        assert!(!app.opening);
        assert!(app.front_after_open.is_none(), "consumed by the return");
        assert_eq!(app.sessions[app.active].path, SECOND);

        // A parked repository whose pin has no tab opens one.
        open_elsewhere(&mut app);
        clicked(&mut app, FIRST, THIRD);
        assert!(app.front_after_open.is_none());
        assert_eq!(app.worktree_opening.as_deref(), Some(THIRD));
    }

    #[test]
    fn a_pin_of_another_repository_shows_its_branch_from_the_glance() {
        let mut app = catalogued_app();
        app.settings.sidebar.pin(ELSEWHERE, ELSEWHERE_WT);
        app.settings.sidebar.pin(ELSEWHERE, ELSEWHERE);
        app.settings.sidebar.pin(ELSEWHERE, r"D:\elsewhere\gone");
        app.rebuild_sidebar();
        let pin = |app: &GitApp, path: &str| app.sidebar.pinned.iter().find(|row| row.path == path).expect("pinned").clone();

        // No glance at all: nothing is known, so nothing is missing.
        for path in [ELSEWHERE_WT, ELSEWHERE, r"D:\elsewhere\gone"] {
            let row = pin(&app, path);
            assert!(row.foreign && !row.missing, "{path}");
            assert_eq!(row.branch, "");
        }

        // A read that found nothing says the same.
        glanced(&mut app, ELSEWHERE, None);
        assert!(!pin(&app, ELSEWHERE_WT).missing);

        // The glance arriving fills the rows in.
        glanced(
            &mut app,
            ELSEWHERE,
            Some(core_domain::RepositoryGlance {
                head: GlanceHead::Branch("main".to_string()),
                linked: vec![WorktreeGlance { path: ELSEWHERE_WT.to_string(), head: GlanceHead::Branch("topic".to_string()) }],
                ..Default::default()
            }),
        );
        let linked_row = pin(&app, ELSEWHERE_WT);
        assert_eq!((linked_row.branch.as_str(), linked_row.is_default, linked_row.missing), ("topic", false, false));
        assert_eq!(linked_row.colour, None);
        assert!(linked_row.foreign && linked_row.pinned && !linked_row.has_tab && !linked_row.in_front);
        assert_eq!((linked_row.ahead, linked_row.behind), (0, 0));
        assert_eq!(linked_row.name, "wt");
        let own = pin(&app, ELSEWHERE);
        assert_eq!((own.branch.as_str(), own.is_default, own.missing), ("main", true, false));
        let gone = pin(&app, r"D:\elsewhere\gone");
        assert!(gone.missing, "the glance has neither");

        // A detached head reads so, and an unknown one reads empty.
        glanced(
            &mut app,
            ELSEWHERE,
            Some(core_domain::RepositoryGlance {
                head: GlanceHead::Detached,
                linked: vec![WorktreeGlance { path: ELSEWHERE_WT.to_string(), head: GlanceHead::Unknown }],
                ..Default::default()
            }),
        );
        assert_eq!(pin(&app, ELSEWHERE).branch, DETACHED);
        assert_eq!(pin(&app, ELSEWHERE_WT).branch, "");
    }

    #[test]
    fn a_pin_that_cannot_be_opened_leaves_nothing_pending() {
        // Another open is in flight: the click is ignored.
        let mut app = first_open_with_a_pin_of_elsewhere();
        app.opening = true;
        clicked(&mut app, ELSEWHERE, ELSEWHERE_WT);
        assert!(app.front_after_open.is_none());
        assert!(app.opening);

        // The repository no longer has the worktree: it opens, no tab is forced.
        let mut app = first_open_with_a_pin_of_elsewhere();
        clicked(&mut app, ELSEWHERE, ELSEWHERE_WT);
        open_elsewhere(&mut app);
        load_catalogue_list(&mut app, vec![linked(ELSEWHERE, "trunk", true)]);
        assert!(app.worktree_opening.is_none(), "no tab was forced");
        assert!(app.front_after_open.is_none());
        assert_eq!(app.sessions.len(), 1);
        assert!(app.sidebar.pinned[0].missing);

        // The open fails: nothing is left to hit a later, unrelated open.
        let mut app = first_open_with_a_pin_of_elsewhere();
        clicked(&mut app, ELSEWHERE, ELSEWHERE_WT);
        let _ = app.update(Message::RepositoryOpened(ELSEWHERE.to_string(), Err(open_failure(ELSEWHERE, "no"))));
        assert!(app.front_after_open.is_none());
        assert!(!app.opening);
    }

    #[test]
    fn a_linked_worktrees_branch_changing_redraws_its_pin() {
        let mut app = catalogued_app();
        app.settings.sidebar.pin(ELSEWHERE, ELSEWHERE_WT);
        let answer = |path: &str, head: &str| core_domain::RepositoryGlance {
            head: GlanceHead::Branch("main".to_string()),
            linked: vec![WorktreeGlance { path: path.to_string(), head: GlanceHead::Branch(head.to_string()) }],
            ..Default::default()
        };
        glanced(&mut app, ELSEWHERE, Some(answer(ELSEWHERE_WT, "one")));
        assert_eq!(app.sidebar.pinned[0].branch, "one");

        // Only the linked entry's head differs: same count, same main head.
        glanced(&mut app, ELSEWHERE, Some(answer(ELSEWHERE_WT, "two")));
        assert_eq!(app.sidebar.pinned[0].branch, "two");

        // Only its path differs: the pin's folder is no longer there.
        glanced(&mut app, ELSEWHERE, Some(answer(r"D:\elsewhere\renamed", "two")));
        assert!(app.sidebar.pinned[0].missing);
    }

    // ---- The menus and the Forget question ----

    /// `D:\a` with an order, two hidden marks and a pin: something to lose.
    fn arranged_repository(app: &mut GitApp) {
        app.settings.sidebar.arrangements.push(WorktreeArrangement {
            repository: r"D:\a".to_string(),
            order: vec![r"D:\a\x".to_string(), r"D:\a\y".to_string()],
            hidden: vec![r"D:\a\h1".to_string(), r"D:\a\h2".to_string()],
        });
        app.settings.sidebar.pin(r"D:\a", r"D:\a\x");
    }

    #[test]
    fn forget_asks_only_when_there_is_something_to_lose() {
        let mut app = repositories_app();
        arranged_repository(&mut app);
        let saved = counting_saves(&mut app);

        let _ = app.update(Message::ForgetRepository(r"D:\a".to_string()));
        assert_eq!(app.confirm_forget.as_deref(), Some(r"D:\a"), "it asks");
        assert!(listed(&app).contains(&r"D:\a"), "and forgets nothing yet");
        assert!(app.settings.sidebar.arranged_summary(r"D:\a").is_some());
        assert_eq!(saves(&saved, 0), 0);

        let _ = app.update(Message::CancelForgetRepository);
        assert_eq!(app.confirm_forget, None);
        assert!(listed(&app).contains(&r"D:\a"));
        assert!(app.settings.sidebar.arranged_summary(r"D:\a").is_some(), "Cancel changes nothing");
        assert_eq!(saves(&saved, 0), 0);

        let _ = app.update(Message::ForgetRepository(r"D:\a".to_string()));
        let _ = app.update(Message::ConfirmForgetRepository);
        assert_eq!(app.confirm_forget, None);
        assert!(!listed(&app).contains(&r"D:\a"));
        assert_eq!(app.settings.sidebar.arranged_summary(r"D:\a"), None, "its arrangement goes too");
        assert!(!app.settings.sidebar.is_pinned(r"D:\a\x"), "and its pins");
        assert_eq!(saves(&saved, 1), 1);

        // Nothing arranged: forgotten at once, as before.
        let _ = app.update(Message::ForgetRepository(r"D:\b".to_string()));
        assert_eq!(app.confirm_forget, None);
        assert!(!listed(&app).contains(&r"D:\b"));
        assert_eq!(saves(&saved, 2), 2);
    }

    #[test]
    fn the_open_repository_is_never_forgotten() {
        let mut app = repositories_app();
        let open = app.repository_root().expect("a repository is open");
        app.settings.remember_recent(&open);
        let _ = app.update(Message::ForgetRepository(open.clone()));
        assert!(app.settings.recent_repositories.iter().any(|path| same_repository_path(path, &open)));
        assert_eq!(app.confirm_forget, None);
    }

    #[test]
    fn a_confirm_with_nothing_asked_forgets_nothing() {
        let mut app = repositories_app();
        let _ = app.update(Message::ConfirmForgetRepository);
        assert_eq!(listed(&app).len(), 3);
    }

    #[test]
    fn escape_closes_the_forget_question() {
        let mut app = repositories_app();
        arranged_repository(&mut app);
        let _ = app.update(Message::ForgetRepository(r"D:\a".to_string()));
        assert!(app.confirm_forget.is_some());
        let _ = app.update(Message::Escape);
        assert_eq!(app.confirm_forget, None);
        assert!(listed(&app).contains(&r"D:\a"), "Escape forgets nothing");
        assert!(app.settings.sidebar.arranged_summary(r"D:\a").is_some());
    }

    #[test]
    fn the_forget_question_says_what_goes() {
        let ask = |ordered, hidden, pinned, rows| {
            forget_question("ISL-Backend", core_domain::Arranged { ordered, hidden, pinned, rows, named: false })
        };
        let named = |ordered, pinned| {
            forget_question("ISL-Backend", core_domain::Arranged { ordered, hidden: 0, pinned, rows: 0, named: true }).1
        };
        assert_eq!(named(false, 0), "Its name goes with it. Nothing on disk changes.");
        assert_eq!(named(true, 2), "Its name, worktree order and 2 pins go with it. Nothing on disk changes.");
        assert_eq!(
            ask(true, 2, 1, 0),
            (
                "Forget ISL-Backend?".to_string(),
                "Its worktree order, 2 hidden marks and 1 pin go with it. Nothing on disk changes.".to_string()
            )
        );
        assert_eq!(ask(false, 0, 1, 0).1, "Its 1 pin goes with it. Nothing on disk changes.");
        assert_eq!(ask(true, 0, 0, 0).1, "Its worktree order goes with it. Nothing on disk changes.");
        assert_eq!(ask(false, 0, 2, 0).1, "Its 2 pins go with it. Nothing on disk changes.");
        assert_eq!(ask(false, 1, 0, 0).1, "Its 1 hidden mark goes with it. Nothing on disk changes.");
        assert_eq!(ask(true, 1, 0, 0).1, "Its worktree order and 1 hidden mark go with it. Nothing on disk changes.");
        assert_eq!(ask(false, 2, 1, 0).1, "Its 2 hidden marks and 1 pin go with it. Nothing on disk changes.");
        assert_eq!(
            ask(true, 0, 1, 2).1,
            "Its worktree order, 1 pin and 2 workspace rows go with it. Nothing on disk changes."
        );
        assert_eq!(ask(false, 0, 0, 1).1, "Its 1 workspace row goes with it. Nothing on disk changes.");
        assert_eq!(ask(false, 0, 0, 3).1, "Its 3 workspace rows go with it. Nothing on disk changes.");
    }

    #[test]
    fn the_forget_question_names_the_repositorys_folder() {
        let mut app = repositories_app();
        arranged_repository(&mut app);
        let _ = app.update(Message::ForgetRepository(r"D:\a".to_string()));
        let (title, body) = app.forget_prompt().expect("it is asked");
        assert_eq!(title, "Forget a?");
        assert_eq!(body, "Its worktree order, 2 hidden marks and 1 pin go with it. Nothing on disk changes.");
    }

    #[test]
    fn the_menus_run_the_sidebar_rules() {
        use crate::context_menu::ContextActionKind as Kind;
        let run = |app: &mut GitApp, kind| {
            let _ = app.update(Message::ContextMenuAction(kind));
        };
        let mut app = catalogued_app();
        let saved = counting_saves(&mut app);
        app.rebuild_sidebar();

        run(&mut app, Kind::PinWorktree { repository: FIRST.to_string(), path: THIRD.to_string() });
        assert!(app.settings.sidebar.is_pinned(THIRD));
        assert_eq!(row_paths(app.sidebar.pinned.iter()), vec![THIRD]);
        assert!(app.sidebar.tabs.iter().all(|tab| !tab.pinned), "the third worktree has no tab");
        assert_eq!(saves(&saved, 1), 1);
        run(&mut app, Kind::PinWorktree { repository: FIRST.to_string(), path: THIRD.to_string() });
        assert_eq!(saves(&saved, 1), 1, "pinning what is pinned changes and saves nothing");

        run(&mut app, Kind::HideWorktree { path: THIRD.to_string() });
        assert!(app.sidebar.pinned.is_empty(), "hiding unpins");
        assert_eq!(row_paths(app.sidebar.hidden.iter()), vec![THIRD]);
        assert_eq!(saves(&saved, 2), 2);

        run(&mut app, Kind::ShowWorktree { path: THIRD.to_string() });
        assert!(app.sidebar.hidden.is_empty());
        assert_eq!(saves(&saved, 3), 3);

        run(&mut app, Kind::PinWorktree { repository: FIRST.to_string(), path: SECOND.to_string() });
        assert!(app.sidebar.tabs[1].pinned, "a tab knows its worktree is pinned");
        run(&mut app, Kind::UnpinWorktree { path: SECOND.to_string() });
        assert!(!app.sidebar.tabs[1].pinned);
        run(&mut app, Kind::HideWorktree { path: SECOND.to_string() });
        assert!(app.sidebar.tabs[1].hidden, "and whether it is hidden");
    }

    #[test]
    fn the_menus_moves_and_forget_run_the_messages_a_drag_and_a_cross_would() {
        use crate::context_menu::ContextActionKind as Kind;
        let mut app = repositories_app();
        let _ = app.update(Message::ContextMenuAction(Kind::MoveInList {
            list: ListId::Repositories,
            item: r"D:\c".to_string(),
            to: core_domain::ListMove::Top,
        }));
        assert_eq!(listed(&app), vec![r"D:\c", r"D:\a", r"D:\b"]);

        arranged_repository(&mut app);
        let _ = app.update(Message::ContextMenuAction(Kind::ForgetRepository { path: r"D:\a".to_string() }));
        assert_eq!(app.confirm_forget.as_deref(), Some(r"D:\a"), "the menu's Forget asks too");
    }

    // ---- Workspaces: a picked set's rows, the chips and the window's title ----

    use core_domain::{RepositoryGlance, SetColour, SetIcon, WorkingSetItem};

    fn whole(repository: &str) -> WorkingSetItem {
        WorkingSetItem::new(repository, repository)
    }

    fn named(mut item: WorkingSetItem, name: &str) -> WorkingSetItem {
        item.name = Some(name.to_string());
        item
    }

    /// A set called "CIM Wolt" holding `items`, picked, and the model rebuilt.
    fn pick_a_set(app: &mut GitApp, items: Vec<WorkingSetItem>) -> u32 {
        let sidebar = &mut app.settings.sidebar;
        let id = sidebar.create_set("CIM Wolt", SetColour::Violet, SetIcon::Bolt).expect("a free name");
        for item in items {
            assert!(sidebar.add_to_set(id, item), "added once");
        }
        assert!(sidebar.pick_set(Some(id)));
        app.rebuild_sidebar();
        id
    }

    /// What a read of `ELSEWHERE` finds: on `trunk`, with one linked worktree on `topic`.
    fn elsewhere_glance() -> RepositoryGlance {
        RepositoryGlance {
            head: GlanceHead::Branch("trunk".to_string()),
            linked: vec![WorktreeGlance { path: ELSEWHERE_WT.to_string(), head: GlanceHead::Branch("topic".to_string()) }],
            ..Default::default()
        }
    }

    fn shown_rows(app: &GitApp) -> Vec<(&str, &str)> {
        app.sidebar.repositories.iter().map(|row| (row.name.as_str(), row.second_line.as_str())).collect()
    }

    #[test]
    fn a_picked_sets_rows_replace_the_repositories() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let items = vec![
            whole(ELSEWHERE),
            named(WorkingSetItem::new(FIRST, SECOND), "CIM Backend"),
            WorkingSetItem::new(ELSEWHERE, ELSEWHERE_WT),
        ];
        pick_a_set(&mut app, items);
        glanced(&mut app, ELSEWHERE, Some(elsewhere_glance()));

        let rows = &app.sidebar.repositories;
        assert_eq!(
            shown_rows(&app),
            vec![("elsewhere", "trunk"), ("wt", "topic"), ("CIM Backend", "feature")],
            "in his order, a repository's rows together"
        );
        assert_eq!(rows.iter().map(|row| row.worktrees).collect::<Vec<_>>(), vec![2, 0, 0]);
        assert_eq!(rows.iter().map(|row| row.badge.as_str()).collect::<Vec<_>>(), vec!["EL", "EL", "FI"]);
        assert_eq!(
            rows.iter().map(|row| row.repository.as_str()).collect::<Vec<_>>(),
            vec![ELSEWHERE, ELSEWHERE, FIRST]
        );
        assert_eq!(rows.iter().map(|row| row.path.as_str()).collect::<Vec<_>>(), vec![ELSEWHERE, ELSEWHERE_WT, SECOND]);
        assert_eq!(rows.iter().map(|row| row.is_worktree).collect::<Vec<_>>(), vec![false, true, true]);
        assert!(rows.iter().all(|row| !row.missing));
        assert_eq!(app.sidebar.picked_set, Some((app.settings.sidebar.picked.expect("picked"), "CIM Wolt".to_string())));
    }

    #[test]
    fn a_rows_second_line_before_anything_is_read() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        pick_a_set(&mut app, vec![whole(ELSEWHERE), WorkingSetItem::new(ELSEWHERE, ELSEWHERE_WT)]);

        let rows = &app.sidebar.repositories;
        assert_eq!(rows[0].second_line, parent_folder(ELSEWHERE), "the whole repository: where it lives");
        assert_eq!(rows[1].second_line, "", "a worktree: nothing yet");
        assert!(!rows[0].missing && !rows[1].missing, "nothing is known to be gone");
    }

    #[test]
    fn a_gone_worktree_is_missing() {
        // A closed repository: a read that does not list it.
        let mut app = first_open_with_a_pin_of_elsewhere();
        pick_a_set(&mut app, vec![WorkingSetItem::new(ELSEWHERE, ELSEWHERE_WT)]);
        glanced(&mut app, ELSEWHERE, Some(RepositoryGlance { head: GlanceHead::Branch("trunk".to_string()), ..Default::default() }));
        assert!(app.sidebar.repositories[0].missing);
        assert_eq!(app.sidebar.repositories[0].second_line, "");
        glanced(&mut app, ELSEWHERE, Some(elsewhere_glance()));
        assert!(!app.sidebar.repositories[0].missing, "listed again");

        // The open repository: a loaded worktree list without it.
        let mut app = first_open_with_a_pin_of_elsewhere();
        pick_a_set(&mut app, vec![WorkingSetItem::new(FIRST, SECOND), WorkingSetItem::new(FIRST, r"D:\gone")]);
        let missing: Vec<bool> = app.sidebar.repositories.iter().map(|row| row.missing).collect();
        assert_eq!(missing, vec![false, true]);

        // Before the list has loaded nothing is known to be gone.
        app.worktree_catalogue.clear();
        app.rebuild_sidebar();
        assert!(app.sidebar.repositories.iter().all(|row| !row.missing));
    }

    #[test]
    fn only_the_row_in_front_is_outlined() {
        let outlined = |app: &GitApp| -> Vec<bool> { app.sidebar.repositories.iter().map(|row| row.current).collect() };
        let mut app = first_open_with_a_pin_of_elsewhere();
        push_session(&mut app, THIRD);
        pick_a_set(&mut app, vec![whole(FIRST), WorkingSetItem::new(FIRST, SECOND)]);

        app.active = 1;
        app.rebuild_sidebar();
        assert_eq!(outlined(&app), vec![false, true], "a worktree's tab in front");
        app.active = 0;
        app.rebuild_sidebar();
        assert_eq!(outlined(&app), vec![true, false], "the repository's own tab in front");
        app.active = 2;
        app.rebuild_sidebar();
        assert_eq!(outlined(&app), vec![false, false], "a tab that is no row outlines no row");

        // A worktree with no row of the repository: a tab that is no row outlines nothing.
        let mut app = first_open_with_a_pin_of_elsewhere();
        push_session(&mut app, THIRD);
        pick_a_set(&mut app, vec![WorkingSetItem::new(FIRST, SECOND)]);
        app.active = 2;
        app.rebuild_sidebar();
        assert_eq!(outlined(&app), vec![false]);

        // The open repository is not in the set.
        let mut app = first_open_with_a_pin_of_elsewhere();
        pick_a_set(&mut app, vec![whole(ELSEWHERE)]);
        assert_eq!(outlined(&app), vec![false]);
    }

    #[test]
    fn sorted_by_name_a_set_goes_by_the_names_shown() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let items = vec![
            whole(ELSEWHERE),
            named(WorkingSetItem::new(FIRST, SECOND), "Beta"),
            named(WorkingSetItem::new(ELSEWHERE, ELSEWHERE_WT), "alpha"),
        ];
        pick_a_set(&mut app, items);
        let names = |app: &GitApp| -> Vec<String> { app.sidebar.repositories.iter().map(|row| row.name.clone()).collect() };
        assert_eq!(names(&app), vec!["elsewhere", "alpha", "Beta"], "his order, a repository's rows together");

        app.settings.sidebar.repository_sort = core_domain::ListSort::Name;
        app.rebuild_sidebar();
        assert_eq!(names(&app), vec!["alpha", "elsewhere", "Beta"], "by the names shown, ignoring case: alpha brings its repository first");
    }

    #[test]
    fn all_is_drawn_as_before_when_a_set_exists() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        glanced(&mut app, ELSEWHERE, Some(elsewhere_glance()));
        app.rebuild_sidebar();
        let before = app.sidebar.repositories.clone();
        assert_eq!(before.len(), 2);

        let id = app.settings.sidebar.create_set("CIM Wolt", SetColour::Violet, SetIcon::Bolt).expect("name");
        assert!(app.settings.sidebar.add_to_set(id, whole(ELSEWHERE)));
        app.rebuild_sidebar();

        assert_eq!(app.sidebar.repositories, before, "a set that is not picked changes no row");
        assert!(app.sidebar.picked_set.is_none());
        for row in &before {
            assert_eq!(row.repository, row.path);
            assert!(!row.is_worktree && !row.missing);
        }
        assert!(before[0].current, "the open repository is outlined, as before");
    }

    #[test]
    fn the_chips() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        app.rebuild_sidebar();
        assert!(app.sidebar.chips.is_empty(), "no set, no chips");

        let first = app.settings.sidebar.create_set("CIM Wolt", SetColour::Gold, SetIcon::Star).expect("name");
        let second = app.settings.sidebar.create_set("Core", SetColour::Teal, SetIcon::Beaker).expect("name");
        assert!(app.settings.sidebar.add_to_set(second, whole(ELSEWHERE)));
        app.rebuild_sidebar();

        let chips = &app.sidebar.chips;
        assert_eq!(chips.len(), 3);
        assert_eq!(
            chips[0],
            ChipRow { id: None, name: "All".to_string(), icon: Icon::ListFlat, colour: None, rows: 2, picked: true }
        );
        assert_eq!(
            chips[1],
            ChipRow {
                id: Some(first),
                name: "CIM Wolt".to_string(),
                icon: Icon::StarFull,
                colour: Some(SetColour::Gold),
                rows: 0,
                picked: false
            }
        );
        assert_eq!((chips[2].id, chips[2].rows, chips[2].icon), (Some(second), 1, Icon::Beaker));

        assert!(app.settings.sidebar.pick_set(Some(second)));
        app.rebuild_sidebar();
        let picked: Vec<bool> = app.sidebar.chips.iter().map(|chip| chip.picked).collect();
        assert_eq!(picked, vec![false, false, true]);
    }

    #[test]
    fn the_windows_title() {
        let mut welcome = GitApp::welcome();
        welcome.rebuild_sidebar();
        assert_eq!(welcome.window_title(), "GitCthulhu", "no session");

        let mut app = first_open_with_a_pin_of_elsewhere();
        app.active = 1;
        app.rebuild_sidebar();
        assert_eq!(app.window_title(), "GitCthulhu | first \u{203a} second", "All: the tab in front");

        let items = vec![named(WorkingSetItem::new(FIRST, SECOND), "CIM Backend")];
        pick_a_set(&mut app, items);
        assert_eq!(app.window_title(), "GitCthulhu | CIM Wolt | first \u{203a} CIM Backend", "his name for the row");

        push_session(&mut app, THIRD);
        app.active = 2;
        app.rebuild_sidebar();
        assert_eq!(app.window_title(), "GitCthulhu | CIM Wolt | first \u{203a} third", "no row: the folder's name");
    }

    // ---- Workspaces round two: which repository a tab is, and the strip ----

    const OTHER: &str = r"D:\other";

    /// `FIRST` open with a tab on `SECOND` behind and its three worktrees listed, the repositories
    /// in `recent` already listed when the window is made.
    fn open_with_recent(recent: &[&str]) -> GitApp {
        let settings =
            AppSettings { recent_repositories: recent.iter().map(|path| path.to_string()).collect(), ..AppSettings::default() };
        let mut app = app_opened_with(FIRST, settings);
        push_session(&mut app, SECOND);
        load_catalogue_list(&mut app, all_three());
        app
    }

    /// Every tab the strip draws below the pinned row, group after group.
    fn strip_tabs(app: &GitApp) -> Vec<&StripTab> {
        app.sidebar.strip.groups.iter().flat_map(|group| &group.tabs).collect()
    }

    fn strip_tab<'a>(app: &'a GitApp, folder: &str) -> &'a StripTab {
        strip_tabs(app).into_iter().find(|tab| same_path(&tab.folder, folder)).unwrap_or_else(|| panic!("{folder} is not drawn"))
    }

    #[test]
    fn every_tab_carries_its_repositorys_badge() {
        let mut app = open_with_recent(&[FIRST]);
        push_session(&mut app, THIRD);
        app.rebuild_sidebar();
        let badges: Vec<&str> = app.sidebar.tabs.iter().map(|tab| tab.badge.as_str()).collect();
        assert_eq!(badges, vec!["FI", "FI", "FI"], "a worktree's tab wears its repository's letters, not its own");
        let drawn: Vec<(&str, &str)> = strip_tabs(&app).iter().map(|tab| (tab.folder.as_str(), tab.badge.as_str())).collect();
        assert_eq!(drawn, [(FIRST, "FI"), (SECOND, "FI"), (THIRD, "FI")], "no workspace: the strip is every tab");

        // Another repository opened: its own letters.
        let mut app = open_with_recent(&[FIRST, ELSEWHERE]);
        open_elsewhere(&mut app);
        assert!(app.sidebar.tabs.iter().all(|tab| tab.badge == "EL"));
    }

    #[test]
    fn the_strip_follows_the_picked_workspace() {
        let mut app = open_with_recent(&[FIRST, ELSEWHERE, OTHER]);
        glanced(&mut app, ELSEWHERE, Some(elsewhere_glance()));
        let id = pick_a_set(&mut app, vec![whole(ELSEWHERE), named(whole(FIRST), "Core"), whole(OTHER)]);

        let tabs = strip_tabs(&app);
        assert_eq!(tabs.iter().map(|tab| tab.folder.as_str()).collect::<Vec<_>>(), vec![FIRST, ELSEWHERE, OTHER]);
        assert_eq!(tabs.iter().map(|tab| tab.badge.as_str()).collect::<Vec<_>>(), vec!["FI", "EL", "OT"]);
        assert_eq!(tabs.iter().map(|tab| tab.repository.as_str()).collect::<Vec<_>>(), vec![FIRST, ELSEWHERE, OTHER]);
        assert_eq!(
            tabs.iter().map(|tab| tab.session).collect::<Vec<_>>(),
            vec![Some(0), None, None],
            "the open repository's tab is on its row, the others have none"
        );
        assert_eq!(
            tabs.iter().map(|tab| tab.label.as_str()).collect::<Vec<_>>(),
            vec!["main", "trunk", "other"],
            "from the glance, from the tab, and the folder's name while nothing is known"
        );
        assert_eq!(tabs.iter().map(|tab| tab.colour.is_some()).collect::<Vec<_>>(), vec![true, false, false]);
        assert_eq!(tabs.iter().map(|tab| tab.in_front).collect::<Vec<_>>(), vec![true, false, false]);
        assert!(tabs.iter().all(|tab| !tab.missing && !tab.closable && tab.drag == ListId::Set(id)), "a row has no ×");

        // The groups follow their names (the row's own, "Core" for the first), not his row order.
        assert!(app.settings.sidebar.move_in_set(id, OTHER, FIRST));
        app.rebuild_sidebar();
        assert_eq!(
            strip_tabs(&app).iter().map(|tab| tab.folder.as_str()).collect::<Vec<_>>(),
            vec![FIRST, ELSEWHERE, OTHER]
        );

        // Back to All: the strip is every tab again.
        pick(&mut app, None);
        let tabs = strip_tabs(&app);
        assert_eq!(tabs.iter().map(|tab| tab.folder.as_str()).collect::<Vec<_>>(), vec![FIRST, SECOND]);
        assert!(tabs.iter().all(|tab| tab.closable && tab.drag == ListId::Worktrees));
    }

    #[test]
    fn a_missing_row_is_a_missing_tab() {
        let mut app = open_with_recent(&[FIRST, ELSEWHERE]);
        glanced(&mut app, ELSEWHERE, Some(RepositoryGlance { head: GlanceHead::Branch("trunk".to_string()), ..Default::default() }));
        pick_a_set(
            &mut app,
            vec![WorkingSetItem::new(FIRST, SECOND), WorkingSetItem::new(FIRST, r"D:\gone"), WorkingSetItem::new(ELSEWHERE, ELSEWHERE_WT)],
        );

        let missing: Vec<bool> = [SECOND, r"D:\gone", ELSEWHERE_WT].iter().map(|folder| strip_tab(&app, folder).missing).collect();
        assert_eq!(missing, vec![false, true, true]);
        assert_eq!(strip_tab(&app, r"D:\gone").session, None);

        // Listed again by a read: no longer missing.
        glanced(&mut app, ELSEWHERE, Some(elsewhere_glance()));
        assert!(!strip_tab(&app, ELSEWHERE_WT).missing);
        assert_eq!(strip_tab(&app, ELSEWHERE_WT).label, "topic");
    }

    #[test]
    fn an_extra_tab_in_front_outlines_no_row() {
        let mut app = open_with_recent(&[FIRST]);
        pick_a_set(&mut app, vec![whole(FIRST)]);
        assert_eq!(outlined(&app), vec![true]);
        assert_eq!(app.window_title(), "GitCthulhu | CIM Wolt | first");

        // SECOND is a tab of the open repository that is no row: it is in front, and no row is.
        app.active = 1;
        app.rebuild_sidebar();
        assert_eq!(outlined(&app), vec![false], "not the repository's whole row in its place");
        assert!(!strip_tab(&app, FIRST).in_front);
        assert!(strip_tab(&app, SECOND).in_front);
        assert_eq!(strip_tab(&app, SECOND).drag, ListId::Worktrees);
        assert_eq!(app.window_title(), "GitCthulhu | CIM Wolt | first \u{203a} second", "the title names that folder");
    }

    #[test]
    fn the_windows_title_names_the_repository() {
        let mut app = open_with_recent(&[FIRST]);
        app.active = 1;
        app.rebuild_sidebar();
        assert_eq!(app.window_title(), "GitCthulhu | first \u{203a} second", "All: the repository, then the folder");
        app.active = 0;
        app.rebuild_sidebar();
        assert_eq!(app.window_title(), "GitCthulhu | first", "the repository's own folder says no more");

        // A workspace, the own folder unnamed: no place.
        let id = pick_a_set(&mut app, vec![whole(FIRST), WorkingSetItem::new(FIRST, SECOND)]);
        assert_eq!(app.window_title(), "GitCthulhu | CIM Wolt | first");
        // A name he gave always shows, on the own folder too.
        assert!(app.settings.sidebar.name_in_set(id, FIRST, "Core"));
        app.rebuild_sidebar();
        assert_eq!(app.window_title(), "GitCthulhu | CIM Wolt | first \u{203a} Core");
        // A worktree's row: the folder's name, or his.
        app.active = 1;
        app.rebuild_sidebar();
        assert_eq!(app.window_title(), "GitCthulhu | CIM Wolt | first \u{203a} second");
        assert!(app.settings.sidebar.name_in_set(id, SECOND, "Spike"));
        app.rebuild_sidebar();
        assert_eq!(app.window_title(), "GitCthulhu | CIM Wolt | first \u{203a} Spike");

        // Another repository open: its name leads.
        let mut app = open_with_recent(&[FIRST, ELSEWHERE]);
        open_elsewhere(&mut app);
        assert_eq!(app.window_title(), "GitCthulhu | elsewhere");
    }

    #[test]
    fn the_branch_row_names_the_repository() {
        let mut app = open_with_recent(&[FIRST, ELSEWHERE]);
        assert_eq!(app.sidebar.repository_name, "first");
        app.active = 1;
        app.rebuild_sidebar();
        assert_eq!(app.sidebar.repository_name, "first", "a worktree's tab is still the repository's");

        open_elsewhere(&mut app);
        assert_eq!(app.sidebar.repository_name, "elsewhere");

        let mut welcome = GitApp::welcome();
        welcome.rebuild_sidebar();
        assert_eq!(welcome.sidebar.repository_name, "");
    }

    #[test]
    fn the_plus_list_leaves_out_rows() {
        let mut app = open_with_recent(&[FIRST]);
        assert_eq!(row_paths(app.sidebar.unopened()), vec![THIRD], "under All: the worktree with no tab");

        let id = pick_a_set(&mut app, vec![whole(FIRST), WorkingSetItem::new(FIRST, THIRD)]);
        assert!(row_paths(app.sidebar.unopened()).is_empty(), "it is a row: the strip has it already");

        assert!(app.settings.sidebar.remove_from_set(id, THIRD));
        app.rebuild_sidebar();
        assert_eq!(row_paths(app.sidebar.unopened()), vec![THIRD], "not a row any more");
    }

    #[test]
    fn a_strip_tabs_menu_choice_moves_it_in_or_out_of_the_workspace() {
        use crate::context_menu::ContextActionKind;
        let mut app = open_with_recent(&[FIRST]);
        let id = pick_a_set(&mut app, vec![whole(FIRST)]);
        let _ = app.update(Message::SelectWorktreeTab(1));
        assert_eq!(strip_tab(&app, SECOND).drag, ListId::Worktrees, "SECOND is no row");

        let item = WorkingSetItem::new(FIRST, SECOND);
        let _ = app.update(Message::ContextMenuAction(ContextActionKind::AddToWorkspace { set: id, item }));
        assert_eq!(set_folders(&app, id), vec![FIRST, SECOND], "a new row, last");
        let row = strip_tab(&app, SECOND);
        assert_eq!((row.drag, row.session, row.closable), (ListId::Set(id), Some(1), false), "a row now, on its tab");

        let _ = app.update(Message::ContextMenuAction(ContextActionKind::RemoveFromSet { set: id, folder: SECOND.to_string() }));
        assert_eq!(strip_tab(&app, SECOND).drag, ListId::Worktrees, "no row again, its tab still open");
        assert_eq!(app.sessions.len(), 2);
    }

    /// What `fingerprint` makes of `settings` alone: the other inputs are empty.
    fn print(settings: &SidebarSettings) -> u64 {
        let folder = |path: &str| path.to_string();
        fingerprint(&ModelSource {
            repository: None,
            settings,
            catalogue: &[],
            sessions: Sessions::new(&[]),
            active: 0,
            folder: &folder,
            repositories: &[],
            glances: &[],
            worktree_colours: crate::worktree_ink::WORKTREE_COLOURS.map(crate::theme::hex_color),
        })
    }

    #[test]
    fn every_change_to_a_set_rebuilds_the_model() {
        use core_domain::ListMove;
        let mut settings = SidebarSettings::default();
        let first = settings.create_set("One", SetColour::Violet, SetIcon::Bolt).expect("name");
        let second = settings.create_set("Two", SetColour::Gold, SetIcon::Star).expect("name");
        assert!(settings.add_to_set(first, whole(r"D:\a")));
        assert!(settings.add_to_set(first, whole(r"D:\b")));

        let changes = |settings: &mut SidebarSettings, what: &str, change: &dyn Fn(&mut SidebarSettings)| {
            let before = print(settings);
            change(settings);
            assert_ne!(before, print(settings), "{what} must rebuild the model");
        };
        changes(&mut settings, "a name", &|s| {
            s.edit_set(first, "One!", SetColour::Violet, SetIcon::Bolt).expect("name");
        });
        changes(&mut settings, "a colour", &|s| {
            s.edit_set(first, "One!", SetColour::Pink, SetIcon::Bolt).expect("name");
        });
        changes(&mut settings, "an icon", &|s| {
            s.edit_set(first, "One!", SetColour::Pink, SetIcon::Globe).expect("name");
        });
        changes(&mut settings, "the order of the sets", &|s| {
            assert!(s.move_set(second, ListMove::Up));
        });
        changes(&mut settings, "a row added", &|s| {
            assert!(s.add_to_set(first, whole(r"D:\c")));
        });
        changes(&mut settings, "a row moved", &|s| {
            let top = s.set(first).expect("the set").items[0].folder().to_string();
            assert!(s.move_in_set(first, r"D:\c", &top));
        });
        changes(&mut settings, "a row's name", &|s| {
            assert!(s.name_in_set(first, r"D:\c", "See"));
        });
        changes(&mut settings, "the picked set", &|s| {
            assert!(s.pick_set(Some(first)));
        });

        let before = print(&settings);
        assert!(settings.note_last(first, r"D:\a"));
        assert_eq!(before, print(&settings), "`last` is drawn nowhere");
    }

    // ---- Workspaces: picking one, and clicking, removing and dragging its rows ----

    /// A set called `name` holding `items`, listed but not picked.
    fn make_set(app: &mut GitApp, name: &str, items: Vec<WorkingSetItem>) -> u32 {
        let sidebar = &mut app.settings.sidebar;
        let (colour, icon) = sidebar.unused_look();
        let id = sidebar.create_set(name, colour, icon).expect("a free name");
        for item in items {
            assert!(sidebar.add_to_set(id, item), "added once");
        }
        app.rebuild_sidebar();
        id
    }

    fn last_of(app: &GitApp, id: u32) -> Option<String> {
        app.settings.sidebar.set(id).and_then(|set| set.last.clone())
    }

    fn outlined(app: &GitApp) -> Vec<bool> {
        app.sidebar.repositories.iter().map(|row| row.current).collect()
    }

    fn folders(app: &GitApp) -> Vec<&str> {
        app.sidebar.repositories.iter().map(|row| row.path.as_str()).collect()
    }

    fn set_folders(app: &GitApp, id: u32) -> Vec<String> {
        app.settings.sidebar.set(id).map(|set| set.items.iter().map(|item| item.folder().to_string()).collect()).unwrap_or_default()
    }

    fn pick(app: &mut GitApp, id: Option<u32>) {
        let _ = app.update(Message::WorkingSetPicked(id));
    }

    fn click_row(app: &mut GitApp, folder: &str) {
        let _ = app.update(Message::SetRowClicked { folder: folder.to_string() });
    }

    #[test]
    fn a_pick_opens_the_row_last_in_front() {
        let both = || vec![whole(ELSEWHERE), WorkingSetItem::new(ELSEWHERE, ELSEWHERE_WT)];
        let mut app = first_open_with_a_pin_of_elsewhere();
        let id = make_set(&mut app, "CIM Wolt", both());
        assert!(app.settings.sidebar.note_last(id, ELSEWHERE_WT));

        pick(&mut app, Some(id));
        assert!(app.opening);
        assert_eq!(app.settings.sidebar.picked, Some(id));
        assert_eq!(app.front_after_open, Some((ELSEWHERE.to_string(), ELSEWHERE_WT.to_string(), false)));
        open_elsewhere(&mut app);
        load_catalogue_list(&mut app, elsewhere_list());
        land(&mut app, ELSEWHERE_WT);
        assert_eq!(app.sessions[app.active].path, ELSEWHERE_WT, "that tab is in front");
        assert_eq!(outlined(&app), vec![false, true], "and its row is outlined");

        // Nothing was last in front: the first row's own folder comes forward.
        let mut app = first_open_with_a_pin_of_elsewhere();
        let id = make_set(&mut app, "CIM Wolt", both());
        pick(&mut app, Some(id));
        assert_eq!(app.front_after_open, Some((ELSEWHERE.to_string(), ELSEWHERE.to_string(), false)));
        open_elsewhere(&mut app);
        load_catalogue_list(&mut app, elsewhere_list());
        assert_eq!(app.sessions[app.active].path, ELSEWHERE);
        assert_eq!(outlined(&app), vec![true, false]);
    }

    #[test]
    fn a_pick_of_where_he_already_is_opens_nothing() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let saved = counting_saves(&mut app);
        let id = make_set(&mut app, "CIM Wolt", vec![whole(FIRST), WorkingSetItem::new(FIRST, SECOND)]);
        assert!(app.settings.sidebar.note_last(id, SECOND), "the other row was last in front");
        app.repository_filter = "typed".to_string();

        pick(&mut app, Some(id));

        assert!(!app.opening);
        assert!(app.front_after_open.is_none());
        assert_eq!(app.settings.sidebar.picked, Some(id), "it is picked all the same");
        assert_eq!(app.sessions[app.active].path, FIRST, "the tab in front stays");
        assert!(app.repository_filter.is_empty(), "the filter is cleared on a switch");
        assert_eq!(saves(&saved, 1), 1);
    }

    #[test]
    fn picking_all_opens_nothing_and_shows_every_repository_in_order() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        app.settings.recent_repositories = vec![ELSEWHERE.to_string(), FIRST.to_string()];
        pick_a_set(&mut app, vec![whole(FIRST)]);
        assert_eq!(folders(&app), vec![FIRST]);
        let saved = counting_saves(&mut app);

        pick(&mut app, None);

        assert!(!app.opening);
        assert!(app.settings.sidebar.picked.is_none());
        assert_eq!(folders(&app), vec![ELSEWHERE, FIRST], "every listed repository, in the order he kept");
        assert!(app.sidebar.picked_set.is_none());
        assert_eq!(saves(&saved, 1), 1);
    }

    #[test]
    fn an_empty_set_opens_nothing() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let id = make_set(&mut app, "CIM Wolt", Vec::new());
        pick(&mut app, Some(id));
        assert!(!app.opening);
        assert_eq!(app.settings.sidebar.picked, Some(id));
        assert!(app.sidebar.repositories.is_empty());
    }

    #[test]
    fn a_pick_of_a_set_that_is_not_there_does_nothing() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        app.repository_filter = "typed".to_string();
        pick(&mut app, Some(99));
        assert!(app.settings.sidebar.picked.is_none());
        assert_eq!(app.repository_filter, "typed");
        assert!(!app.opening);
    }

    #[test]
    fn a_pick_while_a_repository_opens_is_ignored() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let one = make_set(&mut app, "One", vec![whole(ELSEWHERE)]);
        let two = make_set(&mut app, "Two", vec![whole(ELSEWHERE), WorkingSetItem::new(ELSEWHERE, ELSEWHERE_WT)]);
        assert!(app.settings.sidebar.pick_set(Some(one)));
        app.repository_filter = "typed".to_string();
        let _ = app.update(Message::OpenRepository(ELSEWHERE.to_string()));
        assert!(app.opening);
        let saved = counting_saves(&mut app);

        pick(&mut app, Some(two));
        pick(&mut app, None);

        assert_eq!(app.settings.sidebar.picked, Some(one));
        assert!(app.front_after_open.is_none());
        assert_eq!(app.repository_filter, "typed");
        assert_eq!(saves(&saved, 0), 0, "nothing was saved");
    }

    #[test]
    fn a_failed_open_leaves_the_set_picked_and_nothing_pending() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let one = make_set(&mut app, "One", vec![whole(ELSEWHERE), WorkingSetItem::new(ELSEWHERE, ELSEWHERE_WT)]);
        let two = make_set(&mut app, "Two", vec![whole(ELSEWHERE)]);

        pick(&mut app, Some(one));
        assert!(app.front_after_open.is_some());
        let _ = app.update(Message::RepositoryOpened(ELSEWHERE.to_string(), Err(open_failure(ELSEWHERE, "no"))));

        assert_eq!(app.settings.sidebar.picked, Some(one), "still picked");
        assert!(app.front_after_open.is_none(), "nothing pending");
        assert!(app.open_failure.is_some(), "the error shows as today");
        assert!(!app.opening);

        pick(&mut app, Some(two));
        assert!(app.opening, "another pick opens at once");
        assert_eq!(app.settings.sidebar.picked, Some(two));
        assert!(app.open_failure.is_none());
    }

    #[test]
    fn a_click_on_each_kind_of_row() {
        // Whole, closed, alone in the set: it means its own folder all the same.
        let mut app = first_open_with_a_pin_of_elsewhere();
        pick_a_set(&mut app, vec![whole(ELSEWHERE)]);
        click_row(&mut app, ELSEWHERE);
        assert!(app.opening);
        assert_eq!(app.front_after_open, Some((ELSEWHERE.to_string(), ELSEWHERE.to_string(), true)));

        // Whole, closed, beside its own worktree: the same.
        let mut app = first_open_with_a_pin_of_elsewhere();
        pick_a_set(&mut app, vec![whole(ELSEWHERE), WorkingSetItem::new(ELSEWHERE, ELSEWHERE_WT)]);
        click_row(&mut app, ELSEWHERE);
        assert!(app.opening);
        assert_eq!(app.front_after_open, Some((ELSEWHERE.to_string(), ELSEWHERE.to_string(), true)));

        // Whole, open, with its worktree in front and also a row: the own folder's tab comes forward.
        let mut app = first_open_with_a_pin_of_elsewhere();
        app.active = 1;
        pick_a_set(&mut app, vec![whole(FIRST), WorkingSetItem::new(FIRST, SECOND)]);
        assert_eq!(outlined(&app), vec![false, true]);
        click_row(&mut app, FIRST);
        assert_eq!(app.sessions[app.active].path, FIRST);
        assert!(!app.opening);
        assert_eq!(outlined(&app), vec![true, false]);

        // A worktree row of the open repository: its tab, opened if need be.
        click_row(&mut app, SECOND);
        assert_eq!(app.sessions[app.active].path, SECOND);
        pick_a_set_row_added(&mut app, THIRD);
        click_row(&mut app, THIRD);
        assert_eq!(app.worktree_opening.as_deref(), Some(THIRD));

        // The outlined row: nothing.
        let mut app = first_open_with_a_pin_of_elsewhere();
        pick_a_set(&mut app, vec![whole(FIRST), WorkingSetItem::new(FIRST, SECOND)]);
        let tabs = app.sessions.len();
        click_row(&mut app, FIRST);
        assert!(!app.opening && app.worktree_opening.is_none());
        assert_eq!((app.active, app.sessions.len()), (0, tabs));

        // A worktree row of a closed repository opens it with that tab in front.
        let mut app = first_open_with_a_pin_of_elsewhere();
        pick_a_set(&mut app, vec![WorkingSetItem::new(ELSEWHERE, ELSEWHERE_WT)]);
        click_row(&mut app, ELSEWHERE_WT);
        assert!(app.opening);
        assert_eq!(app.front_after_open, Some((ELSEWHERE.to_string(), ELSEWHERE_WT.to_string(), true)));
    }

    #[test]
    fn a_press_on_another_repositorys_row_tab_switches_with_that_tab_in_front() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        pick_a_set(
            &mut app,
            vec![whole(FIRST), WorkingSetItem::new(FIRST, SECOND), WorkingSetItem::new(ELSEWHERE, ELSEWHERE_WT)],
        );

        // Cold: never opened this run. The full open runs, and the pressed tab is in front when it lands.
        click_row(&mut app, ELSEWHERE_WT);
        assert!(app.opening);
        open_elsewhere(&mut app);
        load_catalogue_list(&mut app, elsewhere_list());
        land(&mut app, ELSEWHERE_WT);
        assert!(app.is_current_repository(ELSEWHERE));
        assert_eq!(app.sessions[app.active].path, ELSEWHERE_WT);

        // Warm: left this run. No open runs, and the pressed tab is in front at once.
        click_row(&mut app, SECOND);
        assert!(!app.opening, "no opener");
        assert!(app.is_current_repository(FIRST));
        assert_eq!(app.sessions[app.active].path, SECOND);
        assert!(app.front_after_open.is_none(), "nothing left pending");

        click_row(&mut app, ELSEWHERE_WT);
        assert!(!app.opening);
        assert!(app.is_current_repository(ELSEWHERE));
        assert_eq!(app.sessions[app.active].path, ELSEWHERE_WT);
    }

    /// A worktree of the open repository added to the picked set.
    fn pick_a_set_row_added(app: &mut GitApp, folder: &str) {
        let id = app.settings.sidebar.picked.expect("a picked set");
        assert!(app.settings.sidebar.add_to_set(id, WorkingSetItem::new(FIRST, folder)));
        app.rebuild_sidebar();
    }

    #[test]
    fn a_removed_worktree_stays_as_a_missing_row() {
        // The open repository: its list arrives without the worktree.
        let mut app = first_open_with_a_pin_of_elsewhere();
        let id = pick_a_set(&mut app, vec![whole(FIRST), WorkingSetItem::new(FIRST, THIRD)]);
        load_catalogue_list(&mut app, vec![linked(FIRST, "main", true), linked(SECOND, "feature", false)]);
        let missing: Vec<bool> = app.sidebar.repositories.iter().map(|row| row.missing).collect();
        assert_eq!(missing, vec![false, true]);

        let tabs = app.sessions.len();
        click_row(&mut app, THIRD);
        assert!(app.worktree_opening.is_none() && !app.opening, "a click opens nothing");
        assert_eq!(app.sessions.len(), tabs);

        let saved = counting_saves(&mut app);
        let (pins, order) = (app.settings.sidebar.pinned.clone(), app.settings.sidebar.arrangements.clone());
        let _ = app.update(Message::RemoveFromSet { set: id, folder: THIRD.to_string() });
        assert_eq!(set_folders(&app, id), vec![FIRST], "× still takes it out");
        assert_eq!((app.sessions.len(), &app.settings.sidebar.pinned, &app.settings.sidebar.arrangements), (tabs, &pins, &order));
        assert_eq!(saves(&saved, 1), 1);

        // A closed repository: a read that does not list it. A pick of the set opens nothing.
        let mut app = first_open_with_a_pin_of_elsewhere();
        let id = make_set(&mut app, "CIM Wolt", vec![WorkingSetItem::new(ELSEWHERE, ELSEWHERE_WT)]);
        assert!(app.settings.sidebar.note_last(id, ELSEWHERE_WT));
        glanced(&mut app, ELSEWHERE, Some(RepositoryGlance { head: GlanceHead::Branch("trunk".to_string()), ..Default::default() }));
        pick(&mut app, Some(id));
        assert!(!app.opening);
        assert!(app.front_after_open.is_none());
        assert_eq!(app.settings.sidebar.picked, Some(id));
    }

    #[test]
    fn what_was_last_in_front_is_kept() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let id = pick_a_set(&mut app, vec![whole(FIRST), WorkingSetItem::new(FIRST, SECOND)]);
        let _ = app.update(Message::SelectWorktreeTab(1));
        assert_eq!(last_of(&app, id).as_deref(), Some(SECOND));
        let _ = app.update(Message::SelectWorktreeTab(0));
        assert_eq!(last_of(&app, id).as_deref(), Some(FIRST));

        // A pin outside the set: the set stays picked, no row is outlined, and `last` is kept.
        clicked(&mut app, ELSEWHERE, ELSEWHERE_WT);
        open_elsewhere(&mut app);
        load_catalogue_list(&mut app, elsewhere_list());
        land(&mut app, ELSEWHERE_WT);
        assert_eq!(app.sessions[app.active].path, ELSEWHERE_WT);
        assert_eq!(app.settings.sidebar.picked, Some(id));
        assert!(outlined(&app).iter().all(|current| !current));
        assert_eq!(last_of(&app, id).as_deref(), Some(FIRST));

        // While the tabs are put back, a tab shown for a moment is not recorded.
        let mut app = crate::app::tests::app_remembering(&[FIRST, SECOND, THIRD], SECOND);
        let id = pick_a_set(
            &mut app,
            vec![whole(FIRST), WorkingSetItem::new(FIRST, SECOND), WorkingSetItem::new(FIRST, THIRD)],
        );
        load_catalogue_list(&mut app, all_three());
        assert!(app.worktree_opening.is_some(), "the restore is under way");
        assert_eq!(last_of(&app, id), None, "FIRST is in front for the moment");
        land(&mut app, SECOND);
        assert_eq!(last_of(&app, id), None);
        land(&mut app, THIRD);
        assert_eq!(app.sessions[app.active].path, SECOND);
        assert_eq!(last_of(&app, id).as_deref(), Some(SECOND), "recorded once the restore is done");
    }

    #[test]
    fn a_draft_survives_a_switch_there_and_back() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let _ = app.update(Message::CommitMessageChanged("half-written message".into()));
        let there = make_set(&mut app, "There", vec![whole(ELSEWHERE)]);
        let back = make_set(&mut app, "Back", vec![whole(FIRST)]);

        pick(&mut app, Some(there));
        open_elsewhere(&mut app);
        load_catalogue_list(&mut app, elsewhere_list());
        assert!(app.is_current_repository(ELSEWHERE));
        assert!(app.session().commit_message.is_empty(), "the other repository starts as itself");

        // Left this run: the pick switches back warm, with no open to wait for.
        pick(&mut app, Some(back));
        assert!(!app.opening);
        assert!(app.is_current_repository(FIRST));
        assert_eq!(app.session().commit_message, "half-written message");
        assert_eq!(app.settings.sidebar.picked, Some(back));
    }

    #[test]
    fn the_picked_set_is_shown_at_start_and_opens_nothing() {
        let mut settings =
            AppSettings { recent_repositories: vec![FIRST.to_string(), ELSEWHERE.to_string()], ..AppSettings::default() };
        let id = settings.sidebar.create_set("CIM Wolt", SetColour::Violet, SetIcon::Bolt).expect("name");
        assert!(settings.sidebar.add_to_set(id, whole(ELSEWHERE)));
        assert!(settings.sidebar.pick_set(Some(id)));

        let app = app_opened_with(FIRST, settings);

        assert_eq!(folders(&app), vec![ELSEWHERE], "the set's rows");
        assert_eq!(outlined(&app), vec![false], "none is current");
        assert!(!app.opening);
        assert!(app.front_after_open.is_none());
        assert_eq!(app.sessions.len(), 1);
        assert_eq!(app.sidebar.picked_set, Some((id, "CIM Wolt".to_string())));
    }

    #[test]
    fn a_drag_in_a_set_moves_only_that_set() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let other = make_set(&mut app, "Other", vec![whole(FIRST), whole(ELSEWHERE)]);
        let id = pick_a_set(
            &mut app,
            vec![whole(ELSEWHERE), WorkingSetItem::new(ELSEWHERE, ELSEWHERE_WT), whole(FIRST)],
        );
        let (recent, others) = (app.settings.recent_repositories.clone(), set_folders(&app, other));
        let saved = counting_saves(&mut app);
        assert!(app.can_drag(ListId::Set(id)));

        press(&mut app, ListId::Set(id), ELSEWHERE, ListClick::OpenSetRow);
        over(&mut app, ELSEWHERE_WT);
        over(&mut app, FIRST);
        release(&mut app);

        assert_eq!(set_folders(&app, id), vec![FIRST, ELSEWHERE, ELSEWHERE_WT], "onto another repository: all its rows");
        assert_eq!(folders(&app), vec![FIRST, ELSEWHERE, ELSEWHERE_WT], "the rows follow");
        assert_eq!(app.settings.recent_repositories, recent, "the repositories' order is untouched");
        assert_eq!(set_folders(&app, other), others, "so is the other set");
        assert!(!app.opening, "a drag that went somewhere is not a click");
        assert_eq!(saves(&saved, 1), 1, "saved once");

        // A menu's move works on the same set, and the same rule stops it while sorted.
        let _ = app.update(Message::ListMoved { list: ListId::Set(id), item: ELSEWHERE_WT.to_string(), to: core_domain::ListMove::Top });
        assert_eq!(set_folders(&app, id), vec![ELSEWHERE_WT, ELSEWHERE, FIRST]);

        // Sorted, or filtered: no drag starts. A sort stops a menu's move too; a filter does not.
        let drag_is_a_click = |app: &mut GitApp| {
            assert!(!app.can_drag(ListId::Set(id)));
            press(app, ListId::Set(id), FIRST, ListClick::OpenSetRow);
            over(app, ELSEWHERE);
            assert!(!app.list_drag.as_ref().expect("held").moved, "the pointer crossing rows never makes it a drag");
            let _ = app.update(Message::ListDragCancelled);
        };
        let step = |app: &mut GitApp| {
            let _ = app.update(Message::ListMoved { list: ListId::Set(id), item: FIRST.to_string(), to: core_domain::ListMove::Up });
        };
        let before = set_folders(&app, id);
        app.settings.sidebar.repository_sort = core_domain::ListSort::Name;
        drag_is_a_click(&mut app);
        step(&mut app);
        assert_eq!(set_folders(&app, id), before);
        app.settings.sidebar.repository_sort = core_domain::ListSort::Manual;
        app.repository_filter = "x".to_string();
        drag_is_a_click(&mut app);
        step(&mut app);
        assert_eq!(set_folders(&app, id), vec![FIRST, ELSEWHERE_WT, ELSEWHERE], "past a repository's rows, not between them");
    }

    // ---- Workspaces: making, editing, deleting and renaming ----

    use crate::app::SetPrompt;
    use crate::view::{delete_set_question, name_fault_text};
    use core_domain::SetNameFault;

    fn type_name(app: &mut GitApp, name: &str) {
        let _ = app.update(Message::SetPromptName(name.to_string()));
    }

    fn submit_prompt(app: &mut GitApp) {
        let _ = app.update(Message::SetPromptSubmitted);
    }

    fn set_names(app: &GitApp) -> Vec<String> {
        app.settings.sidebar.sets.iter().map(|set| set.name.clone()).collect()
    }

    #[test]
    fn making_a_set_picks_it_and_opens_nothing() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let before = make_set(&mut app, "Before", vec![whole(ELSEWHERE)]);
        let look = app.settings.sidebar.unused_look();
        assert_ne!(look, (SetColour::default(), SetIcon::default()), "the first look is taken");
        let saved = counting_saves(&mut app);

        let _ = app.update(Message::AskNewSet { filing: None });
        assert_eq!(
            app.set_prompt,
            Some(SetPrompt::Edit {
                id: None,
                name: String::new(),
                colour: look.0,
                icon: look.1,
                filing: None
            }),
            "it starts with the unused look"
        );

        type_name(&mut app, "  CIM Wolt ");
        submit_prompt(&mut app);

        assert!(app.set_prompt.is_none());
        let id = app.settings.sidebar.picked.expect("it is picked");
        assert_ne!(id, before);
        let set = app.settings.sidebar.set(id).expect("it exists");
        assert_eq!((set.name.as_str(), set.colour, set.icon), ("CIM Wolt", look.0, look.1));
        assert!(set.items.is_empty());
        assert!(!app.opening && app.front_after_open.is_none());
        assert!(app.is_current_repository(FIRST));
        assert!(app.sidebar.repositories.is_empty(), "its list is empty");
        assert_eq!(saves(&saved, 1), 1, "saved once");
    }

    #[test]
    fn making_one_from_a_rows_menu_files_the_row_and_stays_put() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let other = pick_a_set(&mut app, vec![whole(FIRST)]);
        let saved = counting_saves(&mut app);

        let filed = WorkingSetItem::new(ELSEWHERE, ELSEWHERE_WT);
        let _ = app.update(Message::AskNewSet { filing: Some(filed.clone()) });
        type_name(&mut app, "Filed away");
        submit_prompt(&mut app);

        let made = app.settings.sidebar.sets.last().expect("a new set");
        assert_eq!((made.name.as_str(), made.items.clone()), ("Filed away", vec![filed]));
        assert_eq!(app.settings.sidebar.picked, Some(other), "not picked");
        assert!(app.is_current_repository(FIRST));
        assert!(!app.opening);
        assert!(app.front_after_open.is_none());
        assert_eq!(folders(&app), vec![FIRST], "the picked set's rows are as they were");
        assert_eq!(app.sidebar.chips.len(), 3, "its chip appears");
        assert_eq!(saves(&saved, 1), 1);
    }

    #[test]
    fn a_bad_name_keeps_the_dialog_open() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        make_set(&mut app, "CIM Wolt", Vec::new());
        let saved = counting_saves(&mut app);
        let _ = app.update(Message::AskNewSet { filing: None });

        type_name(&mut app, "all");
        assert_eq!(app.set_prompt_fault, None, "nothing is said before a submit is refused");
        submit_prompt(&mut app);
        assert!(app.set_prompt.is_some(), "the dialog stays");
        assert_eq!(app.set_prompt_fault, Some(SetNameFault::Reserved));
        assert_eq!(set_names(&app), vec!["CIM Wolt"], "nothing is made");
        type_name(&mut app, "alL");
        assert_eq!(app.set_prompt_fault, None, "the next keystroke clears it");

        type_name(&mut app, "   ");
        submit_prompt(&mut app);
        assert_eq!(app.set_prompt_fault, Some(SetNameFault::Empty));
        type_name(&mut app, "cim wolt");
        submit_prompt(&mut app);
        assert_eq!(app.set_prompt_fault, Some(SetNameFault::Taken));
        assert_eq!(set_names(&app), vec!["CIM Wolt"]);
        assert!(app.settings.sidebar.picked.is_none());
        assert_eq!(saves(&saved, 0), 0, "nothing was saved");

        assert_eq!(name_fault_text(SetNameFault::Empty, ""), "Give it a name.");
        assert_eq!(
            name_fault_text(SetNameFault::Reserved, "All"),
            "\"All\" is the whole list. Choose another name."
        );
        assert_eq!(
            name_fault_text(SetNameFault::Taken, " cim wolt "),
            "There is already a workspace called cim wolt."
        );

        // A name is cut as it is typed, and then goes through.
        type_name(&mut app, &"x".repeat(core_domain::MAX_SET_NAME + 20));
        let Some(SetPrompt::Edit { name, .. }) = &app.set_prompt else { panic!("the dialog is open") };
        assert_eq!(name.chars().count(), core_domain::MAX_SET_NAME);
        submit_prompt(&mut app);
        assert!(app.set_prompt.is_none());
        assert_eq!(set_names(&app).len(), 2);
    }

    #[test]
    fn editing_keeps_the_rows_and_the_id() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let id = make_set(&mut app, "CIM Wolt", vec![whole(FIRST), whole(ELSEWHERE)]);
        assert!(app.settings.sidebar.note_last(id, ELSEWHERE));
        let rows = app.settings.sidebar.set(id).expect("set").items.clone();
        let saved = counting_saves(&mut app);

        let _ = app.update(Message::AskEditSet(id));
        let Some(SetPrompt::Edit { id: Some(asked), name, colour, icon, filing: None }) = app.set_prompt.clone() else {
            panic!("an edit is asked");
        };
        assert_eq!((asked, name.as_str()), (id, "CIM Wolt"));
        assert_eq!((colour, icon), (SetColour::Violet, SetIcon::Bolt));

        let _ = app.update(Message::SetPromptColour(SetColour::Pink));
        let _ = app.update(Message::SetPromptIcon(SetIcon::Globe));
        submit_prompt(&mut app);

        assert!(app.set_prompt.is_none());
        let set = app.settings.sidebar.set(id).expect("same id");
        assert_eq!((set.name.as_str(), set.colour, set.icon), ("CIM Wolt", SetColour::Pink, SetIcon::Globe));
        assert_eq!(set.items, rows);
        assert_eq!(set.last.as_deref(), Some(ELSEWHERE));
        assert_eq!(saves(&saved, 1), 1);

        // Another set's name is refused; its own is fine.
        let other = make_set(&mut app, "Other", Vec::new());
        let _ = app.update(Message::AskEditSet(other));
        type_name(&mut app, "CIM WOLT");
        submit_prompt(&mut app);
        assert_eq!(app.set_prompt_fault, Some(SetNameFault::Taken));
        type_name(&mut app, "OTHER");
        submit_prompt(&mut app);
        assert_eq!(app.settings.sidebar.set(other).expect("set").name, "OTHER");
    }

    #[test]
    fn cancel_changes_nothing() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let id = make_set(&mut app, "CIM Wolt", vec![whole(FIRST)]);
        let before = app.settings.sidebar.clone();
        let saved = counting_saves(&mut app);

        let _ = app.update(Message::AskEditSet(id));
        type_name(&mut app, "Else");
        let _ = app.update(Message::SetPromptColour(SetColour::Coral));
        let _ = app.update(Message::SetPromptCancelled);
        assert!(app.set_prompt.is_none());

        let _ = app.update(Message::AskNewSet { filing: None });
        type_name(&mut app, "New");
        let _ = app.update(Message::SetPromptCancelled);
        let _ = app.update(Message::AskDeleteSet(id));
        let _ = app.update(Message::SetPromptCancelled);

        assert!(app.set_prompt.is_none());
        assert_eq!(app.settings.sidebar, before);
        assert_eq!(saves(&saved, 0), 0);
    }

    #[test]
    fn deleting_asks_only_when_there_are_rows() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let empty = make_set(&mut app, "Empty", Vec::new());
        let full = make_set(&mut app, "CIM Wolt", vec![whole(FIRST), whole(ELSEWHERE), WorkingSetItem::new(FIRST, SECOND)]);
        let saved = counting_saves(&mut app);

        let _ = app.update(Message::AskDeleteSet(empty));
        assert!(app.set_prompt.is_none(), "an empty one goes at once");
        assert_eq!(set_names(&app), vec!["CIM Wolt"]);
        assert_eq!(saves(&saved, 1), 1);

        let _ = app.update(Message::AskDeleteSet(full));
        assert_eq!(app.set_prompt, Some(SetPrompt::Delete { id: full }));
        assert!(app.settings.sidebar.set(full).is_some(), "nothing yet");
        assert_eq!(
            delete_set_question("CIM Wolt", 3),
            (
                "Delete CIM Wolt?".to_string(),
                "Its list of 3 goes with it. Nothing on disk changes, and the repositories stay under All.".to_string()
            )
        );

        // Deleting the picked one shows All and opens nothing.
        assert!(app.settings.sidebar.pick_set(Some(full)));
        app.rebuild_sidebar();
        assert_eq!(folders(&app).len(), 3);
        let (recent, pins) = (app.settings.recent_repositories.clone(), app.settings.sidebar.pinned.clone());
        submit_prompt(&mut app);
        assert!(app.set_prompt.is_none());
        assert!(app.settings.sidebar.sets.is_empty());
        assert!(app.settings.sidebar.picked.is_none());
        assert_eq!(folders(&app), vec![FIRST, ELSEWHERE], "every listed repository again");
        assert!(!app.opening && app.front_after_open.is_none());
        assert_eq!((app.settings.recent_repositories.clone(), app.settings.sidebar.pinned.clone()), (recent, pins));
        assert_eq!(saves(&saved, 2), 2);
    }

    #[test]
    fn a_prompt_about_a_set_that_has_gone_is_dropped() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let id = make_set(&mut app, "CIM Wolt", vec![whole(FIRST)]);
        let _ = app.update(Message::AskDeleteSet(id));
        assert!(app.settings.sidebar.delete_set(id));
        let saved = counting_saves(&mut app);
        submit_prompt(&mut app);
        assert!(app.set_prompt.is_none());
        assert_eq!(saves(&saved, 0), 0, "nothing changed, so nothing is saved");

        let id = make_set(&mut app, "Again", vec![whole(FIRST)]);
        let _ = app.update(Message::AskEditSet(id));
        assert!(app.settings.sidebar.delete_set(id));
        submit_prompt(&mut app);
        assert!(app.set_prompt.is_none());
        assert!(app.settings.sidebar.sets.is_empty());

        // A set that is not there is not asked about.
        let _ = app.update(Message::AskEditSet(99));
        let _ = app.update(Message::AskDeleteSet(99));
        let _ = app.update(Message::AskRenameSetRow { set: 99, folder: FIRST.to_string() });
        assert!(app.set_prompt.is_none());
    }

    #[test]
    fn renaming_a_row() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let id = pick_a_set(&mut app, vec![whole(FIRST), WorkingSetItem::new(FIRST, SECOND)]);
        let saved = counting_saves(&mut app);

        let _ = app.update(Message::AskRenameSetRow { set: id, folder: SECOND.to_string() });
        assert_eq!(
            app.set_prompt,
            Some(SetPrompt::RenameRow { set: id, folder: SECOND.to_string(), name: "second".to_string() }),
            "it starts with the name shown"
        );
        type_name(&mut app, "CIM Backend");
        submit_prompt(&mut app);
        assert!(app.set_prompt.is_none());
        assert_eq!(shown_rows(&app)[1].0, "CIM Backend");
        assert_eq!(saves(&saved, 1), 1);

        // The other set's rows and the folder's own name are not touched.
        let other = make_set(&mut app, "Other", vec![WorkingSetItem::new(FIRST, SECOND)]);
        assert_eq!(app.settings.sidebar.set(other).expect("set").items[0].name, None);

        // Blank goes back to the folder's name.
        let _ = app.update(Message::AskRenameSetRow { set: id, folder: SECOND.to_string() });
        type_name(&mut app, "   ");
        submit_prompt(&mut app);
        assert_eq!(shown_rows(&app)[1].0, "second");
        assert_eq!(app.settings.sidebar.set(id).expect("set").items[1].name, None);
    }

    #[test]
    fn renaming_a_repository_names_it_everywhere_and_leaves_its_folder() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let saved = counting_saves(&mut app);
        let folder = core_domain::folder_name(FIRST).to_string();
        let ask = Message::ContextMenuAction(crate::context_menu::ContextActionKind::RenameRepository { repository: FIRST.to_string() });

        let _ = app.update(ask.clone());
        assert_eq!(
            app.set_prompt,
            Some(SetPrompt::RenameRepository { repository: FIRST.to_string(), name: folder.clone() }),
            "it starts with the name shown"
        );
        type_name(&mut app, "amp-rea");
        submit_prompt(&mut app);
        assert!(app.set_prompt.is_none());
        assert_eq!(saves(&saved, 1), 1);

        let row = app.sidebar.repositories.iter().find(|row| row.path == FIRST).expect("its row");
        assert_eq!((row.name.as_str(), row.badge.as_str()), ("amp-rea", "AR"));
        assert!(row.tip.contains(&crate::session::shown_path(FIRST)), "the folder is still in the tip: {}", row.tip);
        assert_eq!(app.sidebar.repository_name, "amp-rea");
        assert!(app.sidebar.title.contains("amp-rea"), "{}", app.sidebar.title);
        assert_eq!(app.settings.recent_repositories[0], FIRST, "the folder is the one it was");
        let other = app.sidebar.repositories.iter().find(|row| row.path == ELSEWHERE).expect("the other row");
        assert_eq!(other.name, "elsewhere", "no other repository is renamed");

        // Blank goes back to the folder's name.
        let _ = app.update(ask);
        assert!(matches!(&app.set_prompt, Some(SetPrompt::RenameRepository { name, .. }) if name == "amp-rea"));
        type_name(&mut app, "   ");
        submit_prompt(&mut app);
        let row = app.sidebar.repositories.iter().find(|row| row.path == FIRST).expect("its row");
        assert_eq!(row.name, folder);
        assert!(app.settings.sidebar.names.is_empty());
    }

    #[test]
    fn a_renamed_row_with_no_branch_shows_its_whole_folder() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let _ = app.update(Message::AskRenameRepository(ELSEWHERE.to_string()));
        type_name(&mut app, "Other place");
        submit_prompt(&mut app);
        let row = app.sidebar.repositories.iter().find(|row| row.path == ELSEWHERE).expect("its row");
        assert_eq!((row.name.as_str(), row.second_line.as_str()), ("Other place", crate::session::shown_path(ELSEWHERE).as_str()));
    }

    #[test]
    fn a_repository_that_is_not_listed_is_not_renamed() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let _ = app.update(Message::AskRenameRepository(r"D:\nowhere".to_string()));
        assert!(app.set_prompt.is_none());
    }

    #[test]
    fn a_workspace_row_of_the_repository_takes_his_name_for_it() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        app.settings.sidebar.name_repository(FIRST, "amp-rea");
        let id = pick_a_set(&mut app, vec![whole(FIRST), WorkingSetItem::new(FIRST, SECOND)]);
        assert_eq!(shown_rows(&app)[0].0, "amp-rea");
        assert_eq!(shown_rows(&app)[1].0, "second", "a worktree's row keeps its folder's name");

        let _ = app.update(Message::AskRenameSetRow { set: id, folder: FIRST.to_string() });
        assert!(matches!(&app.set_prompt, Some(SetPrompt::RenameRow { name, .. }) if name == "amp-rea"));
        submit_prompt(&mut app);
        assert_eq!(app.settings.sidebar.set(id).expect("set").items[0].name, None, "saved as it was, the row has no name of its own");
    }

    #[test]
    fn the_forget_question_says_his_name_goes() {
        let mut app = repositories_app();
        app.settings.sidebar.name_repository(r"D:\a", "Alpha");
        let _ = app.update(Message::ForgetRepository(r"D:\a".to_string()));
        let (title, body) = app.forget_prompt().expect("it is asked");
        assert_eq!(title, "Forget Alpha?");
        assert_eq!(body, "Its name goes with it. Nothing on disk changes.");
    }

    #[test]
    fn escape_closes_the_prompt_and_the_list_keys_wait() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let id = make_set(&mut app, "CIM Wolt", vec![whole(FIRST)]);
        assert!(!app.modal_open());
        for ask in [
            Message::AskNewSet { filing: None },
            Message::AskEditSet(id),
            Message::AskDeleteSet(id),
            Message::AskRenameSetRow { set: id, folder: FIRST.to_string() },
            Message::AskRenameRepository(FIRST.to_string()),
        ] {
            let _ = app.update(ask);
            assert!(app.set_prompt.is_some());
            assert!(app.modal_open(), "the list keys wait");
            let _ = app.update(Message::Escape);
            assert!(app.set_prompt.is_none(), "Escape closes it");
            assert!(!app.modal_open());
        }
        assert_eq!(set_names(&app), vec!["CIM Wolt"]);
    }

    #[test]
    fn a_prompt_survives_a_repository_opening_behind_it() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let _ = app.update(Message::AskNewSet { filing: Some(whole(FIRST)) });
        type_name(&mut app, "all");
        submit_prompt(&mut app);
        let _ = app.update(Message::SetPromptColour(SetColour::Teal));
        let _ = app.update(Message::SetPromptIcon(SetIcon::Star));
        let asked = app.set_prompt.clone();
        assert!(asked.is_some());

        let _ = app.update(Message::OpenRepository(ELSEWHERE.to_string()));
        open_elsewhere(&mut app);

        assert!(app.is_current_repository(ELSEWHERE));
        assert_eq!(app.set_prompt, asked, "what was typed is kept");
        assert_eq!(app.set_prompt_fault, Some(SetNameFault::Reserved), "and so is what was said about it");
    }

    #[test]
    fn a_chip_moves_a_step_and_saves() {
        use core_domain::ListMove;
        let mut app = first_open_with_a_pin_of_elsewhere();
        let one = make_set(&mut app, "One", Vec::new());
        let two = make_set(&mut app, "Two", Vec::new());
        let saved = counting_saves(&mut app);
        let _ = app.update(Message::SetMoved { id: two, to: ListMove::Up });
        assert_eq!(set_names(&app), vec!["Two", "One"]);
        let _ = app.update(Message::SetMoved { id: two, to: ListMove::Up });
        assert_eq!(set_names(&app), vec!["Two", "One"], "already first");
        let _ = app.update(Message::SetMoved { id: 99, to: ListMove::Down });
        assert_eq!(app.settings.sidebar.sets.iter().map(|set| set.id).collect::<Vec<_>>(), vec![two, one]);
        assert_eq!(saves(&saved, 1), 1, "saved once");
    }

    #[test]
    fn the_arrows_list_closes_on_a_pick_and_on_escape() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let id = make_set(&mut app, "One", vec![whole(FIRST)]);

        // The arrow opens it and a second press shuts it.
        let _ = app.update(Message::SetListToggled);
        assert!(app.set_list.is_some());
        let _ = app.update(Message::SetListToggled);
        assert!(app.set_list.is_none());

        // A pick, the pencil, the + and Escape each close it.
        let _ = app.update(Message::SetListToggled);
        pick(&mut app, Some(id));
        assert!(app.set_list.is_none(), "a pick closes it");
        assert_eq!(app.settings.sidebar.picked, Some(id));

        for ask in [Message::AskEditSet(id), Message::AskNewSet { filing: None }] {
            let _ = app.update(Message::SetListToggled);
            let _ = app.update(ask);
            assert!(app.set_list.is_none(), "a prompt closes it");
            let _ = app.update(Message::SetPromptCancelled);
        }

        let _ = app.update(Message::SetListToggled);
        assert!(app.set_list.is_some());
        let _ = app.update(Message::Escape);
        assert!(app.set_list.is_none(), "Escape closes it");

        // While a repository opens the arrow does nothing.
        let _ = app.update(Message::OpenRepository(ELSEWHERE.to_string()));
        assert!(app.opening);
        let _ = app.update(Message::SetListToggled);
        assert!(app.set_list.is_none());
    }

    #[test]
    fn moving_a_chip_saves_the_order() {
        use crate::context_menu::{ContextActionKind, ContextTarget};
        use core_domain::ListMove;
        let mut app = first_open_with_a_pin_of_elsewhere();
        let one = make_set(&mut app, "One", Vec::new());
        let two = make_set(&mut app, "Two", Vec::new());
        let saved = counting_saves(&mut app);

        let _ = app.update(Message::OpenContextMenu { target: ContextTarget::Set { id: two } });
        let _ = app.update(Message::ContextMenuAction(ContextActionKind::MoveSet { id: two, to: ListMove::Up }));
        assert!(app.context_menu.is_none());
        assert_eq!(app.settings.sidebar.sets.iter().map(|set| set.id).collect::<Vec<_>>(), vec![two, one]);
        assert_eq!(app.sidebar.chips.iter().map(|chip| chip.name.as_str()).collect::<Vec<_>>(), vec!["All", "Two", "One"]);
        assert_eq!(saves(&saved, 1), 1, "saved once");

        // The other two entries are the pencil's and the delete's.
        let _ = app.update(Message::ContextMenuAction(ContextActionKind::EditSet { id: one }));
        assert!(matches!(app.set_prompt, Some(SetPrompt::Edit { id: Some(edited), .. }) if edited == one));
        let _ = app.update(Message::SetPromptCancelled);
        let _ = app.update(Message::ContextMenuAction(ContextActionKind::DeleteSet { id: one }));
        assert_eq!(set_names(&app), vec!["Two"], "an empty one goes at once");
    }

    // ---- Workspaces: adding rows ----

    use crate::palette::{PalettePurpose, PaletteTarget};

    const FRESH: &str = r"D:\fresh";
    const NOT_READ: &str = r"D:\notread";

    /// What `places` offers: the repository a row belongs to, its folder and its branch.
    fn offered(
        repository: Option<&str>,
        catalogue: &[Worktree],
        listed: &[&str],
        glances: &[(String, Option<RepositoryGlance>)],
    ) -> Vec<(String, String, String)> {
        let settings = SidebarSettings::default();
        let folder = |path: &str| path.to_string();
        let listed: Vec<String> = listed.iter().map(|path| path.to_string()).collect();
        let source = ModelSource {
            repository,
            settings: &settings,
            catalogue,
            sessions: Sessions::new(&[]),
            active: 0,
            folder: &folder,
            repositories: &listed,
            glances,
            worktree_colours: crate::worktree_ink::WORKTREE_COLOURS.map(crate::theme::hex_color),
        };
        places(&source)
            .into_iter()
            .map(|place| (place.item.repository.clone(), place.item.folder().to_string(), place.branch))
            .collect()
    }

    fn trio(repository: &str, folder: &str, branch: &str) -> (String, String, String) {
        (repository.to_string(), folder.to_string(), branch.to_string())
    }

    fn glance_of(repository: &str, glance: RepositoryGlance) -> (String, Option<RepositoryGlance>) {
        (core_domain::repository_key(repository), Some(glance))
    }

    #[test]
    fn every_place_is_offered_once() {
        // The open repository from what is loaded, a closed one from its glance, one not read yet alone.
        let glances = [glance_of(ELSEWHERE, elsewhere_glance())];
        assert_eq!(
            offered(Some(FIRST), &all_three(), &[FIRST, ELSEWHERE, NOT_READ], &glances),
            vec![
                trio(FIRST, FIRST, "main"),
                trio(FIRST, SECOND, "feature"),
                trio(FIRST, THIRD, "other"),
                trio(ELSEWHERE, ELSEWHERE, "trunk"),
                trio(ELSEWHERE, ELSEWHERE_WT, "topic"),
                trio(NOT_READ, NOT_READ, ""),
            ]
        );

        // A listed linked worktree of a closed repository: only as that repository's worktree, whichever
        // of the two is listed first.
        for listed in [[ELSEWHERE, ELSEWHERE_WT], [ELSEWHERE_WT, ELSEWHERE]] {
            assert_eq!(
                offered(None, &[], &listed, &glances),
                vec![trio(ELSEWHERE, ELSEWHERE, "trunk"), trio(ELSEWHERE, ELSEWHERE_WT, "topic")],
                "{listed:?}"
            );
        }

        // A listed linked worktree of the open repository: the same.
        assert_eq!(
            offered(Some(FIRST), &all_three(), &[SECOND, FIRST], &[]),
            vec![trio(FIRST, FIRST, "main"), trio(FIRST, SECOND, "feature"), trio(FIRST, THIRD, "other")]
        );

        // The open repository is itself a linked worktree whose main one is listed: its list is the main's.
        assert_eq!(
            offered(Some(SECOND), &all_three(), &[SECOND, FIRST], &[]),
            vec![trio(FIRST, FIRST, "main"), trio(FIRST, SECOND, "feature"), trio(FIRST, THIRD, "other")]
        );

        // The main one is not listed: the open one keeps its own list, the main folder a worktree of it.
        assert_eq!(
            offered(Some(SECOND), &all_three(), &[SECOND], &[]),
            vec![trio(SECOND, SECOND, "feature"), trio(SECOND, FIRST, "main"), trio(SECOND, THIRD, "other")]
        );
    }

    /// A set with the picked look, and the Add window open on it.
    fn adding_to(app: &mut GitApp, items: Vec<WorkingSetItem>) -> u32 {
        let id = make_set(app, "CIM Wolt", items);
        assert!(app.settings.sidebar.pick_set(Some(id)));
        app.rebuild_sidebar();
        let _ = app.update(Message::AskAddToSet(id));
        id
    }

    /// The rows the window lists, as (label, detail).
    fn listed_rows(app: &GitApp) -> Vec<(String, String)> {
        let (items, ranked) = app.palette_results();
        ranked.iter().map(|&index| (items[index].label.clone(), items[index].detail.clone())).collect()
    }

    fn row_with_label(app: &GitApp, label: &str) -> usize {
        let (items, ranked) = app.palette_results();
        ranked.iter().position(|&index| items[index].label == label).unwrap_or_else(|| panic!("no row {label}"))
    }

    #[test]
    fn a_pick_in_the_add_window_adds_and_opens_nothing() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        glanced(&mut app, ELSEWHERE, Some(elsewhere_glance()));
        let id = adding_to(&mut app, Vec::new());
        assert_eq!(app.palette.as_ref().map(|palette| palette.purpose), Some(PalettePurpose::AddToSet(id)));
        let (tabs, active) = (app.sessions.len(), app.active);
        let saved = counting_saves(&mut app);

        let rows = listed_rows(&app);
        assert_eq!(rows[0], ("first".to_string(), "first \u{b7} main".to_string()), "the folder's name, then the repository and the branch");
        assert!(rows.contains(&("second".to_string(), "first \u{b7} feature".to_string())));
        assert!(rows.contains(&("wt".to_string(), "elsewhere \u{b7} topic".to_string())));
        assert_eq!(rows.last().map(|row| row.0.as_str()), Some("Open another folder\u{2026}"));

        let position = row_with_label(&app, "second");
        let _ = app.update(Message::PaletteActivate(position));

        assert_eq!(set_folders(&app, id), vec![SECOND]);
        assert_eq!(app.settings.sidebar.set(id).map(|set| set.items[0].clone()), Some(WorkingSetItem::new(FIRST, SECOND)));
        assert!(app.palette.is_none(), "the window closes");
        assert!(!app.opening && app.front_after_open.is_none() && app.worktree_opening.is_none());
        assert_eq!((app.sessions.len(), app.active), (tabs, active), "nothing opened");
        assert_eq!(saves(&saved, 1), 1, "saved once");

        // A second row goes after the first.
        let _ = app.update(Message::AskAddToSet(id));
        let position = row_with_label(&app, "first");
        let _ = app.update(Message::PaletteActivate(position));
        assert_eq!(set_folders(&app, id), vec![SECOND, FIRST]);
        assert_eq!(app.settings.sidebar.set(id).map(|set| set.items[1].clone()), Some(whole(FIRST)), "a repository's own folder is the whole repository");
    }

    #[test]
    fn what_is_in_the_set_is_left_out() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        glanced(&mut app, ELSEWHERE, Some(elsewhere_glance()));
        let _ = adding_to(&mut app, vec![whole(FIRST), WorkingSetItem::new(FIRST, SECOND), WorkingSetItem::new(ELSEWHERE, ELSEWHERE_WT)]);

        let names: Vec<String> = listed_rows(&app).into_iter().map(|row| row.0).collect();
        assert_eq!(names, vec!["third", "elsewhere", "Open another folder\u{2026}"]);

        // Typing narrows it, and the last entry stays.
        let _ = app.update(Message::PaletteQueryChanged("zzz".to_string()));
        let names: Vec<String> = listed_rows(&app).into_iter().map(|row| row.0).collect();
        assert_eq!(names, vec!["Open another folder\u{2026}"]);
        let _ = app.update(Message::PaletteQueryChanged("thi".to_string()));
        let names: Vec<String> = listed_rows(&app).into_iter().map(|row| row.0).collect();
        assert_eq!(names, vec!["third", "Open another folder\u{2026}"]);
    }

    #[test]
    fn a_carried_dialog_with_a_name_field_asks_for_the_keys_again() {
        // `Task`s cannot be inspected here: the rule is `SetPrompt::has_field`, which both the
        // dialog's opening and the carry across `RepositoryOpened` use to focus the field.
        let mut app = first_open_with_a_pin_of_elsewhere();
        let id = make_set(&mut app, "CIM Wolt", vec![whole(FIRST)]);
        let _ = app.update(Message::AskNewSet { filing: None });
        assert!(app.set_prompt.as_ref().is_some_and(SetPrompt::has_field));
        open_elsewhere(&mut app);
        assert!(app.is_current_repository(ELSEWHERE));
        assert!(app.set_prompt.as_ref().is_some_and(SetPrompt::has_field), "carried, with its field");
        assert!(!SetPrompt::Delete { id }.has_field());
        assert!(SetPrompt::RenameRow { set: id, folder: FIRST.to_string(), name: String::new() }.has_field());
    }

    #[test]
    fn the_add_window_is_not_opened_while_a_repository_opens() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let id = make_set(&mut app, "CIM Wolt", vec![whole(FIRST)]);
        app.opening = true;
        let _ = app.update(Message::AskAddToSet(id));
        assert!(app.palette.is_none(), "a palette would vanish under his typing when the open ends");
        app.opening = false;
        let _ = app.update(Message::AskAddToSet(id));
        assert!(app.palette.is_some());
    }

    #[test]
    fn the_add_window_lists_what_was_there_when_it_opened() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        glanced(&mut app, ELSEWHERE, Some(elsewhere_glance()));
        let _ = adding_to(&mut app, Vec::new());
        let before = listed_rows(&app);
        // The model changes while the window is open: a folder is listed, a worktree appears.
        app.settings.recent_repositories.push(FRESH.to_string());
        app.worktree_catalogue.clear();
        glanced(&mut app, ELSEWHERE, None);
        assert_eq!(listed_rows(&app), before, "worked out once, when the window opened");
    }

    #[test]
    fn another_folder_joins_once_it_has_opened() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let id = make_set(&mut app, "CIM Wolt", vec![whole(FIRST)]);
        let _ = app.update(Message::AskAddToSet(id));
        let saved = counting_saves(&mut app);

        // The last entry asks for the folder and adds nothing yet.
        let last = listed_rows(&app).len() - 1;
        let _ = app.update(Message::PaletteActivate(last));
        assert!(app.palette.is_none());
        assert!(!app.opening && app.add_after_open.is_none(), "the dialog has not answered");

        let _ = app.update(Message::FolderForSetChosen(id, Some(FRESH.to_string())));
        assert!(app.opening);
        assert_eq!(app.add_after_open, Some((id, FRESH.to_string())));
        assert_eq!(set_folders(&app, id), vec![FIRST], "nothing is added until it has opened");
        assert!(!app.settings.recent_repositories.iter().any(|path| path == FRESH));

        let _ = app.update(Message::RepositoryOpened(FRESH.to_string(), Ok(opened(Arc::new(populated_repo())))));
        assert!(app.is_current_repository(FRESH));
        assert!(app.add_after_open.is_none(), "used once");
        assert!(app.settings.recent_repositories.iter().any(|path| path == FRESH), "it joins All");
        assert_eq!(set_folders(&app, id), vec![FIRST, FRESH], "and the workspace");
        assert_eq!(app.settings.sidebar.set(id).map(|set| set.items[1].clone()), Some(whole(FRESH)), "the whole repository");
        assert_eq!(app.settings.sidebar.picked, None, "it is not picked");
        assert!(saves(&saved, 1) >= 1, "saved");

        // The open fails: neither the row nor the pending pair stays.
        let mut app = first_open_with_a_pin_of_elsewhere();
        let id = make_set(&mut app, "CIM Wolt", vec![whole(FIRST)]);
        let _ = app.update(Message::FolderForSetChosen(id, Some(FRESH.to_string())));
        assert!(app.add_after_open.is_some());
        let _ = app.update(Message::RepositoryOpened(FRESH.to_string(), Err(open_failure(FRESH, "no"))));
        assert!(app.add_after_open.is_none());
        assert_eq!(set_folders(&app, id), vec![FIRST]);
        assert!(!app.settings.recent_repositories.iter().any(|path| path == FRESH));
        assert!(!app.opening);

        // Chosen while another open runs: nothing is pending, and nothing joins when that one lands.
        let mut app = first_open_with_a_pin_of_elsewhere();
        let id = make_set(&mut app, "CIM Wolt", vec![whole(FIRST)]);
        let _ = app.update(Message::OpenRepository(ELSEWHERE.to_string()));
        assert!(app.opening);
        let _ = app.update(Message::FolderForSetChosen(id, Some(FRESH.to_string())));
        let _ = app.update(Message::ChooseFolderForSet(id));
        assert!(app.add_after_open.is_none());
        open_elsewhere(&mut app);
        assert_eq!(set_folders(&app, id), vec![FIRST]);

        // A dialog that was cancelled changes nothing.
        let mut app = first_open_with_a_pin_of_elsewhere();
        let id = make_set(&mut app, "CIM Wolt", vec![whole(FIRST)]);
        let _ = app.update(Message::FolderForSetChosen(id, None));
        assert!(app.add_after_open.is_none() && !app.opening);
    }

    #[test]
    fn add_to_workspace_lists_those_without_it() {
        let mut app = first_open_with_a_pin_of_elsewhere();
        let one = make_set(&mut app, "One", vec![whole(FIRST)]);
        let two = make_set(&mut app, "Two", Vec::new());
        let three = make_set(&mut app, "Three", vec![whole(ELSEWHERE)]);
        let item = whole(FIRST);

        let _ = app.update(Message::AskFileInSet(item.clone()));
        let palette = app.palette.as_ref().expect("open");
        assert_eq!(palette.purpose, PalettePurpose::FileInSet);
        assert_eq!(palette.filing.as_ref(), Some(&item));
        let names: Vec<String> = listed_rows(&app).into_iter().map(|row| row.0).collect();
        assert_eq!(names, vec!["Two", "Three", "New workspace\u{2026}"], "One has it already");
        let (items, ranked) = app.palette_results();
        assert_eq!(items[ranked[0]].target, PaletteTarget::FileIn { set: Some(two), item: item.clone() });
        assert_eq!(items[ranked[2]].target, PaletteTarget::FileIn { set: None, item: item.clone() });

        // "New workspace..." stays last whatever is typed.
        let _ = app.update(Message::PaletteQueryChanged("zzz".to_string()));
        let names: Vec<String> = listed_rows(&app).into_iter().map(|row| row.0).collect();
        assert_eq!(names, vec!["New workspace\u{2026}"]);
        let _ = app.update(Message::PaletteQueryChanged(String::new()));

        // A workspace takes it; nothing is picked or opened.
        let saved = counting_saves(&mut app);
        let _ = app.update(Message::PaletteActivate(0));
        assert!(app.palette.is_none());
        assert_eq!(set_folders(&app, two), vec![FIRST]);
        assert_eq!(set_folders(&app, one), vec![FIRST], "the others are as they were");
        assert!(app.settings.sidebar.picked.is_none() && !app.opening);
        assert_eq!(saves(&saved, 1), 1);

        // "New workspace..." opens the prompt with the row waiting to go in.
        let _ = app.update(Message::AskFileInSet(item.clone()));
        let names: Vec<String> = listed_rows(&app).into_iter().map(|row| row.0).collect();
        assert_eq!(names, vec!["Three", "New workspace\u{2026}"]);
        let _ = app.update(Message::PaletteActivate(1));
        assert!(app.palette.is_none());
        assert!(matches!(&app.set_prompt, Some(SetPrompt::Edit { id: None, filing: Some(filing), .. }) if *filing == item));
        assert_eq!(set_folders(&app, three), vec![ELSEWHERE]);

        // Every workspace has it: only the way to make one.
        let _ = app.update(Message::SetPromptCancelled);
        assert!(app.settings.sidebar.add_to_set(three, item.clone()));
        let _ = app.update(Message::AskFileInSet(item));
        let names: Vec<String> = listed_rows(&app).into_iter().map(|row| row.0).collect();
        assert_eq!(names, vec!["New workspace\u{2026}"]);
    }

    #[test]
    fn the_plus_over_a_workspace_and_a_set_rows_menu_send_what_they_say() {
        use crate::context_menu::{ContextActionKind, ContextTarget};
        let mut app = first_open_with_a_pin_of_elsewhere();
        let id = pick_a_set(&mut app, vec![whole(FIRST), WorkingSetItem::new(FIRST, SECOND)]);
        let item = WorkingSetItem::new(FIRST, SECOND);

        let _ = app.update(Message::OpenContextMenu {
            target: ContextTarget::SetRow { set: id, set_name: "CIM Wolt".to_string(), item: item.clone() },
        });
        let _ = app.update(Message::ContextMenuAction(ContextActionKind::RenameInSet { set: id, folder: SECOND.to_string() }));
        assert!(matches!(&app.set_prompt, Some(SetPrompt::RenameRow { set, folder, .. }) if *set == id && folder == SECOND));
        let _ = app.update(Message::SetPromptCancelled);

        let _ = app.update(Message::ContextMenuAction(ContextActionKind::AddToSet { item: item.clone() }));
        assert_eq!(app.palette.as_ref().map(|palette| palette.purpose), Some(PalettePurpose::FileInSet));
        assert_eq!(app.palette.as_ref().and_then(|palette| palette.filing.clone()), Some(item));
        let _ = app.update(Message::Escape);
        assert!(app.palette.is_none());

        let _ = app.update(Message::ContextMenuAction(ContextActionKind::RemoveFromSet { set: id, folder: SECOND.to_string() }));
        assert_eq!(set_folders(&app, id), vec![FIRST]);
    }

    // ---- The Repositories list in groups by kind ----

    use core_domain::RepoKind;

    const BACKEND: &str = r"D:\Repos\Backend";
    const ISL_BACKEND: &str = r"D:\Repos\ISL\ISL-Backend";
    const FRONTEND: &str = r"D:\Repos\Frontend";
    const DUNDAS: &str = r"D:\Repos\Dundas";
    const SECOND_FRONTEND: &str = r"D:\Repos\ISL\ISL-Frontend";

    /// Listed in no kind's order: FIRST is Other, then a frontend, a backend, a second backend, a second
    /// frontend and an analytics repository.
    /// No organisation for the ISL repositories either, so no kind is split: these are the kinds' rules.
    fn kinded_app() -> GitApp {
        let mut app = catalogued_app();
        app.settings.recent_repositories =
            [FIRST, FRONTEND, ISL_BACKEND, DUNDAS, BACKEND, SECOND_FRONTEND].map(str::to_string).to_vec();
        app.settings.sidebar.choose_org(ISL_BACKEND, Some(None));
        app.settings.sidebar.choose_org(SECOND_FRONTEND, Some(None));
        app.rebuild_sidebar();
        app
    }

    fn row_names(app: &GitApp) -> Vec<&str> {
        app.sidebar.repositories.iter().map(|row| row.name.as_str()).collect()
    }

    fn group_summary(app: &GitApp) -> Vec<(RepoKind, std::ops::Range<usize>, bool)> {
        app.sidebar.kind_groups.iter().map(|group| (group.kind, group.rows.clone(), group.folded)).collect()
    }

    #[test]
    fn under_all_rows_are_grouped_by_kind_in_order() {
        let app = kinded_app();
        assert_eq!(row_names(&app), ["ISL-Backend", "Backend", "Frontend", "ISL-Frontend", "Dundas", "first"], "his order within a kind");
        assert_eq!(
            group_summary(&app),
            [
                (RepoKind::Backend, 0..2, false),
                (RepoKind::Frontend, 2..4, false),
                (RepoKind::Analytics, 4..5, false),
                (RepoKind::Other, 5..6, false),
            ],
            "the table's order, and no group for a kind with no repository"
        );
        let kinds: Vec<RepoKind> = app.sidebar.repositories.iter().map(|row| row.kind).collect();
        assert_eq!(
            kinds,
            [RepoKind::Backend, RepoKind::Backend, RepoKind::Frontend, RepoKind::Frontend, RepoKind::Analytics, RepoKind::Other]
        );
        assert_eq!(
            app.settings.recent_repositories,
            [FIRST, FRONTEND, ISL_BACKEND, DUNDAS, BACKEND, SECOND_FRONTEND],
            "the saved order is not rewritten"
        );
    }

    #[test]
    fn within_a_kind_a_to_z_sorts_when_asked() {
        let mut app = kinded_app();
        let _ = app.update(Message::RepositorySortChosen(core_domain::ListSort::Name));
        assert_eq!(row_names(&app), ["Backend", "ISL-Backend", "Frontend", "ISL-Frontend", "Dundas", "first"]);
    }

    #[test]
    fn a_group_folds_and_its_fold_is_saved() {
        let mut app = kinded_app();
        let saved = counting_saves(&mut app);

        let _ = app.update(Message::KindFoldToggled(RepoKind::Frontend));
        assert_eq!(app.settings.sidebar.folded_kinds, [RepoKind::Frontend]);
        assert_eq!(saves(&saved, 1), 1);
        let folded: Vec<(RepoKind, bool)> = app.sidebar.kind_groups.iter().map(|group| (group.kind, group.folded)).collect();
        assert_eq!(
            folded,
            [(RepoKind::Backend, false), (RepoKind::Frontend, true), (RepoKind::Analytics, false), (RepoKind::Other, false)]
        );
        assert_eq!(app.sidebar.repositories.len(), 6, "a folded group's rows are still in the model: the view skips them");

        let _ = app.update(Message::KindFoldToggled(RepoKind::Frontend));
        assert!(app.settings.sidebar.folded_kinds.is_empty());
        assert_eq!(saves(&saved, 2), 2);
        assert!(app.sidebar.kind_groups.iter().all(|group| !group.folded));
    }

    #[test]
    fn grouping_off_gives_the_old_list() {
        let mut app = kinded_app();
        let saved = counting_saves(&mut app);

        let _ = app.update(Message::GroupByKindToggled);
        assert!(app.settings.sidebar.group_by_kind_off);
        assert_eq!(saves(&saved, 1), 1);
        assert!(app.sidebar.kind_groups.is_empty());
        assert_eq!(row_names(&app), ["first", "Frontend", "ISL-Backend", "Dundas", "Backend", "ISL-Frontend"], "his order, as before");

        let _ = app.update(Message::GroupByKindToggled);
        assert!(!app.settings.sidebar.group_by_kind_off);
        assert_eq!(app.sidebar.kind_groups.len(), 4);
        assert_eq!(saves(&saved, 2), 2);
    }

    #[test]
    fn a_workspace_is_grouped_when_he_asks_and_on_its_own() {
        let mut app = kinded_app();
        let id = pick_a_set(&mut app, vec![whole(FRONTEND), whole(FIRST), whole(BACKEND), whole(SECOND_FRONTEND)]);
        assert!(app.sidebar.kind_groups.is_empty());
        assert_eq!(row_names(&app), ["Frontend", "first", "Backend", "ISL-Frontend"], "the workspace's own order");
        let saved = counting_saves(&mut app);

        let _ = app.update(Message::GroupByKindToggled);
        assert_eq!(saves(&saved, 1), 1);
        assert!(!app.settings.sidebar.group_by_kind_off, "All keeps its own choice");
        let kinds: Vec<RepoKind> = app.sidebar.kind_groups.iter().map(|group| group.kind).collect();
        assert_eq!(kinds, [RepoKind::Backend, RepoKind::Frontend, RepoKind::Other]);
        assert_eq!(row_names(&app), ["Backend", "Frontend", "ISL-Frontend", "first"], "his order within a kind");

        // Folded here, and only here.
        let _ = app.update(Message::SetGroupFoldToggled { set: id, kind: RepoKind::Frontend, org: None });
        assert_eq!(app.sidebar.kind_groups.iter().map(|group| group.folded).collect::<Vec<_>>(), [false, true, false]);
        assert!(app.settings.sidebar.folded_kinds.is_empty());

        // A step, and a drag, stay among the rows of the group.
        let _ = app.update(Message::ListMoved { list: ListId::Set(id), item: SECOND_FRONTEND.to_string(), to: core_domain::ListMove::Up });
        assert_eq!(row_names(&app), ["Backend", "ISL-Frontend", "Frontend", "first"], "past the rows of other kinds between them");
        press(&mut app, ListId::Set(id), BACKEND, ListClick::OpenSetRow);
        over(&mut app, FRONTEND);
        assert_eq!(app.list_drag.as_ref().and_then(|drag| drag.over.clone()), None, "another group is no place to land");
        release(&mut app);

        // Each kind's rows are by repository inside it, and one repository folds on its own.
        let blocks = |app: &GitApp| -> Vec<(String, std::ops::Range<usize>, bool)> {
            app.sidebar.repository_blocks.iter().map(|block| (block.label.clone(), block.rows.clone(), block.folded)).collect()
        };
        assert_eq!(blocks(&app)[1], ("ISL-Frontend".to_string(), 1..2, false));
        let _ = app.update(Message::SetRepositoryFoldToggled { set: id, repository: FRONTEND.to_string() });
        assert_eq!(blocks(&app)[2], ("Frontend".to_string(), 2..3, true));

        // Split by organisation as under All.
        app.settings.sidebar.choose_org(SECOND_FRONTEND, Some(Some("ISL".to_string())));
        app.settings.sidebar.choose_org(FRONTEND, Some(Some("QWK".to_string())));
        app.rebuild_sidebar();
        let labels: Vec<&str> = app.sidebar.kind_groups.iter().map(|group| group.label.as_str()).collect();
        assert_eq!(labels, ["BACKEND", "FRONTEND \u{b7} ISL", "FRONTEND \u{b7} QWK", "OTHER"]);

        let _ = app.update(Message::WorkingSetPicked(None));
        assert_eq!(app.sidebar.kind_groups.len(), 5, "back under All, grouped again, with Frontend split now");
        assert!(app.settings.sidebar.set(id).is_some());
    }

    #[test]
    fn a_workspaces_rows_are_under_their_repositorys_name() {
        // Two worktrees in folders called "main", of two repositories, and filed in turn.
        const BACK_MAIN: &str = r"D:\wt\backend\main";
        const FRONT_MAIN: &str = r"D:\wt\frontend\main";
        let mut app = kinded_app();
        let items = vec![
            WorkingSetItem::new(BACKEND, BACK_MAIN),
            WorkingSetItem::new(FRONTEND, FRONT_MAIN),
            whole(BACKEND),
            whole(FRONTEND),
        ];
        let id = pick_a_set(&mut app, items);
        let seen = |app: &GitApp| -> Vec<(String, Vec<String>)> {
            app.sidebar
                .repository_blocks
                .iter()
                .map(|block| {
                    let rows = app.sidebar.repositories[block.rows.clone()].iter().map(|row| row.path.clone()).collect();
                    (block.label.clone(), rows)
                })
                .collect()
        };
        let block = |label: &str, rows: [&str; 2]| (label.to_string(), rows.map(str::to_string).to_vec());
        assert_eq!(seen(&app), [block("Backend", [BACK_MAIN, BACKEND]), block("Frontend", [FRONT_MAIN, FRONTEND])]);
        assert_eq!(row_names(&app), ["main", "Backend", "main", "Frontend"], "the names alone do not tell them apart");
        let strip: Vec<&str> = app.sidebar.strip.groups.iter().map(|group| group.label.as_str()).collect();
        assert!(strip.contains(&"Backend") && strip.contains(&"Frontend"), "the names the strip's boxes have: {strip:?}");

        // A step past the end of a repository's rows takes the repository; inside them, the row.
        let step = |app: &mut GitApp, item: &str, to| {
            let _ = app.update(Message::ListMoved { list: ListId::Set(id), item: item.to_string(), to });
        };
        step(&mut app, BACKEND, core_domain::ListMove::Down);
        assert_eq!(seen(&app), [block("Frontend", [FRONT_MAIN, FRONTEND]), block("Backend", [BACK_MAIN, BACKEND])]);
        step(&mut app, BACKEND, core_domain::ListMove::Up);
        assert_eq!(seen(&app)[1], block("Backend", [BACKEND, BACK_MAIN]));
        step(&mut app, BACK_MAIN, core_domain::ListMove::Top);
        assert_eq!(seen(&app), [block("Backend", [BACK_MAIN, BACKEND]), block("Frontend", [FRONT_MAIN, FRONTEND])]);
        let before = app.settings.clone();
        step(&mut app, BACK_MAIN, core_domain::ListMove::Top);
        step(&mut app, BACK_MAIN, core_domain::ListMove::Up);
        step(&mut app, FRONTEND, core_domain::ListMove::Down);
        assert_eq!(app.settings, before, "as far as each goes");

        // Dragged onto another repository's row, the whole of it goes there.
        press(&mut app, ListId::Set(id), FRONTEND, ListClick::OpenSetRow);
        over(&mut app, BACK_MAIN);
        release(&mut app);
        assert_eq!(seen(&app), [block("Frontend", [FRONT_MAIN, FRONTEND]), block("Backend", [BACK_MAIN, BACKEND])]);

        let _ = app.update(Message::WorkingSetPicked(None));
        assert!(app.sidebar.repository_blocks.is_empty(), "under All every row is a repository");
    }

    #[test]
    fn choosing_a_kind_moves_the_row_and_automatic_moves_it_back() {
        let mut app = kinded_app();
        let saved = counting_saves(&mut app);

        let _ = app.update(Message::KindChosen { repository: DUNDAS.to_string(), kind: Some(RepoKind::Backend) });
        assert_eq!(saves(&saved, 1), 1);
        assert_eq!(app.settings.sidebar.chosen_kind(DUNDAS), Some(RepoKind::Backend));
        assert_eq!(row_names(&app), ["ISL-Backend", "Dundas", "Backend", "Frontend", "ISL-Frontend", "first"], "in his order among the backends");
        assert_eq!(group_summary(&app)[0], (RepoKind::Backend, 0..3, false));
        assert!(app.sidebar.kind_groups.iter().all(|group| group.kind != RepoKind::Analytics), "its old group is gone");

        // The same choice again changes nothing and saves nothing (the count below would be 3).
        let _ = app.update(Message::KindChosen { repository: DUNDAS.to_string(), kind: Some(RepoKind::Backend) });

        let _ = app.update(Message::KindChosen { repository: DUNDAS.to_string(), kind: None });
        assert_eq!(saves(&saved, 2), 2);
        assert_eq!(app.settings.sidebar.chosen_kind(DUNDAS), None);
        assert_eq!(row_names(&app), ["ISL-Backend", "Backend", "Frontend", "ISL-Frontend", "Dundas", "first"]);
    }

    #[test]
    fn a_kind_is_only_chosen_for_a_listed_repository() {
        let mut app = kinded_app();
        let _ = app.update(Message::KindChosen { repository: r"D:\nowhere".to_string(), kind: Some(RepoKind::Tools) });
        assert!(app.settings.sidebar.kinds.is_empty());
    }

    #[test]
    fn the_names_a_read_found_decide_the_kind_until_he_chooses() {
        let mut app = kinded_app();
        let plain = r"D:\Repos\plain";
        app.settings.recent_repositories.push(plain.to_string());
        glanced(
            &mut app,
            plain,
            Some(core_domain::RepositoryGlance { top_names: vec![".obsidian".to_string()], ..Default::default() }),
        );
        let kind_of = |app: &GitApp| app.sidebar.repositories.iter().find(|row| row.path == plain).map(|row| row.kind);
        assert_eq!(kind_of(&app), Some(RepoKind::Vaults));

        let _ = app.update(Message::KindChosen { repository: plain.to_string(), kind: Some(RepoKind::Mobile) });
        assert_eq!(kind_of(&app), Some(RepoKind::Mobile), "his choice wins");
    }

    #[test]
    fn every_kind_input_rebuilds_the_model() {
        let mut app = kinded_app();
        let plain = r"D:\Repos\plain";
        app.settings.recent_repositories.push(plain.to_string());
        app.rebuild_sidebar();
        let before = app.sidebar.clone();

        // A read's names.
        glanced(&mut app, plain, Some(core_domain::RepositoryGlance { top_names: vec!["Dundas.BI.slnx".to_string()], ..Default::default() }));
        assert_ne!(app.sidebar, before, "a glance's names");
        let after_names = app.sidebar.clone();
        glanced(&mut app, plain, Some(core_domain::RepositoryGlance { top_names: vec!["Cargo.toml".to_string()], ..Default::default() }));
        assert_ne!(app.sidebar, after_names, "other names, the same count");

        // A choice, a fold, the switch: set on the settings, then the model asked for again without
        // the message that would normally say so, as the window does after any message.
        let settled = app.sidebar.clone();
        app.settings.sidebar.choose_kind(plain, Some(RepoKind::Harness));
        app.rebuild_sidebar();
        assert_ne!(app.sidebar, settled, "a choice");
        let settled = app.sidebar.clone();
        app.settings.sidebar.toggle_kind_fold(RepoKind::Harness);
        app.rebuild_sidebar();
        assert_ne!(app.sidebar, settled, "a fold");
        let settled = app.sidebar.clone();
        app.settings.sidebar.group_by_kind_off = true;
        app.rebuild_sidebar();
        assert_ne!(app.sidebar, settled, "the switch");
    }

    #[test]
    fn a_drag_stays_in_its_group() {
        let mut app = kinded_app();
        // Drag ISL-Backend onto Frontend: another kind, so nothing is recorded and nothing moves.
        let order = app.settings.recent_repositories.clone();
        press(&mut app, ListId::Repositories, ISL_BACKEND, ListClick::OpenRepository);
        over(&mut app, FRONTEND);
        assert_eq!(
            app.list_drag.as_ref().map(|drag| (drag.over.clone(), drag.moved)),
            Some((None, true)),
            "no landing there, and it is a drag: letting go is neither a drop nor a click"
        );
        release(&mut app);
        assert_eq!(app.settings.recent_repositories, order);
        assert!(!app.opening, "not a click");

        // Onto the other backend, past a frontend and an analytics row in the saved order: it lands there.
        press(&mut app, ListId::Repositories, ISL_BACKEND, ListClick::OpenRepository);
        over(&mut app, DUNDAS);
        over(&mut app, BACKEND);
        release(&mut app);
        let backends: Vec<&str> =
            app.settings.recent_repositories.iter().map(String::as_str).filter(|path| [BACKEND, ISL_BACKEND].contains(path)).collect();
        assert_eq!(backends, [BACKEND, ISL_BACKEND]);
        let others: Vec<&str> = app
            .settings
            .recent_repositories
            .iter()
            .map(String::as_str)
            .filter(|path| ![BACKEND, ISL_BACKEND].contains(path))
            .collect();
        assert_eq!(others, [FIRST, FRONTEND, DUNDAS, SECOND_FRONTEND], "the other kinds keep their relative order");
        assert_eq!(row_names(&app), ["Backend", "ISL-Backend", "Frontend", "ISL-Frontend", "Dundas", "first"]);
    }

    #[test]
    fn a_menu_step_stays_in_its_group() {
        let mut app = kinded_app();
        // ISL-Backend is first of the backends: Down goes past Backend, whatever sits between them in the saved order.
        let _ = app.update(Message::ListMoved { list: ListId::Repositories, item: ISL_BACKEND.to_string(), to: core_domain::ListMove::Down });
        assert_eq!(row_names(&app), ["Backend", "ISL-Backend", "Frontend", "ISL-Frontend", "Dundas", "first"]);
        let _ = app.update(Message::ListMoved { list: ListId::Repositories, item: ISL_BACKEND.to_string(), to: core_domain::ListMove::Down });
        assert_eq!(row_names(&app)[..2], ["Backend", "ISL-Backend"], "already last in its group");
        let _ = app.update(Message::ListMoved { list: ListId::Repositories, item: ISL_BACKEND.to_string(), to: core_domain::ListMove::Top });
        assert_eq!(row_names(&app)[..2], ["ISL-Backend", "Backend"]);
    }

    #[test]
    fn the_open_repositorys_row_keeps_its_loaded_branch_and_count_when_its_glance_disagrees() {
        let mut app = catalogued_app();
        app.settings.recent_repositories = vec![FIRST.to_string()];
        app.sessions[0].state.branches = vec![branch("trunk", true, 0, 0)];
        app.rebuild_sidebar();
        let before = app.sidebar.repositories.clone();

        glanced(&mut app, FIRST, Some(glance_of_branch(core_domain::GlanceHead::Branch("elsewhere".to_string()), 7)));

        let row = &app.sidebar.repositories[0];
        assert_eq!((row.second_line.as_str(), row.worktrees), ("trunk", 3), "what is loaded, not what the read says");
        assert_eq!(row, &before[0]);
    }

    // ---- Asking for a kind ----

    fn asking_kind_of(app: &mut GitApp, repository: &str) {
        let _ = app.update(Message::AskKind(repository.to_string()));
    }

    #[test]
    fn the_kind_list_has_automatic_first_then_the_ten_with_the_current_one_marked() {
        use crate::palette::{PalettePurpose, PaletteTarget};
        let mut app = kinded_app();
        asking_kind_of(&mut app, ISL_BACKEND);
        let palette = app.palette.as_ref().expect("the list is open");
        assert_eq!(palette.purpose, PalettePurpose::Kind);
        assert_eq!(palette.kind_of.as_deref(), Some(ISL_BACKEND));

        let rows = listed_rows(&app);
        let labels: Vec<&str> = rows.iter().map(|row| row.0.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Automatic (Backend)",
                "Backend",
                "Frontend",
                "Mobile",
                "Integration",
                "Infrastructure",
                "Analytics",
                "Harness",
                "Tools",
                "Vaults",
                "Other"
            ]
        );
        assert_eq!(rows[0].1, "current", "no choice of his: Automatic is the current one");
        assert!(rows[1..].iter().all(|row| row.1.is_empty()));

        let (items, ranked) = app.palette_results();
        assert_eq!(items[ranked[0]].target, PaletteTarget::KindIs { repository: ISL_BACKEND.to_string(), kind: None });
        assert_eq!(items[ranked[2]].target, PaletteTarget::KindIs { repository: ISL_BACKEND.to_string(), kind: Some(RepoKind::Frontend) });
    }

    #[test]
    fn the_kind_list_marks_his_choice_and_names_what_automatic_would_be() {
        let mut app = kinded_app();
        app.settings.sidebar.choose_kind(DUNDAS, Some(RepoKind::Tools));
        asking_kind_of(&mut app, DUNDAS);
        let rows = listed_rows(&app);
        assert_eq!(rows[0], ("Automatic (Analytics)".to_string(), String::new()));
        let marked: Vec<&str> = rows.iter().filter(|row| row.1 == "current").map(|row| row.0.as_str()).collect();
        assert_eq!(marked, ["Tools"]);
    }

    #[test]
    fn a_pick_in_the_kind_list_chooses_and_closes() {
        let mut app = kinded_app();
        asking_kind_of(&mut app, DUNDAS);
        let at = row_with_label(&app, "Harness");
        let _ = app.update(Message::PaletteActivate(at));
        assert!(app.palette.is_none());
        assert_eq!(app.settings.sidebar.chosen_kind(DUNDAS), Some(RepoKind::Harness));

        asking_kind_of(&mut app, DUNDAS);
        let _ = app.update(Message::PaletteActivate(row_with_label(&app, "Automatic (Analytics)")));
        assert_eq!(app.settings.sidebar.chosen_kind(DUNDAS), None);
    }

    #[test]
    fn a_repositorys_menu_sends_kind_to_its_list() {
        use crate::context_menu::{ContextActionKind, ContextTarget};
        let mut app = kinded_app();
        let _ = app.update(Message::OpenContextMenu { target: ContextTarget::Repository { path: DUNDAS.to_string(), current: false } });
        let _ = app.update(Message::ContextMenuAction(ContextActionKind::AskKind { repository: DUNDAS.to_string() }));
        assert_eq!(app.palette.as_ref().map(|palette| palette.purpose), Some(crate::palette::PalettePurpose::Kind));
    }

    #[test]
    fn the_sort_menus_choices_set_the_sort_and_the_grouping() {
        use crate::context_menu::ContextActionKind;
        let mut app = kinded_app();
        let _ = app.update(Message::ContextMenuAction(ContextActionKind::SetRepositorySort(core_domain::ListSort::Name)));
        assert_eq!(app.settings.sidebar.repository_sort, core_domain::ListSort::Name);
        let _ = app.update(Message::ContextMenuAction(ContextActionKind::SetRepositorySort(core_domain::ListSort::Name)));
        assert_eq!(app.settings.sidebar.repository_sort, core_domain::ListSort::Name, "a choice, not a toggle");
        let _ = app.update(Message::ContextMenuAction(ContextActionKind::SetRepositorySort(core_domain::ListSort::Manual)));
        assert_eq!(app.settings.sidebar.repository_sort, core_domain::ListSort::Manual);
        let _ = app.update(Message::ContextMenuAction(ContextActionKind::ToggleGroupByKind));
        assert!(app.settings.sidebar.group_by_kind_off);
    }

    // ---- The tab strip, round three: a pinned row, groups by kind and organisation, option A ----

    mod strip {
        use super::*;
        use crate::app::tests::messages_from;

        /// A worktree of ISL-Backend.
        const ISL_WT: &str = r"D:\Repos\ISL\ISL-Backend-24727";

        /// Every tab the strip draws, the pinned row first, by folder.
        fn drawn(app: &GitApp) -> Vec<&str> {
            let strip = &app.sidebar.strip;
            strip.pinned.iter().chain(strip.groups.iter().flat_map(|group| &group.tabs)).map(|tab| tab.folder.as_str()).collect()
        }

        fn tab<'a>(app: &'a GitApp, folder: &str) -> &'a StripTab {
            let strip = &app.sidebar.strip;
            strip
                .pinned
                .iter()
                .chain(strip.groups.iter().flat_map(|group| &group.tabs))
                .find(|tab| same_path(&tab.folder, folder))
                .unwrap_or_else(|| panic!("{folder} is not drawn"))
        }

        /// Each group's label and its tabs' folders.
        fn groups(app: &GitApp) -> Vec<(&str, Vec<&str>)> {
            app.sidebar
                .strip
                .groups
                .iter()
                .map(|group| (group.label.as_str(), group.tabs.iter().map(|tab| tab.folder.as_str()).collect()))
                .collect()
        }

        fn status_at(head: Option<&str>) -> core_domain::RepoStatus {
            core_domain::RepoStatus {
                staged_files: vec![],
                unstaged_files: vec![],
                untracked_files: vec![],
                tracking: None,
                head_commit_id: head.map(str::to_string),
                kinds: Default::default(),
                operation: None,
                conflicted_files: vec![],
                rebase: None,
            }
        }

        fn index_of(app: &GitApp, path: &str) -> usize {
            app.sessions.iter().position(|session| same_path(&session.path, path)).expect("a tab")
        }

        /// `FIRST` open, a workspace of six repositories picked: Frontend (QWK), first (Tools),
        /// Backend (QWK), other (a Backend with no organisation), Dundas (a Backend, "qwk") and
        /// ISL-Backend (ISL from its name).
        fn kinded_workspace() -> (GitApp, u32) {
            let mut app = open_with_recent(&[FIRST, FRONTEND, BACKEND, OTHER, DUNDAS, ISL_BACKEND]);
            let sidebar = &mut app.settings.sidebar;
            sidebar.choose_kind(FIRST, Some(RepoKind::Tools));
            sidebar.choose_kind(OTHER, Some(RepoKind::Backend));
            sidebar.choose_kind(DUNDAS, Some(RepoKind::Backend));
            sidebar.choose_org(BACKEND, Some(Some("QWK".to_string())));
            sidebar.choose_org(DUNDAS, Some(Some("qwk".to_string())));
            sidebar.choose_org(FRONTEND, Some(Some("QWK".to_string())));
            let rows = vec![whole(FRONTEND), whole(FIRST), whole(BACKEND), whole(OTHER), whole(DUNDAS), whole(ISL_BACKEND)];
            let id = pick_a_set(&mut app, rows);
            (app, id)
        }

        #[test]
        fn a_tab_label_is_the_branch() {
            let mut app = open_with_recent(&[FIRST, ELSEWHERE]);
            assert_eq!(tab(&app, FIRST).label, "main");
            assert_eq!(tab(&app, SECOND).label, "feature");

            // SECOND on a detached HEAD: its open tab names the commit its status read.
            load_catalogue_list(&mut app, vec![linked(FIRST, "main", true), linked(SECOND, "", false), linked(THIRD, "other", false)]);
            app.sessions[1].state.current_status = Some(status_at(Some("abc1234def5678")));
            app.rebuild_sidebar();
            assert_eq!(tab(&app, SECOND).label, "(detached) abc1234");
            app.sessions[1].state.current_status = Some(status_at(None));
            app.rebuild_sidebar();
            assert_eq!(tab(&app, SECOND).label, "(detached)", "no id read: none shown");

            // A closed repository's row knows no id; a worktree that has gone is missing.
            let glance = RepositoryGlance {
                head: GlanceHead::Branch("trunk".to_string()),
                linked: vec![WorktreeGlance { path: ELSEWHERE_WT.to_string(), head: GlanceHead::Detached }],
                ..Default::default()
            };
            glanced(&mut app, ELSEWHERE, Some(glance));
            pick_a_set(&mut app, vec![WorkingSetItem::new(ELSEWHERE, ELSEWHERE_WT), WorkingSetItem::new(FIRST, r"D:\gone")]);
            assert_eq!(tab(&app, ELSEWHERE_WT).label, "(detached)");
            let gone = tab(&app, r"D:\gone");
            assert_eq!((gone.label.as_str(), gone.missing), ("missing", true));
        }

        #[test]
        fn the_tip_names_the_row_folder_and_path() {
            let mut app = open_with_recent(&[FIRST]);
            let shown = crate::session::shown_path;
            assert_eq!(tab(&app, SECOND).tip, format!("second\n{}\nfeature", shown(SECOND)));

            pick_a_set(&mut app, vec![named(WorkingSetItem::new(FIRST, SECOND), "CIM Backend"), WorkingSetItem::new(FIRST, r"D:\gone")]);
            assert_eq!(tab(&app, SECOND).tip, format!("CIM Backend\nsecond\n{}\nfeature", shown(SECOND)), "his name first");
            assert_eq!(tab(&app, r"D:\gone").tip, format!("gone\n{}\nmissing", shown(r"D:\gone")));
        }

        #[test]
        fn the_pinned_row() {
            let mut app = open_with_recent(&[FIRST, ELSEWHERE, ISL_BACKEND]);
            app.settings.sidebar.pin(ISL_BACKEND, ISL_WT);
            app.settings.sidebar.pin(FIRST, THIRD);
            app.settings.sidebar.pin(ELSEWHERE, ELSEWHERE_WT);
            app.rebuild_sidebar();

            let pinned: Vec<(&str, &str, Option<&str>)> = app
                .sidebar
                .strip
                .pinned
                .iter()
                .map(|tab| (tab.folder.as_str(), tab.badge.as_str(), tab.repository_prefix.as_deref()))
                .collect();
            assert_eq!(
                pinned,
                [(ISL_WT, "IB", Some("ISL-Backend")), (THIRD, "FI", Some("first")), (ELSEWHERE_WT, "EL", Some("elsewhere"))],
                "in pin order, from any repository, each naming its repository"
            );
            assert!(app.sidebar.strip.pinned.iter().all(|tab| tab.drag == ListId::Pinned));
            let colours: Vec<bool> = app.sidebar.strip.pinned.iter().map(|tab| tab.colour.is_some()).collect();
            assert_eq!(colours, [false, true, false], "the open repository's worktree colour only");
            assert_eq!(drawn(&app), [ISL_WT, THIRD, ELSEWHERE_WT, FIRST, SECOND], "above the groups");

            // A press on another repository's pin: the switch, with that tab in front, opened by hand.
            press(&mut app, ListId::Pinned, ELSEWHERE_WT, ListClick::OpenWorktree { repository: ELSEWHERE.to_string() });
            release(&mut app);
            assert!(app.opening);
            open_elsewhere(&mut app);
            load_catalogue_list(&mut app, elsewhere_list());
            land(&mut app, ELSEWHERE_WT);
            assert_eq!(app.sessions[app.active].path, ELSEWHERE_WT);
            assert!(app.sessions[app.active].opened_by_hand);
            let front = tab(&app, ELSEWHERE_WT);
            assert_eq!((front.in_front, front.session), (true, Some(app.active)));

            // No pins, no row.
            app.settings.sidebar.pinned.clear();
            app.rebuild_sidebar();
            assert!(app.sidebar.strip.pinned.is_empty());
        }

        #[test]
        fn a_tab_of_another_repository_is_pinned_from_its_menu() {
            use crate::context_menu::ContextActionKind;
            let mut app = open_with_recent(&[FIRST, ELSEWHERE]);
            pick_a_set(&mut app, vec![WorkingSetItem::new(FIRST, SECOND), WorkingSetItem::new(ELSEWHERE, ELSEWHERE_WT)]);
            assert!(app.sidebar.strip.pinned.is_empty());

            let pin = ContextActionKind::PinWorktree { repository: ELSEWHERE.to_string(), path: ELSEWHERE_WT.to_string() };
            let _ = app.update(Message::ContextMenuAction(pin));
            let pinned: Vec<(&str, Option<&str>)> =
                app.sidebar.strip.pinned.iter().map(|tab| (tab.folder.as_str(), tab.repository_prefix.as_deref())).collect();
            assert_eq!(pinned, [(ELSEWHERE_WT, Some("elsewhere"))], "in the pinned row, naming its repository");
            assert_eq!(drawn(&app).iter().filter(|folder| **folder == ELSEWHERE_WT).count(), 1, "and no longer in its box");
            assert!(app.is_current_repository(FIRST) && !app.opening, "pinning opens nothing");

            let _ = app.update(Message::ContextMenuAction(ContextActionKind::UnpinWorktree { path: ELSEWHERE_WT.to_string() }));
            assert!(app.sidebar.strip.pinned.is_empty());
            assert!(drawn(&app).contains(&ELSEWHERE_WT), "back in its box");
        }

        /// A tab on `folder`, in front or not; the rest is of no matter to where it sits.
        fn bare(folder: &str, in_front: bool) -> StripTab {
            StripTab {
                folder: folder.to_string(),
                repository: String::new(),
                badge: String::new(),
                label: folder.to_string(),
                tip: String::new(),
                colour: None,
                session: None,
                in_front,
                missing: false,
                repository_prefix: None,
                closable: false,
                drag: ListId::Worktrees,
                branch: String::new(),
                is_default: false,
                foreign: false,
            }
        }

        fn group_of(tabs: Vec<StripTab>) -> TabGroup {
            TabGroup { repository: String::new(), kind: RepoKind::Other, org: None, label: String::new(), tabs }
        }

        #[test]
        fn the_front_tab_first_is_at_the_top_and_last_at_the_bottom() {
            let tabs = |front: usize| (0..5).map(|at| bare(&format!("t{at}"), at == front)).collect::<Vec<_>>();
            assert_eq!(front_share_of(&[], &[group_of(tabs(0))]), Some(0.0));
            assert_eq!(front_share_of(&[], &[group_of(tabs(4))]), Some(1.0));
            assert_eq!(front_share_of(&[], &[group_of(tabs(2))]), Some(0.5));
        }

        #[test]
        fn the_share_runs_over_the_pinned_row_and_every_group_in_the_order_drawn() {
            let pinned = [bare("p0", false), bare("p1", false)];
            let first = group_of(vec![bare("a0", false), bare("a1", false)]);
            let second = group_of(vec![bare("b0", false), bare("b1", true)]);
            assert_eq!(front_share_of(&pinned, &[first, second]), Some(1.0), "the last of six");
            let pinned = [bare("p0", true), bare("p1", false)];
            assert_eq!(front_share_of(&pinned, &[group_of(vec![bare("a0", false)])]), Some(0.0), "a pin in front");
        }

        #[test]
        fn no_front_tab_has_no_share_and_a_lone_tab_has_the_top() {
            assert_eq!(front_share_of(&[], &[]), None);
            assert_eq!(front_share_of(&[bare("p", false)], &[group_of(vec![bare("a", false)])]), None);
            assert_eq!(front_share_of(&[], &[group_of(vec![bare("a", true)])]), Some(0.0));
        }

        /// The task is `Task::none()`: no stream to run.
        fn started_nothing(task: iced::Task<Message>) -> bool {
            iced_runtime::task::into_stream(task).is_none()
        }

        #[test]
        fn the_model_carries_the_front_tabs_share() {
            let mut app = open_with_recent(&[FIRST]);
            pin_toggled(&mut app, FIRST, SECOND);
            let _ = app.update(Message::SelectWorktreeTab(0));
            let share = app.sidebar.strip.front_share.expect("a tab in front");
            assert!((0.0..=1.0).contains(&share));
            let at = drawn(&app).iter().position(|folder| same_path(folder, &app.sessions[0].path)).unwrap();
            assert_eq!(share, at as f32 / (drawn(&app).len() - 1) as f32);
        }

        #[test]
        fn a_changed_front_tab_snaps_the_strip_and_the_same_one_sends_nothing() {
            let mut app = open_with_recent(&[FIRST]);
            pin_toggled(&mut app, FIRST, SECOND);
            let _ = app.update(Message::SelectWorktreeTab(0));
            let front = app.sessions[0].path.clone();
            assert_eq!(app.strip_front.as_deref(), Some(front.as_str()), "update noted the front tab it followed");
            assert!(started_nothing(app.follow_front_tab()), "rebuilt with the same tab in front");
            let _ = app.update(Message::SelectWorktreeTab(0));
            assert!(started_nothing(app.follow_front_tab()), "a press on the front tab");
            // What was followed last is another tab: the front differs, and the strip is told once.
            app.strip_front = Some("elsewhere".to_string());
            assert!(!started_nothing(app.follow_front_tab()), "the front changed");
            assert!(started_nothing(app.follow_front_tab()), "and only once");
            app.strip_front = None;
            assert!(!started_nothing(app.follow_front_tab()), "the first front tab");
        }

        #[test]
        fn update_follows_a_front_tab_that_changes_and_no_other_message() {
            let mut app = open_with_recent(&[FIRST]);
            pin_toggled(&mut app, FIRST, SECOND);
            let _ = app.update(Message::SelectWorktreeTab(0));
            let before = app.strip_front.clone();
            let _ = app.update(Message::SelectWorktreeTab(1));
            let after = app.strip_front.clone();
            assert_ne!(before, after, "another tab in front is followed");
            assert_eq!(after.as_deref(), Some(app.sessions[1].path.as_str()));
            let _ = app.update(Message::WindowResized(iced::Size::new(900.0, 700.0)));
            assert_eq!(app.strip_front, after, "a resize moves no front tab");
        }

        #[test]
        fn a_pinned_row_tab_is_drawn_once() {
            let mut app = open_with_recent(&[FIRST]);
            pin_toggled(&mut app, FIRST, SECOND);
            assert_eq!(drawn(&app), [SECOND, FIRST], "under All: in the pinned row only");
            let pinned = &app.sidebar.strip.pinned[0];
            assert_eq!((pinned.session, pinned.closable), (Some(1), true), "with its ×");

            pick_a_set(&mut app, vec![whole(FIRST), WorkingSetItem::new(FIRST, SECOND)]);
            assert_eq!(drawn(&app), [SECOND, FIRST], "a workspace row and an open tab: still once");
            let _ = app.update(Message::SelectWorktreeTab(1));
            assert_eq!(drawn(&app), [SECOND, FIRST], "in front: still once");
            assert!(app.sidebar.strip.pinned[0].in_front);
        }

        #[test]
        fn a_pinned_tab_closes_its_tab_and_keeps_the_pin() {
            let mut app = open_with_recent(&[FIRST]);
            pin_toggled(&mut app, FIRST, SECOND);

            let _ = app.update(Message::CloseWorktreeTab(1));

            assert_eq!(paths(&app), [FIRST]);
            assert!(app.settings.sidebar.is_pinned(SECOND), "the pin stays");
            let pinned = &app.sidebar.strip.pinned[0];
            assert_eq!((pinned.folder.as_str(), pinned.session, pinned.closable), (SECOND, None, false), "no tab, no ×");
        }

        #[test]
        fn groups_follow_kind_then_organisation_then_name() {
            let (mut app, _) = kinded_workspace();
            assert_eq!(
                groups(&app),
                [
                    ("ISL-Backend", vec![ISL_BACKEND]),
                    ("Backend", vec![BACKEND]),
                    ("Dundas", vec![DUNDAS]),
                    ("other", vec![OTHER]),
                    ("Frontend", vec![FRONTEND]),
                    ("first", vec![FIRST]),
                ],
                "kinds in order, organisations by name ignoring case, none last, then the name ignoring case"
            );
            assert!(app.sidebar.strip.labels);
            let keys: Vec<(&str, RepoKind, Option<&str>)> = app
                .sidebar
                .strip
                .groups
                .iter()
                .map(|group| (group.repository.as_str(), group.kind, group.org.as_deref()))
                .collect();
            assert_eq!(keys[1], (BACKEND, RepoKind::Backend, Some("QWK")), "the first spelling");
            assert_eq!(keys[3], (OTHER, RepoKind::Backend, None));

            // One group is still labelled.
            let tools = make_set(&mut app, "Tools only", vec![whole(FIRST)]);
            app.settings.sidebar.pick_set(Some(tools));
            app.rebuild_sidebar();
            assert_eq!(groups(&app), [("first", vec![FIRST])]);
            assert!(app.sidebar.strip.labels);
            // Under All the strip is the open repository's: its group, labelled.
            app.settings.sidebar.pick_set(None);
            app.rebuild_sidebar();
            assert_eq!(groups(&app), [("first", vec![FIRST, SECOND])]);
            assert!(app.sidebar.strip.labels);
        }

        #[test]
        fn tabs_of_two_repositories_of_one_kind_are_two_groups() {
            let mut app = open_with_recent(&[FIRST, BACKEND, ISL_BACKEND]);
            pick_a_set(&mut app, vec![whole(BACKEND), whole(ISL_BACKEND)]);
            let labels: Vec<&str> = groups(&app).into_iter().map(|(label, _)| label).collect();
            // ISL-Backend has the organisation ISL and Backend none, which comes last; `first` is the
            // open repository's tab in front, of another kind.
            assert_eq!(labels, ["ISL-Backend", "Backend", "first"]);
            let backends: Vec<_> = app.sidebar.strip.groups.iter().filter(|group| group.kind == RepoKind::Backend).collect();
            assert_eq!(backends.len(), 2, "one kind, two groups");
        }

        #[test]
        fn one_group_is_labelled() {
            let mut app = open_with_recent(&[FIRST]);
            pick_a_set(&mut app, vec![whole(FIRST)]);
            assert_eq!(groups(&app), [("first", vec![FIRST])]);
            assert!(app.sidebar.strip.labels);
        }

        #[test]
        fn a_renamed_repository_row_names_its_group() {
            let mut app = open_with_recent(&[FIRST, BACKEND, ISL_BACKEND]);
            pick_a_set(&mut app, vec![named(whole(BACKEND), "Platform"), named(WorkingSetItem::new(ISL_BACKEND, ISL_WT), "wip")]);
            let labels: Vec<&str> = groups(&app).into_iter().map(|(label, _)| label).collect();
            assert_eq!(labels, ["ISL-Backend", "Platform", "first"], "the whole row's name names the group; a worktree row's does not");
            assert_eq!(tab(&app, ISL_WT).tip.lines().next(), Some("wip"), "the worktree keeps its own name");
        }

        #[test]
        fn a_tab_of_another_root_joins_its_repositorys_group() {
            let mut app = open_with_recent(&[FIRST, BACKEND]);
            // The same repository spelt another way, with a worktree kept elsewhere.
            let elsewhere = WorkingSetItem::new("d:\\repos\\backend\\", r"D:\Repos\Backend-wt");
            pick_a_set(&mut app, vec![whole(BACKEND), elsewhere]);
            let backend: Vec<_> = groups(&app).into_iter().filter(|(label, _)| *label == "Backend").collect();
            assert_eq!(backend, [("Backend", vec![BACKEND, r"D:\Repos\Backend-wt"])], "one group, not two");
        }

        #[test]
        fn group_by_kind_off_still_splits_by_repository() {
            let (mut app, _) = kinded_workspace();
            app.settings.sidebar.group_by_kind_off = true;
            app.rebuild_sidebar();
            assert_eq!(
                groups(&app),
                [
                    ("Frontend", vec![FRONTEND]),
                    ("first", vec![FIRST]),
                    ("Backend", vec![BACKEND]),
                    ("other", vec![OTHER]),
                    ("Dundas", vec![DUNDAS]),
                    ("ISL-Backend", vec![ISL_BACKEND]),
                ],
                "one group per repository, in his order"
            );
            assert!(app.sidebar.strip.labels);
        }

        #[test]
        fn a_pinned_tab_carries_its_repository_name() {
            let mut app = open_with_recent(&[FIRST, ISL_BACKEND]);
            app.settings.sidebar.choose_org(ISL_BACKEND, Some(Some("qwk".to_string())));
            app.settings.sidebar.pin(ISL_BACKEND, ISL_WT);
            app.rebuild_sidebar();
            let prefixes: Vec<Option<&str>> = app.sidebar.strip.pinned.iter().map(|tab| tab.repository_prefix.as_deref()).collect();
            assert_eq!(prefixes, [Some("ISL-Backend")], "the folder's name as it is, and no organisation");
        }

        #[test]
        fn a_tab_with_a_job_running_is_drawn_in_a_workspace() {
            let mut settings = AppSettings {
                recent_repositories: vec![FIRST.to_string(), ELSEWHERE.to_string()],
                ..AppSettings::default()
            };
            settings.remember_tabs(FIRST, &[FIRST.to_string(), SECOND.to_string(), THIRD.to_string()], FIRST);
            let mut app = app_opened_with(FIRST, settings);
            load_catalogue_list(&mut app, all_three());
            land(&mut app, SECOND);
            land(&mut app, THIRD);
            pick_a_set(&mut app, vec![whole(ELSEWHERE)]);
            let second = index_of(&app, SECOND);
            assert!(!app.sessions[second].opened_by_hand);
            assert_eq!(drawn(&app), [ELSEWHERE, FIRST], "SECOND, put there by the app, is hidden");

            // A pull starts there; he switches away. The tab stays while the job runs.
            app.sessions[second].state.loading = true;
            app.rebuild_sidebar();
            assert_eq!(drawn(&app), [ELSEWHERE, FIRST, SECOND], "busy, so drawn");

            // The job ends: hidden again.
            app.sessions[second].state.loading = false;
            app.rebuild_sidebar();
            assert_eq!(drawn(&app), [ELSEWHERE, FIRST]);

            // An automatic fetch is not his job: it holds no tab open.
            app.sessions[second].state.loading = true;
            app.sessions[second].quiet_load = true;
            app.rebuild_sidebar();
            assert_eq!(drawn(&app), [ELSEWHERE, FIRST], "a quiet load shows nothing");
        }

        #[test]
        fn option_a_hides_what_the_app_opened() {
            // FIRST's own tab is made as it opens; SECOND and THIRD are put back from the last launch.
            let mut settings = AppSettings {
                recent_repositories: vec![FIRST.to_string(), ELSEWHERE.to_string()],
                ..AppSettings::default()
            };
            settings.remember_tabs(FIRST, &[FIRST.to_string(), SECOND.to_string(), THIRD.to_string()], FIRST);
            let mut app = app_opened_with(FIRST, settings);
            load_catalogue_list(&mut app, all_three());
            land(&mut app, SECOND);
            land(&mut app, THIRD);
            assert_eq!(paths(&app), [FIRST, SECOND, THIRD]);
            assert!(app.sessions.iter().all(|session| !session.opened_by_hand), "the app opened all three");
            assert_eq!(drawn(&app), [FIRST, SECOND, THIRD], "under All: every tab");

            pick_a_set(&mut app, vec![whole(ELSEWHERE)]);
            assert_eq!(drawn(&app), [ELSEWHERE, FIRST], "the row, and the tab in front; the others hidden");
            assert_eq!(app.sessions.len(), 3, "still open");

            app.settings.sidebar.pick_set(None);
            app.rebuild_sidebar();
            assert_eq!(drawn(&app), [FIRST, SECOND, THIRD], "and shown under All");
        }

        #[test]
        fn a_tab_opened_by_hand_is_shown_in_every_workspace() {
            let mut app = open_with_recent(&[FIRST, ELSEWHERE]);
            let one = make_set(&mut app, "One", vec![whole(FIRST)]);
            let two = make_set(&mut app, "Two", vec![whole(ELSEWHERE)]);
            app.settings.sidebar.pick_set(Some(one));
            app.rebuild_sidebar();

            let _ = app.update(Message::OpenWorktree(THIRD.to_string()));
            land(&mut app, THIRD);
            assert!(app.sessions[index_of(&app, THIRD)].opened_by_hand);
            let _ = app.update(Message::SelectWorktreeTab(index_of(&app, FIRST)));
            assert_eq!(drawn(&app), [FIRST, THIRD], "SECOND, put there by the app, stays hidden");

            app.settings.sidebar.pick_set(Some(two));
            app.rebuild_sidebar();
            assert_eq!(drawn(&app), [ELSEWHERE, FIRST, THIRD], "one mark per tab, not per workspace");

            // A tab already open, brought forward by hand, is shown from then on.
            let _ = app.update(Message::OpenWorktree(SECOND.to_string()));
            assert!(app.sessions[index_of(&app, SECOND)].opened_by_hand);
            let _ = app.update(Message::SelectWorktreeTab(index_of(&app, FIRST)));
            assert_eq!(drawn(&app), [ELSEWHERE, FIRST, SECOND, THIRD]);
        }

        #[test]
        fn the_tab_in_front_is_always_drawn() {
            let mut app = open_with_recent(&[FIRST, ELSEWHERE]);
            pick_a_set(&mut app, vec![whole(ELSEWHERE)]);
            assert_eq!(drawn(&app), [ELSEWHERE, FIRST]);

            let _ = app.update(Message::SelectWorktreeTab(1));
            assert_eq!(drawn(&app), [ELSEWHERE, SECOND], "the app put SECOND there; in front, it is drawn");
            assert!(tab(&app, SECOND).in_front);

            // The one tab he opened is closed: whichever the app brings forward is drawn.
            let _ = app.update(Message::OpenWorktree(THIRD.to_string()));
            land(&mut app, THIRD);
            assert_eq!(drawn(&app), [ELSEWHERE, THIRD]);
            let _ = app.update(Message::CloseWorktreeTab(index_of(&app, THIRD)));
            let front = app.sessions[app.active].path.clone();
            assert!(!app.sessions[app.active].opened_by_hand);
            assert_eq!(drawn(&app), [ELSEWHERE, front.as_str()]);
            assert!(tab(&app, &front).in_front);
            assert_eq!(tab(&app, &front).session, Some(app.active));
        }

        #[test]
        fn a_new_worktrees_tab_is_shown() {
            let new = r"D:\first-new";
            let mut app = open_with_recent(&[FIRST, ELSEWHERE]);
            pick_a_set(&mut app, vec![whole(ELSEWHERE)]);
            let key = app.sessions[0].key();

            // `git worktree add` finished: what the window does next is what that message's task sends.
            let next = messages_from(&mut app, Message::WorktreeCreated {
                session: key,
                repository: FIRST.to_string(),
                path: new.to_string(),
                set: None,
                open_tab: true,
                result: Ok(None),
            });
            assert!(next.iter().any(|message| matches!(message, Message::OpenWorktree(path) if path == new)));
            for message in next {
                let _ = app.update(message);
            }
            assert_eq!(app.worktree_opening.as_deref(), Some(new));
            land(&mut app, new);
            assert!(app.sessions[index_of(&app, new)].opened_by_hand, "the tab a new worktree opens is his");
            load_catalogue_list(
                &mut app,
                vec![linked(FIRST, "main", true), linked(SECOND, "feature", false), linked(THIRD, "other", false), linked(new, "topic", false)],
            );
            let _ = app.update(Message::SelectWorktreeTab(index_of(&app, FIRST)));

            assert_eq!(drawn(&app), [ELSEWHERE, FIRST, new], "behind, it is still drawn");
            assert_eq!(tab(&app, new).label, "topic");
        }

        #[test]
        fn a_workspace_picks_own_open_is_not_his() {
            // A row of the open repository with no tab: the pick opens it.
            let mut app = open_with_recent(&[FIRST, ELSEWHERE]);
            let id = make_set(&mut app, "Rows", vec![WorkingSetItem::new(FIRST, THIRD)]);
            pick(&mut app, Some(id));
            assert_eq!(app.worktree_opening.as_deref(), Some(THIRD), "the pick opens its row");
            land(&mut app, THIRD);
            assert_eq!(app.sessions[app.active].path, THIRD);
            assert!(!app.sessions[app.active].opened_by_hand, "the app's choice, not his press");

            // A row of another repository: the switch brings its tab in front, unmarked.
            let mut app = open_with_recent(&[FIRST, ELSEWHERE]);
            let id = make_set(&mut app, "Elsewhere", vec![WorkingSetItem::new(ELSEWHERE, ELSEWHERE_WT)]);
            pick(&mut app, Some(id));
            assert_eq!(app.front_after_open, Some((ELSEWHERE.to_string(), ELSEWHERE_WT.to_string(), false)));
            open_elsewhere(&mut app);
            load_catalogue_list(&mut app, elsewhere_list());
            land(&mut app, ELSEWHERE_WT);
            assert_eq!(app.sessions[app.active].path, ELSEWHERE_WT);
            assert!(!app.sessions[app.active].opened_by_hand);
        }

        #[test]
        fn a_press_on_another_repositorys_row_tab_marks_it() {
            let mut app = open_with_recent(&[FIRST, ELSEWHERE]);
            let id = pick_a_set(&mut app, vec![WorkingSetItem::new(ELSEWHERE, ELSEWHERE_WT)]);
            press(&mut app, ListId::Set(id), ELSEWHERE_WT, ListClick::OpenRowTab);
            release(&mut app);
            assert_eq!(app.front_after_open, Some((ELSEWHERE.to_string(), ELSEWHERE_WT.to_string(), true)));
            open_elsewhere(&mut app);
            load_catalogue_list(&mut app, elsewhere_list());
            land(&mut app, ELSEWHERE_WT);
            assert_eq!(app.sessions[app.active].path, ELSEWHERE_WT);
            assert!(app.sessions[app.active].opened_by_hand, "his press");
        }

        #[test]
        fn a_worktree_pinned_under_another_root_is_drawn_once() {
            let settings = AppSettings {
                recent_repositories: [FIRST, ELSEWHERE, ELSEWHERE_WT].map(str::to_string).to_vec(),
                ..AppSettings::default()
            };
            let mut app = app_opened_with(FIRST, settings);
            app.settings.sidebar.pin(ELSEWHERE, ELSEWHERE_WT);
            // The linked worktree opened as a repository of its own: its tab is the pinned one.
            let _ = app.update(Message::RepositoryOpened(ELSEWHERE_WT.to_string(), Ok(opened(Arc::new(populated_repo())))));
            assert!(app.is_current_repository(ELSEWHERE_WT));

            assert_eq!(drawn(&app).iter().filter(|folder| same_path(folder, ELSEWHERE_WT)).count(), 1, "{:?}", drawn(&app));
            let pinned = tab(&app, ELSEWHERE_WT);
            assert_eq!((pinned.session, pinned.in_front, pinned.closable), (Some(app.active), true, true));
            // Under All every tab is drawn, each once.
            let strip = &app.sidebar.strip;
            let mut sessions: Vec<usize> =
                strip.pinned.iter().chain(strip.groups.iter().flat_map(|group| &group.tabs)).filter_map(|tab| tab.session).collect();
            sessions.sort_unstable();
            assert_eq!(sessions, (0..app.sessions.len()).collect::<Vec<_>>());
        }

        #[test]
        fn a_drag_stays_in_its_group() {
            let (mut app, id) = kinded_workspace();
            // A second row of Backend, a worktree kept under its root.
            const BACKEND_WT: &str = r"D:\Repos\Backend-wt";
            assert!(app.settings.sidebar.add_to_set(id, WorkingSetItem::new(BACKEND, BACKEND_WT)));
            app.rebuild_sidebar();
            assert_eq!(groups(&app)[1], ("Backend", vec![BACKEND, BACKEND_WT]));
            let order = set_folders(&app, id);

            // Backend onto Dundas, a repository of its own now (and of its organisation): no landing, no click.
            press(&mut app, ListId::Set(id), BACKEND, ListClick::OpenRowTab);
            over(&mut app, DUNDAS);
            assert_eq!(app.list_drag.as_ref().map(|drag| (drag.over.clone(), drag.moved)), Some((None, true)));
            release(&mut app);
            assert_eq!(set_folders(&app, id), order);
            assert!(!app.opening, "not a click");

            // Onto its own worktree, in its group: it lands there.
            press(&mut app, ListId::Set(id), BACKEND, ListClick::OpenRowTab);
            over(&mut app, BACKEND_WT);
            release(&mut app);
            assert_eq!(groups(&app)[1], ("Backend", vec![BACKEND_WT, BACKEND]));
        }

        #[test]
        fn the_sidebar_splits_backend_by_organisation_and_only_then() {
            let settings = AppSettings {
                recent_repositories: [FIRST, FRONTEND, ISL_BACKEND, DUNDAS, BACKEND, SECOND_FRONTEND].map(str::to_string).to_vec(),
                ..AppSettings::default()
            };
            let mut app = app_opened_with(FIRST, settings);
            let summary = |app: &GitApp| -> Vec<(String, Vec<String>, bool)> {
                app.sidebar
                    .kind_groups
                    .iter()
                    .map(|group| {
                        let names = app.sidebar.repositories[group.rows.clone()].iter().map(|row| row.name.clone()).collect();
                        (group.label.clone(), names, group.folded)
                    })
                    .collect()
            };
            let group = |label: &str, names: &[&str], folded: bool| {
                (label.to_string(), names.iter().map(|name| name.to_string()).collect::<Vec<_>>(), folded)
            };

            // Before he tags anything, ISL-Backend's name gives ISL and Backend has none.
            app.rebuild_sidebar();
            assert_eq!(
                summary(&app),
                [
                    group("BACKEND \u{b7} ISL", &["ISL-Backend"], false),
                    group("BACKEND", &["Backend"], false),
                    group("FRONTEND \u{b7} ISL", &["ISL-Frontend"], false),
                    group("FRONTEND", &["Frontend"], false),
                    group("ANALYTICS", &["Dundas"], false),
                    group("OTHER", &["first"], false),
                ]
            );

            // One organisation for every backend: no split.
            app.settings.sidebar.choose_org(BACKEND, Some(Some("isl".to_string())));
            app.rebuild_sidebar();
            assert_eq!(summary(&app)[0], group("BACKEND", &["ISL-Backend", "Backend"], false));

            // Tagged QWK: split again, by name.
            app.settings.sidebar.choose_org(BACKEND, Some(Some("QWK".to_string())));
            // Only Backend and Frontend: an organisation chosen for Tools never shows.
            app.settings.sidebar.choose_kind(DUNDAS, Some(RepoKind::Tools));
            app.settings.sidebar.choose_org(DUNDAS, Some(Some("QWK".to_string())));
            app.rebuild_sidebar();
            let labels: Vec<String> = summary(&app).into_iter().map(|(label, _, _)| label).collect();
            assert_eq!(labels, ["BACKEND \u{b7} ISL", "BACKEND \u{b7} QWK", "FRONTEND \u{b7} ISL", "FRONTEND", "TOOLS", "OTHER"]);

            // A split group folds on its own, saved as a split fold.
            let _ = app.update(Message::OrgFoldToggled { kind: RepoKind::Backend, org: Some("qwk".to_string()) });
            assert_eq!(summary(&app)[1], group("BACKEND \u{b7} QWK", &["Backend"], true));
            assert!(!summary(&app)[0].2, "ISL stays open");
            assert_eq!(app.settings.sidebar.folded_orgs, [core_domain::OrgFold::new(RepoKind::Backend, Some("qwk".to_string()))]);
            assert!(app.settings.sidebar.folded_kinds.is_empty());

            // A drag stays in its split group.
            press(&mut app, ListId::Repositories, ISL_BACKEND, ListClick::OpenRepository);
            over(&mut app, BACKEND);
            assert_eq!(app.list_drag.as_ref().map(|drag| (drag.over.clone(), drag.moved)), Some((None, true)));
            release(&mut app);
        }

        #[test]
        fn every_strip_input_rebuilds_the_model() {
            let (mut app, _) = kinded_workspace();
            let settled = app.sidebar.clone();
            app.settings.sidebar.choose_org(OTHER, Some(Some("ISL".to_string())));
            app.rebuild_sidebar();
            assert_ne!(app.sidebar, settled, "an organisation choice");

            let settled = app.sidebar.clone();
            app.sessions[1].opened_by_hand = true;
            app.rebuild_sidebar();
            assert_ne!(app.sidebar, settled, "a tab opened by hand");

            load_catalogue_list(&mut app, vec![linked(FIRST, "main", true), linked(SECOND, "", false), linked(THIRD, "other", false)]);
            app.sessions[1].state.current_status = Some(status_at(Some("aaaaaaa1")));
            app.rebuild_sidebar();
            let settled = app.sidebar.clone();
            app.sessions[1].state.current_status = Some(status_at(Some("bbbbbbb2")));
            app.rebuild_sidebar();
            assert_ne!(app.sidebar, settled, "a detached tab's commit");

            app.settings.sidebar.pick_set(None);
            app.rebuild_sidebar();
            let settled = app.sidebar.clone();
            app.settings.sidebar.toggle_org_fold(RepoKind::Backend, Some("ISL"));
            app.rebuild_sidebar();
            assert_ne!(app.sidebar, settled, "a split fold");
        }

        // ---- Tagging an organisation ----

        #[test]
        fn choosing_an_organisation_regroups_the_strip() {
            use crate::palette::{PalettePurpose, PaletteTarget};
            let (mut app, _) = kinded_workspace();

            // A repository that is no Backend or Frontend is offered no organisation.
            let _ = app.update(Message::AskOrganisation(FIRST.to_string()));
            assert!(app.palette.is_none(), "Tools has none");

            let _ = app.update(Message::AskOrganisation(OTHER.to_string()));
            let palette = app.palette.as_ref().expect("the list is open");
            assert_eq!((palette.purpose, palette.kind_of.as_deref()), (PalettePurpose::Organisation, Some(OTHER)));
            assert_eq!(
                listed_rows(&app),
                [("ISL".to_string(), String::new()), ("QWK".to_string(), String::new()), ("None".to_string(), String::new())],
                "no name to detect; the organisations in use and the one ISL-Backend's name says; Automatic is the current one but is not offered"
            );

            // A name already there is typed and picked: it is not offered as new.
            let _ = app.update(Message::PaletteQueryChanged("isl".to_string()));
            let (items, ranked) = app.palette_results();
            assert_eq!(items[*ranked.last().expect("a row")].label, "ISL");
            assert_eq!(
                items[*ranked.last().expect("a row")].target,
                PaletteTarget::OrganisationIs { repository: OTHER.to_string(), choice: Some(Some("ISL".to_string())) }
            );
            let _ = app.update(Message::PaletteActivate(row_with_label(&app, "ISL")));
            assert!(app.palette.is_none());
            assert_eq!(
                groups(&app),
                [
                    ("ISL-Backend", vec![ISL_BACKEND]),
                    ("other", vec![OTHER]),
                    ("Backend", vec![BACKEND]),
                    ("Dundas", vec![DUNDAS]),
                    ("Frontend", vec![FRONTEND]),
                    ("first", vec![FIRST]),
                ],
                "the one with none is gone: other sits under ISL, by name"
            );

            // Asked again, the choice is the current one and the other names are listed.
            let _ = app.update(Message::AskOrganisation(OTHER.to_string()));
            let rows = listed_rows(&app);
            assert_eq!(rows[0], ("ISL".to_string(), "current".to_string()), "known names first");
            let _ = app.update(Message::PaletteActivate(row_with_label(&app, "None")));
            assert_eq!(groups(&app)[0], ("ISL-Backend", vec![ISL_BACKEND]), "a deliberate None leaves ISL");
            assert_eq!(groups(&app)[3], ("other", vec![OTHER]), "with none, after the organisations");
        }

        #[test]
        fn the_organisation_list_offers_a_detected_one() {
            let (mut app, _) = kinded_workspace();
            let _ = app.update(Message::AskOrganisation(OTHER.to_string()));
            let labels: Vec<String> = listed_rows(&app).into_iter().map(|(label, _)| label).collect();
            assert_eq!(labels, ["ISL", "QWK", "None"], "ISL comes from ISL-Backend's name, with no choice made");

            let _ = app.update(Message::PaletteQueryChanged("isl".to_string()));
            let labels: Vec<String> = listed_rows(&app).into_iter().map(|(label, _)| label).collect();
            assert!(!labels.iter().any(|label| label.starts_with("New:")), "typing ISL offers the one there is: {labels:?}");
            assert_eq!(labels, ["ISL"]);
        }

        #[test]
        fn the_plus_list_offers_hidden_tabs_marked_open() {
            let mut settings = AppSettings {
                recent_repositories: vec![FIRST.to_string(), ELSEWHERE.to_string()],
                ..AppSettings::default()
            };
            settings.remember_tabs(FIRST, &[FIRST.to_string(), SECOND.to_string()], FIRST);
            let mut app = app_opened_with(FIRST, settings);
            load_catalogue_list(&mut app, all_three());
            land(&mut app, SECOND);
            let folders = |rows: Vec<&WorktreeRow>| -> Vec<String> { rows.into_iter().map(|row| row.path.clone()).collect() };
            assert!(app.sidebar.hidden_tabs().next().is_none(), "under All every tab is drawn");

            pick_a_set(&mut app, vec![whole(ELSEWHERE)]);
            assert_eq!(drawn(&app), [ELSEWHERE, FIRST], "SECOND is open but hidden");
            assert_eq!(folders(app.sidebar.hidden_tabs().collect()), [SECOND]);
            assert_eq!(folders(app.sidebar.unopened().collect()), [THIRD], "the list's other entries are as before");

            // A pick brings it forward and marks it his.
            let _ = app.update(Message::OpenWorktree(SECOND.to_string()));
            assert_eq!(app.sessions[app.active].path, SECOND);
            assert!(app.sessions[app.active].opened_by_hand);
            let _ = app.update(Message::SelectWorktreeTab(index_of(&app, FIRST)));
            assert_eq!(drawn(&app), [ELSEWHERE, FIRST, SECOND], "now drawn, though it is not in front");
            assert!(app.sidebar.hidden_tabs().next().is_none());
        }
    }
}
