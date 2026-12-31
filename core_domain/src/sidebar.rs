//! The sidebar's own order: which way each list is sorted, the worktrees pinned from any
//! repository, and each repository's saved worktree order and hidden worktrees. Pure rules on
//! one value; the window only asks and shows, and the settings file keeps it.

use serde::{Deserialize, Serialize};

use crate::working_set::free_set_id;
use crate::{repository_key, same_repository_path, KindChoice, OrgChoice, OrgFold, RepoKind, WorkingSet, Worktree};

/// How a list is ordered: the user's own order, or by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListSort {
    #[default]
    Manual,
    Name,
}

/// Where a row goes when it is moved one step, or to the top, without a drag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListMove {
    Up,
    Down,
    Top,
}

/// A worktree pinned to the top of the sidebar, from whichever repository it belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedWorktree {
    pub repository: String,
    pub path: String,
}

/// What the user arranged for one repository's worktrees.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorktreeArrangement {
    pub repository: String,
    #[serde(default)]
    pub order: Vec<String>,
    #[serde(default)]
    pub hidden: Vec<String>,
}

/// Which parts of the sidebar are folded. Every `false` is the starting state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SidebarFolds {
    pub repositories_folded: bool,
    pub worktrees_folded: bool,
    pub pinned_folded: bool,
    pub open_folded: bool,
    pub other_open: bool,
    pub hidden_open: bool,
}

/// Everything the sidebar remembers about order, pins and hidden worktrees.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SidebarSettings {
    pub repository_sort: ListSort,
    pub worktree_sort: ListSort,
    /// The picked working set's identifier; `None` is All. Kept before the lists of tables.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picked: Option<u32>,
    /// The Repositories list is grouped by kind unless this is set; `false` is the starting state.
    pub group_by_kind_off: bool,
    /// The kinds whose group is folded, each once. A list of plain values, so before the tables.
    /// A name this version does not know is dropped as it loads: it folds nothing.
    #[serde(deserialize_with = "crate::kind::load_known_kinds")]
    pub folded_kinds: Vec<RepoKind>,
    pub pinned: Vec<PinnedWorktree>,
    pub arrangements: Vec<WorktreeArrangement>,
    pub sets: Vec<WorkingSet>,
    /// The kinds the user chose over what the names say, one per repository.
    #[serde(serialize_with = "crate::kind::save_known_choices")]
    pub kinds: Vec<KindChoice>,
    /// The organisation the user chose for a Backend or Frontend repository, one per repository.
    /// Absent is Automatic; a choice with no name is a deliberate "None".
    pub orgs: Vec<OrgChoice>,
    /// The names the user gave repositories, one per repository. Absent is the folder's name.
    pub names: Vec<RepositoryName>,
    /// The folded groups of a kind split by organisation. A name this version does not know for a
    /// kind is dropped as it loads.
    #[serde(deserialize_with = "crate::kind::load_known_org_folds")]
    pub folded_orgs: Vec<OrgFold>,
    pub folds: SidebarFolds,
}

/// What Forget would lose for a repository; `None` when nothing was arranged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Arranged {
    pub ordered: bool,
    pub hidden: usize,
    pub pinned: usize,
    /// Rows of the repository over all workspaces.
    pub rows: usize,
    /// It has a name of his own.
    pub named: bool,
}

/// His own name for one repository, shown in place of its folder's name. Only the app knows it:
/// the folder is never renamed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryName {
    pub repository: String,
    pub name: String,
}

/// Last folder name of a path.
pub fn folder_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed)
}

/// Put the item at `source` where the one at `target` is now: dropped on a row above, it lands
/// before that row; on a row below, after it.
pub(crate) fn move_onto<T>(items: &mut Vec<T>, source: usize, target: usize) -> bool {
    if source == target || source >= items.len() || target >= items.len() {
        return false;
    }
    let moving = items.remove(source);
    items.insert(target, moving);
    true
}

/// Move the item at `index` one step or to the top. False when it is already as far as it goes.
pub(crate) fn move_step<T>(items: &mut Vec<T>, index: usize, to: ListMove) -> bool {
    if index >= items.len() {
        return false;
    }
    match to {
        ListMove::Up if index > 0 => {
            items.swap(index, index - 1);
            true
        }
        ListMove::Top if index > 0 => {
            let moving = items.remove(index);
            items.insert(0, moving);
            true
        }
        ListMove::Down if index + 1 < items.len() => {
            items.swap(index, index + 1);
            true
        }
        _ => false,
    }
}

fn contains_folder(paths: &[String], path: &str) -> bool {
    paths.iter().any(|known| same_repository_path(known, path))
}

/// Each folder once, the first spelling kept.
fn without_repeats(paths: &mut Vec<String>) {
    let mut seen: Vec<String> = Vec::new();
    paths.retain(|path| {
        let key = repository_key(path);
        if seen.contains(&key) {
            false
        } else {
            seen.push(key);
            true
        }
    });
}

impl SidebarSettings {
    /// His own name for `repository`, if he gave it one.
    pub fn chosen_name(&self, repository: &str) -> Option<&str> {
        self.names
            .iter()
            .find(|named| same_repository_path(&named.repository, repository))
            .map(|named| named.name.as_str())
    }

