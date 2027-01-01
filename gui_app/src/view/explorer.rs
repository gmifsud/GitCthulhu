//! Left branch tree, after the JetBrains Git log: one filter box, one scroll, groups for
//! HEAD, Local, Remote, Worktrees, Stashes and Tags, branch names folded into folders at
//! each `/`. A click filters the log to a branch; a double-click checks a local branch out;
//! everything else is on the right-click menu of each row.

use std::collections::HashMap;

use crate::app::{GitApp, Message};
use crate::context_menu::ContextTarget;
use crate::ref_tree::{ref_rows, RefRow};
use crate::selection::Selection;
use crate::ref_admin::RefMessage;
use crate::session::{same_path, ExplorerSection};
use crate::sidebar::{landing_side, Landing, ListClick, ListDrag, ListId, WorktreeRow};
use crate::theme::DesignTokens;
use crate::worktree_ink::WorktreeInks;
use core_domain::Branch;
use iced::widget::button::Status;
use iced::widget::scrollable::{Direction, Scrollbar};
use iced::widget::text::Wrapping;
use iced::widget::{button, column, container, mouse_area, row, scrollable, text, text_input, Space};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding, Shadow};

use super::chrome::{field_style, glyph, icon_button, one_line, Reading};
use super::hover_row::hover_row;
use super::repositories::drag_pointer;
use crate::icons::Icon;

/// Text-input id of the branch-tree filter.
pub(crate) const REF_FILTER_ID: &str = "ref-filter";
/// From one level's chevron to the next one's. Small, because the guide lines show the levels.
const STEP: f32 = 10.0;
/// The slot a chevron sits in, empty on a row that does not fold, so the marks line up.
const CHEVRON_SLOT: f32 = 10.0;
/// Between a row's chevron slot, its mark and its content.
const PART_GAP: f32 = 4.0;
const ROW_PAD_X: f32 = 6.0;
/// Over and under a worktree row's text.
const WORKTREE_PAD_Y: f32 = 2.0;
/// The room a worktree row keeps before its name for the "has a tab" dot.
const DOT_SLOT: f32 = 8.0;
const DETACHED: &str = "(detached)";
const FILTER_PLACEHOLDER: &str = "Branch or tag";

