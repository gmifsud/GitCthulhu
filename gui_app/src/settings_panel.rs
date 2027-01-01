//! Settings: what it holds and how it is found.
//!
//! Every setting is described once, in [`SETTINGS`]. The page, the section list and the search
//! all read that list, and the view draws each entry's control by its [`SettingId`].

use iced::advanced::widget::operation::{Focusable, Operation, Outcome};
use iced::advanced::widget::Id;
use iced::{Rectangle, Size, Vector};

use core_domain::PanelPlace;

use crate::appearance::FontRole;
use crate::view::HEADER_HEIGHT;

/// The panel's size in a window with room for it.
pub(crate) const PANEL: Size = Size::new(720.0, 520.0);
/// Kept between the panel and the window's edges.
pub(crate) const MARGIN: f32 = 8.0;
/// Stands in for the window's size until iced first reports it.
const USUAL_WINDOW: Size = Size::new(1280.0, 800.0);

/// Settings as it is on screen. What it changes is in `AppSettings`.
#[derive(Debug, Default)]
pub(crate) struct SettingsPanel {
    pub open: bool,
    /// Where the user dragged it to; kept as it is when the window is too small for it.
    pub place: Option<PanelPlace>,
    /// Held by its title bar: how far from the panel's corner it was taken.
    pub drag: Option<Vector>,
    pub query: String,
    /// The section the list marks; kept while Settings is closed, so it reopens where it was.
    pub section: SettingsSection,
    /// The section last asked for, marked while the page is where it stopped for it.
    pub chosen: Option<SettingsSection>,
    /// The last press was on the panel: shortcuts that touch git wait until the app is pressed.
    pub has_keys: bool,
    /// The drop-down that is open.
    pub menu: Option<SettingId>,
    /// Moves on to shut the open drop-down: iced keeps whether one is open to itself, so it
    /// closes only when its widget starts afresh.
    pub menu_epoch: u64,
    /// A drop-down's list was just chosen from. Its press is still to be reported, and counts as
    /// on the panel wherever it was: the list may hang below.
    pub choice_press: bool,
    /// A size being typed, which may not be one that is allowed yet.
    pub size_draft: Option<(SettingId, String)>,
    /// The row of the Keyboard list that waits for its keys: the next key press is theirs.
    pub key_capture: Option<crate::actions::ActionId>,
    /// What a row of the Keyboard list says about the last keys pressed for it.
    pub key_note: Option<(crate::actions::ActionId, crate::keyboard_settings::KeyNote)>,
}

impl SettingsPanel {
    /// What a size's box shows: what is being typed in it, else the size in use.
    pub fn size_shown(&self, id: SettingId, size: u8) -> String {
        match &self.size_draft {
            Some((typed, text)) if *typed == id => text.clone(),
            _ => size.to_string(),
        }
    }

    pub fn shut_menu(&mut self) {
        if self.menu.take().is_some() {
            self.menu_epoch += 1;
        }
    }
}

/// Where the panel is drawn: where the user put it, or at the top right under the header, and
/// always wholly inside the window.
pub(crate) fn panel_rect(place: Option<PanelPlace>, window: Size) -> Rectangle {
    let window = if window.width <= 0.0 || window.height <= 0.0 { USUAL_WINDOW } else { window };
    let fit = |wanted: f32, room: f32| wanted.min(room - 2.0 * MARGIN).max(0.0);
    let (width, height) = (fit(PANEL.width, window.width), fit(PANEL.height, window.height));
    let (x, y) = match place {
        Some(place) => (f32::from(place.x), f32::from(place.y)),
        None => (window.width, HEADER_HEIGHT + MARGIN),
    };
    Rectangle {
        x: x.min(window.width - width - MARGIN).max(MARGIN),
        y: y.min(window.height - height - MARGIN).max(MARGIN),
        width,
        height,
    }
}

/// The panel's card.
pub(crate) const PANEL_ID: &str = "settings-panel";
/// The scrollable that holds the settings.
pub(crate) const PAGE_ID: &str = "settings-page";

/// Takes the keyboard from every field on one side of the panel's edge. A press on one layer
/// never reaches the layers under it, so a field there would keep its focus and go on taking what
/// is typed: only one side may have the keyboard.
pub(crate) struct Unfocus {
    /// The fields to empty: the panel's own, or all the others.
    panel: bool,
    /// The walk is inside the panel.
    inside: bool,
}

