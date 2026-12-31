use crate::app::{GitApp, Message};
use crate::palette::REPOSITORY_SCOPE;
use crate::theme::DesignTokens;
use iced::widget::{column, container, row, text, Space};
use iced::{Alignment, Background, Border, Color, Element, Length, Shadow, Theme};

use super::chrome::{branch_chip, quiet_button, Reading};
use super::refs::current_branch_name;

/// Identity row: app mark, repository name and folder, then app-level commands.
const TITLE_ROW_HEIGHT: f32 = 36.0;
/// Branch row: the branch chip and tracking line, then branch and view commands.
/// Its own row so a long repository path can never push the chip around.
const BRANCH_ROW_HEIGHT: f32 = 34.0;
/// Both rows plus the hairline under them: where the area below the header starts.
pub(crate) const HEADER_HEIGHT: f32 = TITLE_ROW_HEIGHT + BRANCH_ROW_HEIGHT + 1.0;
const TOP_BAR_PADDING: f32 = 12.0;
const CLUSTER_SPACING: f32 = 8.0;
const COMMAND_SPACING: f32 = 6.0;

const OPEN_REPOSITORY: &str = "Open…";
const CLONE_REPOSITORY: &str = "Clone…";
const INIT_REPOSITORY: &str = "Initialise…";
const RECENT_REPOSITORIES: &str = "Recent";
const SETTINGS: &str = "Settings";
const NEW_WORKSPACE: &str = "New workspace";
const MARK_HEIGHT: f32 = 11.0;
const MARK_THICKNESS: f32 = 2.0;
const MARK_GAP: f32 = 1.5;

pub(super) fn top_bar<'a>(
    app: &'a GitApp,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    column![
        chrome_row(title_row(app, tokens, reading), TITLE_ROW_HEIGHT, tokens),
        chrome_row(branch_row(app, tokens, reading), BRANCH_ROW_HEIGHT, tokens),
    ]
    .into()
}

fn chrome_row<'a>(
    content: Element<'a, Message>,
    height: f32,
    tokens: DesignTokens,
) -> Element<'a, Message> {
    // At least `height` tall, taller when a long name wraps: names are never clipped.
    let pad = ((height - 22.0) / 2.0).max(4.0);
    container(content)
        .width(Length::Fill)
        .padding([pad, TOP_BAR_PADDING])
        .align_y(Alignment::Center)
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_chrome)),
            text_color: Some(tokens.text_primary),
            border: Border::default(),
            shadow: Shadow::default(),
        })
        .into()
}

fn title_row<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let path = &app.session().path;
    let mut bar = row![super::wordmark::wordmark(app.settings.header_mark, tokens, reading), separator(tokens)]
        .spacing(CLUSTER_SPACING)
        .align_y(Alignment::Center)
        .width(Length::Fill);
    if app.sidebar.chips.is_empty() {
        // No workspace made: the repository and its folder, and a way to make one.
        bar = bar.push(repository_name(app.settings.sidebar.chosen_name(path), path, tokens, reading)).push(repository_folder(path, tokens, reading));
        bar = bar.push(quiet_button(NEW_WORKSPACE, Message::AskNewSet { filing: None }, !app.opening, tokens, reading));
    } else {
        // The chips take the place of the name and folder: the window's title and the tab say which
        // folder this is, and the whole of it is in their tips.
        bar = bar.push(super::working_sets::chips_row(app, tokens, reading));
    }
    bar = bar.push(quiet_button(
        RECENT_REPOSITORIES,
        Message::TogglePalette(format!("{REPOSITORY_SCOPE} ")),
        !app.session().state.loading && app.settings.recent_repositories.len() > 1,
        tokens,
        reading,
    ));
    bar = bar.push(quiet_button(
        CLONE_REPOSITORY,
        Message::OpenClone,
        !app.session().state.loading,
        tokens,
        reading,
    ));
    // Picks a folder, then shows it and its name: nothing is created until that is confirmed.
    bar = bar.push(quiet_button(
        INIT_REPOSITORY,
        Message::ChooseInitFolder,
        !app.session().state.loading && !app.opening,
        tokens,
        reading,
    ));
    bar = bar.push(quiet_button(
        OPEN_REPOSITORY,
        Message::ChooseRepositoryFolder,
        !app.session().state.loading,
        tokens,
        reading,
    ));
    bar.push(quiet_button(
        SETTINGS,
        app.settings_button(),
        true,
        tokens,
        reading,
    ))
    .into()
}

