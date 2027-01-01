mod blame;
mod branch;
mod branch_notice;
mod tidy;
mod activity;
mod branch_popup;
mod changes;
mod chrome;
mod compare;
mod repositories;
mod file_history;
mod files_nav;
mod clone;
mod commands;
mod confirm;
mod context_overlay;
mod custom_actions;
mod diff_marks;
mod diff_overlay;
mod dock;
mod explorer;
mod filter_bar;
mod gate;
mod bisect;
mod gitflow;
mod lfs;
mod history;
mod history_scrollbar;
mod hover_row;
mod init;
mod inspect;
mod keyboard;
mod opening;
mod lost_stashes;
mod operation;
mod palette;
mod patch;
mod word_line;
mod publishing;
mod ref_prompt;
mod refs;
mod selectable;
mod settings;
mod shortcuts;
mod sidebar_worktrees;
mod status_bar;
mod tabs;
mod terminal;
mod top_bar;
mod welcome;
pub(crate) mod wordmark;
mod workspace;
mod working_sets;
mod worktrees;
mod yielding;

/// The limits on a dragged history column, which the app enforces as the edge moves.
pub(crate) use history::{MAX_DRAGGED_COLUMN, MIN_GRAPH_COL_WIDTH};
pub(crate) use repositories::RAIL_WIDTH;
/// The workspace dialogs' words, which the sidebar's tests check.
#[cfg(test)]
pub(crate) use {confirm::delete_set_question, working_sets::name_fault_text};
/// A patch's kind and line counts, which the commit suggestion lists for the last commit's files.
pub(crate) use patch::{patch_kind, patch_stats, wrap_fit};
/// Where to scroll the palette's list so that a row shows.
pub(crate) use palette::scroll_to_row as palette_scroll;
pub(crate) use tidy::show_tidy_row;
/// The keys code with a caret uses itself, which no action may be given (`actions::refusal`).
pub(crate) use diff_overlay::code_area_owns;
/// Where the area under the header starts, which Settings first opens in.
pub(crate) use top_bar::HEADER_HEIGHT;

use crate::app::{GitApp, Message};
use iced::widget::{column, container, opaque, row, stack, Space};
use iced::{Background, Border, Element, Length, Rectangle, Shadow, Size, Theme};

use branch::branch_prompt;
use chrome::{compact, hairline, reading, Reading};
use crate::theme::DesignTokens;
use confirm::{confirm_detach, confirm_discard, confirm_drop_stash, confirm_forget_repository, history_prompt, stash_dialog};
use context_overlay::context_menu_overlay;
use gate::gate;
use palette::palette_overlay;
use settings::settings_panel;
use status_bar::status_bar;
use tabs::tab_strip;
use terminal::terminal_pane;
use top_bar::top_bar;
use welcome::welcome;
use workspace::workspace;
use worktrees::worktree_prompt;

/// The checked-out branch's name, or "Detached HEAD".
pub(crate) fn current_branch(branches: &[core_domain::Branch]) -> String {
    refs::current_branch_name(branches)
}

/// A layer over the whole window: it takes every press, and `covered` records that it is up.
fn covering<'a>(layer: Element<'a, Message>, covered: &mut bool) -> Element<'a, Message> {
    *covered = true;
    opaque(layer)
}

impl GitApp {
    pub(crate) fn view(&self) -> Element<'_, Message> {
        let tokens = self.tokens;
        let reading = compact(reading(&self.settings));

