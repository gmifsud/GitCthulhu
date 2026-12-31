//! The create / remove worktree dialogs. The worktree rows are in the Explorer
//! (`view/explorer.rs`) and the tab strip; they draw the sidebar model.
//!
//! Remove is only offered from a worktree's menu, never from a tab's `×`, and never for the main
//! worktree.

use crate::app::{Message, WorktreePrompt};
use crate::sidebar::DETACHED;
use crate::theme::DesignTokens;
use crate::worktree_removal::{RemovalCheck, RemovePrompt};
use crate::new_worktree::{CreatePrompt, Read, Upkeep};
use crate::palette::PalettePurpose;
use core_domain::{folder_name, WorktreeBranch, WorktreeFault, WorktreeLosses};
use iced::widget::{column, container, row, scrollable, text, text_input};
use iced::{Alignment, Background, Border, Element, Length, Shadow, Theme};

use super::chrome::{accent_button, command_button, field_style, tick_box, Reading};

/// The create or remove dialog. `error` is git's last message, shown here because the status
/// bar sits behind the dialog. `set` names the workspace a new worktree can join.
pub(super) fn worktree_prompt<'a>(
    prompt: &'a WorktreePrompt,
    set: Option<&'a str>,
    names: &'a core_domain::SidebarSettings,
    error: Option<&'a str>,
    busy: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let mut card = match prompt {
        WorktreePrompt::Create(prompt) => create_card(prompt, set, names, busy, tokens, reading),
        WorktreePrompt::Remove(prompt) => remove_card(prompt, busy, tokens, reading),
    };
    if let Some(error) = error {
        card = card.push(
            problem_text(error, tokens, reading),
        );
    }
    modal(card, tokens)
}

fn heading<'a>(
    label: &'static str,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    text(label)
        .font(reading.font)
        .size(reading.size + 2.0)
        .style(move |_| text::Style {
            color: Some(tokens.text_primary),
        })
        .into()
}

fn body_text<'a>(
    label: impl Into<String>,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    text(label.into())
        .font(reading.font)
        .size(reading.size)
        .style(move |_| text::Style {
            color: Some(tokens.text_secondary),
        })
        .into()
}

/// In the colour every problem has in the dialogs. Words with no blank, such as a path, break too.
fn problem_text<'a>(label: impl Into<String>, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    super::chrome::full_text(label.into(), reading.font, reading.size, tokens.accent_primary)
}

const CREATE_WIDTH: f32 = 760.0;
const FIELD_LABELS: [&str; 3] = ["Repository", "Branch", "Folder"];
const FIELD_GAP: f32 = 12.0;
const FIELD_PAD: f32 = 6.0;
const BROWSE: &str = "Browse…";

fn field_label_width(reading: Reading) -> f32 {
    FIELD_LABELS.iter().map(|label| crate::text_measure::width(label, reading.font, reading.size)).fold(0.0, f32::max).ceil() + 1.0
}

/// A field: its label, its box and button, and what there is to say of it below.
fn field<'a>(
    label: &'static str,
    input: Element<'a, Message>,
    button: Element<'a, Message>,
    below: Vec<Element<'a, Message>>,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let mut lines = column![row![input, button].spacing(8).align_y(Alignment::Center)].spacing(6).width(Length::Fill);
    for line in below {
        lines = lines.push(line);
    }
    // The label sits level with the text in the box.
    let label = container(body_text(label, tokens, reading)).padding([6, 0]).width(Length::Fixed(field_label_width(reading)));
    row![label, lines].spacing(FIELD_GAP).into()
}

/// What was picked, in a box that opens its list when it is pressed.
fn picked_box<'a>(value: String, chosen: bool, pick: Option<Message>, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let ink = if chosen { tokens.text_primary } else { tokens.text_muted };
    let base = container(super::chrome::full_text(value, reading.font, reading.size, ink))
        .padding(6)
        .width(Length::Fill)
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_app)),
            border: Border { color: tokens.border, width: 1.0, radius: tokens.radius.control.into() },
            ..container::Style::default()
        });
    match pick {
        Some(message) => iced::widget::mouse_area(base).on_press(message).interaction(iced::mouse::Interaction::Pointer).into(),
        None => base.into(),
    }
}

/// A problem, and what puts it right.
fn fault_lines<'a>(
    message: String,
    fixes: Vec<(String, Message)>,
    busy: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let mut lines = column![problem_text(message, tokens, reading)].spacing(6).width(Length::Fill);
    if !fixes.is_empty() {
        let buttons = fixes.into_iter().map(|(label, message)| command_button(label, message, !busy, tokens, reading));
        lines = lines.push(iced::widget::Row::with_children(buttons).spacing(8).wrap());
    }
    lines.into()
}

