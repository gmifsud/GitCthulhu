//! Right inspector, after the JetBrains Git log.
//!
//! A commit, tag or stash shows its changed files as a folder tree on top, scrolling by itself,
//! and its details pinned below, which fold to one line. Anything else (the current branch, a
//! working-tree file) shows the working tree.

use crate::app::{GitApp, Message};
use crate::changes::change_sections;
use crate::context_menu::ContextTarget;
use crate::ref_pills::refs_at;
use crate::ref_tree::{path_rows, RefRow};
use crate::selection::{short_hash, Selection};
use crate::theme::DesignTokens;
use core_domain::{Commit, RepoStatus};
use iced::advanced::text::Wrapping;
use iced::widget::{column, container, row, scrollable};
use iced::{Alignment, Element, Length};

use super::changes::wip_working_tree_block;
use super::chrome::{glyph, hairline, pane_title, select_full_text, select_label, select_text, Reading};
use super::selectable::steady;
use crate::icons::Icon;
use super::explorer::{label_text, tree_row, tree_row_with};
use super::patch::{patch_kind, patch_stats};

/// Collapse-state scope of the changed-files tree, shared with the branch tree's store.
const FILES_SCOPE: &str = "files";
/// The prefix of a folder's collapse key, before its path.
const FILES_KEY: &str = "files/";
/// The most of the panel's height the open details take; the files have the rest.
const DETAILS_SHARE: f32 = 0.4;
const DETAILS: &str = "Details";
const SUMMARY: &str = "Summary";
const DESCRIPTION: &str = "Description";
const OVERVIEW: &str = "Overview";
const PARENTS: &str = "Parents";
const CHILDREN: &str = "Children";
const COMMITS: &str = "Commits";
const CHIP_PADDING: [f32; 2] = [1.0, 6.0];
const CHIP_SPACING: f32 = 5.0;

pub(crate) fn show_wip_block(status: Option<&RepoStatus>) -> bool {
    status.is_some_and(|status| !change_sections(status, true).is_empty() || !status.conflicted_files.is_empty())
}

/// A selection that names one object in history: its files and details replace the working tree.
fn shows_object(selection: &Selection) -> bool {
    matches!(
        selection,
        Selection::Commit { .. } | Selection::Tag { .. } | Selection::Stash { .. }
    )
}

pub(crate) fn files_navigator<'a>(
    app: &'a GitApp,
    selection: &Selection,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    if let Some(marked) = app.session().marked_commits() {
        // Several commits: the files any of them changed, then what they are together.
        let commits = marked.len();
        let folded = app.settings.details_folded;
        return iced::widget::responsive(move |size| {
            files_over_details(
                several_files_tree(app, commits, tokens, reading),
                format!("{commits} commits"),
                (!folded).then(|| several_details(app, commits, tokens, reading)),
                size.height,
                tokens,
                reading,
            )
        })
        .into();
    }
    if shows_object(selection) {
        let folded = app.settings.details_folded;
        let selection = selection.clone();
        return iced::widget::responsive(move |size| {
            files_over_details(
                changed_files_tree(app, &selection, tokens, reading),
                details_line(app, &selection),
                (!folded).then(|| details(app, &selection, tokens, reading)),
                size.height,
                tokens,
                reading,
            )
        })
        .into();
    }
    let status = app.session().state.current_status.as_ref();
    if !show_wip_block(status) {
        return muted_note("Working tree clean. Select a commit to see its files.", tokens, reading);
    }
    // The block scrolls its own file list; the toolbar and commit box stay put.
    wip_working_tree_block(app, selection, tokens, reading)
}

/// The files in a scroll of their own on top, and under them the details behind a header that
/// folds them: `details` is `None` while they are folded, and the files then have the room. Open,
/// the details scroll by themselves in at most [`DETAILS_SHARE`] of the panel's `height`, so many
/// files never push them out of sight and long details never hide the files.
fn files_over_details<'a>(
    files: Element<'a, Message>,
    line: String,
    details: Option<Element<'a, Message>>,
    height: f32,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let open = details.is_some();
    let mut panel = column![
        scrollable(container(files).width(Length::Fill)).width(Length::Fill).height(Length::Fill),
        hairline(tokens),
        details_header(open, line, tokens, reading),
    ]
    .width(Length::Fill)
    .height(Length::Fill);
    if let Some(details) = details {
        panel = panel.push(
            container(scrollable(container(details).width(Length::Fill)).width(Length::Fill))
                .width(Length::Fill)
                .max_height((height * DETAILS_SHARE).floor()),
        );
    }
    panel.into()
}