pub(super) fn explorer_pane<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let session = app.session();
    let collapsed = session.explorer_collapsed;
    let filter = app.ref_filter.trim();
    let branches = &session.state.branches;
    let head = branches.iter().find(|branch| branch.is_head && !branch.is_remote);
    let locals: Vec<&Branch> = branches.iter().filter(|branch| !branch.is_remote).collect();
    let remotes: Vec<&Branch> = branches.iter().filter(|branch| branch.is_remote).collect();
    // Each leaf row looks its branch up once here; a scan of every branch per row made the
    // tree quadratic in the number of branches.
    let by_name: BranchesByName = branches
        .iter()
        .map(|branch| ((branch.is_remote, branch.name.as_str()), branch))
        .collect();
    // The worktree colours were worked out once for this message, in the model.
    let inks = &app.sidebar.inks;
    let selected = session.selection.as_ref();

    let mut tree = column![].spacing(0).width(Length::Fill);

    // HEAD (current branch): a click shows only what HEAD reaches.
    let head_label = head.map_or_else(|| DETACHED.to_string(), |branch| branch.name.clone());
    tree = tree.push(tree_row(
        0,
        None,
        Some(glyph(Icon::Branch, reading.size, tokens.accent_primary, &reading)),
        row![
            label_text("HEAD", tokens.text_primary, reading),
            label_text(&format!("({head_label})"), tokens.text_muted, reading),
        ]
        .spacing(6)
        .into(),
        session.focus_current_branch,
        Message::ToggleFocusCurrentBranch,
        None,
        tokens,
        reading,
    ));

    // Local
    tree = tree.push(group_header("Local", locals.len(), ExplorerSection::Local, collapsed.local, None, tokens, reading));
    if !collapsed.local {
        let rows = ref_rows("local", locals.iter().map(|branch| branch.name.as_str()), filter, |key| session.ref_folder_open(key));
        for row_data in rows {
            tree = tree.push(branch_tree_row(app, &row_data, false, &by_name, inks, selected, tokens, reading));
        }
        if locals.is_empty() {
            tree = tree.push(hint_row("No local branches", tokens, reading));
        }
    }

    // Remote: one folder per remote, then the branch's own folders (closed by default).
    let add_remote = icon_button(
        Icon::Add,
        "Add remote…",
        "remote-new",
        app.tip_ready("remote-new"),
        Message::Refs(RefMessage::AskAddRemote),
        !session.state.loading,
        false,
        tokens,
        reading,
    );
    tree = tree.push(group_header("Remote", remotes.len(), ExplorerSection::Remote, collapsed.remote, Some(add_remote), tokens, reading));
    if !collapsed.remote {
        let mut rows = ref_rows(REMOTE_SCOPE, remotes.iter().map(|branch| branch.name.as_str()), filter, |key| session.ref_folder_open(key));
        rows.extend(remotes_without_branches(&session.state.remotes, &remotes, filter));
        for row_data in rows {
            tree = tree.push(branch_tree_row(app, &row_data, true, &by_name, inks, selected, tokens, reading));
        }
        if remotes.is_empty() {
            tree = tree.push(hint_row("No remote branches", tokens, reading));
        }
    }

    // Worktrees
    let worktrees = &app.sidebar.shown;
    let new_worktree = icon_button(
        Icon::Add,
        "New worktree…",
        "worktree-new",
        app.tip_ready("worktree-new"),
        Message::AskCreateWorktree,
        !app.worktree_busy,
        false,
        tokens,
        reading,
    );
    // Hidden worktrees are not in the group; the header says how many are.
    let hidden = app.sidebar.hidden.len();
    let count = if hidden == 0 { worktrees.len().to_string() } else { format!("{} · {hidden} hidden", worktrees.len()) };
    tree = tree.push(group_header("Worktrees", count, ExplorerSection::Worktrees, collapsed.worktrees, Some(new_worktree), tokens, reading));
    if !collapsed.worktrees {
        let inspected = app.inspected_path();
        // A drag counts here only while the worktrees can reorder. Rows are handles only while
        // the filter is empty: a filtered list would drop the row where the user cannot see.
        let draggable = app.can_drag(ListId::Worktrees) && filter.is_empty();
        let drag = app.list_drag.as_ref().filter(|drag| drag.list == ListId::Worktrees && app.can_drag(ListId::Worktrees));
        // The landing line needs the whole order, and is worked out only while a drag is on.
        let order: Vec<&str> = if drag.is_some() {
            app.worktree_catalogue.iter().map(|entry| entry.path.as_str()).collect()
        } else {
            Vec::new()
        };
        let mut rows = column![].spacing(0).width(Length::Fill);
        for entry in worktrees.iter().filter(|entry| matches_filter(filter, &[&entry.path, &entry.branch])) {
            let landing = drag.and_then(|drag| landing_side(&order, drag, &entry.path));
            rows = rows.push(worktree_row(entry, inspected, drag, landing, draggable, tokens, reading));
        }
        // Leaving the group while dragging means "not here": letting go then drops nothing.
        tree = tree.push(if drag.is_some() {
            Element::from(mouse_area(rows).on_exit(Message::ListDragLeft).interaction(drag_pointer(drag)))
        } else {
            rows.into()
        });
        for worktree in &app.missing_worktrees {
            let branch = worktree.branch.as_deref().unwrap_or(DETACHED);
            if matches_filter(filter, &[&worktree.path, branch]) {
                let target = ContextTarget::MissingWorktree {
                    repository: app.repository_root().unwrap_or_default(),
                    worktree: worktree.clone(),
                };
                tree = tree.push(missing_row(worktree, target, tokens, reading));
            }
        }
        if worktrees.is_empty() {
            tree = tree.push(hint_row("No worktrees loaded", tokens, reading));
        }
    }

    // Stashes
    let stashes = &session.state.stashes;
    tree = tree.push(group_header("Stashes", stashes.len(), ExplorerSection::Stashes, collapsed.stashes, None, tokens, reading));
    if !collapsed.stashes {
        for stash in stashes.iter().filter(|stash| matches_filter(filter, &[&stash.message])) {
            let is_selected = matches!(selected, Some(Selection::Stash { commit_id, .. }) if *commit_id == stash.commit_id);
            tree = tree.push(tree_row(
                1,
                None,
                Some(glyph(Icon::Stash, reading.size, tokens.text_muted, &reading)),
                row![
                    label_text(&stash.message, tokens.text_secondary, reading),
                    label_text(&format!("stash@{{{}}}", stash.index), tokens.text_muted, reading),
                ]
                .spacing(6)
                .into(),
                is_selected,
                Message::Select(Selection::stash(stash)),
                Some(ContextTarget::Stash(stash.clone())),
                tokens,
                reading,
            ));
        }
        if stashes.is_empty() {
            tree = tree.push(hint_row("No stashes", tokens, reading));
        }
    }

    // Tags
    let tags = &session.state.tags;
    let head_commit = session.state.current_status.as_ref().and_then(|status| status.head_commit_id.clone());
    let can_tag = head_commit.is_some() && !session.state.loading;
    let new_tag = icon_button(
        Icon::Add,
        "New tag on HEAD…",
        "tag-new",
        app.tip_ready("tag-new"),
        Message::Refs(RefMessage::AskNewTag { commit_id: head_commit.unwrap_or_default() }),
        can_tag,
        false,
        tokens,
        reading,
    );
    tree = tree.push(group_header("Tags", tags.len(), ExplorerSection::Tags, collapsed.tags, Some(new_tag), tokens, reading));
    if !collapsed.tags {
        for tag in tags.iter().filter(|tag| matches_filter(filter, &[&tag.name])) {
            let is_selected = matches!(selected, Some(Selection::Tag { name, .. }) if *name == tag.name);
            tree = tree.push(tree_row(
                1,
                None,
                Some(glyph(Icon::Tag, reading.size, tokens.added, &reading)),
                label_text(&tag.name, tokens.text_secondary, reading),
                is_selected,
                Message::Select(Selection::Tag {
                    name: tag.name.clone(),
                    commit_id: tag.commit_id.clone(),
                }),
                Some(ContextTarget::Tag {
                    name: tag.name.clone(),
                    commit_id: tag.commit_id.clone(),
                }),
                tokens,
                reading,
            ));
        }
        if tags.is_empty() {
            tree = tree.push(hint_row("No tags", tokens, reading));
        }
    }

    let filter_box = container(
        text_input(FILTER_PLACEHOLDER, &app.ref_filter)
            .id(REF_FILTER_ID)
            .on_input(Message::RefFilterChanged)
            .font(reading.font)
            .size(reading.size)
            .padding([4, 8])
            .style(field_style(tokens)),
    )
    .padding([4, 6]);

    column![
        filter_box,
        scrollable(tree.padding(Padding { top: 0.0, right: 8.0, bottom: 8.0, left: 0.0 }))
            .direction(Direction::Vertical(Scrollbar::new().width(6).scroller_width(6)))
            .height(Length::Fill),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// What the keys of the Remote section's folders start with.
const REMOTE_SCOPE: &str = "remote";

/// The remote whose heading the folder `key` is. A remote's name may hold a slash.
fn remote_of_folder<'r>(key: &str, remotes: &'r [String]) -> Option<&'r str> {
    let name = key.strip_prefix(REMOTE_SCOPE)?.strip_prefix('/')?;
    remotes.iter().map(String::as_str).find(|remote| *remote == name)
}

