use crate::app::{HistoryPrompt, Message, StashPrompt, STASH_MESSAGE_ID};
use crate::theme::DesignTokens;
use core_domain::ResetMode;
use iced::widget::{column, container, pick_list, row, text, text_input};
use iced::{Alignment, Background, Border, Element, Length, Shadow, Theme};

use super::chrome::{accent_button, command_button, field_style, pick_menu_style, pick_style, tick_box, Reading};

const DIALOG_WIDTH: f32 = 420.0;

pub(super) fn confirm_discard<'a>(
    question: &crate::changes::DiscardQuestion,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    dialog(
        question.title,
        &question.detail,
        &question.body,
        true,
        question.confirm,
        Message::ConfirmDiscard,
        Message::CancelDiscard,
        tokens,
        reading,
    )
}

pub(super) fn confirm_drop_stash<'a>(
    message: &str,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    dialog(
        "Drop this stash?",
        message,
        "The saved change is discarded. The worktree is left as it is.",
        false,
        "Drop",
        Message::ConfirmDropStash,
        Message::CancelDropStash,
        tokens,
        reading,
    )
}

/// The Forget question: `title` and `body` are `sidebar::forget_question`'s, `path` is the
/// repository's folder. Nothing on disk is touched either way.
pub(super) fn confirm_forget_repository<'a>(
    title: &str,
    path: &str,
    body: &str,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    dialog(
        title,
        &crate::session::shown_path(path),
        body,
        true,
        "Forget",
        Message::ConfirmForgetRepository,
        Message::CancelForgetRepository,
        tokens,
        reading,
    )
}

/// The Delete question for a workspace that has rows: `name` and how many `rows` it lists.
pub(crate) fn delete_set_question(name: &str, rows: usize) -> (String, String) {
    (
        format!("Delete {name}?"),
        format!("Its list of {rows} goes with it. Nothing on disk changes, and the repositories stay under All."),
    )
}

pub(super) fn confirm_delete_set<'a>(
    name: &str,
    rows: usize,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let (title, body) = delete_set_question(name, rows);
    dialog(&title, "", &body, false, "Delete", Message::SetPromptSubmitted, Message::SetPromptCancelled, tokens, reading)
}

pub(super) fn confirm_detach<'a>(
    commit_id: &str,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let short = crate::selection::short_hash(commit_id);
    dialog(
        "Detach HEAD?",
        short,
        "HEAD will point at this commit. Local changes may block the checkout or carry over.",
        false,
        "Detach",
        Message::ConfirmDetachHead,
        Message::CancelDetach,
        tokens,
        reading,
    )
}