    /// What `repository` is called wherever it is named: his name for it, else its folder's.
    pub fn name_of<'a>(&'a self, repository: &'a str) -> &'a str {
        self.chosen_name(repository).unwrap_or_else(|| folder_name(repository))
    }

    /// Give `repository` a name of his own, trimmed and cut to `MAX_SET_NAME` characters. Blank,
    /// or the folder's own name, goes back to the folder's. False when nothing changed.
    pub fn name_repository(&mut self, repository: &str, name: &str) -> bool {
        let name = crate::working_set::cut(name.trim());
        let wanted = (!name.is_empty() && name != folder_name(repository)).then_some(name);
        if self.chosen_name(repository) == wanted.as_deref() {
            return false;
        }
        self.names.retain(|named| !same_repository_path(&named.repository, repository));
        if let Some(name) = wanted {
            self.names.push(RepositoryName { repository: repository.to_string(), name });
        }
        true
    }

    /// `listed` in the saved order, unknown folders after it in the order given. With
    /// `ListSort::Name`, by folder name ignoring case, then by path.
    pub fn arranged(&self, repository: &str, listed: &[Worktree]) -> Vec<Worktree> {
        match self.worktree_sort {
            ListSort::Name => {
                let mut sorted = listed.to_vec();
                sorted.sort_by_key(|worktree| {
                    (folder_name(&worktree.path).to_lowercase(), repository_key(&worktree.path))
                });
                sorted
            }
            ListSort::Manual => self.manual(repository, listed),
        }
    }

    /// The Manual order, whatever `worktree_sort` says: what a move works on and saves.
    fn manual(&self, repository: &str, listed: &[Worktree]) -> Vec<Worktree> {
        let mut shown: Vec<Worktree> = Vec::with_capacity(listed.len());
        let mut taken = vec![false; listed.len()];
        for arrangement in self
            .arrangements
            .iter()
            .filter(|arrangement| same_repository_path(&arrangement.repository, repository))
        {
            for saved in &arrangement.order {
                let found = listed
                    .iter()
                    .enumerate()
                    .find(|(index, worktree)| !taken[*index] && same_repository_path(&worktree.path, saved));
                if let Some((index, worktree)) = found {
                    taken[index] = true;
                    shown.push(worktree.clone());
                }
            }
        }
        for (index, worktree) in listed.iter().enumerate() {
            if !taken[index] {
                shown.push(worktree.clone());
            }
        }
        shown
    }

    fn arrangement_mut(&mut self, repository: &str) -> &mut WorktreeArrangement {
        let at = self
            .arrangements
            .iter()
            .position(|arrangement| same_repository_path(&arrangement.repository, repository));
        match at {
            Some(index) => &mut self.arrangements[index],
            None => {
                self.arrangements.push(WorktreeArrangement {
                    repository: repository.to_string(),
                    ..WorktreeArrangement::default()
                });
                self.arrangements.last_mut().expect("just pushed")
            }
        }
    }

    fn save_order(&mut self, repository: &str, shown: &[Worktree]) {
        let order = shown.iter().map(|worktree| worktree.path.clone()).collect();
        self.arrangement_mut(repository).order = order;
    }

    /// Take `onto`'s place (before it coming from below, after it from above), as
    /// `AppSettings::move_repository` does. Saves the whole order as shown.
    pub fn move_worktree(&mut self, repository: &str, listed: &[Worktree], from: &str, onto: &str) -> bool {
        let mut shown = self.manual(repository, listed);
        let position = |path: &str| shown.iter().position(|worktree| same_repository_path(&worktree.path, path));
        let (Some(source), Some(target)) = (position(from), position(onto)) else {
            return false;
        };
        if !move_onto(&mut shown, source, target) {
            return false;
        }
        self.save_order(repository, &shown);
        true
    }

    /// Move one worktree a step up or down, or to the top. Saves the whole order as shown.
    pub fn move_worktree_to(&mut self, repository: &str, listed: &[Worktree], path: &str, to: ListMove) -> bool {
        let mut shown = self.manual(repository, listed);
        let Some(index) = shown.iter().position(|worktree| same_repository_path(&worktree.path, path)) else {
            return false;
        };
        if !move_step(&mut shown, index, to) {
            return false;
        }
        self.save_order(repository, &shown);
        true
    }

    /// Drop from the order and the hidden marks what `listed` no longer has. Pins stay.
    pub fn prune(&mut self, repository: &str, listed: &[Worktree]) -> bool {
        let mut changed = false;
        for arrangement in self
            .arrangements
            .iter_mut()
            .filter(|arrangement| same_repository_path(&arrangement.repository, repository))
        {
            let known = |path: &String| listed.iter().any(|worktree| same_repository_path(&worktree.path, path));
            let before = arrangement.order.len() + arrangement.hidden.len();
            arrangement.order.retain(known);
            arrangement.hidden.retain(known);
            changed |= before != arrangement.order.len() + arrangement.hidden.len();
        }
        changed
    }

