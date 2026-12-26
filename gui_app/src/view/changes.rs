//! The working tree, after the JetBrains Commit tool window: a toolbar on top, the changed
//! files in the middle (the only part that scrolls), the commit message and Commit at the
//! bottom. File names are coloured by how they changed.

use std::collections::{HashMap, HashSet};

use crate::app::{GitApp, Message};
use crate::changes::{
    change_rows, change_sections, filtered_files, filtered_marked_paths, folder_totals, kind_mark, ChangeChip, ChangeRow,
    ChangeSection, FolderTotals,
};
use crate::icons::Icon;
use crate::selection::Selection;
use crate::theme::DesignTokens;
use core_domain::FileDisposition;
use iced::widget::button::Status;
use iced::widget::{button, column, container, horizontal_space, mouse_area, row, scrollable, text, text_editor, text_input, Space};
use iced::{Alignment, Background, Border, Color, Element, Length, Shadow};

use super::chrome::{
    editor_style, field_style, glyph, hairline, icon_button, kind_badge, labelled_button, one_line, one_line_height, tick_box, Reading,
};
use super::history::hover_tip_at;
use super::commands::can_commit;

/// Rows drawn per section. Each row is several widgets, so a huge untracked set would stall
/// layout. "Select all" still covers every file; only the drawing is bounded.
const FILE_ROWS_SHOWN: usize = 500;
const INDENT: f32 = 14.0;
const CHECK_SIZE: f32 = 16.0;
/// Round a row's line: high enough to hit without aiming.
const ROW_PAD: [f32; 2] = [4.0, 6.0];
/// Between the parts of a row.
const ROW_GAP: f32 = 6.0;

/// How a file or folder row is spaced. With the boxes a row is high, so a box is hit without
/// aiming; without them the whole row is the target, so rows are lower and more of them fit.
#[derive(Clone, Copy)]
struct RowFit {
    /// Above and below, then left and right, of the row's line.
    pad: [f32; 2],
    /// Between the parts of a row.
    gap: f32,
}

impl RowFit {
    fn of(boxes: bool) -> Self {
        if boxes {
            Self { pad: ROW_PAD, gap: ROW_GAP }
        } else {
            Self { pad: [1.0, ROW_PAD[1]], gap: 4.0 }
        }
    }

    /// Where a folder's arrow starts, from the row's left edge (after its box, when it has
    /// one). A top folder starts at the edge, in line with the section header. Each level
    /// steps in by one part of a row (`size` wide) and its gap, which puts a folder's arrow
    /// under the icon of the folder it is in.
    fn folder_lead(self, depth: usize, size: f32) -> f32 {
        depth as f32 * (size + self.gap)
    }

    /// Where a file's letter starts. In a tree it stands where a folder's icon would, one
    /// part further in than a folder's arrow: under the name of the folder the file is in.
    fn file_lead(self, depth: usize, tree: bool, size: f32) -> f32 {
        self.folder_lead(depth, size) + if tree { size + self.gap } else { 0.0 }
    }

    /// A row that starts `lead` in from its left edge.
    fn line<'a>(self, lead: f32) -> iced::widget::Row<'a, Message> {
        // The row's own gap follows the space, so the space is that much short of `lead`.
        row![].spacing(self.gap).align_y(Alignment::Center).push_maybe(
            (lead > 0.0).then(|| Space::with_width(Length::Fixed(lead - self.gap))),
        )
    }

    /// Of one row, at a text `size`.
    #[cfg(test)]
    fn height(self, size: f32) -> f32 {
        one_line_height(size) + self.pad[0] * 2.0
    }
}

/// A file's or folder's name. It keeps its own width when the row has room, and is the part
/// that narrows (cut at its end) when the row has not, so the counts after it are never the
/// ones pushed out of sight.
fn name_label<'a>(name: &str, color: Color, reading: Reading) -> Element<'a, Message> {
    super::yielding::yielding(label(name, color, reading)).into()
}
const PANEL_PAD: [f32; 2] = [4.0, 8.0];

/// ✦ has something to describe: what Commit would commit. Cheap, as the view asks on every rebuild.
fn can_suggest(app: &GitApp) -> bool {
    let session = app.session();
    crate::suggestion::has_something_to_suggest(session.state.current_status.as_ref(), session.amending.as_deref())
}

