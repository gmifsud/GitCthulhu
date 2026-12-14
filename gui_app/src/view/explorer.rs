//! Left branch tree, after the JetBrains Git log: one filter box, one scroll, groups for
//! HEAD, Local, Remote, Worktrees, Stashes and Tags, branch names folded into folders at
//! each `/`. A click filters the log to a branch; a double-click checks a local branch out;
//! everything else is on the right-click menu of each row.

use std::collections::HashMap;

use crate::app::{GitApp, Message};
use crate::context_menu::ContextTarget;
use crate::ref_tree::{ref_rows, RefRow};
use crate::selection::Selection;
use crate::session::{same_path, ExplorerSection};
use crate::sidebar::WorktreeRow;
use crate::theme::DesignTokens;
use crate::worktree_ink::WorktreeInks;
use core_domain::Branch;
use iced::widget::button::Status;
use iced::widget::scrollable::{Direction, Scrollbar};
use iced::widget::text::Wrapping;
use iced::widget::{button, column, container, mouse_area, row, scrollable, text, text_input, Space};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding, Shadow};

use super::chrome::{field_style, glyph, icon_button, one_line, Reading};
use crate::icons::Icon;

/// Text-input id of the branch-tree filter.
pub(crate) const REF_FILTER_ID: &str = "ref-filter";
const INDENT: f32 = 14.0;
const ROW_PAD_X: f32 = 6.0;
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
    tree = tree.push(group_header("Remote", remotes.len(), ExplorerSection::Remote, collapsed.remote, None, tokens, reading));
    if !collapsed.remote {
        let rows = ref_rows("remote", remotes.iter().map(|branch| branch.name.as_str()), filter, |key| session.ref_folder_open(key));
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
        for entry in worktrees.iter().filter(|entry| matches_filter(filter, &[&entry.path, &entry.branch])) {
            tree = tree.push(worktree_row(app, entry, inspected, tokens, reading));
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
            let is_selected = matches!(selected, Some(Selection::Stash { index, message }) if *index == stash.index && *message == stash.message);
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
                Message::Select(Selection::Stash {
                    index: stash.index,
                    message: stash.message.clone(),
                }),
                Some(ContextTarget::Stash {
                    index: stash.index,
                    message: stash.message.clone(),
                }),
                tokens,
            ));
        }
        if stashes.is_empty() {
            tree = tree.push(hint_row("No stashes", tokens, reading));
        }
    }

    // Tags
    let tags = &session.state.tags;
    tree = tree.push(group_header("Tags", tags.len(), ExplorerSection::Tags, collapsed.tags, None, tokens, reading));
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

/// Every whitespace-separated term appears (case-insensitive) in one of `fields`.
fn matches_filter(filter: &str, fields: &[&str]) -> bool {
    let haystack = fields.join("\n").to_lowercase();
    filter.split_whitespace().all(|term| haystack.contains(&term.to_lowercase()))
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
                None,
                tokens,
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
            )
        }
    }
}

/// The one row shape of the tree: indent, optional chevron, mark, one-line content.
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
) -> Element<'a, Message> {
    let mut line = row![Space::with_width(Length::Fixed(depth as f32 * INDENT))]
        .spacing(4)
        .align_y(Alignment::Center);
    line = line.push(container(chevron.unwrap_or_else(|| Space::with_width(0).into())).width(Length::Fixed(10.0)));
    if let Some(mark) = mark {
        line = line.push(mark);
    }
    line = line.push(container(content).width(Length::Fill).clip(true));
    let body = button(line)
        .padding([2.0, ROW_PAD_X])
        .width(Length::Fill)
        .on_press(on_press)
        .style(move |_theme, status| row_style(tokens, status, selected));
    match context {
        Some(target) => mouse_area(body).on_right_press(Message::OpenContextMenu { target }).into(),
        None => body.into(),
    }
}

fn row_style(tokens: DesignTokens, status: Status, selected: bool) -> iced::widget::button::Style {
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
    container(label_text(label, tokens.text_muted, reading))
        .padding(Padding { left: INDENT + 16.0, top: 2.0, bottom: 2.0, right: 0.0 })
        .into()
}

/// One line per worktree: folder name, its branch, default/locked tags. A click inspects it
/// (the active tab and the terminal stay where they are), a double-click opens its tab;
/// right-click offers open, new, folder, copy and remove. Its mark and branch are in the
/// worktree's colour, as its tab, pill and graph line are. Everything it shows about itself
/// is in the model's row; `inspected` is the one thing the window holds apart.
fn worktree_row<'a>(
    app: &'a GitApp,
    entry: &'a WorktreeRow,
    inspected: Option<&str>,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let open = entry.has_tab;
    let active = entry.in_front;
    let inspected = inspected.is_some_and(|path| same_path(path, &entry.path));
    let colour = entry.colour.unwrap_or(tokens.text_secondary);
    let (ahead, behind) = tracking_for_worktree(app, entry);
    // The folder, then its branch, each whole: a long one wraps and the row grows.
    let small = crate::appearance::step_down(reading.size, 1.0, 10.0);
    let folder = container(super::chrome::full_text(
        // Two worktrees in folders of the same name read apart (`a/wt`, `b/wt`).
        entry.name.clone(),
        reading.font,
        reading.size,
        if open { tokens.text_primary } else { tokens.text_secondary },
    ))
    .width(Length::Fill)
    .align_y(Alignment::Center);
    let branch_line = container(super::chrome::full_text(entry.branch.clone(), reading.font, small, colour))
        .width(Length::Fill)
        .align_y(Alignment::Center);
    let mut content = row![folder].spacing(6).align_y(Alignment::Center);
    if entry.is_default {
        content = content.push(wt_tag("Default", tokens, reading));
    }
    if entry.locked {
        content = content.push(wt_tag("locked", tokens, reading));
    }
    content = content.push(tracking_badges(ahead, behind, tokens, reading));
    let content = column![content, branch_line].spacing(0);
    tree_row(
        1,
        None,
        Some(glyph(Icon::Worktree, crate::appearance::step_down(reading.size, 2.0, 9.0), colour, &reading)),
        content.into(),
        active || inspected,
        Message::WorktreeClicked(entry.path.clone()),
        Some(ContextTarget::Worktree {
            path: entry.path.clone(),
            branch: Some(entry.branch.clone()).filter(|name| name != DETACHED).unwrap_or_default(),
            is_main: entry.is_default,
        }),
        tokens,
    )
}

fn wt_tag<'a>(label: &'static str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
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

fn tracking_for_worktree(app: &GitApp, entry: &WorktreeRow) -> (usize, usize) {
    if let Some(session) = app
        .sessions
        .iter()
        .find(|session| same_path(&session.path, &entry.path))
    {
        if let Some(branch) = session
            .state
            .branches
            .iter()
            .find(|b| b.is_head && !b.is_remote)
        {
            return session.branch_counts(branch);
        }
    }
    if entry.branch.is_empty() || entry.branch == DETACHED {
        return (0, 0);
    }
    for session in &app.sessions {
        if let Some(branch) = session
            .state
            .branches
            .iter()
            .find(|b| !b.is_remote && b.name == entry.branch)
        {
            return session.branch_counts(branch);
        }
    }
    (0, 0)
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
    let size = crate::appearance::step_down(reading.size, 1.0, 11.0);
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
