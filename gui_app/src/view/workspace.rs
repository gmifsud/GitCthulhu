use crate::app::{GitApp, Message};
use crate::layout::{HunkMode, LayoutPreset, WorkspacePane};
use crate::selection::{context_label, Selection};
use crate::theme::DesignTokens;
use iced::widget::pane_grid::{self, Content};
use iced::widget::{button, column, container, row, text};
use iced::{Alignment, Background, Border, Element, Length, Shadow, Theme};

use super::chrome::{command_button, glyph, hairline, icon_button, pane_title, Reading};
use crate::icons::Icon;
use super::commands::{can_commit, can_stash, labelled_command_buttons, placed_commands, CommandPlace};
use super::filter_bar::filter_bar;
use super::explorer::explorer_pane;
use super::files_nav::files_navigator;
use super::history::history_pane;
use super::inspect::inspected_worktree;
use super::blame::{blame_controls, blame_pane, blame_switch, blame_title};
use super::patch::{patch_pane, span_notices};

const PANE_SPACING: f32 = 4.0;
const SPLIT_HIT: f32 = 8.0;
const HEAD_PADDING_Y: f32 = 4.0;
const HEAD_PADDING_X: f32 = 8.0;
const COMMAND_SPACING: f32 = 6.0;
const FILES_RAIL_WIDTH: f32 = 36.0;
const FILES_TITLE: &str = "Explorer";
const DIFF_TITLE: &str = "Diff";
const DIFF_MODE_TIP: &str = "diff-mode";
const DIFF_FOLDS_TIP: &str = "diff-folds";
const DIFF_FILES_TIP: &str = "diff-files";
/// Widest the Inspector head's selection name grows before it clips.
const CONTEXT_LABEL_MAX_WIDTH: f32 = 260.0;

pub(super) fn workspace<'a>(
    app: &'a GitApp,
    selection: &Selection,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let grid = pane_grid::PaneGrid::new(&app.panes, move |_pane, kind, _maximised| {
        let surface = kind;
        let body = match kind {
            WorkspacePane::Graph => graph(app, selection, app.layout, tokens, reading),
            WorkspacePane::Inspector => inspector(app, selection, app.layout, tokens, reading),
            WorkspacePane::Diff => diff(app, selection, app.layout, tokens, reading),
            WorkspacePane::Files => files_rail(app, selection, app.layout, tokens, reading),
        };
        Content::new(body).style(move |_theme| pane_surface(tokens, *surface))
    })
    .spacing(PANE_SPACING)
    .on_resize(SPLIT_HIT, Message::PaneResized)
    .width(Length::Fill)
    .height(Length::Fill);

    // Focus hides both rails. Each side always has its place, so folding one never moves the
    // grid, which would reset what is scrolled in it.
    let focus = app.hunk_mode == HunkMode::Focus;
    let nothing = || Element::from(iced::widget::Space::new(Length::Shrink, Length::Shrink));
    let left = if app.files_rail_open || focus {
        nothing()
    } else {
        collapsed_rail(app.layout, Icon::ChevronRight, Message::ToggleFilesRail, tokens, reading)
    };
    let right = if app.inspector_open || focus {
        nothing()
    } else {
        collapsed_rail(app.layout, Icon::ChevronLeft, Message::ToggleInspector, tokens, reading)
    };
    match app.layout {
        LayoutPreset::Stacked => column![left, grid, right].width(Length::Fill).height(Length::Fill).into(),
        LayoutPreset::Log | LayoutPreset::Columns | LayoutPreset::InspectorOverDiff => {
            row![left, grid, right].width(Length::Fill).height(Length::Fill).into()
        }
    }
}