fn branch_row<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let branch_name = current_branch_name(&app.session().state.branches);
    let summary = crate::tracking::tracking_summary(
        app.session().state.current_status.as_ref(),
        app.session().state.loading,
        on_branch(app),
    );

    // Three slots: the two sides share the spare width equally, so the sync group sits on the
    // window's centre line whatever the branch name or path. Each side clips rather than push.
    let left = container(
        row![
            repository_label(&app.sidebar.repository_name, tokens, reading),
            branch_chip(
                branch_name,
                Message::ToggleBranchList,
                !app.session().state.loading,
                app.files_rail_open && !app.session().explorer_collapsed.local,
                tokens,
                reading,
            ),
            tracking(summary, tokens, reading),
        ]
        .spacing(COMMAND_SPACING)
        .align_y(Alignment::Center)
        // A long branch pushes the status line onto the next line instead of cutting either.
        .wrap(),
    )
    .width(Length::Fill);
    // The compare / conflict window: the selected change against HEAD, or yours against
    // theirs when the file is conflicted.
    let right = container(
        row![
            super::chrome::labelled_button(
                crate::icons::Icon::Compare,
                "Compare".to_string(),
                Message::OpenCompare { path: None, against: None },
                !app.session().state.loading,
                false,
                tokens,
                reading,
            ),
            diff_window_toggle(app, tokens, reading),
        ]
        // Beside, Wide and Focus place the Diff pane, which is not there while the window is.
        .push_maybe(app.diff_window.is_off().then(|| hunk_segment(app.hunk_mode, tokens)))
        .push(layout_segment(app.layout, tokens))
        .spacing(COMMAND_SPACING)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .align_x(iced::alignment::Horizontal::Right)
    .clip(true);

    row![left, sync_place(app, tokens, reading), right]
        .spacing(COMMAND_SPACING)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .into()
}

/// The open repository's name at the start of the branch row, so a branch is never read without
/// the repository it is in. Nothing on the welcome screen, which has no repository.
fn repository_label<'a>(name: &str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    if name.is_empty() {
        return Space::new(Length::Shrink, Length::Shrink).into();
    }
    text(name.to_string())
        .font(reading.font)
        .size(reading.size)
        .wrapping(iced::widget::text::Wrapping::None)
        .style(move |_| iced::widget::text::Style { color: Some(tokens.text_secondary) })
        .into()
}

const FLOAT_TIP_KEY: &str = "sync-float";
const FETCH_TIP_KEY: &str = "sync-fetch";
const SHOW_TIP_KEY: &str = "sync-show";

/// What stands in the header where the sync buttons are by default: the buttons with a switch
/// that floats them, nothing while they float, or the button that brings a hidden dock back.
fn sync_place<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    use core_domain::DockPlace;
    match app.settings.sync_dock {
        DockPlace::Bar => row![
            sync_group(app, tokens, reading),
            // The same tools as on the floating dock, so pinning the dock here loses none.
            super::dock::rule(tokens),
            super::dock::tools(app, tokens, reading),
            super::dock::rule(tokens),
            super::chrome::icon_button(
                crate::icons::Icon::Pinned,
                "Float these buttons over the window",
                FLOAT_TIP_KEY,
                app.tip_ready(FLOAT_TIP_KEY),
                Message::SyncDockPlaced(DockPlace::Floating),
                true,
                false,
                tokens,
                reading,
            ),
        ]
        .spacing(COMMAND_SPACING)
        .align_y(Alignment::Center)
        .into(),
        DockPlace::Floating => Space::new(Length::Shrink, Length::Shrink).into(),
        DockPlace::Hidden => super::chrome::icon_button(
            crate::icons::Icon::Eye,
            "Show Fetch, Pull, Push and Stash",
            SHOW_TIP_KEY,
            app.tip_ready(SHOW_TIP_KEY),
            Message::SyncDockPlaced(DockPlace::Floating),
            true,
            false,
            tokens,
            reading,
        ),
    }
}