/// A heading for each remote that no branch puts one there for, so that it can be changed too.
fn remotes_without_branches(remotes: &[String], branches: &[&Branch], filter: &str) -> Vec<RefRow> {
    let has_branch = |remote: &str| {
        branches.iter().any(|branch| branch.name.strip_prefix(remote).is_some_and(|rest| rest.starts_with('/')))
    };
    remotes
        .iter()
        .filter(|remote| !has_branch(remote) && matches_filter(filter, &[remote]))
        .map(|remote| RefRow::Folder { key: format!("{REMOTE_SCOPE}/{remote}"), label: remote.clone(), depth: 0, open: false, leaves: 0 })
        .collect()
}

/// Where the chevrons of `level` are centred, and so where the guide line of what they fold is. A
/// section's header is level 0.
fn level_x(level: usize, reading: Reading) -> f32 {
    (ROW_PAD_X + reading.size / 2.0 + level as f32 * STEP).round()
}

/// The left padding of a row at `depth`: its chevron slot is centred on that level.
fn row_left(depth: usize, reading: Reading) -> f32 {
    level_x(depth, reading) - CHEVRON_SLOT / 2.0
}

/// The guide lines a row at `depth` carries on: one for each level it is inside.
fn guides(depth: usize, reading: Reading) -> Vec<f32> {
    (0..depth).map(|level| level_x(level, reading)).collect()
}