/// `branches` are what can be merged (every branch but the current one); `current` names HEAD.
/// `blocked` is the push GitHub refused, for the dialog about it.
pub(super) fn history_prompt<'a>(
    prompt: &HistoryPrompt,
    branches: &[String],
    current: &str,
    preview: Option<&crate::app::MergePreviewState>,
    blocked: Option<&crate::push_blocked::PushBlocked>,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    match prompt {
        HistoryPrompt::CherryPick { id } => dialog(
            "Cherry-pick this commit?",
            id,
            "The commit is applied onto the current branch.",
            true,
            "Cherry-pick",
            Message::ConfirmCherryPick,
            Message::CancelHistory,
            tokens,
            reading,
        ),
        HistoryPrompt::Revert { id } => dialog(
            "Revert this commit?",
            crate::selection::short_hash(id),
            "A new commit undoes its changes on the current branch. History is not rewritten.",
            true,
            "Revert",
            Message::ConfirmRevert,
            Message::CancelHistory,
            tokens,
            reading,
        ),
        HistoryPrompt::Reset { id } => reset_dialog(id, tokens, reading),
        HistoryPrompt::Merge { name, no_ff } => merge_dialog(name, *no_ff, branches, current, preview, tokens, reading),
        HistoryPrompt::Rebase { name } => dialog(
            "Rebase onto this branch?",
            name,
            "The current branch is rewritten onto this tip. Commits that are not already on it are replayed.",
            false,
            "Rebase",
            Message::ConfirmRebase,
            Message::CancelHistory,
            tokens,
            reading,
        ),
        HistoryPrompt::UndoPushed { id } => dialog(
            "Undo this commit?",
            crate::selection::short_hash(id),
            UNDO_PUSHED_WARNING,
            true,
            "Undo commit",
            Message::ConfirmUndoCommit,
            Message::CancelHistory,
            tokens,
            reading,
        ),
        HistoryPrompt::AmendPushed { id } => dialog(
            "Amend this commit?",
            crate::selection::short_hash(id),
            AMEND_PUSHED_WARNING,
            true,
            "Amend",
            Message::ConfirmAmend,
            Message::CancelHistory,
            tokens,
            reading,
        ),
        HistoryPrompt::Abort(operation) => {
            let (title, body) = abort_text(*operation);
            dialog(&title, "", &body, false, "Abort", Message::ConfirmAbort, Message::CancelHistory, tokens, reading)
        }
        HistoryPrompt::Skip(operation) => dialog(
            "Skip this commit?",
            "",
            &skip_text(*operation),
            false,
            "Skip",
            Message::ConfirmSkip,
            Message::CancelHistory,
            tokens,
            reading,
        ),
        HistoryPrompt::PushElsewhere { branch, remote, upstream } => push_elsewhere_dialog(branch, remote, upstream, tokens, reading),
        HistoryPrompt::ForcePush { upstream, behind, .. } => force_push_dialog(upstream, *behind, tokens, reading),
        HistoryPrompt::PushBlocked => push_blocked_dialog(blocked, tokens, reading),
    }
}

/// The Abort question's title and body.
pub(crate) fn abort_text(operation: core_domain::RepoOperation) -> (String, String) {
    let noun = operation.noun();
    (
        format!("Abort the {noun}?"),
        format!("The branch and its files go back to how they were before the {noun}. Conflicts you have already resolved are lost."),
    )
}

pub(crate) fn skip_text(operation: core_domain::RepoOperation) -> String {
    format!(
        "The {} goes on without the commit it stopped at. What you have changed or resolved for it is lost.",
        operation.noun()
    )
}

/// The question when a branch follows one of another name.
fn push_elsewhere_dialog<'a>(branch: &str, remote: &str, upstream: &str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let body = format!(
        "{branch} follows {upstream}, which has another name. Pushed as {remote}/{branch}, it follows that one from then on. Pushed to {upstream}, its commits are added there."
    );
    let card = column![
        heading("Where should this push go?".to_string(), tokens, reading),
        text(body)
            .font(reading.font)
            .size(reading.size)
            .style(move |_| text::Style { color: Some(tokens.text_secondary) }),
        // One under the other: branch names are long.
        accent_button(format!("Push as {remote}/{branch}"), Message::ConfirmPushOwnName, true, tokens, reading),
        command_button(format!("Push to {upstream}"), Message::ConfirmPushUpstream, true, tokens, reading),
        command_button("Cancel", Message::CancelHistory, true, tokens, reading),
    ];
    modal(card, tokens)
}