/// The ways out of a fault: a button's label and what it does.
fn fixes(fault: &WorktreeFault, prompt: &CreatePrompt) -> Vec<(String, Message)> {
    let upkeep = |path: &str, upkeep| Message::WorktreeUpkeep { repository: prompt.repository.clone(), path: path.to_string(), upkeep };
    match fault {
        WorktreeFault::OpenAt { path, .. } => vec![("Open that worktree".to_string(), Message::OpenHoldingWorktree(path.clone()))],
        WorktreeFault::HeldByMissing { path, .. } | WorktreeFault::FolderRecorded(path) => vec![
            ("Create it again".to_string(), upkeep(path, Upkeep::CreateAgain)),
            ("Clear its record".to_string(), upkeep(path, Upkeep::ClearRecord)),
        ],
        WorktreeFault::BranchExists(name) => {
            vec![("Use that branch".to_string(), Message::WorktreeBranchPicked(WorktreeBranch::Existing(name.clone())))]
        }
        WorktreeFault::NoSuchBranch(name) => vec![(
            "Make it a new branch".to_string(),
            Message::WorktreeBranchPicked(WorktreeBranch::New { name: name.clone(), start: prompt.start() }),
        )],
        WorktreeFault::FolderTaken { free: Some(free), .. } => {
            vec![(format!("Use {}", folder_name(free)), Message::WorktreePathSuggested(free.clone()))]
        }
        _ => Vec::new(),
    }
}

fn create_card<'a>(
    prompt: &'a CreatePrompt,
    set: Option<&'a str>,
    names: &'a core_domain::SidebarSettings,
    busy: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> iced::widget::Column<'a, Message> {
    let read = matches!(prompt.choices, Read::Done(_));
    let pick = |purpose, enabled: bool| (enabled && !busy).then_some(Message::PickForWorktree(purpose));
    let choose = |label, purpose, enabled: bool| {
        command_button(label, Message::PickForWorktree(purpose), enabled && !busy, tokens, reading)
    };
    let faults = prompt.faults();
    let about = |folder: bool| -> Vec<Element<'a, Message>> {
        faults
            .iter()
            .filter(|fault| fault.is_folder() == folder)
            .map(|fault| fault_lines(fault.message(), fixes(fault, prompt), busy, tokens, reading))
            .collect()
    };

    let mut repository_lines = vec![super::chrome::full_text(
        crate::session::shown_path(&prompt.repository),
        reading.font,
        reading.size,
        tokens.text_muted,
    )];
    if let Read::Failed(error) = &prompt.choices {
        repository_lines.push(problem_text(format!("Its branches could not be read. {error}"), tokens, reading));
    }

    let mut branch_lines = about(false);
    if branch_lines.is_empty() {
        branch_lines.push(match (&prompt.choices, prompt.branch_note()) {
            (Read::Running(_), _) => body_text("Reading the branches…", tokens, reading),
            (_, Some(note)) => body_text(note, tokens, reading),
            (_, None) => body_text("Pick one from the list, or type a new branch's name there.", tokens, reading),
        });
    }
    if matches!(prompt.branch, Some(WorktreeBranch::New { .. })) {
        branch_lines.push(row![choose("Start from another…", PalettePurpose::WorktreeStart, read)].into());
    }

    let mut folder_lines = about(true);
    if let Some(other) = &prompt.folder_of {
        folder_lines.insert(
            0,
            fault_lines(
                format!(
                    "This folder is for {} worktrees, but you chose {}.",
                    names.name_of(other),
                    names.name_of(&prompt.repository)
                ),
                vec![(format!("Make it for {}", names.name_of(other)), Message::WorktreeRepositoryPicked(other.clone()))],
                busy,
                tokens,
                reading,
            ),
        );
    }
    // The field shows a long path from its start, and the end is what tells it apart.
    // What the label, the button, the gaps and the paddings leave it.
    let button = crate::text_measure::width(BROWSE, reading.font, reading.size) + 12.0 + 8.0;
    let room = CREATE_WIDTH - tokens.space.dialog_inset * 2.0 - field_label_width(reading) - FIELD_GAP - button - FIELD_PAD * 2.0;
    if folder_lines.is_empty() && !crate::text_measure::fits_on_one_line(&prompt.path, reading.font, reading.size, room) {
        folder_lines.push(super::chrome::full_text(prompt.path.clone(), reading.font, reading.size, tokens.text_muted));
    }
    if let Read::Failed(error) = &prompt.check {
        folder_lines.push(problem_text(format!("This could not be checked. {error}"), tokens, reading));
    }

    let branch = prompt.branch.as_ref().map(WorktreeBranch::name);
    let mut card = column![
        heading("New worktree", tokens, reading),
        field(
            FIELD_LABELS[0],
            picked_box(
                names.name_of(&prompt.repository).to_string(),
                true,
                pick(PalettePurpose::WorktreeRepository, true),
                tokens,
                reading
            ),
            choose("Change…", PalettePurpose::WorktreeRepository, true),
            repository_lines,
            tokens,
            reading,
        ),
        field(
            FIELD_LABELS[1],
            picked_box(
                branch.unwrap_or("No branch chosen").to_string(),
                branch.is_some(),
                pick(PalettePurpose::WorktreeBranch, read),
                tokens,
                reading,
            ),
            choose("Choose…", PalettePurpose::WorktreeBranch, read),
            branch_lines,
            tokens,
            reading,
        ),
        field(
            FIELD_LABELS[2],
            text_input("Filled in from the branch", &prompt.path)
                .on_input_maybe((!busy).then_some(Message::WorktreePathChanged))
                .font(reading.font)
                .size(reading.size)
                .padding(FIELD_PAD)
                .width(Length::Fill)
                .style(field_style(tokens))
                .into(),
            command_button(BROWSE, Message::ChooseWorktreeFolder, !busy, tokens, reading),
            folder_lines,
            tokens,
            reading,
        ),
    ]
    .spacing(14)
    .padding(tokens.space.dialog_inset)
    .width(Length::Fixed(CREATE_WIDTH));
    if let Some(set) = set {
        card = card.push(
            tick_box(format!("Add to {set}"), prompt.add_to_set, tokens, reading).on_toggle(Message::WorktreeAddToSetToggled),
        );
    }
    card = card.push(
        tick_box("Open its tab when ready", prompt.open_tab, tokens, reading).on_toggle(Message::WorktreeOpenTabToggled),
    );
    let mut buttons = row![
        accent_button("Create", Message::ConfirmCreateWorktree, prompt.ready() && !busy, tokens, reading),
        command_button("Cancel", Message::CancelWorktree, true, tokens, reading),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if busy {
        buttons = buttons.push(body_text("Working…", tokens, reading));
    }
    card.push(buttons)
}