/// Toolbar, scrolling file list, commit box. Fills the height it is given.
pub(crate) fn wip_working_tree_block<'a>(
    app: &'a GitApp,
    selection: &Selection,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let status = app.session().state.current_status.as_ref();
    let list = container(scrollable(wip_file_sections(app, selection, status, tokens, reading)).height(Length::Fill))
        .height(Length::Fill)
        .width(Length::Fill);
    // A click no row takes lets go of the chosen files. Always the same widget, so choosing a
    // file never resets the list's scroll.
    let chosen = !app.session().marked_files.is_empty() || matches!(selection, Selection::File { .. });
    let blank = mouse_area(list);
    let file_list = if chosen { blank.on_press(Message::ClearFileSelection) } else { blank };
    column![
        container(wip_toolbar(app, selection, tokens, reading)).padding(PANEL_PAD),
        container(filter_row(app, tokens, reading)).padding([0.0, PANEL_PAD[1]]),
        hairline(tokens),
        file_list,
        hairline(tokens),
        container(commit_box(app, tokens, reading)).padding(PANEL_PAD),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn wip_toolbar<'a>(app: &'a GitApp, selection: &Selection, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let session = app.session();
    let busy = session.state.loading;
    let stageable = !filtered_marked_paths(session, true).is_empty();
    let unstageable = !filtered_marked_paths(session, false).is_empty();
    let chosen = session.marked_files.len();
    // Discard asks first, and acts on the marks, else on the file whose diff is shown.
    let discardable = chosen > 0 || matches!(selection, Selection::File { .. });
    let any = session.state.current_status.as_ref().is_some_and(|status| {
        !status.staged_files.is_empty() || !status.unstaged_files.is_empty() || !status.untracked_files.is_empty()
    });
    let tool = |icon: Icon, title: &'static str, key: &'static str, message: Message, enabled: bool, on: bool| {
        icon_button(icon, title, key, app.tip_ready(key), message, enabled, on, tokens, reading)
    };
    row![
        tool(Icon::ListFlat, "Show as list", "changes-list", Message::SetFileTree(false), true, !app.files_as_tree),
        tool(Icon::ListTree, "Group by folder", "changes-tree", Message::SetFileTree(true), true, app.files_as_tree),
        tool(Icon::CheckAll, "Select all", "changes-select-all", Message::SelectAllFiles, any, false),
        tool(Icon::ClearAll, "Clear selection", "changes-clear", Message::ClearFileSelection, chosen > 0, false),
        tool(Icon::Add, "Stage selected", "changes-stage", Message::StageMarked, stageable && !busy, false),
        tool(Icon::Remove, "Unstage selected", "changes-unstage", Message::UnstageMarked, unstageable && !busy, false),
        tool(Icon::Discard, "Discard selected…", "changes-discard", Message::AskDiscard, discardable && !busy, false),
        horizontal_space(),
        label(
            &match chosen {
                0 => String::new(),
                1 => "1 selected".to_string(),
                n => format!("{n} selected"),
            },
            tokens.text_muted,
            reading,
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .into()
}

const FILTER_PLACEHOLDER: &str = "Filter changes";

/// A text box for the path and a toggle chip per kind. Shown chips OR together.
fn filter_row<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let filter = &app.session().change_filter;
    let mut chips = row![].spacing(4).align_y(Alignment::Center);
    for chip in ChangeChip::ALL {
        let on = filter.chips.contains(&chip);
        chips = chips.push(
            button(label(chip.label(), if on { tokens.accent_primary } else { tokens.text_secondary }, reading))
                .padding([1.0, 8.0])
                .on_press(Message::ToggleChangeChip(chip))
                .style(move |_theme, status| {
                    let hot = matches!(status, Status::Hovered | Status::Pressed);
                    iced::widget::button::Style {
                        background: Some(Background::Color(if on || hot { tokens.bg_raised } else { tokens.chip })),
                        text_color: tokens.text_secondary,
                        border: Border {
                            color: if on { tokens.accent_primary } else { tokens.chip_border },
                            width: 1.0,
                            radius: tokens.radius.capsule.into(),
                        },
                        shadow: Shadow::default(),
                    }
                }),
        );
    }
    column![
        text_input(FILTER_PLACEHOLDER, &filter.text)
            .on_input(Message::ChangeFilterChanged)
            .font(reading.font)
            .size(reading.size)
            .padding(4)
            .width(Length::Fill)
            .style(field_style(tokens)),
        // On as many lines as they need: never a bar to scroll them sideways.
        chips.wrap(),
    ]
    .spacing(4)
    .padding([4.0, 0.0])
    .into()
}

/// Lines of the commit body that show before it scrolls.
const BODY_LINES: f32 = 4.0;
const BODY_PADDING: f32 = 6.0;

/// The body editor's keys: iced's defaults, except Enter with Ctrl or Cmd held. That chord
/// commits (a global shortcut), and iced 0.13 would also break the line at the caret, so a
/// commit made from mid-body would carry a stray line break.
fn body_key_binding(press: text_editor::KeyPress) -> Option<text_editor::Binding<Message>> {
    use iced::keyboard::{key::Named, Key};
    let commit_chord = matches!(press.key.as_ref(), Key::Named(Named::Enter))
        && (press.modifiers.control() || press.modifiers.command());
    if commit_chord {
        None
    } else {
        text_editor::Binding::from_key_press(press)
    }
}

/// "58 / 72" for a summary of 58 characters, and whether it is over the `guide`.
fn summary_count(summary: &str, guide: u16) -> Option<(String, bool)> {
    let count = summary.chars().count();
    (guide > 0 && count > 0).then(|| (format!("{count} / {guide}"), count > usize::from(guide)))
}

/// Summary, body, and a row with Suggest and Commit. Enter in the summary moves on to the
/// body; Ctrl+Enter commits from either field.
fn commit_box<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let session = app.session();
    let ready = can_commit(app) && !session.state.loading;
    let commit = Message::EditWorktree(session.commit_edit());
    let summary = text_input("Summary", &session.commit_message)
        .on_input(Message::CommitMessageChanged)
        .on_submit(Message::FocusCommitBody)
        .font(reading.font)
        .size(reading.size)
        .padding(6)
        .width(Length::Fill)
        .style(field_style(tokens));
    let body = text_editor(&session.commit_body)
        .placeholder("Description (optional)")
        .on_action(Message::CommitBodyEdited)
        .key_binding(body_key_binding)
        .font(reading.font)
        .size(reading.size)
        .padding(BODY_PADDING)
        .height(Length::Fixed(one_line_height(reading.size) * BODY_LINES + BODY_PADDING * 2.0))
        .style(editor_style(tokens));
    let count = summary_count(&session.commit_message, app.settings.summary_guide).map(|(count, over)| {
        let ink = if over { tokens.removed } else { tokens.text_muted };
        text(count).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(ink) })
    });
    let actions = row![].push_maybe(count).push(horizontal_space()).extend([
        icon_button(
            Icon::Sparkle,
            "Suggest commit message",
            "changes-suggest",
            app.tip_ready("changes-suggest"),
            Message::SuggestCommit,
            !app.agent_busy && !session.state.loading && can_suggest(app),
            false,
            tokens,
            reading,
        ),
        // Nothing to amend before the first commit.
        tick_box("Amend", session.amending.is_some(), tokens, reading).on_toggle_maybe(
            (session.seen_head().is_some() && !session.state.loading).then_some(|_| Message::ToggleAmend),
        )
        .into(),
        labelled_button(
            Icon::Check,
            if session.amending.is_some() { "Amend" } else { "Commit" }.to_string(),
            commit,
            ready,
            true,
            tokens,
            reading,
        ),
    ])
    .spacing(6)
    .align_y(Alignment::Center);
    column![summary, body, actions].spacing(6).into()
}

