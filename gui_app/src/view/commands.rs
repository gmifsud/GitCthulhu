//! Turns a [`RibbonCommand`] into the [`Message`] the window already handles.
//!
//! [`crate::selection::ribbon_commands`] decides which commands a selection
//! allows. This module only places them: icon buttons in the top bar, labelled ones on the
//! Inspector head.

use crate::app::{GitApp, Message};
use crate::changes::filtered_marked_paths;
use crate::jobs::WorktreeEdit;
use crate::selection::{ribbon_commands, RibbonCommand, RibbonItem, Selection};
use crate::icons::Icon;
use crate::theme::DesignTokens;
use core_domain::FileDisposition;
use iced::Element;

use super::chrome::{labelled_button, with_reason, Reading};

/// Where a command is drawn. The rules stay in `ribbon_commands`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CommandPlace {
    TopBar,
    Graph,
    Inspector,
}

pub(super) fn command_place(command: RibbonCommand) -> CommandPlace {
    match command {
        RibbonCommand::Fetch | RibbonCommand::Pull | RibbonCommand::Push | RibbonCommand::Stash => {
            CommandPlace::TopBar
        }
        RibbonCommand::Checkout
        | RibbonCommand::Refresh
        | RibbonCommand::CreateBranch
        | RibbonCommand::RenameBranch
        | RibbonCommand::DeleteBranch
        | RibbonCommand::Merge
        | RibbonCommand::Rebase => CommandPlace::Graph,
        RibbonCommand::Stage
        | RibbonCommand::Unstage
        | RibbonCommand::Discard
        | RibbonCommand::Commit
        | RibbonCommand::CherryPick
        | RibbonCommand::Reset
        | RibbonCommand::Apply
        | RibbonCommand::Pop
        | RibbonCommand::Drop => CommandPlace::Inspector,
    }
}

/// A summary, and something to record: staged changes, or, while amending, the HEAD commit
/// to replace (an amend may only change the message).
pub(super) fn can_commit(app: &GitApp) -> bool {
    let session = app.session();
    !session.commit_message.trim().is_empty()
        && (session.amending.is_some()
            || session
                .state
                .current_status
                .as_ref()
                .is_some_and(|status| !status.staged_files.is_empty()))
}

pub(super) fn can_stash(app: &GitApp) -> bool {
    app.session()
        .state
        .current_status
        .as_ref()
        .is_some_and(|status| !status.staged_files.is_empty() || !status.unstaged_files.is_empty())
}

pub(super) fn placed_commands(
    selection: &Selection,
    can_commit: bool,
    can_stash: bool,
    place: CommandPlace,
) -> Vec<RibbonItem> {
    ribbon_commands(selection, can_commit, can_stash)
        .into_iter()
        .filter(|item| command_place(item.command) == place)
        .collect()
}

/// Icon for each ribbon command.
fn command_mark(command: RibbonCommand) -> Icon {
    match command {
        RibbonCommand::Checkout => Icon::SwitchBranch,
        RibbonCommand::Fetch => Icon::Fetch,
        RibbonCommand::Pull => Icon::Pull,
        RibbonCommand::Push => Icon::Push,
        RibbonCommand::Refresh => Icon::Refresh,
        RibbonCommand::Stage => Icon::Add,
        RibbonCommand::Unstage => Icon::Remove,
        RibbonCommand::Discard => Icon::Discard,
        RibbonCommand::Commit => Icon::Check,
        RibbonCommand::Stash => Icon::Stash,
        RibbonCommand::Apply => Icon::StashApply,
        RibbonCommand::Pop => Icon::StashPop,
        RibbonCommand::Drop => Icon::Trash,
        RibbonCommand::CreateBranch => Icon::Add,
        RibbonCommand::RenameBranch => Icon::Edit,
        RibbonCommand::DeleteBranch => Icon::Trash,
        RibbonCommand::Merge => Icon::Merge,
        RibbonCommand::Rebase => Icon::Compare,
        RibbonCommand::CherryPick => Icon::Commit,
        RibbonCommand::Reset => Icon::Discard,
    }
}