/// What the folded details still say of a commit: its short id and its summary. A tag's or a
/// stash's name comes first.
fn details_line(app: &GitApp, selection: &Selection) -> String {
    let session = app.session();
    let of_commit = |id: &str| match session.commit(id) {
        Some(commit) => format!("{}  {}", short_hash(id), crate::commit_panel::split_message(&commit.message).0),
        None => short_hash(id).to_string(),
    };
    match selection {
        Selection::Commit { id } => of_commit(id),
        Selection::Tag { name, commit_id } => format!("{name}  {}", of_commit(commit_id)),
        Selection::Stash { index, message, .. } => format!("stash@{{{index}}}  {message}"),
        _ => String::new(),
    }
}

/// The band over the details: a press folds them to this band or opens them. `line` says what
/// they are of, on one line, cut where the panel ends; it is in the details whole.
fn details_header<'a>(open: bool, line: String, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let toggle = iced::widget::button(
        row![
            glyph(Icon::fold(open), reading.size, tokens.text_muted, &reading),
            label_text(DETAILS, tokens.text_primary, reading),
            container(label_text(&line, tokens.text_muted, reading)).width(Length::Fill).clip(true),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([3, 8])
    .width(Length::Fill)
    .on_press(Message::ToggleCommitDetails)
    .style(move |_theme, status| super::chrome::section_header_style(tokens, status));
    container(toggle).width(Length::Fill).style(move |_theme| super::chrome::section_header_band_style(tokens)).into()
}

fn muted_note<'a>(note: &str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    container(label_text(note, tokens.text_muted, reading))
        .padding([8, 12])
        .width(Length::Fill)
        .into()
}

/// "N files  +a −r", then the files folded into folders, each with its line counts.
fn changed_files_tree<'a>(app: &'a GitApp, selection: &Selection, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let session = app.session();
    if session.patch_pending {
        return muted_note("Loading files…", tokens, reading);
    }
    if let Some(error) = &session.patch_error {
        return container(label_text(error, tokens.accent_primary, reading))
            .padding([8, 12])
            .into();
    }
    if session.patches.is_empty() {
        return muted_note("No files in this commit", tokens, reading);
    }

    let (total_added, total_removed) = session.patches.iter().fold((0, 0), |(a, r), patch| {
        let (added, removed) = patch_stats(patch);
        (a + added, r + removed)
    });
    let count = session.patches.len();
    let commit = match selection {
        Selection::Commit { id } => Some(id.as_str()),
        Selection::Tag { commit_id, .. } | Selection::Stash { commit_id, .. } => Some(commit_id.as_str()),
        _ => None,
    };
    let heading = row![
        select_label(&format!("{count} {}", if count == 1 { "file" } else { "files" }), tokens.text_secondary, tokens, reading),
        select_label(&format!("+{total_added}"), tokens.added, tokens, reading),
        select_label(&format!("−{total_removed}"), tokens.removed, tokens, reading),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let mut tree = column![container(heading).padding([4, 8])].spacing(0).padding([2, 4]);
    let paths = session.patches.iter().map(|patch| patch.path.as_str());
    let selected_folder = session.diff_folder().map(|folder| folder.path.as_str());
    for data in path_rows(FILES_SCOPE, paths, |key| session.ref_folder_open(key)) {
        // A drag over a name selects in it; only a press that stays put selects the folder or
        // shows the file. The chevron alone folds.
        tree = tree.push(steady(match data {
            RefRow::Folder { key, label, depth, open, leaves } => {
                let folder = key.strip_prefix(FILES_KEY).unwrap_or(&key).to_string();
                let selected = selected_folder == Some(folder.as_str());
                tree_row_with(
                    depth,
                    Some(glyph(Icon::fold(open), reading.size, tokens.text_muted, &reading)),
                    Some(Message::ToggleRefFolder(key)),
                    Some(glyph(if open { Icon::FolderOpened } else { Icon::Folder }, reading.size, tokens.text_muted, &reading)),
                    row![
                        // Whole names, wrapping when the column is narrow.
                        container(linked_name(label.clone(), tokens.text_secondary, tokens, reading)).width(Length::Fill),
                        label_text(&leaves.to_string(), tokens.text_muted, reading),
                    ]
                    .spacing(6)
                    .into(),
                    selected,
                    Some(Message::DiffFolderClicked(folder.clone())),
                    Some(ContextTarget::CommitFolder { path: folder }),
                    tokens,
                    reading,
                )
            }
            RefRow::Leaf { name, label, depth } => {
                let patch = session.patches.iter().find(|patch| patch.path == name);
                let (added, removed) = patch.map(patch_stats).unwrap_or((0, 0));
                let binary = patch.is_some_and(|patch| patch.binary);
                let focused = session.focused_diff_path.as_deref() == Some(name.as_str());
                let kind = patch.map(patch_kind);
                let ink = kind.map_or(tokens.text_primary, |kind| tokens.change_ink(kind));
                let mark = match kind {
                    Some(kind) => super::chrome::kind_badge(kind, tokens, reading),
                    None => glyph(Icon::File, reading.size, tokens.text_muted, &reading),
                };
                let mut line = row![
                    mark,
                    container(linked_name(label.clone(), ink, tokens, reading)).width(Length::Fill),
                ]
                    .spacing(6)
                    .align_y(Alignment::Center);
                if binary {
                    line = line.push(label_text("binary", tokens.text_muted, reading));
                } else {
                    if added > 0 {
                        line = line.push(label_text(&format!("+{added}"), tokens.added, reading));
                    }
                    if removed > 0 {
                        line = line.push(label_text(&format!("−{removed}"), tokens.removed, reading));
                    }
                }
                let menu = commit.map(|commit| ContextTarget::CommitFile { commit: commit.to_string(), path: name.clone() });
                tree_row(depth, None, None, line.into(), focused, Message::FocusDiffPath(name), menu, tokens, reading)
            }
        }));
    }
    tree.into()
}