/// Fetch, Pull ↓n, Push ↑n (or Publish to …, or Force push ↑n) and Stash (n files), fed by
/// the same tracking state as the branch line. A disabled button explains itself on hover.
pub(super) fn sync_group<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let session = app.session();
    let status = session.state.current_status.as_ref();
    let running = running_in(app).or(session.state.loading.then_some("Refresh"));
    let [fetch, pull, push] = crate::tracking::sync_buttons(status, &session.state.remotes, running, on_branch(app));
    let stash = crate::tracking::stash_button(status, running);
    // A greyed Fetch says why instead; the tip is for the one that can be pressed.
    let fetched = crate::tracking::fetch_tip(session.state.last_fetch, crate::activity::unix_now(), &session.state.remotes, &reading.dates())
        .filter(|_| fetch.enabled);
    let fetch = sync_button(crate::icons::Icon::Fetch, fetch, tokens, reading);
    let fetch = match fetched {
        Some(tip) => super::chrome::with_tip(fetch, tip, FETCH_TIP_KEY.to_string(), app.tip_ready(FETCH_TIP_KEY), tokens, reading),
        None => fetch,
    };
    let group = row![
        iced::widget::mouse_area(fetch)
            .on_right_press(Message::OpenContextMenu { target: crate::context_menu::ContextTarget::Fetch }),
        sync_button(crate::icons::Icon::Pull, pull, tokens, reading),
    ]
    .spacing(COMMAND_SPACING)
    .align_y(Alignment::Center);
    // The count of commits behind, as a button of its own: it opens the Incoming window.
    let group = match crate::tracking::review_incoming_label(status) {
        Some(count) => group.push(review_button(app, core_domain::ReviewDirection::Incoming, count, tokens, reading)),
        None => group,
    };
    let group = group.push(sync_button(crate::icons::Icon::Push, push, tokens, reading));
    // The count of commits ahead, as a button of its own: it opens the Outgoing window.
    let group = match crate::tracking::review_outgoing_label(status) {
        Some(count) => group.push(review_button(app, core_domain::ReviewDirection::Outgoing, count, tokens, reading)),
        None => group,
    };
    group.push(sync_button(crate::icons::Icon::Stash, stash, tokens, reading)).into()
}

const REVIEW_TIP_KEY: &str = "review-outgoing";
const REVIEW_INCOMING_TIP_KEY: &str = "review-incoming";

/// "↑3" beside Push, or "↓3" beside Pull: what would be pushed, or what a pull would bring, in
/// a window of its own. It only reads, so it can be pressed while git is busy.
fn review_button<'a>(
    app: &GitApp,
    direction: core_domain::ReviewDirection,
    count: String,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    use crate::outgoing_window::{OutgoingMessage, REVIEW_INCOMING_LABEL, REVIEW_LABEL};
    let review = OutgoingMessage::Review { worktree: None, branch: None };
    let (message, label, key) = match direction {
        core_domain::ReviewDirection::Outgoing => (Message::Outgoing(review), REVIEW_LABEL, REVIEW_TIP_KEY),
        core_domain::ReviewDirection::Incoming => (Message::Incoming(review), REVIEW_INCOMING_LABEL, REVIEW_INCOMING_TIP_KEY),
    };
    let control = iced::widget::button(super::chrome::counted(&count, None, true, reading.font, reading.size, tokens))
        // As tall as Push, and narrower.
        .padding([SYNC_PADDING[0], 6.0])
        .on_press(message)
        .style(move |_theme, status| super::chrome::bordered_button(tokens, status, true, false));
    super::chrome::with_tip(control, label.to_string(), key.to_string(), app.tip_ready(key), tokens, reading)
}

/// Whether the active tab has a local branch checked out; false on a detached HEAD.
fn on_branch(app: &GitApp) -> bool {
    crate::tracking::on_branch(&app.session().state.branches)
}

/// The git action running in the active tab's worktree, by title ("Fetch", "Pull"…).
fn running_in(app: &GitApp) -> Option<&str> {
    let entry = app.activity.running()?;
    match &entry.running {
        Some((crate::activity::Lane::Worktree(path), _)) if *path == app.session().path => {
            Some(entry.record.title.as_str())
        }
        _ => None,
    }
}

/// What a sync button sends. Force push only ever opens its confirm.
fn sync_message(action: crate::tracking::SyncAction) -> Message {
    use crate::tracking::SyncAction;
    match action {
        SyncAction::Fetch => Message::Fetch,
        SyncAction::Pull => Message::Pull,
        SyncAction::Push => Message::Push,
        SyncAction::Publish(remote) => Message::Publish(remote),
        SyncAction::PublishNew => Message::Refs(crate::ref_admin::RefMessage::AskPublish),
        SyncAction::ForcePush => Message::AskForcePush,
        SyncAction::CreateBranch => Message::AskCreateBranchFrom("HEAD".to_string()),
        SyncAction::Stash => Message::StashPush,
    }
}