/// What GitHub refused, what to do about it, git's own words on request, and Retry push.
fn push_blocked_dialog<'a>(blocked: Option<&crate::push_blocked::PushBlocked>, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    use crate::push_blocked::BlockedMessage;
    let say = move |value: String| {
        text(value)
            .font(reading.font)
            .size(reading.size)
            .style(move |_| text::Style { color: Some(tokens.text_secondary) })
    };
    let code = move |value: String| {
        text(value)
            .font(reading.mono)
            .size(reading.mono_size)
            .style(move |_| text::Style { color: Some(tokens.accent_primary) })
    };
    let mut card = column![heading("GitHub blocked this push".to_string(), tokens, reading)];
    let Some(blocked) = blocked else {
        return modal(card.push(command_button("Close", Message::CancelHistory, true, tokens, reading)), tokens);
    };
    card = card.push(say(blocked.refusal.explanation())).push(say(blocked.fix_text().to_string()));
    if let Some(command) = blocked.command() {
        card = card
            .push(code(command.to_string()))
            .push(command_button("Copy command", Message::PushBlocked(BlockedMessage::CopyFix), true, tokens, reading));
    }
    if blocked.refusal.fix() == core_domain::WorkflowFix::TokenSettings {
        card = card.push(command_button("Open token settings", Message::PushBlocked(BlockedMessage::OpenTokenSettings), true, tokens, reading));
    }
    if let Some(note) = &blocked.note {
        card = card.push(say(note.clone()));
    }
    let details = if blocked.details { "Hide git's message" } else { "Show git's message" };
    card = card.push(command_button(details, Message::PushBlocked(BlockedMessage::ToggleDetails), true, tokens, reading));
    if blocked.details {
        // Quieter than the command above it: these are words to read, not to run.
        card = card.push(
            text(blocked.raw())
                .font(reading.mono)
                .size(reading.mono_size)
                .style(move |_| text::Style { color: Some(tokens.text_muted) }),
        );
    }
    let mut buttons = row![].spacing(8).align_y(Alignment::Center);
    if blocked.again.is_some() {
        buttons = buttons.push(accent_button("Retry push", Message::PushBlocked(BlockedMessage::Retry), true, tokens, reading));
    }
    modal(card.push(buttons.push(command_button("Close", Message::CancelHistory, true, tokens, reading))), tokens)
}

/// The force push confirm's title and body: what is replaced, and what the lease guards.
pub(crate) fn force_push_text(upstream: &str, behind: usize) -> (String, String) {
    let commits = if behind == 1 { "1 commit".to_string() } else { format!("{behind} commits") };
    (
        format!("Force push to {upstream}?"),
        format!(
            "Your branch replaces it. The {commits} on {upstream} that you have not pulled will no longer be on the branch. Git refuses if {upstream} moved since your last fetch."
        ),
    )
}

fn force_push_dialog<'a>(upstream: &str, behind: usize, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let (title, body) = force_push_text(upstream, behind);
    let card = column![
        heading(title, tokens, reading),
        text(body)
            .font(reading.font)
            .size(reading.size)
            .style(move |_| text::Style { color: Some(tokens.text_secondary) }),
        row![
            accent_button("Force push", Message::ConfirmForcePush, true, tokens, reading),
            command_button("Cancel", Message::CancelHistory, true, tokens, reading),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ];
    modal(card, tokens)
}

pub(crate) const UNDO_PUSHED_WARNING: &str =
    "This commit is already on a remote. Undoing it rewrites history, so the next push will need a force push.";
pub(crate) const AMEND_PUSHED_WARNING: &str =
    "This commit is already on a remote. Amending rewrites it, so the next push will need a force push.";

fn reset_dialog<'a>(id: &str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let card = column![
        text("Reset to this commit?")
            .font(reading.font)
            .size(reading.size + 2.0)
            .style(move |_| text::Style {
                color: Some(tokens.text_primary),
            }),
        text(id.to_string())
            .font(reading.mono)
            .size(reading.mono_size)
            .style(move |_| text::Style {
                color: Some(tokens.accent_primary),
            }),
        text("Soft keeps the index and the worktree. Mixed keeps the worktree and clears the index. Hard discards the worktree.")
            .font(reading.font)
            .size(reading.size)
            .style(move |_| text::Style {
                color: Some(tokens.text_secondary),
            }),
        row![
            command_button(
                "Soft",
                Message::ConfirmReset(ResetMode::Soft),
                true,
                tokens,
                reading,
            ),
            command_button(
                "Mixed",
                Message::ConfirmReset(ResetMode::Mixed),
                true,
                tokens,
                reading,
            ),
            accent_button(
                "Hard",
                Message::ConfirmReset(ResetMode::Hard),
                true,
                tokens,
                reading,
            ),
            command_button("Cancel", Message::CancelHistory, true, tokens, reading),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(12)
    .padding(tokens.space.dialog_inset)
    .width(Length::Fixed(520.0));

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
    .style(move |_theme: &Theme| scrim(tokens))
    .into()
}