fn pane_surface(tokens: DesignTokens, kind: WorkspacePane) -> container::Style {
    let background = match kind {
        WorkspacePane::Graph => tokens.bg_app,
        WorkspacePane::Inspector => tokens.bg_sidebar,
        WorkspacePane::Diff => tokens.bg_raised,
        WorkspacePane::Files => tokens.bg_sidebar,
    };
    container::Style {
        background: Some(Background::Color(background)),
        text_color: Some(tokens.text_secondary),
        border: Border {
            color: tokens.border,
            width: 1.0,
            radius: tokens.radius.card.into(),
        },
        shadow: Shadow::default(),
    }
}

fn graph<'a>(
    app: &'a GitApp,
    selection: &Selection,
    layout: LayoutPreset,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let _ = layout;
    if let Some(history) = &app.session().file_history {
        return super::file_history::file_history_pane(app, history, selection, tokens, reading);
    }
    // JetBrains keeps the log head for filters; the selection's commands sit on the
    // Inspector head and on each row's right-click menu.
    column![filter_bar(app, tokens, reading), history_pane(app, selection, tokens, reading)]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn inspector<'a>(
    app: &'a GitApp,
    selection: &Selection,
    layout: LayoutPreset,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let _ = layout;
    // Another worktree under inspection replaces the head and its commands: nothing here
    // may act on the active tab while it shows a different worktree.
    if let Some(path) = app.inspected_path() {
        return inspected_worktree(app, path, selection, tokens, reading);
    }
    row![
        panel_rail(app, selection, tokens, reading),
        column![
            inspector_head(app, selection, tokens, reading),
            files_navigator(app, selection, tokens, reading),
        ]
        .width(Length::Fill)
        .height(Length::Fill),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

const RAIL_CLOSE_TIP: &str = "panel-close";
const RAIL_WINDOW_TIP: &str = "panel-diff-window";
const RAIL_BESIDE_TIP: &str = "panel-diff-beside";
const RAIL_BELOW_TIP: &str = "panel-diff-below";
const RAIL_ABOVE_TIP: &str = "panel-commit-above";
const RAIL_NEXT_TIP: &str = "panel-commit-below";
const RAIL_PADDING: f32 = 3.0;
const RAIL_SPACING: f32 = 4.0;

/// The panel's rail: what one does with the panel and with what it shows, as icons with tips.
fn panel_rail<'a>(app: &'a GitApp, selection: &Selection, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let (above, below) = match selection {
        Selection::Commit { id } => crate::commit_panel::neighbours(&app.session().state.commits, id),
        _ => (None, None),
    };
    let look_at = |commit: Option<&core_domain::Commit>| {
        let id = commit.map(|commit| commit.id.clone());
        (id.is_some(), Message::Select(Selection::Commit { id: id.unwrap_or_default() }))
    };
    let item = |icon, title: &str, tip: &'static str, message, enabled, on| {
        icon_button(icon, title, tip, app.tip_ready(tip), message, enabled, on, tokens, reading)
    };
    let window = app.diff_window_toggle();
    let (has_above, to_above) = look_at(above);
    let (has_below, to_below) = look_at(below);
    let rail = column![
        item(Icon::ChevronRight, "Hide this panel", RAIL_CLOSE_TIP, Message::ToggleInspector, true, false),
        item(Icon::Compare, window.label, RAIL_WINDOW_TIP, Message::ToggleDiffWindow, window.enabled, window.on && window.enabled),
        item(Icon::SplitView, "Diff beside the history", RAIL_BESIDE_TIP, Message::SetLayout(LayoutPreset::Columns), true, app.layout == LayoutPreset::Columns),
        item(Icon::ChevronDown, "Diff below the history", RAIL_BELOW_TIP, Message::SetLayout(LayoutPreset::Log), true, app.layout == LayoutPreset::Log),
        item(Icon::ArrowSmallUp, "The commit above", RAIL_ABOVE_TIP, to_above, has_above, false),
        item(Icon::ArrowSmallDown, "The commit below", RAIL_NEXT_TIP, to_below, has_below, false),
    ]
    .spacing(RAIL_SPACING)
    .padding(RAIL_PADDING)
    .align_x(Alignment::Center);
    row![rail, super::chrome::upright_hairline(tokens)].height(Length::Fill).into()
}

