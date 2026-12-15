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
    pub items: Vec<WorkingSetItem>,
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

    /// The one row the window is on: the row whose folder is `front`, else the
    /// whole-repository row of `repository`.
    pub fn outlined(&self, repository: Option<&str>, front: Option<&str>) -> Option<&WorkingSetItem> {
        if let Some(item) = front.and_then(|folder| self.item(folder)) {
            return Some(item);
        }
        let repository = repository?;
        self.items
            .iter()
            .find(|item| item.worktree.is_none() && same_repository_path(&item.repository, repository))
    }

    /// What picking this set opens: nothing when a row is outlined; else `last`, else the first row.
    pub fn to_open(&self, repository: Option<&str>, front: Option<&str>) -> Option<&WorkingSetItem> {
        if self.outlined(repository, front).is_some() {
            return None;
        }
        self.last
            .as_deref()
            .and_then(|folder| self.item(folder))
            .or_else(|| self.items.first())
    }

    /// A whole-repository row with a worktree of the same repository also in the set: it means
    /// its own folder.
    pub fn means_own_folder(&self, item: &WorkingSetItem) -> bool {
        item.worktree.is_none()
            && self
                .items
                .iter()
                .any(|other| other.worktree.is_some() && same_repository_path(&other.repository, &item.repository))
    }
}

fn cut(name: &str) -> String {
    name.chars().take(MAX_SET_NAME).collect::<String>().trim_end().to_string()
}

/// An identifier no set in `taken` has: one more than the highest, or, when that would overflow
/// (a hand-edited `u32::MAX`), the lowest unused one from 1.
pub(crate) fn free_set_id(taken: impl IntoIterator<Item = u32>) -> u32 {
    let taken: Vec<u32> = taken.into_iter().collect();
    let above = taken.iter().max().map_or(Some(1), |highest| highest.checked_add(1));
    above.unwrap_or_else(|| (1..).find(|id| !taken.contains(id)).expect("fewer than u32::MAX sets"))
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
            items: Vec::new(),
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

    /// His name for a row in this set. Blank, or the folder's own name, goes back to the folder's.
    pub fn name_in_set(&mut self, id: u32, folder: &str, name: &str) -> bool {
        let Some(set) = self.set_mut(id) else {
            return false;
        };
        let Some(index) = set.position(folder) else {
            return false;
        };
        let item = &mut set.items[index];
        let name = cut(name.trim());
        let wanted = (!name.is_empty() && name != folder_name(item.folder())).then_some(name);
        let changed = item.name != wanted;
        item.name = wanted;
        changed
    }

    /// Take `onto`'s place in one set, as `move_worktree` does for a repository's list.
    pub fn move_in_set(&mut self, id: u32, from: &str, onto: &str) -> bool {
        let Some(set) = self.set_mut(id) else {
            return false;
        };
        let (Some(source), Some(target)) = (set.position(from), set.position(onto)) else {
            return false;
        };
        move_onto(&mut set.items, source, target)
    }

    /// Move a row of one set a step or to the top.
    pub fn move_in_set_to(&mut self, id: u32, folder: &str, to: ListMove) -> bool {
        let Some(set) = self.set_mut(id) else {
            return false;
        };
        let Some(index) = set.position(folder) else {
            return false;
        };
        move_step(&mut set.items, index, to)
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
    fn one_row_is_outlined() {
        let (settings, id) = with_set(vec![whole(REPO), WorkingSetItem::new(REPO, WT)]);
        let set = settings.set(id).expect("set");
        let folder_of = |item: Option<&WorkingSetItem>| item.map(|item| item.folder().to_string());

        assert_eq!(folder_of(set.outlined(Some(REPO), Some(WT))), Some(WT.to_string()));
        assert_eq!(folder_of(set.outlined(Some(REPO), Some(REPO))), Some(REPO.to_string()));
        assert_eq!(
            folder_of(set.outlined(Some(REPO), Some("/r/back.worktrees/other"))),
            Some(REPO.to_string())
        );
        assert_eq!(folder_of(set.outlined(Some(OTHER), Some(OTHER))), None);

        let (settings, id) = with_set(vec![WorkingSetItem::new(REPO, WT)]);
        let set = settings.set(id).expect("set");
        assert!(set.outlined(Some(REPO), Some("/r/back.worktrees/other")).is_none());
    }

    #[test]
    fn picking_opens_the_last_row_else_the_first() {
        let (mut settings, id) = with_set(vec![whole(OTHER), WorkingSetItem::new(REPO, WT)]);
        let opens = |settings: &SidebarSettings| {
            settings
                .set(id)
                .expect("set")
                .to_open(None, None)
                .map(|item| item.folder().to_string())
        };
        assert_eq!(opens(&settings), Some(OTHER.to_string()));

        assert!(settings.note_last(id, WT));
        assert!(!settings.note_last(id, WT), "already last");
        assert_eq!(opens(&settings), Some(WT.to_string()));

        let set = settings.set(id).expect("set");
        assert!(set.to_open(Some(OTHER), Some(OTHER)).is_none(), "a row is outlined");

        assert!(settings.remove_from_set(id, WT));
        assert_eq!(settings.set(id).expect("set").last, None);
        assert_eq!(opens(&settings), Some(OTHER.to_string()));

        let (empty, empty_id) = with_set(Vec::new());
        assert!(empty.set(empty_id).expect("set").to_open(None, None).is_none());
    }

    #[test]
    fn a_repository_beside_its_worktree_means_its_own_folder() {
        let (settings, id) = with_set(vec![whole(REPO), WorkingSetItem::new(REPO, WT)]);
        let set = settings.set(id).expect("set");
        assert!(set.means_own_folder(&set.items[0]));
        assert!(!set.means_own_folder(&set.items[1]));

        let (settings, id) = with_set(vec![whole(REPO), whole(OTHER)]);
        let set = settings.set(id).expect("set");
        assert!(!set.means_own_folder(&set.items[0]));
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
        assert!(settings.move_in_set_to(first, WT, ListMove::Top));
        assert_eq!(folders(&settings, first), vec![WT, OTHER, REPO]);
        assert!(!settings.move_in_set_to(first, WT, ListMove::Up));
        assert!(!settings.move_in_set(first, WT, "/r/nowhere"));

        assert_eq!(folders(&settings, second), untouched);
    }

    #[test]
    fn sets_touch_nothing_else() {
        let mut settings = SidebarSettings::default();
        settings.pin(REPO, WT);
        settings.hide(REPO, "/r/back.worktrees/old");
        let now = vec![
            crate::Worktree { path: REPO.into(), branch: "main".into(), is_main: true, locked: false },
            crate::Worktree { path: "/r/back.worktrees/a".into(), branch: "a".into(), is_main: false, locked: false },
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