/// Fetch, Pull, Push and Stash are what one reaches for most: taller than the buttons round them.
pub(super) const SYNC_PADDING: [f32; 2] = [6.0, 10.0];

fn sync_button<'a>(
    icon: crate::icons::Icon,
    button: crate::tracking::SyncButton,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    // Create branch… carries Create's own mark, as in the Inspector head.
    let icon = if button.action == crate::tracking::SyncAction::CreateBranch { crate::icons::Icon::Add } else { icon };
    let message = sync_message(button.action);
    let drawn = super::chrome::padded_button(icon, button.label, SYNC_PADDING, message, button.enabled, false, tokens, reading);
    super::chrome::with_reason(drawn, button.reason, button.enabled, tokens, reading)
}

/// A thin upright rule between the mark and the repository.
fn separator<'a>(tokens: DesignTokens) -> Element<'a, Message> {
    container(column![])
        .width(Length::Fixed(1.0))
        .height(Length::Fixed(16.0))
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.border)),
            ..container::Style::default()
        })
        .into()
}

/// His name for the repository, else the folder's own name, which is what people call it.
fn repository_name<'a>(chosen: Option<&str>, path: &str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    super::chrome::full_text(
        chosen.unwrap_or_else(|| crate::session::basename(path)).to_string(),
        crate::appearance::weighted(reading.font, iced::font::Weight::Semibold),
        reading.size,
        tokens.text_primary,
    )
}

/// The full folder, muted, in the room that is left. It says which worktree this window is
/// working in, so it wraps rather than being cut.
fn repository_folder<'a>(path: &str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    container(super::chrome::full_text(crate::session::shown_path(path), reading.mono, crate::appearance::step_down(reading.size, 1.0, 10.0), tokens.text_muted))
        .width(Length::Fill)
        .into()
}

fn tracking<'a>(summary: String, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    super::chrome::counted(&summary, Some(tokens.text_secondary), true, reading.font, reading.size, tokens)
}

/// Starts the Diff window or closes it: filled while it is on, disabled (saying why) when
/// Cthulhu Resolve is not built, and while it starts.
fn diff_window_toggle<'a>(app: &GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let toggle = app.diff_window_toggle();
    super::chrome::with_reason(
        super::chrome::labelled_button(
            crate::icons::Icon::SplitView,
            toggle.label.to_string(),
            Message::ToggleDiffWindow,
            toggle.enabled,
            toggle.on && toggle.enabled,
            tokens,
            reading,
        ),
        toggle.reason,
        toggle.enabled,
        tokens,
        reading,
    )
}

fn hunk_segment<'a>(current: crate::layout::HunkMode, tokens: DesignTokens) -> Element<'a, Message> {
    container(
        row![
            hunk_button(crate::layout::HunkMode::Beside, current, tokens),
            hunk_button(crate::layout::HunkMode::Wide, current, tokens),
            hunk_button(crate::layout::HunkMode::Focus, current, tokens),
        ]
        .spacing(0),
    )
    .style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(tokens.chip)),
        text_color: Some(tokens.text_primary),
        border: Border {
            color: tokens.chip_border,
            width: 1.0,
            radius: tokens.radius.control.into(),
        },
        shadow: Shadow::default(),
    })
    .into()
}

fn hunk_button<'a>(
    mode: crate::layout::HunkMode,
    current: crate::layout::HunkMode,
    tokens: DesignTokens,
) -> Element<'a, Message> {
    let active = mode == current;
    let ink = if active {
        tokens.on_accent
    } else {
        tokens.text_primary
    };
    let label = match mode {
        crate::layout::HunkMode::Beside => "B",
        crate::layout::HunkMode::Wide => "W",
        crate::layout::HunkMode::Focus => "F",
    };
    iced::widget::button(
        text(label)
            .size(11.0)
            .style(move |_| text::Style { color: Some(ink) }),
    )
    .padding([4, 6])
    .on_press(Message::SetHunkMode(mode))
    .style(move |_theme, status| {
        let hot = matches!(
            status,
            iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
        );
        iced::widget::button::Style {
            background: Some(Background::Color(if active {
                tokens.accent_primary
            } else if hot {
                tokens.bg_raised
            } else {
                tokens.chip
            })),
            text_color: ink,
            border: Border {
                color: if active {
                    tokens.accent_primary
                } else {
                    tokens.chip_border
                },
                width: 1.0,
                radius: tokens.radius.joined.into(),
            },
            shadow: Shadow::default(),
        }
    })
    .into()
}