impl Unfocus {
    /// For a press on the panel.
    pub(crate) fn app() -> Self {
        Self { panel: false, inside: false }
    }

    /// For a press anywhere else.
    pub(crate) fn panel() -> Self {
        Self { panel: true, inside: false }
    }
}

impl<T> Operation<T> for Unfocus {
    fn focusable(&mut self, state: &mut dyn Focusable, _id: Option<&Id>) {
        if self.inside == self.panel && state.is_focused() {
            state.unfocus();
        }
    }

    fn container(&mut self, id: Option<&Id>, _bounds: Rectangle, children: &mut dyn FnMut(&mut dyn Operation<T>)) {
        let outside = self.inside;
        self.inside |= id == Some(&Id::new(PANEL_ID));
        children(self);
        self.inside = outside;
    }
}

/// Reads where each section's heading is in the page, from the page's top. iced lays a
/// scrollable's content out as if it were not scrolled, so the offset does not matter.
#[derive(Default)]
pub(crate) struct MeasureHeadings {
    page_top: f32,
    tops: Vec<(SettingsSection, f32)>,
}

impl Operation<Vec<(SettingsSection, f32)>> for MeasureHeadings {
    fn container(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        children: &mut dyn FnMut(&mut dyn Operation<Vec<(SettingsSection, f32)>>),
    ) {
        if id == Some(&Id::new(PAGE_ID)) {
            self.page_top = bounds.y;
        }
        if let Some(section) = SettingsSection::ALL.into_iter().find(|section| id == Some(&Id::new(section.anchor()))) {
            self.tops.push((section, bounds.y - self.page_top));
        }
        children(self);
    }

    fn finish(&self) -> Outcome<Vec<(SettingsSection, f32)>> {
        Outcome::Some(self.tops.clone())
    }
}

/// The sections of the page, top to bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SettingsSection {
    #[default]
    Appearance,
    Git,
    Repository,
    Changes,
    WorktreeTabs,
    Agents,
    Keyboard,
    About,
}

impl SettingsSection {
    pub(crate) const ALL: [SettingsSection; 8] = [
        SettingsSection::Appearance,
        SettingsSection::Git,
        SettingsSection::Repository,
        SettingsSection::Changes,
        SettingsSection::WorktreeTabs,
        SettingsSection::Agents,
        SettingsSection::Keyboard,
        SettingsSection::About,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            SettingsSection::Appearance => "Appearance",
            SettingsSection::Git => "Git",
            SettingsSection::Repository => "This repository",
            SettingsSection::Changes => "Changes",
            SettingsSection::WorktreeTabs => "Worktree tabs",
            SettingsSection::Agents => "Agents and models",
            SettingsSection::Keyboard => "Keyboard",
            SettingsSection::About => "About",
        }
    }

    /// The widget id of the section's heading, which the page is measured and scrolled by.
    pub(crate) fn anchor(self) -> &'static str {
        match self {
            SettingsSection::Appearance => "settings-appearance",
            SettingsSection::Git => "settings-git",
            SettingsSection::Repository => "settings-repository",
            SettingsSection::Changes => "settings-changes",
            SettingsSection::WorktreeTabs => "settings-worktree-tabs",
            SettingsSection::Agents => "settings-agents",
            SettingsSection::Keyboard => "settings-keyboard",
            SettingsSection::About => "settings-about",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingId {
    Theme,
    Accent,
    CodeTheme,
    UiFont,
    TextFont,
    CodeFont,
    GraphFont,
    TerminalFont,
    HeaderMark,
    TimeZone,
    Clock,
    GraphDates,
    TabWidth,
    StaticScrollBars,
    WrapCode,
    AddedLines,
    RemovedLines,
    ChangedText,
    IncomingCommits,
    OutgoingCommits,
    PullMode,
    MergeNoFf,
    FetchPrune,
    AutoFetch,
    ForcePush,
    BranchFromRemote,
    EditorCommand,
    Terminal,
    CloneFolder,
    GitProgram,
    StashOnSwitch,
    OwnName,
    OwnEmail,
    OwnSigning,
    OwnKey,
    OwnLineEndings,
    OwnPullMode,
    OwnPrune,
    ShowUnversioned,
    ChangeCheckboxes,
    SyncDock,
    LineEnds,
    SummaryGuide,
    KeepTab,
    KiloKey,
    KiloModel,
    /// The keys of every action: one entry that holds the whole list.
    Keys,
    /// Shown, not set.
    Version,
}

impl SettingId {
    /// The font this setting chooses, with its size.
    pub(crate) fn font_role(self) -> Option<FontRole> {
        match self {
            SettingId::UiFont => Some(FontRole::Ui),
            SettingId::TextFont => Some(FontRole::Text),
            SettingId::CodeFont => Some(FontRole::Code),
            SettingId::GraphFont => Some(FontRole::Graph),
            SettingId::TerminalFont => Some(FontRole::Terminal),
            _ => None,
        }
    }
}

/// One setting, in words. Its title reads "Group: Name", or the name alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Setting {
    pub id: SettingId,
    pub section: SettingsSection,
    pub group: Option<&'static str>,
    pub name: &'static str,
    pub about: &'static str,
}