fn wip_file_sections<'a>(
    app: &'a GitApp,
    selection: &Selection,
    status: Option<&core_domain::RepoStatus>,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let mut sections_col = column![].spacing(2).padding(PANEL_PAD).width(Length::Fill);
    match status {
        None => sections_col = sections_col.push(label("Not loaded yet", tokens.text_muted, reading)),
        Some(status) => {
            if !status.conflicted_files.is_empty() {
                sections_col = sections_col.push(conflict_section(app, status, tokens, reading));
            }
            let show_untracked = app.settings.show_untracked;
            let sections = change_sections(status, show_untracked);
            let hidden_untracked = if show_untracked { 0 } else { status.untracked_files.len() };
            if sections.is_empty() && status.conflicted_files.is_empty() && hidden_untracked == 0 {
                sections_col = sections_col.push(label("Working tree clean", tokens.text_muted, reading));
            }
            for section in sections {
                sections_col = sections_col.push(section_block(app, selection, status, section, tokens, reading));
            }
            if hidden_untracked > 0 {
                sections_col = sections_col.push(hidden_untracked_line(hidden_untracked, tokens, reading));
            }
        }
    }
    sections_col.into()
}

/// "12 unversioned files hidden · Show", where the section would be, so hiding them never
/// reads as a clean working tree.
fn hidden_untracked_line<'a>(count: usize, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let noun = if count == 1 { "unversioned file" } else { "unversioned files" };
    row![
        label(&format!("{count} {noun} hidden"), tokens.text_muted, reading),
        link(SHOW_UNTRACKED_LABEL, Message::ShowUntrackedChanged(true), tokens, reading),
    ]
    .spacing(8)
    .padding([3.0, 2.0])
    .align_y(Alignment::Center)
    .into()
}