fn diff<'a>(
    app: &'a GitApp,
    _selection: &Selection,
    layout: LayoutPreset,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let _ = layout;
    let session = app.session();
    // What the pane draws: with several commits selected, the one file picked in the tree.
    let patches = session.pane_patches();
    let several_commits = session.marked_commits().is_some();
    // A selected folder is named: the files on show are then not all the commit's.
    let title = match (patches.len(), session.diff_folder().filter(|_| !several_commits)) {
        (0, _) => DIFF_TITLE.to_string(),
        (files, Some(folder)) => format!("{DIFF_TITLE} · {}/ · {files}", folder.path),
        (files, None) => format!("{DIFF_TITLE} · {files}"),
    };
    if let Some(view) = &session.blame {
        let head = row![
            pane_title(blame_title(view), tokens, reading),
            iced::widget::horizontal_space(),
            blame_controls(view, tokens, reading),
            blame_switch(app, tokens, reading),
        ]
        .spacing(COMMAND_SPACING)
        .align_y(Alignment::Center);
        return diff_frame(head.into(), blame_pane(app, view, tokens, reading), tokens);
    }
    // Laid out once per frame: the head counts differences, the pane draws the same lines.
    let layout = app.diff_layout(crate::diff_select::Surface::Pane);
    let changes = layout.changes().len();
    let mut head = row![pane_title(&title, tokens, reading), iced::widget::horizontal_space()]
        .spacing(COMMAND_SPACING)
        .align_y(Alignment::Center);
    if changes > 0 {
        let at = session.diff_change.filter(|at| *at < changes);
        let jump = |forward: bool| {
            crate::diff_view::step(at, changes, forward).map(|_| Message::StepDiffChange(forward))
        };
        let count = match (at, changes) {
            (Some(at), n) => format!("{}/{n} differences", at + 1),
            (None, 1) => "1 difference".to_string(),
            (None, n) => format!("{n} differences"),
        };
        head = head
            .push(step_button(Icon::ArrowSmallUp, jump(false), tokens, reading))
            .push(step_button(Icon::ArrowSmallDown, jump(true), tokens, reading))
            .push(head_text(count, tokens, reading));
    }
    if patches.len() > 1 {
        let position = session
            .focused_diff_path
            .as_deref()
            .and_then(|focused| patches.iter().position(|patch| patch.path == focused))
            .map_or_else(
                || format!("All {} files", patches.len()),
                |index| format!("{}/{} files", index + 1, patches.len()),
            );
        let step = |forward: bool| session.diff_step(forward).map(Message::FocusDiffPath);
        head = head
            .push(step_button(Icon::ChevronLeft, step(false), tokens, reading))
            .push(head_text(position, tokens, reading))
            .push(step_button(Icon::ChevronRight, step(true), tokens, reading));
        if session.focused_diff_path.is_some() {
            head = head.push(command_button("All files", Message::ClearDiffFocus, true, tokens, reading));
        }
    }
    if !patches.is_empty() {
        head = head.push(blame_switch(app, tokens, reading));
        // Several files in one scroll: shut them all to their title rows, or open them all.
        if session.focused_diff_path.is_none() && patches.len() > 1 {
            let closable = app.diff_files_closable();
            head = head.push(icon_button(
                if closable { Icon::CollapseAll } else { Icon::ExpandAll },
                if closable { "Collapse all files" } else { "Expand all files" },
                DIFF_FILES_TIP,
                app.tip_ready(DIFF_FILES_TIP),
                Message::ToggleDiffFiles,
                true,
                !closable,
                tokens,
                reading,
            ));
        }
        // Several files at once are read one by one as their folds are opened, not all together.
        if session.focused_diff_path.is_some() || patches.len() == 1 {
            let folded = !app.diff_show_all && !session.diff_folds.any_open();
            head = head.push(icon_button(
                if folded { Icon::UnfoldLines } else { Icon::FoldLines },
                if folded { "Show all unchanged lines" } else { "Fold unchanged lines" },
                DIFF_FOLDS_TIP,
                app.tip_ready(DIFF_FOLDS_TIP),
                Message::ToggleDiffUnchanged,
                true,
                folded,
                tokens,
                reading,
            ));
        }
        head = head.push(icon_button(
            Icon::SplitView,
            if app.diff_split { "Show unified" } else { "Show side by side" },
            DIFF_MODE_TIP,
            app.tip_ready(DIFF_MODE_TIP),
            Message::ToggleDiffSplit,
            true,
            app.diff_split,
            tokens,
            reading,
        ));
    }
    let pane = patch_pane(app, layout, tokens, reading);
    // Above the diff of several commits: what it holds that was not selected, or leaves out.
    let body = match several_commits.then(|| span_notices(app, tokens, reading)).flatten() {
        Some(notices) => column![notices, pane].width(Length::Fill).height(Length::Fill).into(),
        None => pane,
    };
    diff_frame(head.into(), body, tokens)
}