const REMOVE_WIDTH: f32 = 560.0;
/// Tallest the list of what would go is drawn; the rest scrolls.
const LOSSES_HEIGHT: f32 = 260.0;
/// Most names drawn of each kind; the rest are counted.
const NAMES_SHOWN: usize = 100;

fn remove_card<'a>(
    prompt: &'a RemovePrompt,
    busy: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> iced::widget::Column<'a, Message> {
    let branch = if prompt.branch.is_empty() { DETACHED } else { &prompt.branch };
    let room = REMOVE_WIDTH - tokens.space.dialog_inset * 2.0;
    let path = crate::text_measure::break_at_folders(&crate::session::shown_path(&prompt.path), reading.mono, reading.mono_size, room);
    let left = prompt.check == RemovalCheck::FolderLeft;
    let mut card = column![
        heading(if left { "The folder is still there" } else { "Remove this worktree?" }, tokens, reading),
        text(path).font(reading.mono).size(reading.mono_size).style(move |_| text::Style { color: Some(tokens.accent_primary) }),
    ]
    .spacing(12)
    .padding(tokens.space.dialog_inset)
    .width(Length::Fixed(REMOVE_WIDTH));

    if !left {
        card = card.push(body_text(format!("Branch: {branch}"), tokens, reading));
    }
    match &prompt.check {
        RemovalCheck::Reading => card = card.push(body_text("Looking for files that would be lost…", tokens, reading)),
        RemovalCheck::Failed(error) => {
            card = card.push(body_text(
                format!("What it holds could not be read, so files may be lost that are not named here. {error}"),
                tokens,
                reading,
            ));
        }
        RemovalCheck::FolderLeft => {
            card = card.push(body_text(
                "Git has removed the worktree, but a program has a file in its folder open. Close that program, then delete what is left.",
                tokens,
                reading,
            ));
        }
        RemovalCheck::Ready(losses) => {
            let sections = loss_sections(losses);
            card = card.push(body_text(
                if sections.is_empty() {
                    "The folder is deleted from disk. Everything in it is committed to a branch, so no work is lost."
                } else {
                    "The folder is deleted from disk. It holds work that is nowhere else:"
                },
                tokens,
                reading,
            ));
            if !sections.is_empty() {
                card = card.push(loss_list(sections, tokens, reading));
            }
            if !losses.commits.is_empty() {
                card = card.push(body_text("Keep the commits on a new branch (clear the name to let them go):", tokens, reading));
                card = card.push(
                    text_input("Branch name", &prompt.keep_on)
                        .on_input(Message::WorktreeKeepBranchChanged)
                        .font(reading.font)
                        .size(reading.size)
                        .padding(6)
                        .width(Length::Fill)
                        .style(field_style(tokens)),
                );
            }
        }
    }
    if prompt.needs_agreement() {
        let label = match &prompt.check {
            RemovalCheck::Failed(_) => "Delete it anyway",
            RemovalCheck::Ready(losses) if !losses.commits.is_empty() && !prompt.keep_on.trim().is_empty() => "Delete the files listed",
            _ => "Delete everything listed",
        };
        card = card.push(
            tick_box(format!("{label}. This cannot be undone."), prompt.agreed, tokens, reading).on_toggle(Message::WorktreeForceToggled),
        );
    }
    let ready = prompt.request().is_some() && !busy;
    card.push(
        row![
            accent_button(
                if left { "Delete the folder" } else { "Remove" },
                Message::ConfirmRemoveWorktree,
                ready,
                tokens,
                reading,
            ),
            command_button(if left { "Leave it" } else { "Cancel" }, Message::CancelWorktree, true, tokens, reading),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
}

/// A title and the lines under it, for each kind of loss there is.
fn loss_sections(losses: &WorktreeLosses) -> Vec<(String, Vec<String>)> {
    let commits: Vec<String> = losses
        .commits
        .iter()
        .map(|commit| format!("{} {}", crate::selection::short_hash(&commit.id), commit.subject))
        .collect();
    [
        ("Uncommitted files", losses.uncommitted.clone()),
        ("Files git ignores", losses.ignored.clone()),
        ("Submodules, with any commits not pushed from them", losses.submodules.clone()),
        ("Commits on no branch", commits),
    ]
    .into_iter()
    .filter(|(_, lines)| !lines.is_empty())
    .map(|(title, mut lines)| {
        let count = lines.len();
        if count > NAMES_SHOWN {
            lines.truncate(NAMES_SHOWN);
            lines.push(format!("and {} more", count - NAMES_SHOWN));
        }
        (format!("{title} ({count})"), lines)
    })
    .collect()
}

fn loss_list<'a>(sections: Vec<(String, Vec<String>)>, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let mut list = column![].spacing(8).width(Length::Fill);
    for (title, lines) in sections {
        list = list.push(
            column![
                text(title).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(tokens.text_primary) }),
                text(lines.join("\n")).font(reading.mono).size(reading.mono_size).style(move |_| text::Style { color: Some(tokens.text_secondary) }),
            ]
            .spacing(2),
        );
    }
    container(scrollable(container(list).padding([8, 12])).style(super::chrome::scroll_style(tokens)))
        .width(Length::Fill)
        .max_height(LOSSES_HEIGHT)
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_app)),
            border: Border { color: tokens.border, width: 1.0, radius: tokens.radius.control.into() },
            ..container::Style::default()
        })
        .into()
}