/// "N files in M commits", then every file any of the selected commits changed, once, folded
/// into folders. A press on a file shows its one net diff across them.
fn several_files_tree<'a>(app: &'a GitApp, commits: usize, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let session = app.session();
    let Some(span) = &session.commit_span else {
        return muted_note("Loading files…", tokens, reading);
    };
    if let Some(error) = &span.error {
        return container(select_full_text(error.clone(), reading.font, reading.size, tokens.accent_primary, tokens)).padding([8, 12]).into();
    }
    let Some(read) = &span.read else {
        return muted_note("Loading files…", tokens, reading);
    };
    let heading = select_label(&crate::commit_span::tree_header(read.files.len(), commits), tokens.text_secondary, tokens, reading);
    let mut tree = column![container(heading).padding([4, 8])].spacing(0).padding([2, 4]);
    // Looked up by path once per draw, not once per row.
    let status: std::collections::HashMap<&str, core_domain::FileStatus> = read.files.iter().map(|file| (file.path.as_str(), file.status)).collect();
    let paths = read.files.iter().map(|file| file.path.as_str());
    for data in path_rows(FILES_SCOPE, paths, |key| session.ref_folder_open(key)) {
        tree = tree.push(steady(match data {
            // The chevron alone folds, as for one commit. A folder of several commits cannot be
            // selected: their diff is read one file at a time.
            RefRow::Folder { key, label, depth, open, leaves } => tree_row_with(
                depth,
                Some(glyph(Icon::fold(open), reading.size, tokens.text_muted, &reading)),
                Some(Message::ToggleRefFolder(key)),
                Some(glyph(if open { Icon::FolderOpened } else { Icon::Folder }, reading.size, tokens.text_muted, &reading)),
                row![
                    container(linked_name(label.clone(), tokens.text_secondary, tokens, reading)).width(Length::Fill),
                    label_text(&leaves.to_string(), tokens.text_muted, reading),
                ]
                .spacing(6)
                .into(),
                false,
                None,
                None,
                tokens,
                reading,
            ),
            RefRow::Leaf { name, label, depth } => {
                let kind = status.get(name.as_str()).map(|status| match status {
                    core_domain::FileStatus::Added => core_domain::ChangeKind::Added,
                    core_domain::FileStatus::Deleted => core_domain::ChangeKind::Deleted,
                    core_domain::FileStatus::Renamed => core_domain::ChangeKind::Renamed,
                    _ => core_domain::ChangeKind::Modified,
                });
                let focused = session.focused_diff_path.as_deref() == Some(name.as_str());
                let ink = kind.map_or(tokens.text_primary, |kind| tokens.change_ink(kind));
                let mark = match kind {
                    Some(kind) => super::chrome::kind_badge(kind, tokens, reading),
                    None => glyph(Icon::File, reading.size, tokens.text_muted, &reading),
                };
                let line = row![mark, container(linked_name(label.clone(), ink, tokens, reading)).width(Length::Fill)]
                    .spacing(6)
                    .align_y(Alignment::Center);
                tree_row(depth, None, None, line.into(), focused, Message::FocusDiffPath(name), None, tokens, reading)
            }
        }));
    }
    tree.into()
}