/// Wording of the two in-list switches, shared with the tests.
pub(crate) const SHOW_UNTRACKED_LABEL: &str = "Show";
pub(crate) const HIDE_UNTRACKED_LABEL: &str = "Hide";

/// A small text button in the accent colour, for switches inside a list.
fn link<'a>(value: &'static str, message: Message, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    button(text(value).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(tokens.accent_primary) }))
        .padding([0.0, 4.0])
        .on_press(message)
        .style(move |_theme, status| row_style(tokens, status, false, false))
        .into()
}

fn section_block<'a>(
    app: &'a GitApp,
    selection: &Selection,
    status: &core_domain::RepoStatus,
    section: ChangeSection<'_>,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let folded = app.session().collapsed_sections.contains(&section.place);
    let session = app.session();
    // Built once per section: the rows and the header count both read it.
    let shown = filtered_files(section.files, section.place, &status.kinds, &session.change_filter);
    let count = if session.change_filter.is_active() {
        format!("({} of {})", shown.len(), section.files.len())
    } else {
        count_label(section.files.len())
    };
    let header = section_header(section.title, &count, folded, section.place, tokens, reading);
    // Unversioned Files can be hidden from here as well as from Settings → Changes.
    let header: Element<'a, Message> = if section.place == FileDisposition::Untracked {
        row![
            container(header).width(Length::Fill),
            link(HIDE_UNTRACKED_LABEL, Message::ShowUntrackedChanged(false), tokens, reading),
        ]
        .align_y(Alignment::Center)
        .into()
    } else {
        header
    };
    let mut files = column![header].spacing(0).width(Length::Fill);
    if !folded {
        let collapsed = collapsed_prefixes(app, section.place);
        let rows = change_rows(&shown, section.place, app.files_as_tree, &collapsed);
        let hidden = rows.len().saturating_sub(FILE_ROWS_SHOWN);
        // Both read once per section: every row asks them.
        let marked: HashSet<&str> = session
            .marked_files
            .iter()
            .filter(|mark| mark.place == section.place)
            .map(|mark| mark.path.as_str())
            .collect();
        let totals = if app.files_as_tree {
            folder_totals(&shown, section.place, &session.state.line_counts, &marked)
        } else {
            HashMap::new()
        };
        for row_item in rows.iter().take(FILE_ROWS_SHOWN) {
            files = files.push(change_line(row_item, section.place, status, app, selection, &marked, &totals, tokens, reading));
        }
        if hidden > 0 {
            files = files.push(label(&format!("… and {hidden} more"), tokens.text_muted, reading));
        }
    }
    files.into()
}