        if self.sessions.is_empty() {
            let layer: Element<'_, Message> = match (&self.clone_dialog, &self.init_dialog) {
                (Some(dialog), _) => opaque(clone::clone_dialog(dialog, tokens, reading)),
                (None, Some(dialog)) => opaque(init::init_dialog(dialog, tokens, reading)),
                (None, None) => Space::new(Length::Shrink, Length::Shrink).into(),
            };
            return stack![welcome(self, tokens, reading), layer].into();
        }
        let session = self.session();
        let selection = session.shown_selection();
        // The Repositories column runs the full height between the header and the status bar,
        // beside the tabs, the workspace and the terminal.
        let main = container(stack![column![
            top_bar(self, tokens, reading),
            hairline(tokens),
            row![
                repositories::repositories_column(self, tokens, reading),
                repositories::edge(self, tokens),
                column![
                    tab_strip(self, tokens, reading),
                    operation::operation_banner(self, tokens, reading),
                    branch_notice::deleted_branch_notice(self, tokens, reading),
                    branch_notice::tidied_notice(self, tokens, reading),
                    opening::open_banner(self, tokens, reading),
                    workspace(self, &selection, tokens, reading),
                    terminal_pane(self, tokens, reading),
                ]
                .width(Length::Fill)
                .height(Length::Fill),
            ]
            .height(Length::Fill),
            status_bar(self, tokens, reading),
        ],
        // Always the second layer, empty unless the sync buttons float, so that floating them
        // never moves the window's widgets in the tree (which would reset their scrolling).
        dock::dock_layer(self, tokens, reading)])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_app)),
            text_color: Some(tokens.text_secondary),
            border: Border::default(),
            shadow: Shadow::default(),
        });
        // The root is always `stack![main, settings, layer]`. iced keeps widget state (scroll offsets,
        // text cursors) by position in the tree, so swapping the root for a dialog or wrapping
        // it in a stack only while a menu is open reset every scrollable to the top.
        //
        // `opaque` keeps presses from what is underneath, but not the pointer's moves: the gates do
        // that, over the whole window or, for Settings, over its panel.
        let mut covered = false;
        let layer: Element<'_, Message> = if let Some(dialog) = self.dialog(tokens, reading) {
            let picks = self.compare.is_some() || self.create_prompt().is_some();
            if picks && self.clone_dialog.is_none() {
                // Compare's pickers, and the New worktree dialog's, open the palette over it.
                // Always a stack of two while it is up, so opening the palette never resets its
                // scroll or the field being typed in.
                let picker: Element<'_, Message> = palette_overlay(self, tokens, reading)
                    .unwrap_or_else(|| Space::new(Length::Shrink, Length::Shrink).into());
                stack![covering(dialog, &mut covered), picker].into()
            } else {
                covering(dialog, &mut covered)
            }
        } else if let Some(overlay) = shortcuts::shortcuts_overlay(self, tokens, reading) {
            covering(overlay, &mut covered)
        } else if let Some(overlay) = lost_stashes::lost_stashes_overlay(self, tokens, reading) {
            covering(overlay, &mut covered)
        } else if let Some(overlay) = palette_overlay(self, tokens, reading) {
            overlay
        } else if let Some(overlay) =
            repositories::repositories_flyout(self, top_bar::HEADER_HEIGHT, tokens, reading)
        {
            overlay
        } else if let Some(overlay) = branch_popup::branch_popup(self, tokens, reading) {
            overlay
        } else if let Some(overlay) = working_sets::set_list_overlay(self, tokens, reading) {
            overlay
        } else if let Some(overlay) = context_menu_overlay(self, tokens, reading) {
            overlay
        } else if let Some((label, seconds)) = self.loading_card() {
            // Covers the window and takes every click until the work lands.
            covering(opening::loading_cover(label, seconds, self.cancellable(), tokens, reading), &mut covered)
        } else {
            Space::new(Length::Shrink, Length::Shrink).into()
        };
        let covered = covered.then_some(Rectangle::with_size(Size::INFINITY));
        let (settings, under_settings): (Element<'_, Message>, _) = if self.settings_panel.open {
            (settings_panel(self, tokens), Some(self.settings_rect()))
        } else {
            (Space::new(Length::Shrink, Length::Shrink).into(), None)
        };
        stack![gate(main).covered(covered.or(under_settings)), gate(settings).covered(covered), layer].into()
    }

    /// The modal dialog that is waiting for the user, if any.
    fn dialog(&self, tokens: DesignTokens, reading: Reading) -> Option<Element<'_, Message>> {
        if let Some(dialog) = &self.clone_dialog {
            return Some(clone::clone_dialog(dialog, tokens, reading));
        }
        if let Some(dialog) = &self.init_dialog {
            return Some(init::init_dialog(dialog, tokens, reading));
        }
        if let Some(state) = &self.compare {
            return Some(compare::compare_window(self, state, tokens, reading));
        }
        // Only show the detach dialog while we are waiting for the user (dirty worktree).
        // Clean detach sets confirm_detach then immediately runs the job and clears it.
        if let Some(commit_id) = &self.confirm_detach {
            if self
                .session()
                .state
                .current_status
                .as_ref()
                .is_some_and(|status| {
                    !status.staged_files.is_empty()
                        || !status.unstaged_files.is_empty()
                        || !status.untracked_files.is_empty()
                })
            {
                return Some(confirm_detach(commit_id, tokens, reading));
            }
        }
        if let Some(files) = &self.confirm_discard {
            let question = crate::changes::discard_question(files, self.session().state.current_status.as_ref());
            return Some(confirm_discard(&question, tokens, reading));
        }
        if let Some(stash) = &self.confirm_drop {
            return Some(confirm_drop_stash(&stash.message, tokens, reading));
        }
        if let (Some(path), Some((title, body))) = (&self.confirm_forget, self.forget_prompt()) {
            return Some(confirm_forget_repository(&title, path, &body, tokens, reading));
        }
        if let Some(prompt) = &self.branch_prompt {
            let current = refs::current_branch_name(&self.session().state.branches);
            return Some(branch_prompt(prompt, tokens, reading, &current, self.publish_box_remote(), self.new_branch_note()));
        }
        if let Some(prompt) = &self.ref_prompt {
            return Some(ref_prompt::ref_prompt(self, prompt, tokens, reading));
        }
        if let Some(page) = &self.custom_actions.page {
            return Some(custom_actions::custom_actions_dialog(self, page, tokens, reading));
        }
        if let Some(dialog) = &self.tidy {
            return Some(tidy::tidy_dialog(self, dialog, tokens, reading));
        }
        if let Some(prompt) = &self.history_prompt {
            let branches = &self.session().state.branches;
            let current = refs::current_branch_name(branches);
            let mergeable: Vec<String> = branches
                .iter()
                .filter(|branch| !(branch.is_head && !branch.is_remote))
                .map(|branch| branch.name.clone())
                .collect();
            let preview = self.merge_preview.as_ref().map(|(_, state)| state);
            return Some(history_prompt(prompt, &mergeable, &current, preview, self.push_blocked.as_ref(), tokens, reading));
        }
        if let Some(prompt) = &self.stash_prompt {
            return Some(stash_dialog(prompt, tokens, reading));
        }
        if let Some(prompt) = &self.set_prompt {
            // A prompt whose workspace has gone shows nothing, and the checks below still run.
            if let Some(dialog) = working_sets::set_prompt_dialog(self, prompt, tokens, reading) {
                return Some(dialog);
            }
        }
        if let Some(prompt) = &self.worktree_prompt {
            let set = self.create_prompt().and_then(|prompt| self.settings.sidebar.set(prompt.set?));
            return Some(worktree_prompt(
                prompt,
                set.map(|set| set.name.as_str()),
                &self.settings.sidebar,
                self.error.as_deref(),
                self.worktree_busy,
                tokens,
                reading,
            ));
        }
        None
    }
}

