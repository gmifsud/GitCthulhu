//! Working sets: named sets of repositories and single worktrees, shown on screen as
//! "workspaces". Pure rules on `SidebarSettings`, which keeps them and saves them whole. A set
//! only lists rows; it never touches a repository, a worktree, a pin, an order or a hidden mark.

use serde::{Deserialize, Serialize};

use crate::sidebar::{folder_name, move_onto, move_step};
use crate::{same_repository_path, ListMove, SidebarSettings};

/// The colour of a set's icon. Loads an unknown name as `Violet`; saved as its snake_case name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum SetColour {
    #[default]
    Violet,
    Gold,
    Teal,
    Blue,
    Green,
    Pink,
    Coral,
}

impl SetColour {
    pub const ALL: [SetColour; 7] = [
        SetColour::Violet,
        SetColour::Gold,
        SetColour::Teal,
        SetColour::Blue,
        SetColour::Green,
        SetColour::Pink,
        SetColour::Coral,
    ];

    fn name(self) -> &'static str {
        match self {
            SetColour::Violet => "violet",
            SetColour::Gold => "gold",
            SetColour::Teal => "teal",
            SetColour::Blue => "blue",
            SetColour::Green => "green",
            SetColour::Pink => "pink",
            SetColour::Coral => "coral",
        }
    }
}

impl From<String> for SetColour {
    fn from(name: String) -> Self {
        SetColour::ALL
            .into_iter()
            .find(|colour| colour.name() == name)
            .unwrap_or_default()
    }
}

impl From<SetColour> for String {
    fn from(colour: SetColour) -> Self {
        colour.name().to_string()
    }
}

/// The icon of a set's chip. Loads an unknown name as `Bolt`; saved as its snake_case name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum SetIcon {
    #[default]
    Bolt,
    Star,
    Folder,
    Cloud,
    Tag,
    Terminal,
    Target,
    Beaker,
    Globe,
    Repo,
}

impl SetIcon {
    pub const ALL: [SetIcon; 10] = [
        SetIcon::Bolt,
        SetIcon::Star,
        SetIcon::Folder,
        SetIcon::Cloud,
        SetIcon::Tag,
        SetIcon::Terminal,
        SetIcon::Target,
        SetIcon::Beaker,
        SetIcon::Globe,
        SetIcon::Repo,
    ];

    fn name(self) -> &'static str {
        match self {
            SetIcon::Bolt => "bolt",
            SetIcon::Star => "star",
            SetIcon::Folder => "folder",
            SetIcon::Cloud => "cloud",
            SetIcon::Tag => "tag",
            SetIcon::Terminal => "terminal",
            SetIcon::Target => "target",
            SetIcon::Beaker => "beaker",
            SetIcon::Globe => "globe",
            SetIcon::Repo => "repo",
        }
    }
}

impl From<String> for SetIcon {
    fn from(name: String) -> Self {
        SetIcon::ALL
            .into_iter()
            .find(|icon| icon.name() == name)
            .unwrap_or_default()
    }
}

impl From<SetIcon> for String {
    fn from(icon: SetIcon) -> Self {
        icon.name().to_string()
    }
}

/// The most characters of a set's name, and of a row's own name in a set.
pub const MAX_SET_NAME: usize = 40;

/// Why a set's name is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetNameFault {
    /// Nothing but spaces.
    Empty,
    /// Another set has it, ignoring case.
    Taken,
    /// "All" is the chip that shows every repository.
    Reserved,
}

/// One row of a set: a whole repository, or one worktree of it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkingSetItem {
    pub repository: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    /// His own name for the row, in this set only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl WorkingSetItem {
    /// `folder` inside `repository`; the repository's own folder gives `worktree: None`.
    pub fn new(repository: &str, folder: &str) -> Self {
        let worktree = (!same_repository_path(repository, folder)).then(|| folder.to_string());
        Self {
            repository: repository.to_string(),
            worktree,
            name: None,
        }
    }

    /// The worktree's folder, or the repository's: what identifies the row in its set.
    pub fn folder(&self) -> &str {
        self.worktree.as_deref().unwrap_or(&self.repository)
    }

    /// His name for it, else `folder_name(self.folder())`.
    pub fn shown_name(&self) -> &str {
        self.name.as_deref().unwrap_or_else(|| folder_name(self.folder()))
    }
}