fn layout_segment<'a>(
    current: crate::layout::LayoutPreset,
    tokens: DesignTokens,
) -> Element<'a, Message> {
    container(
        row![
            layout_button(crate::layout::LayoutPreset::Log, current, tokens),
            layout_button(crate::layout::LayoutPreset::Columns, current, tokens),
            layout_button(
                crate::layout::LayoutPreset::InspectorOverDiff,
                current,
                tokens,
            ),
            layout_button(crate::layout::LayoutPreset::Stacked, current, tokens),
        ]
        .spacing(0),
    )
    .style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(tokens.chip)),
        text_color: Some(tokens.text_primary),
        border: Border {
            color: tokens.chip_border,
            width: 1.0,
            radius: tokens.radius.control.into(),
        },
        shadow: Shadow::default(),
    })
    .into()
}

fn layout_button<'a>(
    preset: crate::layout::LayoutPreset,
    current: crate::layout::LayoutPreset,
    tokens: DesignTokens,
) -> Element<'a, Message> {
    let active = preset == current;
    let ink = if active {
        tokens.on_accent
    } else {
        tokens.text_primary
    };
    iced::widget::button(layout_mark(preset, ink))
        .padding([4, 6])
        .on_press(Message::SetLayout(preset))
        .style(move |_theme, status| {
            let hot = matches!(
                status,
                iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
            );
            iced::widget::button::Style {
                background: Some(Background::Color(if active {
                    tokens.accent_primary
                } else if hot {
                    tokens.bg_raised
                } else {
                    tokens.chip
                })),
                text_color: ink,
                border: Border {
                    color: if active {
                        tokens.accent_primary
                    } else {
                        tokens.chip_border
                    },
                    width: 1.0,
                    radius: tokens.radius.joined.into(),
                },
                shadow: Shadow::default(),
            }
        })
        .into()
}

fn layout_mark(preset: crate::layout::LayoutPreset, ink: Color) -> Element<'static, Message> {
    match preset {
        // History | inspector above a full-width diff.
        crate::layout::LayoutPreset::Log => iced::widget::column![
            row![mark_bar(7.0, 5.0, ink), mark_bar(3.0, 5.0, ink)].spacing(MARK_GAP),
            mark_bar(MARK_HEIGHT, 4.0, ink),
        ]
        .spacing(MARK_GAP)
        .into(),
        crate::layout::LayoutPreset::Columns => row![
            mark_bar(MARK_THICKNESS, MARK_HEIGHT, ink),
            mark_bar(MARK_THICKNESS, MARK_HEIGHT, ink),
            mark_bar(MARK_THICKNESS, MARK_HEIGHT, ink),
            mark_bar(MARK_THICKNESS, MARK_HEIGHT, ink),
        ]
        .spacing(MARK_GAP)
        .align_y(Alignment::Center)
        .into(),
        crate::layout::LayoutPreset::InspectorOverDiff => row![
            mark_bar(MARK_THICKNESS, MARK_HEIGHT, ink),
            iced::widget::column![mark_bar(5.0, 4.0, ink), mark_bar(5.0, 5.0, ink),]
                .spacing(MARK_GAP),
            mark_bar(MARK_THICKNESS, MARK_HEIGHT, ink),
        ]
        .spacing(MARK_GAP)
        .align_y(Alignment::Center)
        .into(),
        crate::layout::LayoutPreset::Stacked => iced::widget::column![
            mark_bar(MARK_HEIGHT, MARK_THICKNESS, ink),
            mark_bar(MARK_HEIGHT, MARK_THICKNESS, ink),
            mark_bar(MARK_HEIGHT, MARK_THICKNESS, ink),
            mark_bar(MARK_HEIGHT, MARK_THICKNESS, ink),
        ]
        .spacing(MARK_GAP)
        .into(),
    }
}

fn mark_bar(width: f32, height: f32, ink: Color) -> Element<'static, Message> {
    iced::widget::container(iced::widget::column![])
        .width(Length::Fixed(width))
        .height(Length::Fixed(height))
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(ink)),
            text_color: None,
            border: Border::default(),
            shadow: Shadow::default(),
        })
        .into()
}