const fn setting(
    id: SettingId,
    section: SettingsSection,
    group: Option<&'static str>,
    name: &'static str,
    about: &'static str,
) -> Setting {
    Setting { id, section, group, name, about }
}

/// Every setting, in the order the page shows them.
pub(crate) const SETTINGS: &[Setting] = &[
    setting(
        SettingId::Theme,
        SettingsSection::Appearance,
        None,
        "Theme",
        "The colours of the window, the terminal and the Diff window. As Windows is Dark or Light, \
         by what Windows has for apps.",
    ),
    setting(
        SettingId::Accent,
        SettingsSection::Appearance,
        None,
        "Accent colour",
        "What is current or chosen. Your own is six digits, such as 2A74D8, and is drawn a little \
         darker or lighter where the theme would make it hard to read.",
    ),
    setting(
        SettingId::CodeTheme,
        SettingsSection::Appearance,
        None,
        "Code theme",
        "The colours of code in the Diff pane and of the whole Diff window. A dark window is offered the \
         dark ones: VS Dark, Monokai, Dracula, Night Owl, Nord, GitHub Dark, Solarized Dark, Tomorrow \
         Night, Oceanic Next, One Dark Pro, Tokyo Night, Catppuccin Mocha, Gruvbox Dark, Ayu Dark, Cobalt2, \
         Synthwave '84, Monokai Pro and its Machine, Octagon, Ristretto and Spectrum, Ayu Mirage, \
         Catppuccin Frappé and Macchiato, Challenger Deep, Afterglow, Argonaut, Aurora, Batman, \
         Brogrammer, Campbell, Cobalt Neon and Melanchoolia. A light window is offered the light ones: VS \
         Light, GitHub Light, Solarized Light, One Light, Catppuccin Latte, Gruvbox Light, Ayu Light, Quiet \
         Light and one from the terminal. Each kind of window keeps its own choice. As the window keeps \
         the colours of the theme above.",
    ),
    setting(
        SettingId::UiFont,
        SettingsSection::Appearance,
        None,
        "UI font",
        "Menus, lists, buttons and messages. Any font installed on this computer. Sizes go from 6 to \
         18: drag one or type it.",
    ),
    setting(
        SettingId::TextFont,
        SettingsSection::Appearance,
        None,
        "Text font",
        "Hashes, paths and branch names. Any installed font, at its own size or the UI font's.",
    ),
    setting(
        SettingId::CodeFont,
        SettingsSection::Appearance,
        None,
        "Code font",
        "Diffs, in this window and in the Diff, Outgoing and merge windows. Any installed font; \
         only a monospaced one keeps columns in line. The size is one for all of them; zooming \
         (Ctrl and the wheel) changes only the file on show, on top of it.",
    ),
    setting(
        SettingId::GraphFont,
        SettingsSection::Appearance,
        None,
        "Graph font",
        "The commit graph's table: branch labels, descriptions, dates, authors and hashes. Any \
         installed font, at its own size.",
    ),
    setting(
        SettingId::TerminalFont,
        SettingsSection::Appearance,
        None,
        "Terminal font",
        "The terminal. Any installed font; a monospaced one, or its columns will not line up. It has \
         its own size too.",
    ),
    setting(
        SettingId::HeaderMark,
        SettingsSection::Appearance,
        None,
        "Header mark",
        "How the header draws the app's name.",
    ),
    setting(
        SettingId::TimeZone,
        SettingsSection::Appearance,
        Some("Dates"),
        "Time zone",
        "Which clock dates are read by. In this computer's time, each date has the summer or winter \
         time that was in force then.",
    ),
    setting(
        SettingId::Clock,
        SettingsSection::Appearance,
        Some("Dates"),
        "Clock",
        "How times of day are written.",
    ),
    setting(
        SettingId::SyncDock,
        SettingsSection::Appearance,
        None,
        "Fetch, Pull, Push and Stash",
        "Where the sync buttons are: in the header, on a dock that floats over the bottom of the \
         window with the terminal's switch, or hidden. The dock has a pin that puts them back in \
         the header. Drag it by the dots at its left; a double click on them puts it back at the \
         bottom.",
    ),
    setting(
        SettingId::GraphDates,
        SettingsSection::Appearance,
        Some("Dates"),
        "In the graph",
        "The graph's date column: the date and time, or how long ago, with the full date when you \
         point at it.",
    ),
    setting(
        SettingId::TabWidth,
        SettingsSection::Appearance,
        Some("Diffs"),
        "Tab width",
        "How far apart tab stops are in diffs, in Compare and in blame. The Diff window keeps 4.",
    ),
    setting(
        SettingId::StaticScrollBars,
        SettingsSection::Appearance,
        Some("Diffs"),
        "Scroll bars always on show",
        "Code keeps its scroll bars on show: the one under the Diff pane and Compare that moves long \
         lines sideways, and both in the Diff and Outgoing windows. When off, the pane has no bar \
         under it (Shift and the wheel still scroll sideways) and the windows' bars hide until the \
         pointer is near.",
    ),
    setting(
        SettingId::WrapCode,
        SettingsSection::Appearance,
        Some("Diffs"),
        "Wrap long lines of code",
        "A line too long for its column goes on below instead of off the edge: in the Diff pane, \
         in Compare, and in the separate Diff, Outgoing and merge windows. The Wrap toggle in \
         those windows flips this same choice.",
    ),
    setting(
        SettingId::AddedLines,
        SettingsSection::Appearance,
        Some("Diffs"),
        "Added lines",
        "The colour behind an added line, and how strong it is over the background: in the \
         Diff pane and in the Diff and Outgoing windows. Your own colour is six digits, such as \
         2EA043; left empty it is the theme's green. What is written on the line is drawn a little \
         lighter or darker where the colour would make it hard to read.",
    ),
    setting(
        SettingId::RemovedLines,
        SettingsSection::Appearance,
        Some("Diffs"),
        "Removed lines",
        "As Added lines, for a removed line and the theme's red, such as F85149.",
    ),
    setting(
        SettingId::ChangedText,
        SettingsSection::Appearance,
        Some("Diffs"),
        "Line under changed text",
        "The underline of what changed within a line: how thick it is, whether it is solid, \
         dashed or dotted, and how strong it is (Off is no underline). In the Diff pane, in \
         Compare, and in the Diff and Outgoing windows. Its colour is the change's own, red for \
         what went and green for what came, and is not chosen here.",
    ),
    setting(
        SettingId::IncomingCommits,
        SettingsSection::Appearance,
        Some("Incoming and outgoing"),
        "Incoming commits",
        "The colour of what was fetched and is not in your branch yet: the down arrows and their \
         counts, the graph's marks, and the colour behind such a commit's row or card in the \
         graph, with how strong that is (0 is none). Your own colour is six digits, such as \
         1E90FF; left empty it is the theme's blue. A colour too faint to read is drawn a little \
         lighter or darker.",
    ),
    setting(
        SettingId::OutgoingCommits,
        SettingsSection::Appearance,
        Some("Incoming and outgoing"),
        "Outgoing commits",
        "As Incoming commits, for what is on no remote yet, the up arrows and the theme's \
         violet, such as A371F7.",
    ),
    setting(
        SettingId::PullMode,
        SettingsSection::Git,
        Some("Pull"),
        "Mode",
        "Fast-forward only never starts a merge or a rebase: a diverged branch is refused. \
         Merge records a merge commit when the branch has diverged. Rebase replays your \
         commits onto the upstream. A conflict stops either one for you to resolve.",
    ),
    setting(
        SettingId::MergeNoFf,
        SettingsSection::Git,
        Some("Merge"),
        "Always create a merge commit",
        "The Merge dialog starts with --no-ff ticked. Each merge can still change it.",
    ),
    setting(
        SettingId::FetchPrune,
        SettingsSection::Git,
        Some("Fetch"),
        "Prune",
        "Remove remote branches deleted on the remote (--prune).",
    ),
    setting(
        SettingId::AutoFetch,
        SettingsSection::Git,
        Some("Fetch"),
        "Automatically",
        "Fetches the tab in front while nothing else is running and no dialog is open. It never \
         covers the window, and Activity lists it only when it brought something or failed.",
    ),
    setting(
        SettingId::ForcePush,
        SettingsSection::Git,
        Some("Push"),
        "Force push after an amend or rebase",
        "Force push with lease without asking. Only when Push already offers Force push: the \
         branch diverged because you rewrote it here. The lease still refuses if the remote moved \
         since your last fetch. A branch that is behind someone else's commits still has to pull \
         first.",
    ),
    setting(
        SettingId::BranchFromRemote,
        SettingsSection::Git,
        Some("New branch"),
        "Take the remote branch's name and follow it",
        "A new branch from origin/feature starts out named feature, with origin/feature as its \
         upstream. Under another name it has no upstream until you publish it. When off, the name \
         starts empty and no upstream is set.",
    ),
    setting(
        SettingId::StashOnSwitch,
        SettingsSection::Git,
        Some("Switch branch"),
        "Stash uncommitted changes without asking",
        "They wait in Stashes until you pop them. When off, you are asked each time whether to \
         bring them along or stash them.",
    ),
    setting(
        SettingId::GitProgram,
        SettingsSection::Git,
        None,
        "Git program",
        "The git that runs every command here. The terminal keeps the one on its PATH, and a Diff \
         window that is open changes over when it is next started.",
    ),
    setting(
        SettingId::EditorCommand,
        SettingsSection::Git,
        None,
        "Editor command",
        "What the Diff window's Jump to Source (F4) runs: {file} is the file's full path, \
         {line} its line. Put a program's path in double quotes when it has spaces. Empty opens \
         plain text and source in their default program, without the line; other files need a command here.",
    ),
    setting(
        SettingId::Terminal,
        SettingsSection::Git,
        None,
        "Terminal",
        "The program the terminal starts, with its arguments. Put its path in double quotes when it \
         has spaces. Empty finds PowerShell by itself. A terminal that is open keeps its program: \
         type exit in it to start the new one.",
    ),
    setting(
        SettingId::CloneFolder,
        SettingsSection::Git,
        None,
        "Clone folder",
        "The folder the Clone window starts with. Empty starts it where the last clone went.",
    ),
    setting(SettingId::OwnName, SettingsSection::Repository, Some("Commits"), "Your name", "Who commits here are by. Empty is as everywhere."),
    setting(SettingId::OwnEmail, SettingsSection::Repository, Some("Commits"), "Your email", "The address in commits here. Empty is as everywhere."),
    setting(
        SettingId::OwnSigning,
        SettingsSection::Repository,
        Some("Commits"),
        "Sign",
        "Sign commits made here. Git needs a key for it, and may ask for its password in a window of its own.",
    ),
    setting(
        SettingId::OwnKey,
        SettingsSection::Repository,
        Some("Commits"),
        "Signing key",
        "The key's id, or its file when git signs with SSH. Empty is as everywhere.",
    ),
    setting(
        SettingId::OwnLineEndings,
        SettingsSection::Repository,
        None,
        "Line endings",
        "What git does with CRLF and LF (core.autocrlf). Files that are there are not touched, so \
         some may be listed as changed until they are checked out again.",
    ),
    setting(
        SettingId::OwnPullMode,
        SettingsSection::Repository,
        None,
        "Pull here",
        "What Pull does in this repository when the branch is behind. Kept by GitCthulhu.",
    ),
    setting(
        SettingId::OwnPrune,
        SettingsSection::Repository,
        None,
        "Prune here",
        "Whether Fetch drops remote branches that were deleted on the server. Kept by GitCthulhu.",
    ),
    setting(
        SettingId::ShowUnversioned,
        SettingsSection::Changes,
        None,
        "Show unversioned files",
        "When off, the changes list leaves Unversioned Files out and says how many it hid. \
         Select all, Shift-click and the arrow keys skip them. The Hide and Show links in the \
         list switch the same setting.",
    ),
    setting(
        SettingId::ChangeCheckboxes,
        SettingsSection::Changes,
        None,
        "Checkboxes in the changes list",
        "When off, files and folders have no box to tick. A click picks a file, Ctrl-click adds \
         or drops one and Shift-click takes a run, and the toolbar and the right-click menu \
         stage what is picked.",
    ),
    setting(
        SettingId::LineEnds,
        SettingsSection::Changes,
        Some("Diffs"),
        "Ignore line ends",
        "Leave out lines whose line end alone changed (CRLF or LF). Such a diff has no buttons to \
         stage, unstage or discard a part of it; whole files still can be. The Diff window shows \
         them all.",
    ),
    setting(
        SettingId::SummaryGuide,
        SettingsSection::Changes,
        Some("Commit"),
        "Summary length",
        "Counts the characters of a commit's summary as you type, and colours the count once it is \
         over this. It never stops a commit.",
    ),
    setting(
        SettingId::KeepTab,
        SettingsSection::WorktreeTabs,
        None,
        "Keep when leaving a tab",
        "What a tab remembers when you switch to another: everything, the message and marks, or \
         only its path.",
    ),
    setting(
        SettingId::KiloKey,
        SettingsSection::Agents,
        Some("Kilo"),
        "API key",
        "From kilo.ai → API keys. Used by Suggest commit message. Kept in the system's credential \
         store (Credential Manager on Windows), or in the settings file when that does not work.",
    ),
    setting(
        SettingId::KiloModel,
        SettingsSection::Agents,
        Some("Kilo"),
        "Model",
        "The model that writes commit messages.",
    ),
    setting(
        SettingId::Keys,
        SettingsSection::Keyboard,
        None,
        "Keys",
        "The keys that run each action. Click an action's keys, then press the new ones; Esc cancels. \
         Keys that code and text use themselves cannot be given to an action, so a key pressed in a \
         diff is never taken from it.",
    ),
    setting(
        SettingId::Version,
        SettingsSection::About,
        Some("GitCthulhu"),
        "Version",
        "The version that is running, and the commit it was built on. Changes that were not \
         committed then are not shown.",
    ),
];