fn modal<'a>(
    card: iced::widget::Column<'a, Message>,
    tokens: DesignTokens,
) -> Element<'a, Message> {
    container(
        container(card).style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_sidebar)),
            text_color: Some(tokens.text_primary),
            border: Border {
                color: tokens.border,
                width: 1.0,
                radius: tokens.radius.dialog.into(),
            },
            shadow: tokens.shadow.popup,
        }),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .center_x(Length::Fill)
    .center_y(Length::Fill)
    .style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(tokens.bg_app)),
        text_color: Some(tokens.text_primary),
        border: Border::default(),
        shadow: Shadow::default(),
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_of_loss_is_titled_with_its_whole_count() {
        let losses = WorktreeLosses {
            ignored: (0..NAMES_SHOWN + 5).map(|n| format!("{n}.log")).collect(),
            commits: vec![core_domain::LooseCommit { id: "ab12cd34ef".into(), subject: "Fix".into() }],
            ..Default::default()
        };
        let sections = loss_sections(&losses);
        let titles: Vec<_> = sections.iter().map(|(title, _)| title.as_str()).collect();
        assert_eq!(titles, ["Files git ignores (105)", "Commits on no branch (1)"]);
        assert_eq!(sections[0].1.last().map(String::as_str), Some("and 5 more"));
    }
}