#[allow(clippy::too_many_arguments)]
fn dialog<'a>(
    title: &str,
    detail: &str,
    body: &str,
    detail_mono: bool,
    confirm_label: &'static str,
    confirm: Message,
    cancel: Message,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let (detail_font, detail_size) = if detail_mono { (reading.mono, reading.mono_size) } else { (reading.font, reading.size) };
    // A detail in mono is a path or a hash: a path breaks between its folders.
    let detail = if detail_mono {
        let room = DIALOG_WIDTH - tokens.space.dialog_inset * 2.0;
        crate::text_measure::break_at_folders(detail, detail_font, detail_size, room)
    } else {
        detail.to_string()
    };
    let mut card = column![text(title.to_string())
        .font(reading.font)
        .size(reading.size + 2.0)
        .style(move |_| text::Style {
            color: Some(tokens.text_primary),
        })];
    // A question with nothing to point at (a workspace) has no detail line.
    if !detail.is_empty() {
        card = card.push(text(detail).font(detail_font).size(detail_size).style(move |_| text::Style {
            color: Some(tokens.accent_primary),
        }));
    }
    let card = card
        .push(
            text(body.to_string())
                .font(reading.font)
                .size(reading.size)
                .style(move |_| text::Style {
                    color: Some(tokens.text_secondary),
                }),
        )
        .push(
            row![
                accent_button(confirm_label, confirm, true, tokens, reading),
                command_button("Cancel", cancel, true, tokens, reading),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
    .spacing(12)
    .padding(tokens.space.dialog_inset)
    .width(Length::Fixed(DIALOG_WIDTH));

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
    .style(move |_theme: &Theme| scrim(tokens))
    .into()
}

/// The dimmed backdrop behind a dialog: the screen stays visible underneath.
fn scrim(tokens: DesignTokens) -> container::Style {
    container::Style {
        background: Some(Background::Color(iced::Color { a: SCRIM_ALPHA, ..tokens.bg_app })),
        text_color: Some(tokens.text_primary),
        border: Border::default(),
        shadow: Shadow::default(),
    }
}

const SCRIM_ALPHA: f32 = 0.72;
const FORM_WIDTH: f32 = 460.0;

/// How far under the top of the window a tall dialog hangs.
const HUNG_FROM: f32 = 56.0;

/// A card centred on the scrim.
pub(super) fn modal<'a>(card: iced::widget::Column<'a, Message>, tokens: DesignTokens) -> Element<'a, Message> {
    scrimmed(FORM_WIDTH, card, tokens).center_y(Length::Fill).into()
}

/// The same, hung from the top: what grows below leaves the rows under the pointer where they are.
pub(super) fn hung_modal<'a>(width: f32, card: iced::widget::Column<'a, Message>, tokens: DesignTokens) -> Element<'a, Message> {
    scrimmed(width, card, tokens).padding(iced::Padding { top: HUNG_FROM, ..iced::Padding::ZERO }).into()
}

fn scrimmed<'a>(width: f32, card: iced::widget::Column<'a, Message>, tokens: DesignTokens) -> container::Container<'a, Message> {
    container(
        container(card.spacing(12).padding(tokens.space.dialog_inset).width(Length::Fixed(width))).style(move |_theme: &Theme| {
            container::Style {
                background: Some(Background::Color(tokens.bg_sidebar)),
                text_color: Some(tokens.text_primary),
                border: Border { color: tokens.border, width: 1.0, radius: tokens.radius.dialog.into() },
                shadow: tokens.shadow.popup,
            }
        }),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .center_x(Length::Fill)
    .style(move |_theme: &Theme| scrim(tokens))
}