/// Every whitespace-separated term appears (case-insensitive) in one of `fields`.
fn matches_filter(filter: &str, fields: &[&str]) -> bool {
    // Paths are shown with one separator and kept with either: both are taken.
    let plain = |text: &str| text.to_lowercase().replace('\\', "/");
    let haystack = plain(&fields.join("\n"));
    filter.split_whitespace().all(|term| haystack.contains(&plain(term)))
}

fn group_header<'a>(
    title: &'static str,
    count: impl std::fmt::Display,
    section: ExplorerSection,
    collapsed: bool,
    trailing: Option<Element<'a, Message>>,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let toggle = button(
        row![
            glyph(Icon::fold(!collapsed), reading.size, tokens.text_muted, &reading),
            label_text(title, tokens.text_primary, reading),
            label_text(&count.to_string(), tokens.text_muted, reading),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([3.0, ROW_PAD_X])
    .width(Length::Fill)
    .on_press(Message::ToggleExplorerSection(section))
    .style(move |_theme, status| super::chrome::section_header_style(tokens, status));
    let mut header = row![toggle].align_y(Alignment::Center);
    if let Some(trailing) = trailing {
        header = header.push(trailing);
    }
    let band = container(header).style(move |_theme| super::chrome::section_header_band_style(tokens));
    container(band).padding(Padding { top: 6.0, ..Padding::ZERO }).into()
}

/// Every branch by (is_remote, name), built once per rebuild of the tree.
type BranchesByName<'b> = HashMap<(bool, &'b str), &'b Branch>;

/// A branch-tree row: a folder (toggles) or a branch leaf (click filters the log).
#[allow(clippy::too_many_arguments)]
fn branch_tree_row<'a>(
    app: &'a GitApp,
    data: &RefRow,
    remote: bool,
    by_name: &BranchesByName<'_>,
    inks: &WorktreeInks,
    selected: Option<&Selection>,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let session = app.session();
    match data {
        RefRow::Folder { key, label, depth, open, leaves } => {
            let target = remote_of_folder(key, &session.state.remotes).map(|name| ContextTarget::Remote { name: name.to_string() });
            tree_row(
                depth + 1,
                Some(glyph(Icon::fold(*open), reading.size, tokens.text_muted, &reading)),
                Some(glyph(if *open { Icon::FolderOpened } else { Icon::Folder }, reading.size, tokens.text_muted, &reading)),
                row![
                    label_text(label, tokens.text_secondary, reading),
                    label_text(&leaves.to_string(), tokens.text_muted, reading),
                ]
                .spacing(6)
                .into(),
                false,
                Message::ToggleRefFolder(key.clone()),
                target,
                tokens,
                reading,
            )
        }
        RefRow::Leaf { name, label, depth } => {
            let branch = by_name.get(&(remote, name.as_str())).copied();
            let current = branch.is_some_and(|branch| branch.is_head && !branch.is_remote);
            let in_worktree = !remote
                && app
                    .worktree_catalogue
                    .iter()
                    .any(|entry| entry.branch == *name && !same_path(&entry.path, &session.path));
            // A branch checked out somewhere has that worktree's colour on its mark, the same
            // as its pill, line and tab; the current branch has the current worktree's.
            let worktree_ink = if remote {
                None
            } else if current {
                Some(inks.colour(&session.path))
            } else {
                inks.colour_of_branch(&app.worktree_catalogue, name)
            };
            let is_selected = match selected {
                Some(Selection::Branch { name: chosen, .. }) => !remote && chosen == name,
                Some(Selection::Remote { name: chosen }) => remote && chosen == name,
                _ => false,
            } || session.branch_filter.as_deref() == Some(name.as_str());
            let ink = if current { tokens.accent_primary } else { tokens.text_secondary };
            let mark = if remote { Icon::Cloud } else if in_worktree { Icon::Worktree } else { Icon::Branch };
            // The name takes the spare width and clips, so a long name never squeezes the
            // ahead/behind badge onto a second line.
            let name_cell = container(super::chrome::full_text(label.to_string(), reading.font, reading.size, ink))
                .width(Length::Fill)
                .align_y(Alignment::Center);
            let mut content = row![name_cell].spacing(6).align_y(Alignment::Center);
            if let Some(branch) = branch {
                let (ahead, behind) = session.branch_counts(branch);
                content = content.push(tracking_badges(ahead, behind, tokens, reading));
            }
            let tip = branch.map(|branch| branch.tip.clone()).unwrap_or_default();
            let target = if remote {
                ContextTarget::RemoteBranch { name: name.clone(), tip }
            } else {
                ContextTarget::LocalBranch { name: name.clone(), tip }
            };
            tree_row(
                depth + 1,
                None,
                Some(glyph(mark, reading.size, worktree_ink.unwrap_or(ink), &reading)),
                content.into(),
                is_selected,
                Message::RefClicked { name: name.clone(), remote },
                Some(target),
                tokens,
                reading,
            )
        }
    }
}