/// A named set of rows, with the look of its chip.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkingSet {
    pub id: u32,
    pub name: String,
    pub colour: SetColour,
    pub icon: SetIcon,
    /// The folder of the row the window was last on in this set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<String>,
    /// Its rows are in groups, by kind and organisation, in the sidebar. Off to begin with: they
    /// are in the order he gave them.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub grouped: bool,
    pub items: Vec<WorkingSetItem>,
    /// The groups folded here, apart from those folded under All. A kind this version does not know
    /// is dropped as it loads.
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "crate::kind::load_known_org_folds")]
    pub folded: Vec<crate::OrgFold>,
    /// The repositories whose rows are folded here.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub folded_repositories: Vec<String>,
}

impl WorkingSet {
    pub fn item(&self, folder: &str) -> Option<&WorkingSetItem> {
        self.items.iter().find(|item| same_repository_path(item.folder(), folder))
    }

    fn position(&self, folder: &str) -> Option<usize> {
        self.items
            .iter()
            .position(|item| same_repository_path(item.folder(), folder))
    }

    /// The one row the window is on: the row whose own folder is `front`. A tab that is no row
    /// outlines nothing, not even its repository's whole row.
    pub fn outlined(&self, front: Option<&str>) -> Option<&WorkingSetItem> {
        front.and_then(|folder| self.item(folder))
    }

    /// What picking this set opens: nothing when a row is outlined; else `last`, else the first row.
    pub fn to_open(&self, front: Option<&str>) -> Option<&WorkingSetItem> {
        if self.outlined(front).is_some() {
            return None;
        }
        self.last
            .as_deref()
            .and_then(|folder| self.item(folder))
            .or_else(|| self.items.first())
    }
}

pub(crate) fn cut(name: &str) -> String {
    name.chars().take(MAX_SET_NAME).collect::<String>().trim_end().to_string()
}

/// An identifier no set in `taken` has: one more than the highest, or, when that would overflow
/// (a hand-edited `u32::MAX`), the lowest unused one from 1.
pub(crate) fn free_set_id(taken: impl IntoIterator<Item = u32>) -> u32 {
    let taken: Vec<u32> = taken.into_iter().collect();
    let above = taken.iter().max().map_or(Some(1), |highest| highest.checked_add(1));
    above.unwrap_or_else(|| (1..).find(|id| !taken.contains(id)).expect("fewer than u32::MAX sets"))
}

/// `rows` in one block per repository: the blocks in the order their first rows come, each block's
/// rows in the order given. `repository` is the repository a row belongs to.
pub fn by_repository<T>(rows: Vec<T>, repository: impl Fn(&T) -> &str) -> Vec<Vec<T>> {
    let mut blocks: Vec<Vec<T>> = Vec::new();
    for row in rows {
        match blocks.iter_mut().find(|block| same_repository_path(repository(&block[0]), repository(&row))) {
            Some(block) => block.push(row),
            None => blocks.push(vec![row]),
        }
    }
    blocks
}

fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl SidebarSettings {
    /// The name trimmed and cut to `MAX_SET_NAME` characters, or why it is refused. `except` is
    /// the set being edited, which may keep its own name.
    pub fn check_set_name(&self, name: &str, except: Option<u32>) -> Result<String, SetNameFault> {
        let name = name.trim();
        if name.is_empty() {
            return Err(SetNameFault::Empty);
        }
        if same_name(name, "all") {
            return Err(SetNameFault::Reserved);
        }
        let name = cut(name);
        let taken = self
            .sets
            .iter()
            .any(|set| Some(set.id) != except && same_name(&set.name, &name));
        if taken {
            return Err(SetNameFault::Taken);
        }
        Ok(name)
    }

    /// A new, empty set, last in the list. Does not pick it.
    pub fn create_set(&mut self, name: &str, colour: SetColour, icon: SetIcon) -> Result<u32, SetNameFault> {
        let name = self.check_set_name(name, None)?;
        let id = free_set_id(self.sets.iter().map(|set| set.id));
        self.sets.push(WorkingSet {
            id,
            name,
            colour,
            icon,
            last: None,
            grouped: false,
            items: Vec::new(),
            folded: Vec::new(),
            folded_repositories: Vec::new(),
        });
        Ok(id)
    }

    /// Rename and restyle a set. True when anything changed; false for an unknown set.
    pub fn edit_set(&mut self, id: u32, name: &str, colour: SetColour, icon: SetIcon) -> Result<bool, SetNameFault> {
        let name = self.check_set_name(name, Some(id))?;
        let Some(set) = self.sets.iter_mut().find(|set| set.id == id) else {
            return Ok(false);
        };
        let changed = set.name != name || set.colour != colour || set.icon != icon;
        set.name = name;
        set.colour = colour;
        set.icon = icon;
        Ok(changed)
    }

    /// Delete a set; if it was picked, All is. Nothing else is touched.
    pub fn delete_set(&mut self, id: u32) -> bool {
        let before = self.sets.len();
        self.sets.retain(|set| set.id != id);
        if self.picked == Some(id) {
            self.picked = None;
        }
        before != self.sets.len()
    }

    /// Move a chip: `Up` is left.
    pub fn move_set(&mut self, id: u32, to: ListMove) -> bool {
        let Some(index) = self.sets.iter().position(|set| set.id == id) else {
            return false;
        };
        move_step(&mut self.sets, index, to)
    }

    /// The first colour and the first icon no set uses; the first of all when none is free.
    pub fn unused_look(&self) -> (SetColour, SetIcon) {
        let colour = SetColour::ALL
            .into_iter()
            .find(|colour| self.sets.iter().all(|set| set.colour != *colour))
            .unwrap_or_default();
        let icon = SetIcon::ALL
            .into_iter()
            .find(|icon| self.sets.iter().all(|set| set.icon != *icon))
            .unwrap_or_default();
        (colour, icon)
    }

    pub fn set(&self, id: u32) -> Option<&WorkingSet> {
        self.sets.iter().find(|set| set.id == id)
    }

    fn set_mut(&mut self, id: u32) -> Option<&mut WorkingSet> {
        self.sets.iter_mut().find(|set| set.id == id)
    }

    /// The picked set; `None` when nothing is picked or `picked` names no set.
    pub fn picked_set(&self) -> Option<&WorkingSet> {
        self.picked.and_then(|id| self.set(id))
    }

    /// Pick a set, or All with `None`. True when the choice changed; an unknown set is not picked.
    pub fn pick_set(&mut self, id: Option<u32>) -> bool {
        if let Some(id) = id {
            if self.set(id).is_none() {
                return false;
            }
        }
        let changed = self.picked != id;
        self.picked = id;
        changed
    }

    /// Add a row to a set. False when the set is unknown or its folder is already there.
    pub fn add_to_set(&mut self, id: u32, item: WorkingSetItem) -> bool {
        let Some(set) = self.set_mut(id) else {
            return false;
        };
        if set.item(item.folder()).is_some() {
            return false;
        }
        set.items.push(item);
        true
    }

    /// Take a row out of a set, and forget it as the set's last row. False when it was not there.
    pub fn remove_from_set(&mut self, id: u32, folder: &str) -> bool {
        let Some(set) = self.set_mut(id) else {
            return false;
        };
        let Some(index) = set.position(folder) else {
            return false;
        };
        set.items.remove(index);
        if set.last.as_deref().is_some_and(|last| same_repository_path(last, folder)) {
            set.last = None;
        }
        true
    }

    /// Take the row of a removed worktree out of every set. False when none had it.
    pub fn drop_worktree(&mut self, folder: &str) -> bool {
        let ids: Vec<u32> = self.sets.iter().map(|set| set.id).collect();
        // Every set, not only the first that has it.
        ids.into_iter().filter(|id| self.remove_from_set(*id, folder)).count() > 0
    }

    /// His name for a row in this set. Blank, the folder's own name, or his name for the
    /// repository on its own row, goes back to what the row is called without one.
    pub fn name_in_set(&mut self, id: u32, folder: &str, name: &str) -> bool {
        // What the row is called with no name of its own here: his name for the repository on its
        // own row, else the folder's.
        let plain = self.name_of(folder).to_string();
        let Some(set) = self.set_mut(id) else {
            return false;
        };
        let Some(index) = set.position(folder) else {
            return false;
        };
        let item = &mut set.items[index];
        let name = cut(name.trim());
        let wanted = (!name.is_empty() && name != folder_name(item.folder()) && name != plain).then_some(name);
        let changed = item.name != wanted;
        item.name = wanted;
        changed
    }

    /// Put a set's rows in groups by kind and organisation, or back in his own order. False for an
    /// unknown set.
    pub fn toggle_set_grouping(&mut self, id: u32) -> bool {
        let Some(set) = self.set_mut(id) else {
            return false;
        };
        set.grouped = !set.grouped;
        true
    }

    /// Fold one group of a set (`org` is `None` for a whole kind and for those with no
    /// organisation), or open it again. False for an unknown set.
    pub fn toggle_set_fold(&mut self, id: u32, kind: crate::RepoKind, org: Option<&str>) -> bool {
        let Some(set) = self.set_mut(id) else {
            return false;
        };
        let before = set.folded.len();
        set.folded.retain(|fold| !fold.is(kind, org));
        if set.folded.len() == before {
            set.folded.push(crate::OrgFold::new(kind, org.map(str::to_string)));
        }
        true
    }

    /// Fold one repository's rows in a set, or open them again. False for an unknown set.
    pub fn toggle_set_repository_fold(&mut self, id: u32, repository: &str) -> bool {
        let Some(set) = self.set_mut(id) else {
            return false;
        };
        let before = set.folded_repositories.len();
        set.folded_repositories.retain(|folded| !same_repository_path(folded, repository));
        if set.folded_repositories.len() == before {
            set.folded_repositories.push(repository.to_string());
        }
        true
    }

    /// Take `onto`'s place in one set. A repository's rows are kept together, as they are drawn: on
    /// a row of another repository, all the rows of `from`'s go where that one's are. False, with
    /// nothing changed, when either row is not there or they are the same.
    pub fn move_in_set(&mut self, id: u32, from: &str, onto: &str) -> bool {
        let Some(set) = self.set_mut(id) else {
            return false;
        };
        if set.position(from) == set.position(onto) || set.item(from).is_none() || set.item(onto).is_none() {
            return false;
        }
        let mut repositories = by_repository(std::mem::take(&mut set.items), |item| &item.repository);
        let place = |repositories: &[Vec<WorkingSetItem>], folder: &str| {
            repositories.iter().enumerate().find_map(|(block, rows)| {
                Some((block, rows.iter().position(|row| same_repository_path(row.folder(), folder))?))
            })
        };
        if let (Some((source, row)), Some((target, onto))) = (place(&repositories, from), place(&repositories, onto)) {
            if source == target {
                move_onto(&mut repositories[source], row, onto);
            } else {
                move_onto(&mut repositories, source, target);
            }
        }
        set.items = repositories.into_iter().flatten().collect();
        true
    }

    /// Remember the row the window is on in a set. False when it is not there or already last.
    pub fn note_last(&mut self, id: u32, folder: &str) -> bool {
        let Some(set) = self.set_mut(id) else {
            return false;
        };
        let Some(own) = set.item(folder).map(|item| item.folder().to_string()) else {
            return false;
        };
        if set.last.as_deref() == Some(own.as_str()) {
            return false;
        }
        set.last = Some(own);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PinnedWorktree;

    const REPO: &str = "/r/back";
    const WT: &str = "/r/back.worktrees/wip";
    const OTHER: &str = "/r/front";

    fn whole(repository: &str) -> WorkingSetItem {
        WorkingSetItem::new(repository, repository)
    }

    /// Settings with one set holding `items`; returns the set's id.
    fn with_set(items: Vec<WorkingSetItem>) -> (SidebarSettings, u32) {
        let mut settings = SidebarSettings::default();
        let id = settings.create_set("Work", SetColour::Violet, SetIcon::Bolt).expect("name");
        for item in items {
            assert!(settings.add_to_set(id, item));
        }
        (settings, id)
    }

    fn folders(settings: &SidebarSettings, id: u32) -> Vec<String> {
        settings
            .set(id)
            .expect("set")
            .items
            .iter()
            .map(|item| item.folder().to_string())
            .collect()
    }

    #[test]
    fn a_name_is_checked() {
        let mut settings = SidebarSettings::default();
        assert_eq!(settings.check_set_name("  ", None), Err(SetNameFault::Empty));
        assert_eq!(settings.check_set_name("all", None), Err(SetNameFault::Reserved));
        assert_eq!(settings.check_set_name(" All ", None), Err(SetNameFault::Reserved));

        let id = settings.create_set("CIM Wolt", SetColour::Gold, SetIcon::Star).expect("first");
        assert_eq!(settings.check_set_name("cim wolt", None), Err(SetNameFault::Taken));
        assert_eq!(settings.check_set_name("cim wolt", Some(id)), Ok("cim wolt".to_string()));

        assert_eq!(settings.check_set_name(" CIM 🐙 ", None), Ok("CIM 🐙".to_string()));

        let long = "x".repeat(200);
        let checked = settings.check_set_name(&long, None).expect("cut, not refused");
        assert_eq!(checked.chars().count(), MAX_SET_NAME);
    }

    #[test]
    fn a_removed_worktree_leaves_every_set() {
        let mut sidebar = SidebarSettings::default();
        let mut make = |name: &str| {
            let id = sidebar.create_set(name, SetColour::ALL[0], SetIcon::ALL[0]).expect("a set");
            assert!(sidebar.add_to_set(id, WorkingSetItem::new("/r", "/r/wt")));
            assert!(sidebar.add_to_set(id, WorkingSetItem::new("/r", "/r")));
            id
        };
        let ids = [make("one"), make("two")];
        assert!(sidebar.drop_worktree("/r/wt"));
        assert!(ids.iter().all(|id| sidebar.set(*id).is_some_and(|set| set.items.len() == 1)));
        assert!(!sidebar.drop_worktree("/r/wt"), "nothing left to take out");
    }

    #[test]
    fn a_folder_is_in_a_set_once() {
        let (mut settings, id) = with_set(Vec::new());
        assert!(settings.add_to_set(id, WorkingSetItem::new(REPO, WT)));
        assert!(!settings.add_to_set(id, WorkingSetItem::new(REPO, "/r/back.worktrees/wip/")));
        assert!(!settings.add_to_set(id, WorkingSetItem::new(WT, WT)));
        let set = settings.set(id).expect("set");
        assert_eq!(set.items.len(), 1);
        assert_eq!(set.items[0].repository, REPO);
        assert_eq!(WorkingSetItem::new(REPO, "/r/back/").worktree, None);

        let second = settings.create_set("Other", SetColour::Gold, SetIcon::Star).expect("second");
        assert!(settings.add_to_set(second, WorkingSetItem::new(REPO, WT)));
    }

    #[test]
    fn only_a_row_whose_folder_is_in_front_is_outlined() {
        let (settings, id) = with_set(vec![whole(REPO), WorkingSetItem::new(REPO, WT)]);
        let set = settings.set(id).expect("set");
        let folder_of = |item: Option<&WorkingSetItem>| item.map(|item| item.folder().to_string());

        assert_eq!(folder_of(set.outlined(Some(WT))), Some(WT.to_string()));
        assert_eq!(folder_of(set.outlined(Some(REPO))), Some(REPO.to_string()));
        assert_eq!(folder_of(set.outlined(Some(OTHER))), None, "a folder that is no row");
        assert_eq!(folder_of(set.outlined(None)), None, "nothing in front");
        // A tab of the open repository that is no row (an extra): the repository's whole row is
        // not outlined in its place.
        assert_eq!(folder_of(set.outlined(Some("/r/back.worktrees/other"))), None);

        let (settings, id) = with_set(vec![WorkingSetItem::new(REPO, WT)]);
        let set = settings.set(id).expect("set");
        assert!(set.outlined(Some("/r/back.worktrees/other")).is_none());
    }

    #[test]
    fn picking_opens_the_last_row_else_the_first() {
        let (mut settings, id) = with_set(vec![whole(OTHER), WorkingSetItem::new(REPO, WT)]);
        let opens = |settings: &SidebarSettings| {
            settings
                .set(id)
                .expect("set")
                .to_open(None)
                .map(|item| item.folder().to_string())
        };
        assert_eq!(opens(&settings), Some(OTHER.to_string()));

        assert!(settings.note_last(id, WT));
        assert!(!settings.note_last(id, WT), "already last");
        assert_eq!(opens(&settings), Some(WT.to_string()));

        let set = settings.set(id).expect("set");
        assert!(set.to_open(Some(OTHER)).is_none(), "a row is outlined");

        assert!(settings.remove_from_set(id, WT));
        assert_eq!(settings.set(id).expect("set").last, None);
        assert_eq!(opens(&settings), Some(OTHER.to_string()));

        let (empty, empty_id) = with_set(Vec::new());
        assert!(empty.set(empty_id).expect("set").to_open(None).is_none());
    }

    #[test]
    fn moving_stays_inside_one_set() {
        let rows = vec![
            whole(REPO),
            WorkingSetItem::new(REPO, WT),
            whole(OTHER),
        ];
        let (mut settings, first) = with_set(rows.clone());
        let second = settings.create_set("Second", SetColour::Gold, SetIcon::Star).expect("second");
        for row in rows {
            assert!(settings.add_to_set(second, row));
        }
        let untouched = folders(&settings, second);

        assert!(settings.move_in_set(first, OTHER, REPO));
        assert_eq!(folders(&settings, first), vec![OTHER, REPO, WT]);
        assert!(settings.move_in_set(first, WT, REPO));
        assert_eq!(folders(&settings, first), vec![OTHER, WT, REPO]);
        assert!(!settings.move_in_set(first, WT, WT));
        assert!(!settings.move_in_set(first, WT, "/r/nowhere"));
        assert_eq!(folders(&settings, first), vec![OTHER, WT, REPO]);

        assert_eq!(folders(&settings, second), untouched);
    }

    #[test]
    fn a_repositorys_rows_move_together() {
        // Filed in turn, as rows are added: the rows of REPO have OTHER's between them.
        let (mut settings, id) = with_set(vec![whole(REPO), whole(OTHER), WorkingSetItem::new(REPO, WT)]);
        // A move among REPO's own rows leaves REPO first, though its first row was the one moved.
        assert!(settings.move_in_set(id, REPO, WT));
        assert_eq!(folders(&settings, id), vec![WT, REPO, OTHER]);
        // Onto a row of another repository, the whole of it goes, whichever row was held.
        assert!(settings.move_in_set(id, REPO, OTHER));
        assert_eq!(folders(&settings, id), vec![OTHER, WT, REPO]);

        assert!(settings.toggle_set_repository_fold(id, REPO));
        assert_eq!(settings.set(id).expect("set").folded_repositories, [REPO]);
        assert!(settings.toggle_set_repository_fold(id, REPO));
        assert!(settings.set(id).expect("set").folded_repositories.is_empty());
        assert!(!settings.toggle_set_repository_fold(99, REPO));
    }

    #[test]
    fn sets_touch_nothing_else() {
        let mut settings = SidebarSettings::default();
        settings.pin(REPO, WT);
        settings.hide(REPO, "/r/back.worktrees/old");
        let now = vec![
            crate::Worktree { path: REPO.into(), branch: "main".into(), is_main: true, locked: None },
            crate::Worktree { path: "/r/back.worktrees/a".into(), branch: "a".into(), is_main: false, locked: None },
        ];
        settings.move_worktree(REPO, &now, REPO, "/r/back.worktrees/a");
        let pinned: Vec<PinnedWorktree> = settings.pinned.clone();
        let arrangements = settings.arrangements.clone();

        let id = settings.create_set("Work", SetColour::Violet, SetIcon::Bolt).expect("name");
        assert!(settings.add_to_set(id, WorkingSetItem::new(REPO, WT)));
        assert!(settings.name_in_set(id, WT, "Wip"));
        assert!(settings.remove_from_set(id, WT));
        assert!(settings.delete_set(id));

        assert_eq!(settings.pinned, pinned);
        assert_eq!(settings.arrangements, arrangements);
    }

    #[test]
    fn a_set_is_grouped_and_folded_on_its_own() {
        use crate::RepoKind;
        let mut settings = SidebarSettings::default();
        let one = settings.create_set("One", SetColour::Violet, SetIcon::Bolt).expect("a free name");
        let two = settings.create_set("Two", SetColour::Violet, SetIcon::Bolt).expect("a free name");
        assert!(!settings.set(one).expect("one").grouped, "his own order to begin with");

        assert!(settings.toggle_set_grouping(one));
        assert!(settings.toggle_set_fold(one, RepoKind::Backend, Some("ISL")));
        assert!(settings.toggle_set_fold(one, RepoKind::Backend, None));
        let set = settings.set(one).expect("one");
        assert!(set.grouped && set.folded.len() == 2, "an organisation and none are two groups");
        assert!(!settings.set(two).expect("two").grouped && settings.folded_kinds.is_empty() && settings.folded_orgs.is_empty());

        assert!(settings.toggle_set_fold(one, RepoKind::Backend, Some("isl")), "open again, whatever the case");
        assert!(settings.toggle_set_grouping(one));
        let set = settings.set(one).expect("one");
        assert_eq!((set.grouped, set.folded.len()), (false, 1));
        assert!(!settings.toggle_set_grouping(99) && !settings.toggle_set_fold(99, RepoKind::Backend, None));

        // An older file has neither, and a kind from a newer version folds nothing.
        let old: WorkingSet = serde_json::from_str(r#"{"id":1,"name":"Old","items":[]}"#).expect("loads");
        assert!(!old.grouped && old.folded.is_empty());
        let newer = r#"{"id":1,"grouped":true,"folded":[{"kind":"quantum"},{"kind":"backend"}]}"#;
        let newer: WorkingSet = serde_json::from_str(newer).expect("loads");
        assert_eq!((newer.grouped, newer.folded), (true, vec![crate::OrgFold::new(RepoKind::Backend, None)]));
    }

    #[test]
    fn deleting_the_picked_set_picks_all() {
        let (mut settings, id) = with_set(Vec::new());
        assert!(settings.pick_set(Some(id)));
        assert_eq!(settings.picked_set().map(|set| set.id), Some(id));
        assert!(!settings.pick_set(Some(id)), "already picked");
        assert!(!settings.pick_set(Some(id + 9)), "no such set");
        assert!(settings.delete_set(id));
        assert_eq!(settings.picked, None);
        assert!(settings.picked_set().is_none());
        assert!(!settings.delete_set(id));
    }

    #[test]
    fn a_new_set_takes_the_first_free_look() {
        let mut settings = SidebarSettings::default();
        let (colour, icon) = settings.unused_look();
        assert_eq!((colour, icon), (SetColour::Violet, SetIcon::Bolt));
        let first = settings.create_set("One", colour, icon).expect("one");
        let (colour, icon) = settings.unused_look();
        assert_eq!((colour, icon), (SetColour::Gold, SetIcon::Star));
        let second = settings.create_set("Two", colour, icon).expect("two");
        assert_eq!((first, second), (1, 2));

        settings.delete_set(first);
        assert_eq!(settings.create_set("Three", SetColour::Teal, SetIcon::Folder), Ok(3), "one more than the highest");
        assert_eq!(settings.unused_look(), (SetColour::Violet, SetIcon::Bolt));

        for (index, (colour, icon)) in SetColour::ALL.into_iter().zip(SetIcon::ALL).enumerate() {
            let _ = settings.create_set(&format!("Look {index}"), colour, icon);
        }
        assert_eq!(settings.unused_look().0, SetColour::Violet, "every colour is used: the first again");
    }

    #[test]
    fn a_blank_row_name_goes_back_to_the_folders() {
        let (mut settings, id) = with_set(vec![WorkingSetItem::new(REPO, WT)]);
        assert!(settings.name_in_set(id, WT, "  Wip  "));
        assert_eq!(settings.set(id).expect("set").items[0].shown_name(), "Wip");
        assert!(!settings.name_in_set(id, WT, "Wip"));
        assert!(settings.name_in_set(id, WT, "   "));
        assert_eq!(settings.set(id).expect("set").items[0].name, None);
        assert_eq!(settings.set(id).expect("set").items[0].shown_name(), "wip");

        assert!(settings.name_in_set(id, WT, "Wip"));
        assert!(settings.name_in_set(id, WT, "wip"), "the folder's own name is no name");
        assert_eq!(settings.set(id).expect("set").items[0].name, None);
        assert!(!settings.name_in_set(id, "/r/nowhere", "x"));
    }

    #[test]
    fn editing_and_moving_a_set() {
        let mut settings = SidebarSettings::default();
        let a = settings.create_set("A", SetColour::Violet, SetIcon::Bolt).expect("a");
        let b = settings.create_set("B", SetColour::Gold, SetIcon::Star).expect("b");
        assert_eq!(settings.edit_set(a, "B", SetColour::Violet, SetIcon::Bolt), Err(SetNameFault::Taken));
        assert_eq!(settings.edit_set(a, "a", SetColour::Violet, SetIcon::Bolt), Ok(true));
        assert_eq!(settings.edit_set(a, "a", SetColour::Violet, SetIcon::Bolt), Ok(false));
        assert_eq!(settings.edit_set(a, "a", SetColour::Teal, SetIcon::Cloud), Ok(true));

        assert!(settings.move_set(b, ListMove::Up));
        assert_eq!(settings.sets.iter().map(|set| set.id).collect::<Vec<_>>(), vec![b, a]);
        assert!(!settings.move_set(b, ListMove::Up));
        assert!(settings.move_set(a, ListMove::Top));
        assert!(!settings.move_set(99, ListMove::Top));
    }

    #[test]
    fn an_unknown_colour_or_icon_loads() {
        let text = r#"{"id":4,"name":"x","colour":"mauve","icon":"rocket","items":[]}"#;
        let set: WorkingSet = serde_json::from_str(text).expect("loads");
        assert_eq!((set.colour, set.icon), (SetColour::Violet, SetIcon::Bolt));

        let saved = serde_json::to_string(&WorkingSet {
            colour: SetColour::Coral,
            icon: SetIcon::Repo,
            ..WorkingSet::default()
        })
        .expect("saves");
        assert!(saved.contains(r#""colour":"coral""#) && saved.contains(r#""icon":"repo""#));
        assert!(!saved.contains("last"), "None is skipped");
    }
}