pub(super) fn heading<'a>(value: String, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    text(value)
        .font(reading.font)
        .size(reading.size + 2.0)
        .style(move |_| text::Style { color: Some(tokens.text_primary) })
        .into()
}

pub(super) fn note<'a>(value: impl text::IntoFragment<'a>, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    text(value)
        .font(reading.font)
        .size(reading.size)
        .style(move |_| text::Style { color: Some(tokens.text_secondary) })
        .into()
}

/// Most conflicting files the preview lists by name.
const PREVIEW_NAMES: usize = 8;

/// The preview in words: a headline, the conflicting files to name, and whether it conflicts.
pub(crate) fn merge_preview_text(state: &crate::app::MergePreviewState) -> (String, Vec<String>, bool) {
    use crate::app::MergePreviewState as State;
    let plural = |count: usize, one: &str, many: &str| format!("{count} {}", if count == 1 { one } else { many });
    match state {
        State::Looking => ("Checking what this merge would do…".to_string(), Vec::new(), false),
        State::Failed(error) => (format!("Could not preview this merge: {error}"), Vec::new(), false),
        State::Ready(preview) if preview.commits == 0 => {
            ("Already up to date: there is nothing to merge.".to_string(), Vec::new(), false)
        }
        State::Ready(preview) => {
            let mut headline = format!(
                "Brings in {}, changing {}.",
                plural(preview.commits, "commit", "commits"),
                plural(preview.files.len(), "file", "files"),
            );
            if preview.fast_forward {
                headline.push_str(" Fast-forward: the branch only moves ahead.");
            }
            if preview.conflicts.is_empty() {
                headline.push_str(" No conflicts.");
                return (headline, Vec::new(), false);
            }
            headline.push_str(&format!(" {} would conflict:", plural(preview.conflicts.len(), "file", "files")));
            let mut names: Vec<String> = preview.conflicts.iter().take(PREVIEW_NAMES).cloned().collect();
            if preview.conflicts.len() > PREVIEW_NAMES {
                names.push(format!("… and {} more", preview.conflicts.len() - PREVIEW_NAMES));
            }
            (headline, names, true)
        }
    }
}

/// "Merge into <current>": pick the branch, choose whether to always record a merge commit.
fn merge_dialog<'a>(
    name: &str,
    no_ff: bool,
    branches: &[String],
    current: &str,
    preview: Option<&crate::app::MergePreviewState>,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let chosen = (!name.is_empty()).then(|| name.to_string());
    let mut previewed = column![].spacing(2);
    if let Some(state) = preview {
        let (headline, names, conflicts) = merge_preview_text(state);
        let ink = if conflicts { tokens.vcs_conflicted } else { tokens.text_primary };
        previewed = previewed.push(
            text(headline).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(ink) }),
        );
        for name in names {
            previewed = previewed.push(
                text(name)
                    .font(reading.mono)
                    .size(crate::appearance::step_down(reading.mono_size, 1.0, 11.0))
                    .style(move |_| text::Style { color: Some(tokens.text_secondary) }),
            );
        }
    }
    let card = column![
        heading(format!("Merge into {current}"), tokens, reading),
        pick_list(branches.to_vec(), chosen, Message::MergeTargetPicked)
            .placeholder("Branch to merge")
            .font(reading.font)
            .text_size(reading.size)
            .padding([6, 8])
            .width(Length::Fill)
            .style(pick_style(tokens))
            .menu_style(pick_menu_style(tokens)),
        tick_box("Always create a merge commit (--no-ff)", no_ff, tokens, reading).on_toggle(Message::MergeNoFfToggled),
        previewed,
        note(
            "This preview changes nothing. If files conflict, the merge stays open: use Resolve next conflict, then Commit merge or Abort, from the bar at the top.",
            tokens,
            reading,
        ),
        merge_buttons(crate::app::merge_button_state(name, preview), tokens, reading),
    ];
    modal(card, tokens)
}