/// The Diff pane: its head over what it shows.
fn diff_frame<'a>(head: Element<'a, Message>, body: Element<'a, Message>, tokens: DesignTokens) -> Element<'a, Message> {
    column![
        column![
            container(head)
                .padding([HEAD_PADDING_Y, HEAD_PADDING_X])
                .width(Length::Fill),
            hairline(tokens),
        ],
        body,
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn head_text<'a>(value: String, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    super::chrome::one_line(
        text(value)
            .font(reading.font)
            .size(reading.size)
            .style(move |_| text::Style { color: Some(tokens.text_secondary) }),
        reading.size,
        Length::Shrink,
    )
}

fn inspector_head<'a>(
    app: &'a GitApp,
    selection: &Selection,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    // A file picked in the working tree keeps the branch's head: its own commands are on the
    // toolbar under it, and a head that changed height would move the list from under the pointer.
    let shown = match selection {
        Selection::File { .. } => Selection::Branch {
            name: super::current_branch(&app.session().state.branches),
            current: true,
        },
        other => other.clone(),
    };
    let selection = &shown;
    // The log head holds filters only, so the selection's branch commands join its file commands.
    let items: Vec<_> = [CommandPlace::Graph, CommandPlace::Inspector]
        .into_iter()
        .flat_map(|place| placed_commands(selection, can_commit(app), can_stash(app), place))
        // Commit sits under the message in the working tree, as in the JetBrains Commit window.
        .filter(|item| item.command != crate::selection::RibbonCommand::Commit)
        .collect();
    let mut commands = row![container(super::chrome::one_line(
        text(context_label(selection))
            .font(reading.font)
            .size(reading.size)
            .style(move |_| text::Style {
                color: Some(tokens.accent_primary),
            }),
        reading.size,
        Length::Shrink,
    ))
    .max_width(CONTEXT_LABEL_MAX_WIDTH)]
    .spacing(COMMAND_SPACING)
    .align_y(Alignment::Center);
    for button in labelled_command_buttons(&items, selection, app, tokens, reading) {
        commands = commands.push(button);
    }
    column![
        container(commands.wrap()).width(Length::Fill).padding([HEAD_PADDING_Y, HEAD_PADDING_X]),
        hairline(tokens),
    ]
    .into()
}

fn files_rail<'a>(
    app: &'a GitApp,
    selection: &Selection,
    layout: LayoutPreset,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let _ = (layout, selection);
    column![
        files_head(tokens, reading),
        explorer_pane(app, tokens, reading),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn files_head<'a>(tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let title = FILES_TITLE;
    column![
        row![
            pane_title(title, tokens, reading),
            iced::widget::horizontal_space(),
            button(glyph(Icon::ChevronLeft, reading.size, tokens.text_secondary, &reading))
                .padding([2, 4])
                .on_press(Message::ToggleFilesRail)
                .style(move |_theme, status| rail_button_style(tokens, status)),
        ]
        .spacing(COMMAND_SPACING)
        .align_y(Alignment::Center)
        .padding([HEAD_PADDING_Y, HEAD_PADDING_X]),
        hairline(tokens),
    ]
    .into()
}

