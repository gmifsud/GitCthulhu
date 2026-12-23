//! The bar under the tabs while a merge, rebase, cherry-pick or revert is stopped: what is in
//! progress, how many files still conflict, and Continue or Abort.

use crate::app::{GitApp, Message};
use crate::icons::Icon;
use crate::theme::DesignTokens;
use core_domain::RepoOperation;
use iced::widget::{container, row, text, Space};
use iced::{Alignment, Background, Border, Element, Length, Shadow, Theme};

use super::chrome::{glyph, labelled_button, one_line, Reading};

/// What the bar says, and whether Continue is ready. `staged` is how many files are. Pure, for the tests.
/// `step` is how far a rebase is: the commit it is at, and how many there are.
pub(crate) fn banner_text(
    operation: RepoOperation,
    conflicts: usize,
    staged: usize,
    step: Option<(usize, usize)>,
) -> (String, String, bool) {
    // git refuses to commit these with no change left, and a rebase drops such a commit itself.
    let empty = conflicts == 0 && staged == 0 && matches!(operation, RepoOperation::CherryPick | RepoOperation::Revert);
    let what = match operation {
        RepoOperation::Merge => "Merge in progress",
        RepoOperation::Rebase => "Rebase in progress",
        RepoOperation::CherryPick => "Cherry-pick in progress",
        RepoOperation::Revert => "Revert in progress",
    };
    let state = match conflicts {
        0 if empty => "nothing is left to commit, so skip it".to_string(),
        0 => "all conflicts resolved".to_string(),
        1 => "1 conflicted file: resolve it in the working tree".to_string(),
        n => format!("{n} conflicted files: resolve them in the working tree"),
    };
    let finish = match operation {
        RepoOperation::Merge => "Commit merge".to_string(),
        other => format!("Continue {}", other.noun()),
    };
    let what = match step {
        Some((at, all)) if all > 1 => format!("{what} · commit {at} of {all}"),
        _ => what.to_string(),
    };
    (format!("{what} · {state}"), finish, conflicts == 0 && !empty)
}

/// The bar, or an empty strip. Always one widget, so the tree under it keeps its state.
pub(super) fn operation_banner<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let status = app.session().state.current_status.as_ref();
    let counted = |status: &core_domain::RepoStatus| {
        let step = status.rebase.as_ref().and_then(|rebase| rebase.step);
        status.operation.map(|operation| (operation, status.conflicted_files.len(), status.staged_files.len(), step))
    };
    let Some((operation, conflicts, staged, step)) = status.and_then(counted) else {
        return Space::new(Length::Fill, Length::Fixed(0.0)).into();
    };
    let (message, finish, ready) = banner_text(operation, conflicts, staged, step);
    let busy = app.session().state.loading;
    let ink = if ready { tokens.vcs_added } else { tokens.vcs_conflicted };
    let skip = operation.can_skip().then(|| {
        let only_way_on = conflicts == 0 && !ready;
        labelled_button(Icon::ChevronRight, "Skip this commit".to_string(), Message::SkipOperation, !busy, only_way_on, tokens, reading)
    });
    container(
        row![
            glyph(Icon::Merge, reading.size + 1.0, ink, &reading),
            one_line(
                text(message).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(tokens.text_primary) }),
                reading.size,
                Length::Fill,
            ),
            labelled_button(
                Icon::Merge,
                "Resolve next conflict".to_string(),
                Message::ResolveNextConflict,
                conflicts > 0 && !busy,
                conflicts > 0,
                tokens,
                reading,
            ),
            labelled_button(Icon::Check, finish, Message::ContinueOperation, ready && !busy, true, tokens, reading),
        ]
        .push_maybe(skip)
        .push(labelled_button(
            Icon::Discard,
            format!("Abort {}…", operation.noun()),
            Message::AbortOperation,
            !busy,
            false,
            tokens,
            reading,
        ))
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([4, 12])
    .width(Length::Fill)
    .style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(tokens.bg_raised)),
        text_color: Some(tokens.text_primary),
        border: Border { color: ink, width: 1.0, radius: tokens.radius.pane.into() },
        shadow: Shadow::default(),
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rebase_of_several_commits_says_how_far_it_is() {
        let text = |step| banner_text(RepoOperation::Rebase, 0, 1, step).0;
        assert_eq!(text(Some((3, 6))), "Rebase in progress · commit 3 of 6 · all conflicts resolved");
        assert_eq!(text(Some((1, 1))), text(None));
    }

    #[test]
    fn continue_waits_for_every_conflict() {
        let (text, finish, ready) = banner_text(RepoOperation::Merge, 2, 0, None);
        assert_eq!(text, "Merge in progress · 2 conflicted files: resolve them in the working tree");
        assert_eq!(finish, "Commit merge");
        assert!(!ready);
        let (_, finish, ready) = banner_text(RepoOperation::Rebase, 0, 1, None);
        assert_eq!(finish, "Continue rebase");
        assert!(ready);
    }

    #[test]
    fn a_pick_with_nothing_left_offers_only_skip() {
        for operation in [RepoOperation::CherryPick, RepoOperation::Revert] {
            let (text, _, ready) = banner_text(operation, 0, 0, None);
            assert!(text.ends_with("nothing is left to commit, so skip it"), "{text}");
            assert!(!ready);
            assert!(banner_text(operation, 0, 1, None).2);
        }
        assert!(banner_text(RepoOperation::Merge, 0, 0, None).2, "a merge may change nothing");
        assert!(banner_text(RepoOperation::Rebase, 0, 0, None).2, "a rebase drops it itself");
    }
}