/// Merge and Cancel; a refused Merge says why beside it.
fn merge_buttons<'a>(state: (bool, Option<&'static str>), tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let (enabled, reason) = state;
    let mut buttons = row![
        accent_button("Merge", Message::ConfirmMerge, enabled, tokens, reading),
        command_button("Cancel", Message::CancelHistory, true, tokens, reading),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if let Some(reason) = reason {
        buttons = buttons.push(note(reason, tokens, reading));
    }
    buttons.into()
}

/// Message, untracked option, and what is being stashed.
pub(super) fn stash_dialog<'a>(prompt: &StashPrompt, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let scope = match prompt.paths.as_slice() {
        [] => "Every tracked change is stashed and the working tree is reset to HEAD.".to_string(),
        [path] => format!("Stashes {path} only."),
        paths => format!("Stashes the {} selected files only.", paths.len()),
    };
    let mut card = column![
        heading("Stash changes".to_string(), tokens, reading),
        text_input("Message (optional)", &prompt.message)
            .id(STASH_MESSAGE_ID)
            .on_input(Message::StashMessageChanged)
            .on_submit(Message::ConfirmStash)
            .font(reading.font)
            .size(reading.size)
            .padding(6)
            .style(field_style(tokens)),
        text(scope)
            .font(reading.font)
            .size(reading.size)
            .style(move |_| text::Style { color: Some(tokens.text_secondary) }),
    ];
    if prompt.paths.is_empty() {
        card = card.push(
            tick_box("Include untracked files", prompt.include_untracked, tokens, reading)
                .on_toggle(Message::StashUntrackedToggled),
        );
    }
    card = card.push(
        row![
            accent_button("Stash", Message::ConfirmStash, true, tokens, reading),
            command_button("Cancel", Message::CancelStash, true, tokens, reading),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    );
    modal(card, tokens)
}

#[cfg(test)]
mod merge_preview_tests {
    use super::merge_preview_text;
    use crate::app::MergePreviewState as State;
    use core_domain::MergePreview;

    #[test]
    fn the_preview_says_what_would_happen_in_words() {
        assert_eq!(merge_preview_text(&State::Looking).0, "Checking what this merge would do…");
        assert_eq!(
            merge_preview_text(&State::Ready(MergePreview::default())).0,
            "Already up to date: there is nothing to merge."
        );
        let clean = MergePreview { commits: 1, fast_forward: true, files: vec!["a".into()], conflicts: vec![] };
        assert_eq!(
            merge_preview_text(&State::Ready(clean)),
            ("Brings in 1 commit, changing 1 file. Fast-forward: the branch only moves ahead. No conflicts.".to_string(), vec![], false)
        );
    }

    #[test]
    fn conflicts_are_named_and_a_long_list_is_cut_with_a_count() {
        let files: Vec<String> = (0..12).map(|index| format!("f{index}.rs")).collect();
        let preview = MergePreview { commits: 3, fast_forward: false, files: files.clone(), conflicts: files[..10].to_vec() };
        let (headline, names, conflicts) = merge_preview_text(&State::Ready(preview));
        assert_eq!(headline, "Brings in 3 commits, changing 12 files. 10 files would conflict:");
        assert_eq!(names.len(), 9);
        assert_eq!(names[8], "… and 2 more");
        assert!(conflicts);
    }
}

#[cfg(test)]
mod force_push_tests {
    use super::force_push_text;

    #[test]
    fn the_force_push_confirm_names_what_will_be_overwritten() {
        assert_eq!(
            force_push_text("origin/main", 2),
            (
                "Force push to origin/main?".to_string(),
                "Your branch replaces it. The 2 commits on origin/main that you have not pulled will no longer be on the branch. Git refuses if origin/main moved since your last fetch.".to_string(),
            )
        );
        assert!(force_push_text("origin/main", 1).1.contains("The 1 commit on origin/main that you have not pulled"));
    }
}