/// The settings a search leaves, in order: every word typed must appear, in any letter case, in
/// the setting's section, group, name or description.
pub(crate) fn found(query: &str) -> impl Iterator<Item = &'static Setting> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let keys = keys_found(query);
    SETTINGS.iter().filter(move |setting| {
        // The title as the page shows it, so that typing what is read finds it.
        let title = setting.group.map_or_else(|| setting.name.to_string(), |group| format!("{group}: {}", setting.name));
        let texts = [setting.section.label(), &title, setting.about].map(str::to_lowercase);
        let in_words = words.iter().all(|word| texts.iter().any(|text| text.contains(word.as_str())));
        // The Keyboard list is one setting with a row for each action: an action's name finds it.
        in_words || (setting.id == SettingId::Keys && keys)
    })
}

/// True when what is typed names an action or its default keys.
fn keys_found(query: &str) -> bool {
    let defaults = crate::actions::KeyMap::new(&std::collections::BTreeMap::new());
    let found = crate::keyboard_settings::rows(query, &defaults).next().is_some();
    found
}

/// The section the list marks, for a page scrolled to `offset` out of `reach`. `tops` are the
/// headings' offsets in the page. A section just `chosen` stays marked where the page stopped for
/// it, though a short page end kept its heading from reaching the top.
pub(crate) fn section_in_front(
    tops: &[(SettingsSection, f32)],
    offset: f32,
    reach: f32,
    chosen: Option<SettingsSection>,
) -> Option<SettingsSection> {
    /// Scroll offsets are floats: a heading this near the top is at it.
    const NEAR: f32 = 1.0;

    let stopped_for = tops
        .iter()
        .find(|(section, top)| Some(*section) == chosen && (top.min(reach) - offset).abs() <= NEAR);
    let at_the_end = || (reach > 0.0 && offset >= reach - NEAR).then(|| tops.last()).flatten();
    let last_above = || tops.iter().rev().find(|(_, top)| *top <= offset + NEAR);
    stopped_for.or_else(at_the_end).or_else(last_above).or_else(|| tops.first()).map(|(section, _)| *section)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(query: &str) -> Vec<SettingId> {
        found(query).map(|setting| setting.id).collect()
    }

    #[test]
    fn the_first_place_is_the_top_right() {
        let rect = panel_rect(None, Size::new(1282.0, 832.0));
        assert_eq!((rect.x, rect.width, rect.height), (1282.0 - 720.0 - 8.0, 720.0, 520.0));
        assert_eq!(rect.y, HEADER_HEIGHT + 8.0);
    }

    #[test]
    fn an_absurd_place_is_drawn_in_view() {
        for window in [Size::new(1282.0, 832.0), Size::new(600.0, 400.0), Size::new(0.0, 0.0)] {
            let rect = panel_rect(Some(PanelPlace { x: 65535, y: 65535 }), window);
            let window = if window.width == 0.0 { Size::new(1280.0, 800.0) } else { window };
            assert!(rect.x >= 8.0 && rect.x + rect.width <= window.width - 8.0, "{rect:?} in {window:?}");
            assert!(rect.y >= 8.0 && rect.y + rect.height <= window.height - 8.0, "{rect:?} in {window:?}");
        }
    }

    #[test]
    fn a_window_smaller_than_the_margins_still_has_a_panel() {
        let rect = panel_rect(None, Size::new(10.0, 10.0));
        assert!(rect.width >= 0.0 && rect.height >= 0.0 && rect.x >= 0.0 && rect.y >= 0.0, "{rect:?}");
    }

    #[test]
    fn every_setting_is_listed_once_and_grouped_by_section() {
        for (index, setting) in SETTINGS.iter().enumerate() {
            assert!(SETTINGS[..index].iter().all(|earlier| earlier.id != setting.id), "{:?} twice", setting.id);
        }
        let mut sections: Vec<SettingsSection> = SETTINGS.iter().map(|setting| setting.section).collect();
        sections.dedup();
        assert_eq!(sections, SettingsSection::ALL);
    }

    #[test]
    fn search_looks_everywhere_for_every_word() {
        assert_eq!(ids("pull mode"), [SettingId::PullMode]);
        assert_eq!(ids("PRUNE"), [SettingId::FetchPrune, SettingId::OwnPrune]);
        assert_eq!(ids("agents"), [SettingId::KiloKey, SettingId::KiloModel], "by section");
        assert_eq!(ids("lease"), [SettingId::ForcePush], "by description");
        assert_eq!(ids("editor"), [SettingId::EditorCommand]);
        assert_eq!(ids("gitcthulhu version"), [SettingId::Version]);
        assert_eq!(ids("font prune"), []);
        assert_eq!(ids("code font"), [SettingId::CodeFont]);
        assert_eq!(ids("graph font"), [SettingId::GraphFont]);
        assert_eq!(ids("code theme"), [SettingId::CodeTheme]);
        assert_eq!(ids("monokai"), [SettingId::CodeTheme], "by a theme's name");
        assert_eq!(ids("checkboxes"), [SettingId::ChangeCheckboxes]);
        assert_eq!(ids("dock"), [SettingId::SyncDock]);
    }

    #[test]
    fn spaces_do_not_count() {
        assert_eq!(ids("   ").len(), SETTINGS.len());
        assert_eq!(ids("  pull   mode "), [SettingId::PullMode]);
    }

    #[test]
    fn a_title_is_found_as_it_reads() {
        assert_eq!(ids("pull: mode"), [SettingId::PullMode]);
        assert_eq!(ids("diffs: wrap"), [SettingId::WrapCode]);
        assert_eq!(ids("removed lines"), [SettingId::RemovedLines]);
        assert_eq!(ids("diffs: added"), [SettingId::AddedLines, SettingId::RemovedLines], "the second is told by the first");
        assert_eq!(ids("underline"), [SettingId::ChangedText]);
        assert_eq!(ids("dotted"), [SettingId::ChangedText]);
        assert_eq!(ids("theme's violet"), [SettingId::OutgoingCommits]);
        assert_eq!(ids("incoming and outgoing:"), [SettingId::IncomingCommits, SettingId::OutgoingCommits]);
    }

    #[test]
    fn the_highlight_follows_the_page() {
        use SettingsSection::*;
        let tops = [(Appearance, 0.0), (Git, 300.0), (Changes, 900.0), (WorktreeTabs, 1000.0), (Agents, 1100.0)];
        let front = |offset, chosen| section_in_front(&tops, offset, 800.0, chosen);
        assert_eq!(front(0.0, None), Some(Appearance));
        assert_eq!(front(298.0, None), Some(Appearance));
        assert_eq!(front(299.0, None), Some(Git), "within a pixel of the top");
        assert_eq!(front(500.0, None), Some(Git));
        assert_eq!(front(800.0, None), Some(Agents), "the end of the page");
        assert_eq!(front(800.0, Some(Changes)), Some(Changes), "as near the top as it can get");
        assert_eq!(front(600.0, Some(Changes)), Some(Git), "scrolled away by hand");
        assert_eq!(section_in_front(&tops, 0.0, 0.0, None), Some(Appearance), "a page that fits");
        assert_eq!(section_in_front(&[], 0.0, 0.0, None), None);
    }
}