/// "Merge Conflicts": each file with Yours, Theirs and Resolved, and the same on right-click.
fn conflict_section<'a>(app: &'a GitApp, status: &core_domain::RepoStatus, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    use core_domain::ConflictSide;
    let busy = app.session().state.loading;
    let title = row![
        glyph(Icon::ChevronDown, reading.size, tokens.text_muted, &reading),
        label("Merge Conflicts", tokens.vcs_conflicted, reading),
        label(&count_label(status.conflicted_files.len()), tokens.text_muted, reading),
    ]
    .spacing(6)
    .padding([3.0, 2.0])
    .align_y(Alignment::Center);
    let band = container(title).width(Length::Fill).style(move |_theme| super::chrome::section_header_band_style(tokens));
    let mut rows = column![band].width(Length::Fill);
    // "Yours" and "Theirs" are the other way round in a rebase, so there each goes by its name.
    let side_button = |side: ConflictSide, message| match &status.rebase {
        Some(sides) => hover_tip_at(
            super::chrome::command_button(middle_cut(sides.name(side), SIDE_NAME_CHARS), message, !busy, tokens, reading),
            format!("Keep the version from {}", sides.name(side)),
            iced::widget::tooltip::Position::Bottom,
            tokens,
            reading,
        ),
        None => super::chrome::command_button(
            if side == ConflictSide::Yours { "Yours" } else { "Theirs" },
            message,
            !busy,
            tokens,
            reading,
        ),
    };
    for path in &status.conflicted_files {
        let side = |side| Message::ResolveConflict { path: path.clone(), side };
        let name = row![
            Space::with_width(Length::Fixed(INDENT)),
            glyph(Icon::File, reading.size, tokens.vcs_conflicted, &reading),
            container(label(path, tokens.vcs_conflicted, reading)).width(Length::Fill).clip(true),
        ]
        .spacing(5)
        .align_y(Alignment::Center);
        // Under the name, and wrapped: beside it, four buttons leave the name no room.
        let buttons = row![
            super::chrome::accent_button(
                "Resolve…",
                Message::OpenCompare { path: Some(path.clone()), against: None },
                !busy,
                tokens,
                reading,
            ),
            side_button(ConflictSide::Yours, side(ConflictSide::Yours)),
            side_button(ConflictSide::Theirs, side(ConflictSide::Theirs)),
            super::chrome::command_button("Resolved", Message::MarkResolved(path.clone()), !busy, tokens, reading),
        ]
        .spacing(5)
        .align_y(Alignment::Center)
        .wrap();
        let line = column![name, row![Space::with_width(Length::Fixed(INDENT)), buttons]].spacing(4);
        rows = rows.push(
            mouse_area(container(line).padding(ROW_PAD).width(Length::Fill))
                .on_right_press(Message::OpenContextMenu { target: crate::context_menu::ContextTarget::Conflict { path: path.clone(), rebase: status.rebase.clone() } }),
        );
    }
    rows.into()
}

/// Characters of a branch's name on a conflict row's button; the tip has all of it.
const SIDE_NAME_CHARS: usize = 14;

/// `name` in at most `room` characters, cut in the middle: branches of one ticket start alike.
fn middle_cut(name: &str, room: usize) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= room {
        return name.to_string();
    }
    let tail = (room - 1) / 2;
    let head = room - 1 - tail;
    chars[..head].iter().chain(&['…']).chain(&chars[chars.len() - tail..]).collect()
}

fn collapsed_prefixes(app: &GitApp, place: FileDisposition) -> HashSet<String> {
    app.session()
        .collapsed_dirs
        .iter()
        .filter(|(entry_place, _)| *entry_place == place)
        .map(|(_, prefix)| prefix.clone())
        .collect()
}

fn count_label(count: usize) -> String {
    if count == 1 {
        "1 file".to_string()
    } else {
        format!("{count} files")
    }
}