    /// Pin a worktree, and show it if it was hidden. False when it was already pinned and shown.
    pub fn pin(&mut self, repository: &str, path: &str) -> bool {
        let mut changed = self.show(repository, path);
        if !self.is_pinned(path) {
            self.pinned.push(PinnedWorktree {
                repository: repository.to_string(),
                path: path.to_string(),
            });
            changed = true;
        }
        changed
    }

    pub fn unpin(&mut self, path: &str) -> bool {
        let before = self.pinned.len();
        self.pinned.retain(|pin| !same_repository_path(&pin.path, path));
        before != self.pinned.len()
    }

    pub fn is_pinned(&self, path: &str) -> bool {
        self.pinned.iter().any(|pin| same_repository_path(&pin.path, path))
    }

    /// Put the pin at `from` where `onto` is now, as `move_worktree` does for a repository's list.
    pub fn move_pin(&mut self, from: &str, onto: &str) -> bool {
        let position = |path: &str| self.pinned.iter().position(|pin| same_repository_path(&pin.path, path));
        let (Some(source), Some(target)) = (position(from), position(onto)) else {
            return false;
        };
        move_onto(&mut self.pinned, source, target)
    }

    pub fn move_pin_to(&mut self, path: &str, to: ListMove) -> bool {
        let Some(index) = self.pinned.iter().position(|pin| same_repository_path(&pin.path, path)) else {
            return false;
        };
        move_step(&mut self.pinned, index, to)
    }

    /// Hide a worktree from its repository's lists, and unpin it. False when it was already
    /// hidden and not pinned.
    pub fn hide(&mut self, repository: &str, path: &str) -> bool {
        let mut changed = self.unpin(path);
        if !self.is_hidden(repository, path) {
            self.arrangement_mut(repository).hidden.push(path.to_string());
            changed = true;
        }
        changed
    }

    pub fn show(&mut self, repository: &str, path: &str) -> bool {
        let mut changed = false;
        for arrangement in self
            .arrangements
            .iter_mut()
            .filter(|arrangement| same_repository_path(&arrangement.repository, repository))
        {
            let before = arrangement.hidden.len();
            arrangement.hidden.retain(|known| !same_repository_path(known, path));
            changed |= before != arrangement.hidden.len();
        }
        changed
    }

    pub fn is_hidden(&self, repository: &str, path: &str) -> bool {
        self.arrangements
            .iter()
            .filter(|arrangement| same_repository_path(&arrangement.repository, repository))
            .any(|arrangement| contains_folder(&arrangement.hidden, path))
    }

    /// What Forget would lose for `repository`; `None` when nothing was arranged for it.
    pub fn arranged_summary(&self, repository: &str) -> Option<Arranged> {
        let mut summary = Arranged {
            ordered: false,
            hidden: 0,
            pinned: self
                .pinned
                .iter()
                .filter(|pin| same_repository_path(&pin.repository, repository))
                .count(),
            rows: self
                .sets
                .iter()
                .flat_map(|set| &set.items)
                .filter(|item| same_repository_path(&item.repository, repository))
                .count(),
            named: self.chosen_name(repository).is_some(),
        };
        for arrangement in self
            .arrangements
            .iter()
            .filter(|arrangement| same_repository_path(&arrangement.repository, repository))
        {
            summary.ordered |= !arrangement.order.is_empty();
            summary.hidden += arrangement.hidden.len();
        }
        (summary.ordered || summary.hidden > 0 || summary.pinned > 0 || summary.rows > 0 || summary.named).then_some(summary)
    }

    /// Drop the repository's arrangement and every pin that belongs to it. True when anything
    /// went.
    pub fn forget(&mut self, repository: &str) -> bool {
        let rows = |sets: &[WorkingSet]| sets.iter().map(|set| set.items.len()).sum::<usize>();
        let named = self.names.len();
        self.names.retain(|named| !same_repository_path(&named.repository, repository));
        let before = self.arrangements.len() + self.pinned.len() + rows(&self.sets) + self.kinds.len() + self.orgs.len();
        self.kinds
            .retain(|choice| !same_repository_path(&choice.repository, repository));
        self.orgs
            .retain(|choice| !same_repository_path(&choice.repository, repository));
        self.arrangements
            .retain(|arrangement| !same_repository_path(&arrangement.repository, repository));
        self.pinned
            .retain(|pin| !same_repository_path(&pin.repository, repository));
        for set in &mut self.sets {
            set.items.retain(|item| !same_repository_path(&item.repository, repository));
            let last_is_gone = set.last.as_deref().is_some_and(|last| set.item(last).is_none());
            if last_is_gone {
                set.last = None;
            }
        }
        named != self.names.len()
            || before != self.arrangements.len() + self.pinned.len() + rows(&self.sets) + self.kinds.len() + self.orgs.len()
    }