/// The one row shape of the tree: the guide lines of the levels it is in, optional chevron, mark,
/// one-line content.
#[allow(clippy::too_many_arguments)]
pub(super) fn tree_row<'a>(
    depth: usize,
    chevron: Option<Element<'a, Message>>,
    mark: Option<Element<'a, Message>>,
    content: Element<'a, Message>,
    selected: bool,
    on_press: Message,
    context: Option<ContextTarget>,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    tree_row_with(depth, chevron, None, mark, content, selected, Some(on_press), context, tokens, reading)
}

/// How much wider than its slot a chevron that is a button of its own is, on each side: the
/// slot is only as wide as the glyph, which is little to aim at.
const FOLD_REACH: f32 = 4.0;

/// [`tree_row`] whose chevron can be a button of its own (`fold`, what a press on it sends), so
/// the rest of the row is free to mean something else, or nothing (`on_press` of `None`). The
/// chevron's button reaches into the row's padding and the gap after it, so the row's parts are
/// where they are in a plain row.
#[allow(clippy::too_many_arguments)]
pub(super) fn tree_row_with<'a>(
    depth: usize,
    chevron: Option<Element<'a, Message>>,
    fold: Option<Message>,
    mark: Option<Element<'a, Message>>,
    content: Element<'a, Message>,
    selected: bool,
    on_press: Option<Message>,
    context: Option<ContextTarget>,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let left = row_left(depth, reading);
    // Never further left than the row itself.
    let reach = if fold.is_some() { FOLD_REACH.min(left) } else { 0.0 };
    let chevron = chevron.unwrap_or_else(|| Space::with_width(0).into());
    let slot: Element<'a, Message> = match fold {
        Some(fold) => button(container(chevron).center_x(Length::Fill))
            .padding([2.0, 0.0])
            .width(Length::Fixed(CHEVRON_SLOT + reach + PART_GAP))
            .on_press(fold)
            .style(move |_theme, status| fold_style(tokens, status))
            .into(),
        None => row![container(chevron).center_x(Length::Fixed(CHEVRON_SLOT)), Space::with_width(Length::Fixed(PART_GAP))].into(),
    };
    let mut parts = row![].spacing(PART_GAP).align_y(Alignment::Center);
    if let Some(mark) = mark {
        parts = parts.push(mark);
    }
    parts = parts.push(container(content).width(Length::Fill).clip(true));
    let line = row![slot, parts].align_y(Alignment::Center);
    let body = button(line)
        .padding(Padding { top: 2.0, right: ROW_PAD_X, bottom: 2.0, left: left - reach })
        .width(Length::Fill)
        .on_press_maybe(on_press)
        .style(move |_theme, status| row_style(tokens, status, selected));
    let body: Element<'a, Message> = match context {
        Some(target) => mouse_area(body).on_right_press(Message::OpenContextMenu { target }).into(),
        None => body.into(),
    };
    if depth == 0 {
        return body;
    }
    hover_row(body).guides(guides(depth, reading), tokens.chip_border).into()
}

/// A chevron that is a button of its own: clear at rest, and a step lighter than its row's own
/// hover while the pointer is on it, so it reads as a thing to press.
fn fold_style(tokens: DesignTokens, status: Status) -> iced::widget::button::Style {
    let hot = matches!(status, Status::Hovered | Status::Pressed);
    iced::widget::button::Style {
        background: hot.then_some(Background::Color(tokens.border)),
        text_color: tokens.text_secondary,
        border: Border { radius: tokens.radius.row.into(), ..Border::default() },
        shadow: Shadow::default(),
    }
}