/// "▾ Changes  26 files".
fn section_header<'a>(
    title: &'static str,
    count: &str,
    folded: bool,
    place: FileDisposition,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let header = button(
        row![
            glyph(Icon::fold(!folded), reading.size, tokens.text_muted, &reading),
            label(title, tokens.text_primary, reading),
            label(count, tokens.text_muted, reading),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([3.0, 2.0])
    .width(Length::Fill)
    .on_press(Message::ToggleChangeSection(place))
    .style(move |_theme, status| super::chrome::section_header_style(tokens, status));
    container(header).style(move |_theme| super::chrome::section_header_band_style(tokens)).into()
}

/// One line of text that never wraps, whatever the panel width.
fn label<'a>(value: &str, color: Color, reading: Reading) -> Element<'a, Message> {
    one_line(
        text(value.to_string())
            .font(reading.font)
            .size(reading.size)
            .style(move |_| text::Style { color: Some(color) }),
        reading.size,
        Length::Shrink,
    )
}

#[allow(clippy::too_many_arguments)]
fn change_line<'a>(
    row_item: &ChangeRow,
    place: FileDisposition,
    status: &core_domain::RepoStatus,
    app: &'a GitApp,
    selection: &Selection,
    marked: &HashSet<&str>,
    totals: &HashMap<String, FolderTotals>,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let depth = match row_item {
        ChangeRow::Directory { depth, .. } | ChangeRow::File { depth, .. } => *depth,
    };
    let boxes = app.settings.change_checkboxes;
    let fit = RowFit::of(boxes);
    match row_item {
        ChangeRow::Directory { name, prefix, hidden, files, .. } => {
            let folded = *hidden > 0;
            let target = crate::context_menu::ContextTarget::ChangePath { path: prefix.clone(), place, is_dir: true };
            let total = totals.get(prefix).copied().unwrap_or_default();
            let mut line = fit.line(fit.folder_lead(depth, reading.size));
            if boxes {
                line = line.push(check_box(total.ticked(), Message::ToggleFolderMark { prefix: prefix.clone(), place }, tokens, &reading));
            }
            line = line.extend([
                glyph(Icon::fold(!folded), reading.size, tokens.text_muted, &reading),
                glyph(if folded { Icon::Folder } else { Icon::FolderOpened }, reading.size, tokens.text_muted, &reading),
                name_label(name, tokens.text_secondary, reading),
                label(&count_label(*files), tokens.text_muted, reading),
            ]);
            if total.added > 0 || total.removed > 0 {
                line = line.push(label(&format!("+{}", total.added), tokens.added, reading));
                line = line.push(label(&format!("\u{2212}{}", total.removed), tokens.removed, reading));
            }
            mouse_area(
                button(line)
                .padding(fit.pad)
                .width(Length::Fill)
                .on_press(Message::ToggleChangeDir { prefix: prefix.clone(), place })
                .style(move |_theme, status| row_style(tokens, status, false, false)),
            )
            .on_right_press(Message::OpenContextMenu { target })
            .into()
        }
        ChangeRow::File { name, path, place, .. } => {
            let session = app.session();
            let marked = marked.contains(path.as_str());
            let focused = matches!(
                selection,
                Selection::File { path: selected, place: selected_place }
                    if selected == path && selected_place == place
            );
            let kind = status.kinds.of(*place, path);
            // A list shows "name  folder"; a tree already shows the folder above.
            let (file_name, folder) = if app.files_as_tree {
                (name.as_str(), "")
            } else {
                name.rsplit_once('/').map_or((name.as_str(), ""), |(folder, file)| (file, folder))
            };
            // With a box, the box stands where a folder's would and the step under the
            // folder's name comes after it.
            let tree = app.files_as_tree;
            let mut line = fit.line(if boxes { fit.folder_lead(depth, reading.size) } else { fit.file_lead(depth, tree, reading.size) });
            if boxes {
                line = line.push(check_box(Some(marked), Message::ToggleFileMark { path: path.clone(), place: *place }, tokens, &reading));
                if tree {
                    line = line.push(Space::with_width(Length::Fixed(reading.size)));
                }
            }
            // In a list the folder comes last and is what gets cut, as before.
            let name_cell = if folder.is_empty() {
                name_label(file_name, tokens.change_ink(kind), reading)
            } else {
                label(file_name, tokens.change_ink(kind), reading)
            };
            line = line.push(kind_badge(kind, tokens, reading)).push(name_cell);
            if let Some((added, removed)) = session.state.line_counts.of(*place, path) {
                line = line.push(label(&format!("+{added}"), tokens.added, reading));
                line = line.push(label(&format!("\u{2212}{removed}"), tokens.removed, reading));
            }
            if !folder.is_empty() {
                line = line.push(label(folder, tokens.text_muted, reading));
            }
            // Click selects, Ctrl-click toggles, Shift-click selects a range; right-click acts
            // on the whole selection.
            let line = mouse_area(
                button(line)
                    .padding(fit.pad)
                    .width(Length::Fill)
                    .on_press(Message::FileRowClicked { path: path.clone(), place: *place })
                    .style(move |_theme, status| row_style(tokens, status, focused || marked, focused)),
            )
            .on_right_press(Message::ChangeContextMenu { path: path.clone(), place: *place });
            // The whole path, however much of it the row had room for, and what the letter means.
            // Beside the list: under the pointer it would cover the rows to click next.
            let tip = format!("{path}\n{}", kind_mark(kind).1);
            hover_tip_at(line.into(), tip, iced::widget::tooltip::Position::Left, tokens, reading)
        }
    }
}