/// How long the window takes to build on a large repository: 1,100 branches, 5,000 commits
/// and 16 worktrees of synthetic data, so the numbers compare run to run and machine to
/// machine. Ignored by default; read them in an optimised build:
///
/// ```text
/// cargo test --release -p gui_app perf_harness -- --ignored --nocapture
/// ```
#[cfg(test)]
mod perf_harness {
    use std::sync::Arc;
    use std::time::Instant;

    use core_domain::{Branch, Commit, ViewEvent, Worktree};
    use test_support::FakeGitRepository;

    use super::*;

    const COMMITS: usize = 5_000;
    const LOCAL_BRANCHES: usize = 300;
    const BRANCHES: usize = 1_100;
    const WORKTREES: usize = 16;
    const RUNS: usize = 20;

    fn big_app() -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        let key = app.active_key();
        let commits: Vec<Commit> = (0..COMMITS)
            .map(|index| Commit {
                id: format!("{index:040x}"),
                parent_ids: if index + 1 < COMMITS { vec![format!("{:040x}", index + 1)] } else { vec![] },
                author: format!("author {}", index % 7),
                message: format!("feat(area-{}): subject {index} of a line long enough to be real", index % 13),
                timestamp: 1_700_000_000 - index as i64 * 60,
            })
            .collect();
        let branches: Vec<Branch> = (0..BRANCHES)
            .map(|index| {
                let local = index < LOCAL_BRANCHES;
                Branch {
                    name: if local {
                        format!("feature/area-{}/topic-{index}", index % 20)
                    } else {
                        format!("origin/feature/area-{}/topic-{index}", index % 20)
                    },
                    is_remote: !local,
                    is_head: index == 0,
                    tip: format!("{:040x}", index % COMMITS),
                    ahead: index % 3,
                    behind: index % 5,
                }
            })
            .collect();
        let _ = app.update(Message::RepositoryLoaded(
            key,
            vec![ViewEvent::LogUpdated(commits), ViewEvent::BranchesUpdated(branches)],
        ));
        app.worktree_catalogue = (0..WORKTREES)
            .map(|index| Worktree {
                path: format!("D:/Repos/wt-{index}"),
                branch: format!("feature/area-{}/topic-{index}", index % 20),
                is_main: index == 0,
                locked: None,
            })
            .collect();
        // The views draw the model, which `update` rebuilds; this scene set the catalogue by hand.
        app.rebuild_sidebar();
        app
    }

    /// Milliseconds per run of `build`, after one warm-up run.
    fn per_run<T>(mut build: impl FnMut() -> T) -> f64 {
        drop(build());
        let started = Instant::now();
        for _ in 0..RUNS {
            drop(build());
        }
        started.elapsed().as_secs_f64() * 1_000.0 / RUNS as f64
    }

    #[test]
    #[ignore = "a timing report, not a check: run with --ignored --nocapture in release"]
    fn window_build_times_on_a_large_repository() {
        let mut app = big_app();
        let tokens = app.tokens;
        let reading = compact(reading(&app.settings));
        let session = app.session();
        let selection = session.shown_selection();

        let whole = per_run(|| app.view());
        let explorer_pane = per_run(|| explorer::explorer_pane(&app, tokens, reading));
        let index_started = Instant::now();
        drop(history::history_table(&app, &selection, 1_200.0, tokens, reading));
        let history_first = index_started.elapsed().as_secs_f64() * 1_000.0;
        let history_cached = per_run(|| history::history_table(&app, &selection, 1_200.0, tokens, reading));
        // What one streamed chunk costs the index today: every row again, text already measured.
        let history_rebuilt = per_run(|| {
            app.session_mut().history_generation += 1;
            drop(history::history_table(&app, &selection, 1_200.0, tokens, reading));
        });

        // Settings can stay open all day, so it is paid for on every rebuild.
        app.agent_models = (0..400).map(|index| format!("vendor/model-{index}")).collect();
        let _ = app.update(Message::OpenSettings);
        let with_settings = per_run(|| app.view());

        // The sidebar model is rebuilt after every message, so it must stay far below a frame:
        // 51 worktrees and 8 tabs, timed on its own after the view figures (which keep their scene).
        app.worktree_catalogue = (0..51)
            .map(|index| Worktree {
                path: format!("D:/Repos/wt-{index}"),
                branch: format!("feature/area-{}/topic-{index}", index % 20),
                is_main: index == 0,
                locked: None,
            })
            .collect();
        for index in 1..8 {
            app.sessions.push(crate::session::WorktreeSession::new(
                format!("D:/Repos/wt-{index}"),
                Arc::new(FakeGitRepository::ok()),
                app.settings.clone(),
            ));
        }
        // Moving the front tab changes what the model is built from, so each run builds it.
        let mut front = 0;
        let sidebar_rebuilt = per_run(|| {
            front ^= 1;
            app.active = front;
            app.rebuild_sidebar();
        });
        let sidebar_unchanged = per_run(|| app.rebuild_sidebar());

        eprintln!("perf_harness: {BRANCHES} branches, {COMMITS} commits, {WORKTREES} worktrees");
        eprintln!("  whole window (history pane excluded, it lays out lazily): {whole:.2} ms");
        eprintln!("  the same, Settings open with 400 models loaded:          {with_settings:.2} ms");
        eprintln!("  explorer pane:                                           {explorer_pane:.2} ms");
        eprintln!("  history table, index built cold:                         {history_first:.2} ms");
        eprintln!("  history table, index cached:                             {history_cached:.2} ms");
        eprintln!("  history table, index rebuilt (text cache warm):          {history_rebuilt:.2} ms");
        eprintln!(
            "  sidebar model, 51 worktrees and 8 tabs: built {sidebar_rebuilt:.3} ms, nothing changed {sidebar_unchanged:.3} ms"
        );
    }
}