fn row_style(tokens: DesignTokens, status: Status, selected: bool) -> iced::widget::button::Style {
    // A row that answers no press is drawn as one that does: it is not switched off.
    let hot = matches!(status, Status::Hovered | Status::Pressed);
    iced::widget::button::Style {
        background: Some(Background::Color(if selected {
            tokens.border
        } else if hot {
            tokens.bg_raised
        } else {
            Color::TRANSPARENT
        })),
        text_color: tokens.text_secondary,
        border: Border { radius: tokens.radius.row.into(), ..Border::default() },
        shadow: Shadow::default(),
    }
}

pub(super) fn label_text<'a>(value: &str, color: Color, reading: Reading) -> Element<'a, Message> {
    one_line(
        text(value.to_string())
            .font(reading.font)
            .size(reading.size)
            .wrapping(Wrapping::None)
            .style(move |_| iced::widget::text::Style { color: Some(color) }),
        reading.size,
        Length::Shrink,
    )
}

fn hint_row<'a>(label: &'static str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    // In line with the marks of the rows that would be here.
    let left = row_left(1, reading) + CHEVRON_SLOT + PART_GAP;
    let line = container(label_text(label, tokens.text_muted, reading)).padding(Padding { left, top: 2.0, bottom: 2.0, right: 0.0 });
    hover_row(line).guides(guides(1, reading), tokens.chip_border).into()
}

/// A worktree whose folder is missing: its name, its branch and what is wrong, all quiet. A press
/// opens the menu that puts it right, as a right-click does.
fn missing_row<'a>(
    worktree: &core_domain::MissingWorktree,
    target: ContextTarget,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let small = crate::appearance::step_down(reading.size, 1.0, 10.0);
    let line = |value: String, size: f32| super::chrome::full_text(value, reading.font, size, tokens.text_muted);
    let content = column![
        line(core_domain::folder_name(&worktree.path).to_string(), reading.size),
        line(crate::new_worktree::missing_note(worktree), small),
    ];
    tree_row(
        1,
        None,
        Some(glyph(Icon::Worktree, crate::appearance::step_down(reading.size, 2.0, 9.0), tokens.text_muted, &reading)),
        container(content).padding(Padding { left: DOT_SLOT + 6.0, ..Padding::ZERO }).width(Length::Fill).into(),
        false,
        Message::OpenContextMenu { target: target.clone() },
        Some(target),
        tokens,
        reading,
    )
}