/// Several commits selected: how many, from when to when, by whom, and each by its short id and
/// subject. All of it can be selected and copied.
fn several_details<'a>(app: &'a GitApp, commits: usize, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let session = app.session();
    let mut body = column![].spacing(6).padding([8, 12]).width(Length::Fill);
    body = body.push(pane_title(SUMMARY, tokens, reading)).push(subject(&format!("{commits} commits"), tokens, reading));
    let Some(read) = session.commit_span.as_ref().and_then(|span| span.read.as_ref()) else {
        // Being read, or it failed: the tree under this says which.
        return body.into();
    };
    let dates = reading.dates();
    if let Some((first, last)) = crate::commit_span::date_range(&read.picked) {
        let when = if first == last { dates.full_date(first) } else { format!("{} to {}", dates.full_date(first), dates.full_date(last)) };
        body = body.push(field("Dates", when, tokens, reading));
    }
    body = body.push(field("Authors", crate::commit_span::authors(&read.picked).join(", "), tokens, reading));
    body = body.push(pane_title(COMMITS, tokens, reading));
    for commit in read.picked.iter().take(crate::commit_span::LISTED_COMMITS) {
        body = body.push(
            row![
                select_text(short_hash(&commit.id), reading.mono, reading.mono_size, tokens.accent_primary, tokens),
                container(select_full_text(commit.summary.clone(), reading.font, reading.size, tokens.text_secondary, tokens)).width(Length::Fill),
            ]
            .spacing(8)
            .align_y(Alignment::Start),
        );
    }
    // A very long selection is not drawn row by row; the count says what is not listed, and
    // "Copy ids" on the rows' menu has them all.
    if let Some(more) = read.picked.len().checked_sub(crate::commit_span::LISTED_COMMITS).filter(|more| *more > 0) {
        body = body.push(select_label(&format!("and {more} more"), tokens.text_muted, tokens, reading));
    }
    body.into()
}

/// A folder's or a file's name in a row that is itself a button: whole, wrapping, selectable.
fn linked_name<'a>(name: String, ink: iced::Color, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    select_text(name, reading.font, reading.size, ink, tokens).wrapping(Wrapping::WordOrGlyph).linked().into()
}

/// Subject, hash, author, date, parents and refs, as the JetBrains details pane lists them.
fn details<'a>(app: &'a GitApp, selection: &Selection, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let session = app.session();
    let commit_id = match selection {
        Selection::Commit { id } => Some(id.as_str()),
        Selection::Tag { commit_id, .. } => Some(commit_id.as_str()),
        _ => None,
    };
    let commit = commit_id.and_then(|id| session.commit(id));
    let mut body = column![].spacing(6).padding([8, 12]).width(Length::Fill);

    match selection {
        Selection::Stash { index, message, .. } => {
            body = body
                .push(subject(message, tokens, reading))
                .push(field("Stash", format!("stash@{{{index}}}"), tokens, reading))
                .push(select_label("Tracked changes against the commit it was taken on.", tokens.text_muted, tokens, reading));
            return body.into();
        }
        Selection::Tag { name, .. } => {
            body = body.push(field("Tag", name.clone(), tokens, reading));
        }
        _ => {}
    }
    let Some(commit) = commit else {
        let id = commit_id.unwrap_or_default();
        return body
            .push(field("Commit", id.to_string(), tokens, reading))
            .push(label_text("Not in the loaded history.", tokens.text_muted, reading))
            .into();
    };
    let (summary, description) = crate::commit_panel::split_message(&commit.message);
    body = body.push(pane_title(SUMMARY, tokens, reading)).push(subject(summary, tokens, reading));
    if !description.is_empty() {
        body = body
            .push(pane_title(DESCRIPTION, tokens, reading))
            .push(select_full_text(description, reading.font, reading.size, tokens.text_secondary, tokens));
    }
    let dates = reading.dates();
    let mut chips = row![
        chip(Icon::Commit, short_hash(&commit.id).to_string(), tokens.text_secondary, tokens, reading),
        chip(Icon::Account, commit.author.clone(), tokens.text_secondary, tokens, reading),
        chip(Icon::Target, dates.full_date(commit.timestamp), tokens.text_secondary, tokens, reading),
    ]
    .spacing(CHIP_SPACING);
    // The patches are those of what is selected, which is this commit.
    let stats = crate::commit_panel::stats(&session.patches);
    if stats.files > 0 {
        let files = if stats.files == 1 { "1 file".to_string() } else { format!("{} files", stats.files) };
        chips = chips
            .push(chip(Icon::File, files, tokens.text_secondary, tokens, reading))
            .push(chip(Icon::Add, stats.added.to_string(), tokens.added, tokens, reading))
            .push(chip(Icon::Remove, stats.removed.to_string(), tokens.removed, tokens, reading));
    }
    for pill in refs_at(&commit.id, &session.state.branches, &session.state.tags, &app.worktree_catalogue, &session.path) {
        chips = chips.push(chip(Icon::Branch, pill.label, tokens.accent_primary, tokens, reading));
    }
    // The whole id, where the chip has only its start: a double click takes all of it.
    body = body
        .push(pane_title(OVERVIEW, tokens, reading))
        .push(chips.wrap())
        .push(select_full_text(commit.id.clone(), reading.mono, reading.mono_size, tokens.text_muted, tokens));
    let parents: Vec<&Commit> = commit.parent_ids.iter().filter_map(|id| session.commit(id)).collect();
    let children = crate::commit_panel::children(&session.state.commits, &commit.id);
    for (title, linked) in [(PARENTS, parents), (CHILDREN, children)] {
        if linked.is_empty() {
            continue;
        }
        body = body.push(pane_title(title, tokens, reading));
        for other in linked {
            body = body.push(commit_link(other, tokens, reading));
        }
    }
    body.into()
}