    /// One arrangement per repository, each folder once, never both pinned and hidden
    /// (the pin wins), no pin, arrangement or kind choice for a repository not in
    /// `listed_repositories`, and no kind choice that was a name this version does not know.
    pub fn tidy(&mut self, listed_repositories: &[String]) -> bool {
        let before = self.clone();
        let listed = |repository: &str| contains_folder(listed_repositories, repository);

        self.tidy_kinds(listed);
        self.tidy_orgs(listed);
        // A blank name is no name; the first name of a repository stays.
        let mut named: Vec<String> = Vec::new();
        self.names.retain(|name| {
            let key = repository_key(&name.repository);
            let keep = listed(&name.repository) && !name.name.trim().is_empty() && !named.contains(&key);
            if keep {
                named.push(key);
            }
            keep
        });
        self.pinned.retain(|pin| listed(&pin.repository));
        let mut seen: Vec<String> = Vec::new();
        self.pinned.retain(|pin| {
            let key = repository_key(&pin.path);
            if seen.contains(&key) {
                false
            } else {
                seen.push(key);
                true
            }
        });

        // The first arrangement of a repository stays; later ones are merged into it.
        let mut kept: Vec<WorktreeArrangement> = Vec::new();
        for arrangement in std::mem::take(&mut self.arrangements) {
            if !listed(&arrangement.repository) {
                continue;
            }
            match kept
                .iter_mut()
                .find(|known| same_repository_path(&known.repository, &arrangement.repository))
            {
                Some(known) => {
                    known.order.extend(arrangement.order);
                    known.hidden.extend(arrangement.hidden);
                }
                None => kept.push(arrangement),
            }
        }
        for arrangement in &mut kept {
            without_repeats(&mut arrangement.order);
            without_repeats(&mut arrangement.hidden);
            let pinned = &self.pinned;
            let repository = &arrangement.repository;
            arrangement.hidden.retain(|path| {
                !pinned
                    .iter()
                    .any(|pin| same_repository_path(&pin.repository, repository) && same_repository_path(&pin.path, path))
            });
        }
        self.arrangements = kept;

        let mut sets = std::mem::take(&mut self.sets);
        for set in &mut sets {
            set.items.retain(|item| listed(&item.repository));
            for item in &mut set.items {
                if item.worktree.as_deref().is_some_and(|folder| same_repository_path(folder, &item.repository)) {
                    item.worktree = None;
                }
            }
            let mut folders: Vec<String> = Vec::new();
            set.items.retain(|item| {
                let key = repository_key(item.folder());
                if folders.contains(&key) {
                    false
                } else {
                    folders.push(key);
                    true
                }
            });
            let last_is_gone = set.last.as_deref().is_some_and(|last| set.item(last).is_none());
            if last_is_gone {
                set.last = None;
            }
        }
        // The earlier set keeps a repeated identifier; each later one gets a free number.
        for index in 1..sets.len() {
            if sets[..index].iter().any(|earlier| earlier.id == sets[index].id) {
                sets[index].id = free_set_id(sets.iter().map(|set| set.id));
            }
        }
        if self.picked.is_some_and(|id| sets.iter().all(|set| set.id != id)) {
            self.picked = None;
        }
        self.sets = sets;

        *self != before
    }
}

/// Where a repository's, or one of its worktrees', `HEAD` points, as far as a file read can tell.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum GlanceHead {
    Branch(String),
    Detached,
    #[default]
    Unknown,
}

/// A linked worktree as its repository's `.git` folder records it. `path` is text only: nothing
/// has looked at the folder it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeGlance {
    pub path: String,
    pub head: GlanceHead,
}

/// What can be read of a repository without opening it: the branch it has checked out and the
/// worktrees linked to it, and the names in its top folder (at most 200, in listing order).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RepositoryGlance {
    pub head: GlanceHead,
    pub linked: Vec<WorktreeGlance>,
    /// Names only: nothing was opened or looked behind any of them.
    pub top_names: Vec<String>,
}

impl RepositoryGlance {
    /// The main worktree and the linked ones.
    pub fn worktrees(&self) -> usize {
        1 + self.linked.len()
    }
}

/// Port: what can be read of a repository without opening it. `None` when the folder, or a
/// `.git` that is a real folder inside it, is not there.
pub trait RepositoryGlancer: Send + Sync {
    fn glance(&self, repository: &str) -> Option<RepositoryGlance>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wt(path: &str, branch: &str, is_main: bool) -> Worktree {
        Worktree {
            path: path.to_string(),
            branch: branch.to_string(),
            is_main,
            locked: None,
        }
    }

    fn listed(paths: &[&str]) -> Vec<Worktree> {
        paths
            .iter()
            .enumerate()
            .map(|(index, path)| wt(path, "main", index == 0))
            .collect()
    }

    fn paths(worktrees: &[Worktree]) -> Vec<&str> {
        worktrees.iter().map(|worktree| worktree.path.as_str()).collect()
    }