/// One line per worktree: folder name, its branch, default/locked tags. A click inspects it
/// (the active tab and the terminal stay where they are), a double-click opens its tab;
/// right-click offers open, new, folder, copy and remove. Its mark and branch are in the
/// worktree's colour, as its tab, pill and graph line are; a dot before the name says it has a
/// tab. Everything it shows about itself is in the model's row; `inspected` is the one thing the
/// window holds apart. Press anywhere to click it, or to drag it when the worktrees can reorder.
fn worktree_row<'a>(
    entry: &'a WorktreeRow,
    inspected: Option<&str>,
    drag: Option<&ListDrag>,
    landing: Option<Landing>,
    draggable: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let open = entry.has_tab;
    let active = entry.in_front;
    let dragging = drag.is_some();
    let carried = drag.is_some_and(|drag| same_path(&drag.item, &entry.path));
    let inspected = inspected.is_some_and(|path| same_path(path, &entry.path));
    let selected = active || inspected;
    let colour = entry.colour.unwrap_or(tokens.text_secondary);
    let (ahead, behind) = (entry.ahead, entry.behind);
    let name_ink = if carried {
        tokens.text_muted
    } else if open {
        tokens.text_primary
    } else {
        tokens.text_secondary
    };
    let branch_ink = if carried { tokens.text_muted } else { colour };
    // The folder, then its branch, each whole: a long one wraps and the row grows.
    let small = crate::appearance::step_down(reading.size, 1.0, 10.0);
    let folder = container(super::chrome::full_text(
        // Two worktrees in folders of the same name read apart (`a/wt`, `b/wt`).
        entry.name.clone(),
        reading.font,
        reading.size,
        name_ink,
    ))
    .width(Length::Fill)
    .align_y(Alignment::Center);
    // The branch lines up under the name, past the dot's slot.
    let branch_line = container(super::chrome::full_text(entry.branch.clone(), reading.font, small, branch_ink))
        .width(Length::Fill)
        .padding(Padding { left: DOT_SLOT + 6.0, ..Padding::ZERO })
        .align_y(Alignment::Center);
    let mut content = row![].spacing(6).align_y(Alignment::Center);
    // A mark that does not rely on a shade (audit W6): this worktree has a tab. Its slot is there
    // on every row, so the names line up whether or not a worktree is open.
    let dot_size = crate::appearance::step_down(small, 3.0, 6.0);
    let dot: Element<'a, Message> = if open {
        glyph(Icon::CircleFilled, dot_size, tokens.text_muted, &reading)
    } else {
        Space::with_width(0).into()
    };
    content = content.push(container(dot).width(Length::Fixed(DOT_SLOT)).center_x(Length::Fixed(DOT_SLOT)));
    content = content.push(folder);
    if entry.is_default {
        content = content.push(wt_tag("Default", tokens, reading));
    }
    if entry.locked.is_some() {
        content = content.push(wt_tag("locked", tokens, reading));
    }
    content = content.push(tracking_badges(ahead, behind, tokens, reading));
    // Why it is locked, when it was said.
    let reason = entry.locked.as_deref().filter(|reason| !reason.is_empty()).map(|reason| {
        container(super::chrome::full_text(format!("Locked: {reason}"), reading.font, small, tokens.text_muted))
            .width(Length::Fill)
            .padding(Padding { left: DOT_SLOT + 6.0, ..Padding::ZERO })
    });
    let content = column![content, branch_line].push_maybe(reason).spacing(0);

    // The row's shape is `tree_row`'s: an empty chevron slot, the mark, the content.
    let mut line = row![Space::with_width(Length::Fixed(CHEVRON_SLOT))].spacing(PART_GAP).align_y(Alignment::Center);
    line = line.push(glyph(Icon::Worktree, crate::appearance::step_down(reading.size, 2.0, 9.0), colour, &reading));
    line = line.push(container(content).width(Length::Fill).clip(true));
    let padding = Padding { top: WORKTREE_PAD_Y, right: ROW_PAD_X, bottom: WORKTREE_PAD_Y, left: row_left(1, reading) };
    let base = container(line).padding(padding).width(Length::Fill).style(move |_theme| container::Style {
        background: selected.then_some(Background::Color(crate::worktree_ink::explorer_selected_fill(&tokens))),
        // The row whose tab is in front has the accent outline, as the sidebar's front row has; a
        // row only inspected has the fill alone.
        border: Border {
            color: if active { tokens.accent_primary } else { Color::TRANSPARENT },
            width: if active { 1.0 } else { 0.0 },
            radius: tokens.radius.row.into(),
        },
        ..container::Style::default()
    });
    // These rows touch, so the line has only their padding: thinner than the sidebar's.
    let mut lit = hover_row(base)
        .still(dragging)
        .landing(landing, tokens.accent_primary, 0.0, WORKTREE_PAD_Y * 2.0)
        .guides(guides(1, reading), tokens.chip_border);
    if !selected {
        lit = lit.fill(tokens.bg_raised, tokens.radius.row);
    }

    let mut area = mouse_area(lit).on_right_press(Message::OpenContextMenu {
        target: ContextTarget::Worktree {
            path: entry.path.clone(),
            branch: Some(entry.branch.clone()).filter(|name| name != DETACHED).unwrap_or_default(),
            is_main: entry.is_default,
            repository: entry.repository.clone(),
            marks: crate::context_menu::WorktreeMarks {
                pinned: entry.pinned,
                locked: entry.locked.is_some(),
                ..Default::default()
            },
        },
    });
    area = if draggable {
        area.on_press(Message::ListPressed {
            list: ListId::Worktrees,
            item: entry.path.clone(),
            click: ListClick::InspectWorktree,
        })
    } else {
        area.on_press(Message::WorktreeClicked(entry.path.clone()))
    };
    // Rows report the pointer entering only while a drag is on: never a message per move.
    if dragging {
        area = area.on_enter(Message::ListDragOver(entry.path.clone()));
    } else {
        // A click inspects it. Not the grab hand, which Windows shows as a move arrow.
        area = area.interaction(iced::mouse::Interaction::Pointer);
    }
    area.into()
}