/// The box at the start of a file or folder row. `None` is a folder with only some of its
/// files marked.
fn check_box<'a>(ticked: Option<bool>, message: Message, tokens: DesignTokens, reading: &Reading) -> Element<'a, Message> {
    let marked = ticked != Some(false);
    let mark: Element<'a, Message> = match ticked {
        Some(true) => glyph(Icon::Check, CHECK_SIZE - 3.0, tokens.bg_app, reading),
        None => glyph(Icon::Remove, CHECK_SIZE - 3.0, tokens.bg_app, reading),
        Some(false) => Space::new(Length::Fixed(CHECK_SIZE - 3.0), Length::Fixed(CHECK_SIZE - 3.0)).into(),
    };
    button(container(mark).center(Length::Fixed(CHECK_SIZE)))
        .padding(0)
        .on_press(message)
        .style(move |_theme, status| {
            let hot = matches!(status, Status::Hovered | Status::Pressed);
            iced::widget::button::Style {
                background: Some(Background::Color(if marked { tokens.accent_primary } else { Color::TRANSPARENT })),
                text_color: tokens.bg_app,
                border: Border {
                    color: if marked {
                        tokens.accent_primary
                    } else if hot {
                        tokens.text_secondary
                    } else {
                        tokens.chip_border
                    },
                    width: 1.0,
                    radius: tokens.radius.tag.into(),
                },
                shadow: Shadow::default(),
            }
        })
        .into()
}