/// The same commands as text buttons, "mark Label", for the Inspector head: a word says
/// more than a glyph, and that head has the width.
pub(super) fn labelled_command_buttons(
    items: &[RibbonItem],
    selection: &Selection,
    app: &GitApp,
    tokens: DesignTokens,
    reading: Reading,
) -> Vec<Element<'static, Message>> {
    items
        .iter()
        .map(|item| {
            let enabled = item.enabled && !app.session().state.loading;
            let drawn = labelled_button(
                command_mark(item.command),
                item.label.to_string(),
                command_message(item.command, selection, app),
                enabled,
                item.primary,
                tokens,
                reading,
            );
            with_reason(drawn, item.reason, enabled, tokens, reading)
        })
        .collect()
}

fn command_message(command: RibbonCommand, selection: &Selection, app: &GitApp) -> Message {
    match command {
        RibbonCommand::Checkout => match selection {
            Selection::Branch {
                name,
                current: false,
            } => Message::CheckoutBranch(name.clone()),
            _ => Message::RefreshRepository,
        },
        RibbonCommand::Fetch => Message::Fetch,
        RibbonCommand::Pull => Message::Pull,
        RibbonCommand::Push => Message::Push,
        RibbonCommand::Refresh => Message::RefreshRepository,
        RibbonCommand::Stage => stage_message(app, selection, true),
        RibbonCommand::Unstage => stage_message(app, selection, false),
        RibbonCommand::Discard => Message::AskDiscard,
        RibbonCommand::Commit => {
            Message::EditWorktree(app.session().commit_edit())
        }
        RibbonCommand::Stash => Message::StashPush,
        RibbonCommand::Apply => match selection {
            Selection::Stash { index, .. } => Message::StashApply(*index),
            _ => Message::RefreshRepository,
        },
        RibbonCommand::Pop => match selection {
            Selection::Stash { index, .. } => Message::StashPop(*index),
            _ => Message::RefreshRepository,
        },
        RibbonCommand::Drop => Message::AskDropStash,
        RibbonCommand::CreateBranch => Message::AskCreateBranch,
        RibbonCommand::RenameBranch => Message::AskRenameBranch,
        RibbonCommand::DeleteBranch => Message::AskDeleteBranch,
        RibbonCommand::Merge => Message::AskMerge,
        RibbonCommand::Rebase => Message::AskRebase,
        RibbonCommand::CherryPick => Message::AskCherryPick,
        RibbonCommand::Reset => Message::AskReset,
    }
}

fn stage_message(app: &GitApp, selection: &Selection, stage: bool) -> Message {
    let marked = filtered_marked_paths(app.session(), stage);
    if !marked.is_empty() {
        return if stage {
            Message::EditWorktree(WorktreeEdit::Stage(marked))
        } else {
            Message::EditWorktree(WorktreeEdit::Unstage(marked))
        };
    }
    match selection {
        Selection::File { path, place } if stage != (*place == FileDisposition::Staged) => {
            let paths = vec![path.clone()];
            if stage {
                Message::EditWorktree(WorktreeEdit::Stage(paths))
            } else {
                Message::EditWorktree(WorktreeEdit::Unstage(paths))
            }
        }
        _ => Message::RefreshRepository,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::text_editor;
    use std::sync::Arc;
    use test_support::FakeGitRepository;

    fn app_with_a_staged_file() -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().state.current_status = Some(core_domain::RepoStatus {
            staged_files: vec!["a.txt".to_string()],
            unstaged_files: vec![],
            untracked_files: vec![],
            tracking: None,
            head_commit_id: Some("abc".into()),
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
        });
        app
    }

    #[test]
    fn a_body_alone_does_not_make_a_commit() {
        let mut app = app_with_a_staged_file();
        app.session_mut().commit_body = text_editor::Content::with_text("only a body");
        assert!(!can_commit(&app));
        app.session_mut().commit_message = "a summary".to_string();
        assert!(can_commit(&app));
    }
}
