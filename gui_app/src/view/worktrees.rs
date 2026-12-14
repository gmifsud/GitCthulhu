//! The create / remove worktree dialogs. The worktree rows are in the Explorer
//! (`view/explorer.rs`) and the tab strip; they draw the sidebar model.
//!
//! Remove is only offered from a worktree's menu, never from a tab's `×`, and never for the main
//! worktree.

use crate::app::{Message, WorktreePrompt};
use crate::sidebar::DETACHED;
use crate::theme::DesignTokens;
use iced::widget::{column, container, row, text, text_input};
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
        WorktreePrompt::Remove {
            path,
            branch,
            force,
        } => remove_card(path, branch, *force, busy, tokens, reading),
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

const REMOVE_WIDTH: f32 = 460.0;

fn remove_card<'a>(
    path: &'a str,
    branch: &'a str,
    force: bool,
    busy: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> iced::widget::Column<'a, Message> {
    let branch = if branch.is_empty() { DETACHED } else { branch };
    let room = REMOVE_WIDTH - tokens.space.dialog_inset * 2.0;
    let path = crate::text_measure::break_at_folders(&crate::session::shown_path(path), reading.mono, reading.size, room);
    column![
        heading("Remove this worktree?", tokens, reading),
        text(path)
            .font(reading.mono)
            .size(reading.size)
            .style(move |_| text::Style {
                color: Some(tokens.accent_primary),
            }),
        body_text(format!("Branch: {branch}"), tokens, reading),
        body_text(
            "The folder is deleted from disk. Closing its tab does not do this. A worktree with uncommitted changes needs Force.",
            tokens,
            reading,
        ),
        tick_box("Force remove (discards uncommitted changes)", force, tokens, reading)
            .on_toggle(Message::WorktreeForceToggled),
        row![
            accent_button(
                "Remove",
                Message::ConfirmRemoveWorktree { force },
                !busy,
                tokens,
                reading,
            ),
            command_button("Cancel", Message::CancelWorktree, true, tokens, reading),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(12)
    .padding(tokens.space.dialog_inset)
    .width(Length::Fixed(REMOVE_WIDTH))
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