/// A fact about the commit, as an icon and a value in a small box.
fn chip<'a>(icon: Icon, value: String, ink: iced::Color, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    container(row![glyph(icon, reading.size, ink, &reading), select_label(&value, ink, tokens, reading)].spacing(4).align_y(Alignment::Center))
        .padding(CHIP_PADDING)
        .style(move |_| container::Style {
            border: iced::Border { color: tokens.border, width: 1.0, radius: tokens.radius.tag.into() },
            ..container::Style::default()
        })
        .into()
}

/// Another commit, by its short hash and summary. A click looks at it, as a click on its row does;
/// a drag selects in the hash or in the summary and is no click.
fn commit_link<'a>(commit: &Commit, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let (summary, _) = crate::commit_panel::split_message(&commit.message);
    let line = row![
        select_text(short_hash(&commit.id), reading.mono, reading.mono_size, tokens.accent_primary, tokens).linked(),
        container(super::chrome::one_line(
            select_text(summary, reading.font, reading.size, tokens.text_secondary, tokens).linked(),
            reading.size,
            Length::Shrink,
        ))
        .width(Length::Fill)
        .clip(true),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    steady(
        iced::widget::button(line)
            .padding([2, 6])
            .width(Length::Fill)
            .on_press(Message::Select(Selection::Commit { id: commit.id.clone() }))
            .style(move |_theme, status| super::chrome::bordered_button(tokens, status, true, false)),
    )
    .into()
}

fn subject<'a>(message: &str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    select_text(message, reading.font, reading.size + 1.0, tokens.text_primary, tokens).wrapping(Wrapping::Word).into()
}

/// "Label  value"; a long value (every ref at the commit, say) wraps rather than being cut.
/// Copy hash lives on the commit's right-click menu.
fn field<'a>(label: &'static str, value: String, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    row![
        container(label_text(label, tokens.text_muted, reading)).width(Length::Fixed(56.0)),
        container(select_full_text(value, reading.font, reading.size, tokens.text_secondary, tokens)).width(Length::Fill),
    ]
    .spacing(8)
    .align_y(Alignment::Start)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::RepoStatus;

    fn clean_status() -> RepoStatus {
        RepoStatus {
            staged_files: vec![],
            unstaged_files: vec![],
            untracked_files: vec![],
            tracking: None,
            head_commit_id: None,
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        }
    }

    fn dirty_status() -> RepoStatus {
        RepoStatus {
            staged_files: vec![],
            unstaged_files: vec!["a.rs".into()],
            untracked_files: vec![],
            tracking: None,
            head_commit_id: None,
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        }
    }

    #[test]
    fn wip_block_hidden_when_clean() {
        assert!(!show_wip_block(None));
        assert!(!show_wip_block(Some(&clean_status())));
    }

    #[test]
    fn wip_block_shown_when_dirty() {
        assert!(show_wip_block(Some(&dirty_status())));
    }

    #[test]
    fn only_history_objects_replace_the_working_tree() {
        assert!(shows_object(&Selection::Commit { id: "abc".into() }));
        assert!(shows_object(&Selection::Tag { name: "v1".into(), commit_id: "abc".into() }));
        assert!(shows_object(&Selection::Stash { index: 0, message: "wip".into(), commit_id: "abc".into() }));
        assert!(!shows_object(&Selection::Branch { name: "main".into(), current: false }));
    }
}