/// The operations over real widgets. iced's null renderer, `()`, is only built with debug
/// assertions.
#[cfg(all(test, debug_assertions))]
mod operation_tests {
    use iced::advanced::widget::operation::scrollable as scrolling;
    use iced::advanced::widget::Tree;
    use iced::advanced::{layout, Layout};
    use iced::widget::{column, container, scrollable, text_input, Space};
    use iced::{Element, Length, Size, Theme};

    use super::*;

    type Null<'a> = Element<'a, (), Theme, ()>;

    /// Run `operations` over `view` in turn, on one widget tree.
    fn operate(view: Null<'_>, operations: &mut [&mut dyn Operation]) {
        let mut tree = Tree::new(&view);
        let node = view.as_widget().layout(&mut tree, &(), &layout::Limits::new(Size::ZERO, Size::new(400.0, 300.0)));
        for operation in operations {
            view.as_widget().operate(&mut tree, Layout::new(&node), &(), *operation);
        }
    }

    /// Focuses every field it meets, as two layers of fields can come to be.
    struct FocusAll;

    impl Operation for FocusAll {
        fn focusable(&mut self, state: &mut dyn Focusable, _id: Option<&Id>) {
            state.focus();
        }

        fn container(&mut self, _id: Option<&Id>, _bounds: Rectangle, children: &mut dyn FnMut(&mut dyn Operation)) {
            children(self);
        }
    }