/// How wide [`wt_tag`] draws `label`, for a row that must know what is left beside it.
pub(super) fn wt_tag_width(label: &str, reading: Reading) -> f32 {
    let size = crate::appearance::step_down(reading.size, 3.0, 10.0);
    crate::text_measure::width(label, reading.font, size) + 8.0
}

pub(super) fn wt_tag<'a>(label: &'static str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    use iced::widget::Theme;
    let size = crate::appearance::step_down(reading.size, 3.0, 10.0);
    container(one_line(
        text(label)
            .font(reading.font)
            .size(size)
            .style(move |_| iced::widget::text::Style {
                color: Some(tokens.text_muted),
            }),
        size,
        Length::Shrink,
    ))
    .padding([0, 4])
    .style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(Color::TRANSPARENT)),
        text_color: Some(tokens.text_muted),
        border: Border {
            color: tokens.chip_border,
            width: 1.0,
            radius: tokens.radius.tag.into(),
        },
        shadow: Shadow::default(),
    })
    .into()
}

/// Incoming ↓ and outgoing ↑ counts on one line, in their own colours, nothing when both
/// are zero. The one place these badges are drawn: the branch tree, worktrees and the
/// branches popup all use it, so they always read the same.
pub(super) fn tracking_badges<'a>(
    ahead: usize,
    behind: usize,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    if ahead == 0 && behind == 0 {
        return Space::with_width(0).into();
    }
    let size = crate::appearance::step_down(reading.mono_size, 1.0, 11.0);
    let badge = |value: String, colour: Color| -> Element<'a, Message> {
        one_line(
            text(value)
                .font(reading.mono)
                .size(size)
                .wrapping(Wrapping::None)
                .style(move |_| iced::widget::text::Style { color: Some(colour) }),
            size,
            Length::Shrink,
        )
    };
    let mut badges = row![].spacing(6).align_y(Alignment::Center);
    if behind > 0 {
        badges = badges.push(badge(format!("↓{behind}"), tokens.incoming));
    }
    if ahead > 0 {
        badges = badges.push(badge(format!("↑{ahead}"), tokens.outgoing));
    }
    container(badges).width(Length::Shrink).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_remote_has_one_heading_and_only_that_heading_is_the_remote() {
        let remotes = ["origin".to_string(), "team/fork".to_string(), "empty".to_string()];
        assert_eq!(remote_of_folder("remote/origin", &remotes), Some("origin"));
        assert_eq!(remote_of_folder("remote/team/fork", &remotes), Some("team/fork"));
        for other in ["remote/team", "remote/origin/feature", "local/origin", "remote"] {
            assert_eq!(remote_of_folder(other, &remotes), None, "{other}");
        }

        let branch = |name: &str| Branch { name: name.into(), is_remote: true, is_head: false, tip: String::new(), ahead: Default::default(), behind: Default::default() };
        let (one, two, near) = (branch("origin/main"), branch("team/fork/main"), branch("empty-not/main"));
        let shown = |filter: &str| {
            remotes_without_branches(&remotes, &[&one, &two, &near], filter)
                .into_iter()
                .map(|row| match row {
                    RefRow::Folder { key, .. } => key,
                    RefRow::Leaf { name, .. } => name,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(shown(""), ["remote/empty"]);
        assert_eq!(shown("orig"), Vec::<String>::new());
    }

    #[test]
    fn each_level_hangs_from_the_chevron_above_it() {
        let plain = super::super::chrome::reading(&core_domain::AppSettings::default());
        for size in [11.0, 14.0, 18.0] {
            let reading = Reading { size, ..plain };
            // A section's chevron is drawn from the header's padding, so its middle is half a glyph in.
            assert_eq!(level_x(0, reading), (ROW_PAD_X + size / 2.0).round());
            assert!(guides(0, reading).is_empty(), "a row of no section has no line");
            assert_eq!(guides(3, reading), [level_x(0, reading), level_x(1, reading), level_x(2, reading)]);
            for depth in 1..4 {
                let chevron = row_left(depth, reading) + CHEVRON_SLOT / 2.0;
                assert_eq!(guides(depth + 1, reading).last(), Some(&chevron), "under the middle of the folder's chevron");
                assert!(row_left(depth, reading) > *guides(depth, reading).last().expect("a line"), "right of its parent's line");
            }
        }
    }
}