    fn strings(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|path| path.to_string()).collect()
    }

    const REPO: &str = "/r/main";

    fn with_order(order: &[&str]) -> SidebarSettings {
        SidebarSettings {
            arrangements: vec![WorktreeArrangement {
                repository: REPO.to_string(),
                order: strings(order),
                hidden: Vec::new(),
            }],
            ..SidebarSettings::default()
        }
    }

    #[test]
    fn unknown_worktrees_follow_the_saved_order_in_gits_order() {
        let sidebar = with_order(&["/w/c", "/w/a"]);
        let shown = sidebar.arranged(REPO, &listed(&["/w/a", "/w/b", "/w/c", "/w/d"]));
        assert_eq!(paths(&shown), vec!["/w/c", "/w/a", "/w/b", "/w/d"]);
    }

    #[test]
    fn a_repository_nobody_arranged_shows_git_s_order() {
        let sidebar = SidebarSettings::default();
        let shown = sidebar.arranged(REPO, &listed(&["/w/b", "/w/a"]));
        assert_eq!(paths(&shown), vec!["/w/b", "/w/a"]);
    }

    #[test]
    fn a_vanished_worktree_leaves_no_gap_and_is_pruned() {
        let mut sidebar = with_order(&["/w/c", "/w/gone", "/w/a"]);
        sidebar.arrangements[0].hidden = strings(&["/w/gone"]);
        let now = listed(&["/w/a", "/w/c"]);

        assert_eq!(paths(&sidebar.arranged(REPO, &now)), vec!["/w/c", "/w/a"]);
        assert!(sidebar.prune(REPO, &now));
        assert_eq!(sidebar.arrangements[0].order, strings(&["/w/c", "/w/a"]));
        assert!(sidebar.arrangements[0].hidden.is_empty());
        assert!(!sidebar.prune(REPO, &now), "nothing left to drop");
    }

    #[test]
    fn moving_takes_the_place_of_the_row_dropped_on() {
        let mut sidebar = SidebarSettings::default();
        let now = listed(&["/w/a", "/w/b", "/w/c", "/w/d"]);

        assert!(sidebar.move_worktree(REPO, &now, "/w/a", "/w/c"));
        assert_eq!(paths(&sidebar.arranged(REPO, &now)), vec!["/w/b", "/w/c", "/w/a", "/w/d"]);

        assert!(sidebar.move_worktree(REPO, &now, "/w/d", "/w/b"));
        assert_eq!(paths(&sidebar.arranged(REPO, &now)), vec!["/w/d", "/w/b", "/w/c", "/w/a"]);

        assert!(!sidebar.move_worktree(REPO, &now, "/w/b", "/w/b"));
        assert!(!sidebar.move_worktree(REPO, &now, "/w/b", "/w/zzz"));
        assert!(!sidebar.move_worktree(REPO, &now, "/w/zzz", "/w/b"));
        assert_eq!(paths(&sidebar.arranged(REPO, &now)), vec!["/w/d", "/w/b", "/w/c", "/w/a"]);
    }

    #[test]
    fn move_up_down_and_top() {
        let mut sidebar = SidebarSettings::default();
        let now = listed(&["/w/a", "/w/b", "/w/c"]);

        assert!(sidebar.move_worktree_to(REPO, &now, "/w/c", ListMove::Top));
        assert_eq!(paths(&sidebar.arranged(REPO, &now)), vec!["/w/c", "/w/a", "/w/b"]);
        assert!(sidebar.move_worktree_to(REPO, &now, "/w/a", ListMove::Down));
        assert_eq!(paths(&sidebar.arranged(REPO, &now)), vec!["/w/c", "/w/b", "/w/a"]);
        assert!(sidebar.move_worktree_to(REPO, &now, "/w/b", ListMove::Up));
        assert_eq!(paths(&sidebar.arranged(REPO, &now)), vec!["/w/b", "/w/c", "/w/a"]);
        assert!(!sidebar.move_worktree_to(REPO, &now, "/w/b", ListMove::Up), "already first");
        assert!(!sidebar.move_worktree_to(REPO, &now, "/w/a", ListMove::Down), "already last");
        assert!(!sidebar.move_worktree_to(REPO, &now, "/w/zzz", ListMove::Top));
    }

    #[test]
    fn sorting_by_name_leaves_the_manual_order_alone() {
        let mut sidebar = with_order(&["/w/c", "/w/a", "/w/b"]);
        let now = listed(&["/w/Gamma", "/w/Alpha", "/w/beta"]);
        sidebar.arrangements[0].order = strings(&["/w/Gamma", "/w/Alpha", "/w/beta"]);

        sidebar.worktree_sort = ListSort::Name;
        assert_eq!(paths(&sidebar.arranged(REPO, &now)), vec!["/w/Alpha", "/w/beta", "/w/Gamma"]);
        assert_eq!(sidebar.arrangements[0].order, strings(&["/w/Gamma", "/w/Alpha", "/w/beta"]));

        sidebar.worktree_sort = ListSort::Manual;
        assert_eq!(paths(&sidebar.arranged(REPO, &now)), vec!["/w/Gamma", "/w/Alpha", "/w/beta"]);
    }

    #[test]
    fn pinning_shows_and_hiding_unpins() {
        let mut sidebar = SidebarSettings::default();

        assert!(sidebar.hide(REPO, "/w/a"));
        assert!(sidebar.is_hidden(REPO, "/w/a"));
        assert!(sidebar.pin(REPO, "/w/a"));
        assert!(sidebar.is_pinned("/w/a"));
        assert!(!sidebar.is_hidden(REPO, "/w/a"));

        assert!(sidebar.hide(REPO, "/w/a"));
        assert!(sidebar.is_hidden(REPO, "/w/a"));
        assert!(!sidebar.is_pinned("/w/a"));

        assert!(!sidebar.hide(REPO, "/w/a"), "already hidden and not pinned");
        assert!(sidebar.show(REPO, "/w/a"));
        assert!(!sidebar.show(REPO, "/w/a"));
    }

    #[test]
    fn pins_keep_their_own_order() {
        let mut sidebar = SidebarSettings::default();
        sidebar.pin("/r/a", "/w/x");
        sidebar.pin("/r/b", "/w/y");
        sidebar.pin("/r/a", "/w/z");
        let order = |sidebar: &SidebarSettings| -> Vec<String> {
            sidebar.pinned.iter().map(|pin| pin.path.clone()).collect()
        };
        assert_eq!(order(&sidebar), strings(&["/w/x", "/w/y", "/w/z"]));

        assert!(sidebar.move_pin("/w/z", "/w/x"));
        assert_eq!(order(&sidebar), strings(&["/w/z", "/w/x", "/w/y"]));

        assert!(sidebar.move_pin_to("/w/y", ListMove::Top));
        assert_eq!(order(&sidebar), strings(&["/w/y", "/w/z", "/w/x"]));
        assert!(!sidebar.move_pin_to("/w/y", ListMove::Top));
        assert!(sidebar.unpin("/w/z"));
        assert!(!sidebar.unpin("/w/z"));
    }

    #[test]
    fn forgetting_a_repository_drops_what_was_arranged_for_it() {
        let mut sidebar = SidebarSettings::default();
        let now = listed(&["/a/one", "/a/two"]);
        sidebar.move_worktree("/r/a", &now, "/a/one", "/a/two");
        sidebar.hide("/r/a", "/a/h1");
        sidebar.hide("/r/a", "/a/h2");
        sidebar.pin("/r/a", "/a/two");
        sidebar.pin("/r/b", "/b/one");

        assert_eq!(
            sidebar.arranged_summary("/r/a"),
            Some(Arranged { ordered: true, hidden: 2, pinned: 1, rows: 0, named: false })
        );
        assert!(sidebar.forget("/r/a"));
        assert_eq!(sidebar.arranged_summary("/r/a"), None);
        assert!(sidebar.is_pinned("/b/one"), "the other repository's pin stays");
        assert!(!sidebar.forget("/r/a"));
        assert_eq!(SidebarSettings::default().arranged_summary("/r/nothing"), None);
    }

    #[test]
    fn a_repository_has_his_name_or_its_folders() {
        let mut sidebar = SidebarSettings::default();
        assert_eq!(sidebar.name_of(r"D:\Repos\amp\rea"), "rea");
        assert_eq!(sidebar.chosen_name(r"D:\Repos\amp\rea"), None);

        assert!(sidebar.name_repository(r"D:\Repos\amp\rea", "  amp-rea "));
        assert_eq!(sidebar.name_of(r"D:\Repos\amp\rea"), "amp-rea");
        assert_eq!(sidebar.name_of(r"d:\repos\amp\rea\"), "amp-rea", "the folder, whatever its spelling");
        assert_eq!(sidebar.name_of(r"D:\Repos\other\rea"), "rea", "another folder of the same name keeps its own");
        assert!(!sidebar.name_repository(r"D:\Repos\amp\rea", "amp-rea"), "nothing changed");

        assert!(sidebar.name_repository(r"D:\Repos\amp\rea\", "REA"));
        assert_eq!(sidebar.names.len(), 1, "one name per repository");
        assert_eq!(sidebar.name_of(r"D:\Repos\amp\rea"), "REA");
    }

    #[test]
    fn a_blank_name_or_the_folders_own_goes_back_to_the_folder() {
        let mut sidebar = SidebarSettings::default();
        assert!(!sidebar.name_repository("/r/rea", "   "), "there was none to drop");
        assert!(!sidebar.name_repository("/r/rea", "rea"), "the folder's own name is not kept");
        assert!(sidebar.names.is_empty());

        assert!(sidebar.name_repository("/r/rea", "amp-rea"));
        assert!(sidebar.name_repository("/r/rea", ""));
        assert!(sidebar.names.is_empty());
        assert_eq!(sidebar.name_of("/r/rea"), "rea");

        assert!(sidebar.name_repository("/r/rea", "amp-rea"));
        assert!(sidebar.name_repository("/r/rea", "rea"));
        assert!(sidebar.names.is_empty());
    }

    #[test]
    fn a_name_is_cut_like_a_workspaces() {
        let mut sidebar = SidebarSettings::default();
        assert!(sidebar.name_repository("/r/rea", &"n".repeat(crate::MAX_SET_NAME + 5)));
        assert_eq!(sidebar.name_of("/r/rea").chars().count(), crate::MAX_SET_NAME);
    }

    #[test]
    fn forgetting_a_repository_says_its_name_goes_and_drops_it() {
        let mut sidebar = SidebarSettings::default();
        sidebar.name_repository("/r/a", "Alpha");
        sidebar.name_repository("/r/b", "Beta");
        assert_eq!(
            sidebar.arranged_summary("/r/a"),
            Some(Arranged { ordered: false, hidden: 0, pinned: 0, rows: 0, named: true })
        );
        assert!(sidebar.forget("/r/a"));
        assert_eq!(sidebar.name_of("/r/a"), "a");
        assert_eq!(sidebar.name_of("/r/b"), "Beta", "the other repository keeps its name");
        assert!(!sidebar.forget("/r/a"));
    }

    #[test]
    fn tidying_keeps_one_name_per_listed_repository() {
        let mut sidebar = SidebarSettings {
            names: vec![
                RepositoryName { repository: "/r/a".into(), name: "Alpha".into() },
                RepositoryName { repository: "/r/a/".into(), name: "Again".into() },
                RepositoryName { repository: "/r/gone".into(), name: "Gone".into() },
                RepositoryName { repository: "/r/b".into(), name: "  ".into() },
            ],
            ..SidebarSettings::default()
        };
        assert!(sidebar.tidy(&strings(&["/r/a", "/r/b"])));
        assert_eq!(sidebar.names, vec![RepositoryName { repository: "/r/a".into(), name: "Alpha".into() }]);
    }

    #[test]
    fn forgetting_a_repository_takes_its_rows_out_of_every_set() {
        use crate::{SetColour, SetIcon, WorkingSetItem};
        let mut sidebar = SidebarSettings::default();
        let first = sidebar.create_set("First", SetColour::Violet, SetIcon::Bolt).expect("first");
        let second = sidebar.create_set("Second", SetColour::Gold, SetIcon::Star).expect("second");
        for (set, repository, folder) in [
            (first, "/r/a", "/r/a"),
            (first, "/r/a", "/a/wt"),
            (first, "/r/b", "/r/b"),
            (second, "/r/a", "/r/a"),
            (second, "/r/b", "/b/wt"),
        ] {
            assert!(sidebar.add_to_set(set, WorkingSetItem::new(repository, folder)));
        }
        assert!(sidebar.note_last(first, "/a/wt"));
        assert!(sidebar.note_last(second, "/b/wt"));

        assert_eq!(
            sidebar.arranged_summary("/r/a"),
            Some(Arranged { ordered: false, hidden: 0, pinned: 0, rows: 3, named: false }),
            "a repository with only rows gives a summary"
        );
        assert!(sidebar.forget("/r/a"));

        assert_eq!(sidebar.arranged_summary("/r/a"), None);
        assert_eq!(sidebar.sets.len(), 2, "both sets stay");
        let rows = |id: u32| -> Vec<String> {
            sidebar.set(id).expect("set").items.iter().map(|item| item.folder().to_string()).collect()
        };
        assert_eq!(rows(first), strings(&["/r/b"]));
        assert_eq!(rows(second), strings(&["/b/wt"]));
        assert_eq!(sidebar.set(first).expect("set").last, None, "its last row went");
        assert_eq!(sidebar.set(second).expect("set").last.as_deref(), Some("/b/wt"));
        assert!(!sidebar.forget("/r/a"));
    }

    #[test]
    fn a_new_set_never_overflows_its_identifier() {
        use crate::{SetColour, SetIcon, WorkingSet};
        let mut sidebar = SidebarSettings {
            sets: vec![
                WorkingSet { id: u32::MAX, name: "Edge".into(), ..WorkingSet::default() },
                WorkingSet { id: 1, name: "One".into(), ..WorkingSet::default() },
            ],
            ..SidebarSettings::default()
        };
        let id = sidebar.create_set("New", SetColour::Violet, SetIcon::Bolt).expect("created");
        assert_eq!(id, 2, "no number above the highest: the lowest unused one");
    }

    #[test]
    fn a_hand_edited_set_is_tidied() {
        use crate::{SetColour, SetIcon, WorkingSet, WorkingSetItem};
        let item = |repository: &str, worktree: Option<&str>| WorkingSetItem {
            repository: repository.into(),
            worktree: worktree.map(Into::into),
            name: None,
        };
        let set = |id: u32, name: &str, last: Option<&str>, items: Vec<WorkingSetItem>| WorkingSet {
            id,
            name: name.into(),
            colour: SetColour::Violet,
            icon: SetIcon::Bolt,
            last: last.map(Into::into),
            grouped: false,
            folded: Vec::new(),
            folded_repositories: Vec::new(),
            items,
        };
        let listed = strings(&["/r/a", "/r/b"]);
        let mut sidebar = SidebarSettings {
            picked: Some(7),
            sets: vec![
                set(
                    1,
                    "First",
                    Some("/r/gone"),
                    vec![
                        item("/r/a", None),
                        item("/r/a/", None),
                        item("/r/unlisted", None),
                        item("/r/b", Some("/r/b/")),
                        item("/r/b", Some("/b/wt")),
                        item("/r/b", Some("/b/wt/")),
                    ],
                ),
                set(1, "Repeated", Some("/b/wt"), vec![item("/r/b", Some("/b/wt")), item("/r/a", None)]),
                set(u32::MAX, "Edge", None, vec![item("/r/a", None)]),
                set(u32::MAX, "Edge again", None, Vec::new()),
            ],
            ..SidebarSettings::default()
        };

        assert!(sidebar.tidy(&listed));

        let ids: Vec<u32> = sidebar.sets.iter().map(|set| set.id).collect();
        assert_eq!(ids, vec![1, 2, u32::MAX, 3], "a repeated identifier gets a new one, the later set");
        assert_eq!(sidebar.sets[1].name, "Repeated", "the later set is the one renumbered");
        assert_eq!(sidebar.sets[3].name, "Edge again");
        assert_eq!(sidebar.picked, None, "a picked set that is not there");

        let first = &sidebar.sets[0];
        let folders: Vec<&str> = first.items.iter().map(|row| row.folder()).collect();
        assert_eq!(folders, vec!["/r/a", "/r/b", "/b/wt"], "unlisted row and repeated folders gone");
        assert_eq!(first.items[1].worktree, None, "a worktree that is its own repository is the repository");
        assert_eq!(first.last, None, "a last that names nothing");
        assert_eq!(sidebar.sets[1].last.as_deref(), Some("/b/wt"), "a last that is there stays");
        assert_eq!(sidebar.sets[2].items.len(), 1, "the same folder in another set stays");

        assert!(!sidebar.tidy(&listed), "already tidy");
    }

    #[test]
    fn a_folder_spelt_two_ways_is_one_worktree() {
        let (first, second) = if cfg!(windows) {
            (r"D:\Repos\wt\x", "d:/repos/wt/x/")
        } else {
            ("/repos/wt/x", "/repos/wt/x/")
        };
        let repository = "/r/main";

        let mut pinned = SidebarSettings::default();
        assert!(pinned.pin(repository, first));
        assert!(!pinned.pin(repository, second));
        assert_eq!(pinned.pinned.len(), 1);
        assert!(pinned.is_pinned(second));
        assert!(pinned.unpin(second));
        assert!(pinned.pinned.is_empty());

        let mut hidden = SidebarSettings::default();
        assert!(hidden.hide(repository, first));
        assert!(!hidden.hide(repository, second));
        assert_eq!(hidden.arrangements[0].hidden.len(), 1);
        assert!(hidden.is_hidden(repository, second));

        let mut moved = SidebarSettings::default();
        let now = vec![wt(first, "x", false), wt("/repos/wt/y", "y", false)];
        assert!(moved.move_worktree(repository, &now, second, "/repos/wt/y"));
        assert_eq!(paths(&moved.arranged(repository, &now)), vec!["/repos/wt/y", first]);
        // The repository itself may be spelt two ways, too.
        assert!(moved.move_worktree_to("/r/main/", &now, first, ListMove::Top));
        assert_eq!(moved.arrangements.len(), 1);
    }

    #[test]
    fn a_hand_edited_sidebar_is_tidied() {
        let repository = "/r/main".to_string();
        let mut sidebar = SidebarSettings {
            pinned: vec![
                PinnedWorktree { repository: "/r/unlisted".into(), path: "/w/stray".into() },
                PinnedWorktree { repository: repository.clone(), path: "/w/a".into() },
                PinnedWorktree { repository: repository.clone(), path: "/w/a/".into() },
            ],
            arrangements: vec![
                WorktreeArrangement {
                    repository: repository.clone(),
                    order: strings(&["/w/a", "/w/a", "/w/b"]),
                    hidden: strings(&["/w/a"]),
                },
                WorktreeArrangement {
                    repository: "/r/main/".into(),
                    order: strings(&["/w/b", "/w/c"]),
                    hidden: strings(&["/w/c", "/w/c"]),
                },
                WorktreeArrangement {
                    repository: "/r/unlisted".into(),
                    order: strings(&["/w/z"]),
                    hidden: Vec::new(),
                },
            ],
            ..SidebarSettings::default()
        };

        assert!(sidebar.tidy(std::slice::from_ref(&repository)));
        assert_eq!(sidebar.arrangements.len(), 1);
        assert_eq!(sidebar.arrangements[0].order, strings(&["/w/a", "/w/b", "/w/c"]));
        assert_eq!(sidebar.arrangements[0].hidden, strings(&["/w/c"]));
        assert_eq!(sidebar.pinned.len(), 1);
        assert!(sidebar.is_pinned("/w/a"));
        assert!(!sidebar.is_hidden(&repository, "/w/a"), "the pin wins");
        assert!(!sidebar.is_pinned("/w/stray"));

        assert!(!sidebar.tidy(&[repository]), "already tidy");
    }

    #[test]
    fn folder_name_is_the_last_segment() {
        assert_eq!(folder_name(r"D:\Repos\wt\Alpha"), "Alpha");
        assert_eq!(folder_name("/r/wt/beta/"), "beta");
        assert_eq!(folder_name("solo"), "solo");
        assert_eq!(folder_name(""), "");
    }

    #[test]
    fn a_sidebar_round_trips_through_serde_and_an_empty_table_is_the_default() {
        let sidebar = SidebarSettings {
            worktree_sort: ListSort::Name,
            pinned: vec![PinnedWorktree { repository: "/r".into(), path: "/w".into() }],
            ..SidebarSettings::default()
        };
        let text = serde_json::to_string(&sidebar).expect("serialise");
        assert_eq!(serde_json::from_str::<SidebarSettings>(&text).expect("read back"), sidebar);
        assert_eq!(serde_json::from_str::<SidebarSettings>("{}").expect("empty"), SidebarSettings::default());
    }
}