/// A row's fill: `selected` is marked or shown, `shown` is the one file whose diff is open,
/// which is outlined in the accent so it is found at a glance.
fn row_style(tokens: DesignTokens, status: Status, selected: bool, shown: bool) -> iced::widget::button::Style {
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
        border: Border {
            color: if shown { tokens.accent_primary } else { Color::TRANSPARENT },
            width: if shown { 1.0 } else { 0.0 },
            radius: tokens.radius.row.into(),
        },
        shadow: Shadow::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_summary_is_counted_in_characters_and_over_only_past_the_guide() {
        assert_eq!(summary_count("naïve", 5), Some(("5 / 5".to_string(), false)));
        assert_eq!(summary_count("naïve!", 5), Some(("6 / 5".to_string(), true)));
        assert_eq!(summary_count("", 72), None, "nothing to count yet");
        assert_eq!(summary_count("naïve", 0), None, "off");
    }

    fn press(key: iced::keyboard::Key, modifiers: iced::keyboard::Modifiers) -> text_editor::KeyPress {
        text_editor::KeyPress { key, modifiers, text: None, status: text_editor::Status::Focused }
    }

    #[test]
    fn a_long_branch_name_is_cut_in_the_middle() {
        assert_eq!(middle_cut("main", 14), "main");
        assert_eq!(middle_cut("23542-Eyesel-SL-CustomerOn", 14), "23542-E…omerOn");
        assert_eq!(middle_cut("23542-Eyesel-SL-CustomerOn", 14).chars().count(), 14);
    }

    #[test]
    fn ctrl_enter_in_the_body_commits_without_breaking_the_line() {
        use iced::keyboard::key::Named;
        use iced::keyboard::{Key, Modifiers};
        let enter = || Key::Named(Named::Enter);
        assert!(body_key_binding(press(enter(), Modifiers::CTRL)).is_none(), "Ctrl+Enter is the commit chord");
        assert!(body_key_binding(press(enter(), Modifiers::COMMAND)).is_none(), "Cmd+Enter on macOS");
        assert!(matches!(body_key_binding(press(enter(), Modifiers::empty())), Some(text_editor::Binding::Enter)));
        assert!(matches!(body_key_binding(press(enter(), Modifiers::SHIFT)), Some(text_editor::Binding::Enter)));
        assert!(matches!(
            body_key_binding(press(Key::Named(Named::Backspace), Modifiers::CTRL)),
            Some(text_editor::Binding::Backspace)
        ));
    }

    #[test]
    fn with_the_boxes_the_rows_keep_their_height_and_without_them_more_fit() {
        let (roomy, compact) = (RowFit::of(true), RowFit::of(false));
        assert_eq!((roomy.pad, roomy.gap), ([4.0, 6.0], 6.0), "as it was with the boxes");

        let size = 13.0;
        assert!(compact.height(size) >= one_line_height(size), "never lower than its line of text");
        let pane = 600.0;
        let (before, after) = ((pane / roomy.height(size)).floor(), (pane / compact.height(size)).floor());
        assert!(after >= before * 1.25, "{after} rows where {before} were: at least a quarter more");
        assert!(compact.gap < roomy.gap, "and closer side by side");
    }

    #[test]
    fn a_top_folder_starts_at_the_section_s_edge_and_what_is_in_it_steps_in_under_its_name() {
        let size = 13.0;
        for fit in [RowFit::of(true), RowFit::of(false)] {
            // A folder row is arrow, folder, name; a file row is letter, name. Each part is
            // `size` wide and `gap` from the next.
            let part = size + fit.gap;
            let arrow = |depth| fit.folder_lead(depth, size);
            let (folder_icon, folder_name) = (|depth| arrow(depth) + part, |depth| arrow(depth) + part * 2.0);
            let letter = |depth| fit.file_lead(depth, true, size);

            assert_eq!(arrow(0), 0.0, "no step in from the section header");
            for depth in 0..4 {
                assert_eq!(arrow(depth + 1), folder_icon(depth), "a folder's arrow is under the icon of the folder it is in");
                assert_eq!(letter(depth + 1), folder_name(depth), "a file's letter is under the name of the folder it is in");
                assert_eq!(letter(depth), folder_icon(depth), "and in line with the icons of the folders beside it");
            }
            assert_eq!(fit.file_lead(0, false, size), 0.0, "a flat list has nothing to step under");
        }
    }

    #[test]
    fn counts_read_as_files() {
        assert_eq!(count_label(1), "1 file");
        assert_eq!(count_label(26), "26 files");
    }

    #[test]
    fn suggest_is_offered_whenever_there_is_something_to_describe() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(test_support::FakeGitRepository::ok()));
        app.session_mut().state.current_status = None;
        assert!(!can_suggest(&app), "nothing loaded, nothing to describe");

        let changes = |staged: &[&str], unstaged: &[&str]| core_domain::RepoStatus {
            staged_files: staged.iter().map(|p| p.to_string()).collect(),
            unstaged_files: unstaged.iter().map(|p| p.to_string()).collect(),
            untracked_files: vec![],
            tracking: None,
            head_commit_id: Some("abc".to_string()),
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        };
        app.session_mut().state.current_status = Some(changes(&[], &[]));
        assert!(!can_suggest(&app), "a clean tree");
        app.session_mut().amending = Some("abc".to_string());
        assert!(can_suggest(&app), "an amend describes the last commit");
        app.session_mut().amending = None;
        app.session_mut().state.current_status = Some(changes(&["a.rs"], &[]));
        assert!(can_suggest(&app), "staged work");
        app.session_mut().state.current_status = Some(changes(&[], &["b.rs"]));
        assert!(can_suggest(&app), "nothing staged: all changes, as a draft");
    }

    #[test]
    fn untracked_files_take_the_unversioned_colour() {
        let tokens = DesignTokens::deep_focus();
        let kinds = core_domain::ChangeKinds::default();
        assert_eq!(tokens.change_ink(kinds.of(FileDisposition::Untracked, "a")), tokens.vcs_untracked);
        assert_eq!(tokens.change_ink(kinds.of(FileDisposition::Unstaged, "a")), tokens.vcs_modified);
    }
}