/// What a folded pane leaves at the window's edge: a strip with the button that opens it.
fn collapsed_rail<'a>(
    layout: LayoutPreset,
    icon: Icon,
    open: Message,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let toggle = rail_toggle(icon, open, tokens, reading);
    match layout {
        LayoutPreset::Stacked => container(row![toggle].align_y(Alignment::Center).padding([2, 8]))
            .width(Length::Fill)
            .style(move |_theme: &Theme| rail_container_style(tokens))
            .into(),
        LayoutPreset::Log | LayoutPreset::Columns | LayoutPreset::InspectorOverDiff => {
            container(column![toggle].align_x(Alignment::Center).padding(2).width(Length::Fill))
                .width(Length::Fixed(FILES_RAIL_WIDTH))
                .height(Length::Fill)
                .style(move |_theme: &Theme| rail_container_style(tokens))
                .into()
        }
    }
}

/// The button that folds a pane to its rail, or opens it again.
pub(super) fn rail_toggle<'a>(icon: Icon, message: Message, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    button(glyph(icon, reading.size, tokens.text_secondary, &reading))
        .padding(4)
        .on_press(message)
        .style(move |_theme, status| rail_button_style(tokens, status))
        .into()
}

fn rail_container_style(tokens: DesignTokens) -> container::Style {
    container::Style {
        background: Some(Background::Color(tokens.bg_sidebar)),
        text_color: Some(tokens.text_secondary),
        border: Border {
            color: tokens.border,
            width: 1.0,
            radius: tokens.radius.pane.into(),
        },
        shadow: Shadow::default(),
    }
}

fn rail_button_style(
    tokens: DesignTokens,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let hot = matches!(
        status,
        iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
    );
    iced::widget::button::Style {
        background: Some(Background::Color(if hot {
            tokens.border
        } else {
            tokens.bg_sidebar
        })),
        text_color: tokens.text_primary,
        border: Border {
            color: tokens.chip_border,
            width: 1.0,
            radius: tokens.radius.control.into(),
        },
        shadow: Shadow::default(),
    }
}

/// "‹" or "›" in the Diff head; disabled at either end of the file list.
fn step_button<'a>(icon: Icon, message: Option<Message>, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let enabled = message.is_some();
    button(glyph(icon, reading.size + 1.0, if enabled { tokens.text_primary } else { tokens.text_muted }, &reading))
        .padding([0, 6])
        .on_press_maybe(message)
        .style(move |_theme, status| {
            let hot = enabled && matches!(status, iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed);
            iced::widget::button::Style {
                background: Some(Background::Color(if hot { tokens.border } else { iced::Color::TRANSPARENT })),
                text_color: if enabled { tokens.text_primary } else { tokens.text_muted },
                border: Border { radius: tokens.radius.row.into(), ..Border::default() },
                shadow: Shadow::default(),
            }
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pane_is_a_card_with_its_own_border_and_round_corners() {
        let tokens = DesignTokens::deep_focus();
        for pane in [WorkspacePane::Graph, WorkspacePane::Inspector, WorkspacePane::Diff, WorkspacePane::Files] {
            let border = pane_surface(tokens, pane).border;
            assert_eq!((border.width, border.color), (1.0, tokens.border), "{pane:?}");
            assert_eq!(border.radius, tokens.radius.card.into(), "{pane:?}");
        }
        assert!(tokens.radius.card > tokens.radius.control, "a card is rounder than what is in it");
        assert!(tokens.radius.control > tokens.radius.row && tokens.radius.tag > tokens.radius.row, "a chip and a button are rounder than a row's fill");
    }
}
