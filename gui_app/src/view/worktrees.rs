//! The create / remove worktree dialogs. The worktree rows are in the Explorer
//! (`view/explorer.rs`) and the tab strip; they draw the sidebar model.
//!
//! Remove is only offered from a worktree's menu, never from a tab's `×`, and never for the main
//! worktree.

use crate::app::{Message, WorktreePrompt};
use crate::sidebar::DETACHED;
use crate::theme::DesignTokens;
use crate::worktree_removal::{RemovalCheck, RemovePrompt};
use core_domain::WorktreeLosses;
use iced::widget::{column, container, row, scrollable, text, text_input};
use iced::{Alignment, Background, Border, Element, Length, Shadow, Theme};

use super::chrome::{accent_button, command_button, field_style, tick_box, Reading};

/// The create or remove dialog. `error` is git's last message, shown here because the status
/// bar sits behind the dialog.
pub(super) fn worktree_prompt<'a>(
    prompt: &'a WorktreePrompt,
    error: Option<&'a str>,
    busy: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let mut card = match prompt {
        WorktreePrompt::Create {
            path,
            branch,
            create_branch,
            start_point,
        } => create_card(
            path,
            branch,
            *create_branch,
            start_point.as_deref(),
            busy,
            tokens,
            reading,
        ),
        WorktreePrompt::Remove(prompt) => remove_card(prompt, busy, tokens, reading),
    };
    if let Some(error) = error {
        card = card.push(
            text(error.to_string())
                .font(reading.font)
                .size(reading.size)
                .style(move |_| text::Style {
                    color: Some(tokens.accent_primary),
                }),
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

fn create_card<'a>(
    path: &'a str,
    branch: &'a str,
    create_branch: bool,
    start_point: Option<&'a str>,
    busy: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> iced::widget::Column<'a, Message> {
    let absolute = std::path::Path::new(path.trim()).is_absolute();
    let ready = absolute && !branch.trim().is_empty() && !busy;
    let mut card = column![
        heading("New worktree", tokens, reading),
        body_text(
            "Adds a linked checkout of this repository. Its tab opens when git finishes.",
            tokens,
            reading,
        ),
        row![
            text_input("Absolute folder path", path)
                .on_input(Message::WorktreePathChanged)
                .padding(6)
                .width(Length::Fill)
                .style(field_style(tokens)),
            command_button(
                "Browse…",
                Message::ChooseWorktreeFolder,
                !busy,
                tokens,
                reading,
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(12)
    .padding(tokens.space.dialog_inset)
    .width(Length::Fixed(460.0));
    if !path.trim().is_empty() && !absolute {
        card = card.push(body_text(
            "Use an absolute path, such as D:\\Repos\\feature.",
            tokens,
            reading,
        ));
    }
    card = card.push(
        text_input(
            if create_branch {
                "New branch name"
            } else {
                "Existing local branch"
            },
            branch,
        )
        .on_input(Message::WorktreeBranchChanged)
        .padding(6)
        .width(Length::Fill)
        .style(field_style(tokens)),
    );
    let create_label = match start_point {
        Some(tip) => format!(
            "Create this branch at {}",
            crate::selection::short_hash(tip)
        ),
        None => "Create this branch at HEAD".to_string(),
    };
    card = card.push(
        tick_box(create_label, create_branch, tokens, reading).on_toggle(Message::WorktreeCreateBranchToggled),
    );
    if let Some(tip) = start_point {
        card = card.push(body_text(
            format!("Start tip: {tip}"),
            tokens,
            reading,
        ));
    }
    card.push(
        row![
            accent_button(
                "Create",
                Message::ConfirmCreateWorktree,
                ready,
                tokens,
                reading,
            ),
            command_button("Cancel", Message::CancelWorktree, true, tokens, reading),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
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
    let path = crate::text_measure::break_at_folders(&crate::session::shown_path(&prompt.path), reading.mono, reading.size, room);
    let left = prompt.check == RemovalCheck::FolderLeft;
    let mut card = column![
        heading(if left { "The folder is still there" } else { "Remove this worktree?" }, tokens, reading),
        text(path).font(reading.mono).size(reading.size).style(move |_| text::Style { color: Some(tokens.accent_primary) }),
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
                text(lines.join("\n")).font(reading.mono).size(reading.size).style(move |_| text::Style { color: Some(tokens.text_secondary) }),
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