    #[derive(Default)]
    struct Focused(Vec<bool>);

    impl Operation for Focused {
        fn focusable(&mut self, state: &mut dyn Focusable, _id: Option<&Id>) {
            self.0.push(state.is_focused());
        }

        fn container(&mut self, _id: Option<&Id>, _bounds: Rectangle, children: &mut dyn FnMut(&mut dyn Operation)) {
            children(self);
        }
    }

    #[test]
    fn unfocus_spares_the_panel() {
        let view: Null<'_> = column![
            text_input("Summary", ""),
            container(text_input("Search settings", "")).id(container::Id::new(PANEL_ID)),
            container(text_input("Filter", "")),
        ]
        .into();
        let mut focused = Focused::default();
        operate(view, &mut [&mut FocusAll, &mut Unfocus::app(), &mut focused]);
        assert_eq!(focused.0, [false, true, false]);
    }

    #[test]
    fn unfocus_empties_the_panel_alone() {
        let panel = container(column![container(text_input("Search settings", "")), text_input("Key", "")]);
        let view: Null<'_> =
            column![text_input("Summary", ""), panel.id(container::Id::new(PANEL_ID)), text_input("Filter", "")].into();
        let mut focused = Focused::default();
        operate(view, &mut [&mut FocusAll, &mut Unfocus::panel(), &mut focused]);
        assert_eq!(focused.0, [true, false, false, true]);
    }

    /// Hands a measuring operation the widgets that an untyped walk meets.
    struct Through<'a>(&'a mut MeasureHeadings);

    impl Operation for Through<'_> {
        fn container(&mut self, id: Option<&Id>, bounds: Rectangle, children: &mut dyn FnMut(&mut dyn Operation)) {
            let Through(inner) = self;
            inner.container(id, bounds, &mut |_| {});
            children(self);
        }
    }

    #[test]
    fn headings_are_measured_unscrolled() {
        let heading = |section: SettingsSection| {
            container(Space::new(Length::Fill, Length::Fixed(20.0))).id(container::Id::new(section.anchor()))
        };
        for offset in [0.0, 250.0] {
            let page = scrollable(column![
                heading(SettingsSection::Appearance),
                Space::new(Length::Fill, Length::Fixed(480.0)),
                heading(SettingsSection::Git),
                Space::new(Length::Fill, Length::Fixed(900.0)),
            ])
            .id(scrollable::Id::new(PAGE_ID));
            let view: Null<'_> = column![Space::new(Length::Fill, Length::Fixed(40.0)), page].into();
            let mut scroll = scrolling::scroll_to::<()>(Id::new(PAGE_ID), scrolling::AbsoluteOffset { x: 0.0, y: offset });
            let mut headings = MeasureHeadings::default();
            operate(view, &mut [&mut scroll, &mut Through(&mut headings)]);
            assert_eq!(headings.tops, [(SettingsSection::Appearance, 0.0), (SettingsSection::Git, 500.0)]);
        }
    }
}
