use crate::app::{GitApp, Message};
use crate::appearance::UI_FONTS;
use crate::theme::DesignTokens;
use core_domain::{AppSettings, GitBehaviour, PullMode, WorktreeTabRetention};

/// The Appearance row for the Diff window's text size.
const DIFF_WINDOW_TEXT_SIZE: &str = "Diff window text size";

/// Wraps [`WorktreeTabRetention`] so the Settings pick list can show friendly labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RetentionChoice(WorktreeTabRetention);

const RETENTION_CHOICES: [RetentionChoice; 3] = [
    RetentionChoice(WorktreeTabRetention::Full),
    RetentionChoice(WorktreeTabRetention::Partial),
    RetentionChoice(WorktreeTabRetention::PathOnly),
];

impl std::fmt::Display for RetentionChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            WorktreeTabRetention::Full => "Everything",
            WorktreeTabRetention::Partial => "Message and marks",
            WorktreeTabRetention::PathOnly => "Path only",
        })
    }
}
/// Wraps [`core_domain::HeaderMark`] so the pick list shows readable names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MarkChoice(core_domain::HeaderMark);

const MARK_CHOICES: [MarkChoice; 5] = [
    MarkChoice(core_domain::HeaderMark::ALL[0]),
    MarkChoice(core_domain::HeaderMark::ALL[1]),
    MarkChoice(core_domain::HeaderMark::ALL[2]),
    MarkChoice(core_domain::HeaderMark::ALL[3]),
    MarkChoice(core_domain::HeaderMark::ALL[4]),
];

impl std::fmt::Display for MarkChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(super::wordmark::mark_label(self.0))
    }
}

/// Wraps [`PullMode`] so the pick list names each mode and its command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PullChoice(PullMode);

const PULL_CHOICES: [PullChoice; 3] = [
    PullChoice(PullMode::ALL[0]),
    PullChoice(PullMode::ALL[1]),
    PullChoice(PullMode::ALL[2]),
];

impl std::fmt::Display for PullChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            PullMode::FastForwardOnly => "Fast-forward only (--ff-only)",
            PullMode::Merge => "Merge (fast-forward when possible)",
            PullMode::Rebase => "Rebase (--rebase)",
        })
    }
}

/// Wraps the auto-fetch interval in minutes; 0 is off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FetchEvery(u16);

impl std::fmt::Display for FetchEvery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            0 => f.write_str("Off"),
            1 => f.write_str("Every minute"),
            minutes => write!(f, "Every {minutes} minutes"),
        }
    }
}

/// The intervals offered, plus one a hand-edited settings file holds, so the list never shows
/// a blank for a value that is in force.
fn fetch_choices(current: u16) -> Vec<FetchEvery> {
    let mut choices: Vec<FetchEvery> = GitBehaviour::AUTO_FETCH_CHOICES.into_iter().map(FetchEvery).collect();
    if !GitBehaviour::AUTO_FETCH_CHOICES.contains(&current) {
        choices.push(FetchEvery(current));
        choices.sort_by_key(|choice| choice.0);
    }
    choices
}

/// The Git row for what Jump to Source runs.
const EDITOR_COMMAND: &str = "Editor command";

/// A ready-made editor command, which fills the box when picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct EditorChoice {
    name: &'static str,
    command: &'static str,
}

const EDITOR_CHOICES: [EditorChoice; 3] = [
    EditorChoice { name: "Rider", command: r#"rider --line {line} "{file}""# },
    EditorChoice { name: "VS Code", command: r#"code -g "{file}:{line}""# },
    EditorChoice { name: "Zed", command: r#"zed "{file}:{line}""# },
];

impl std::fmt::Display for EditorChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name)
    }
}

use iced::widget::{
    button, checkbox, column, container, horizontal_space, mouse_area, opaque, pick_list, row, scrollable, slider, text,
    text_input, Space,
};
use iced::{mouse, Alignment, Background, Border, Color, Element, Length, Padding, Shadow, Theme};

use super::chrome::{command_button, field_style, hairline, icon_button, reading, Reading};
use crate::icons::Icon;
use crate::settings_panel::PANEL_ID;
use crate::app::SettingsTab;

const TITLE_BAR_HEIGHT: f32 = 34.0;
const CLOSE_TIP: &str = "Close (Esc)";
/// Form fields stop at a comfortable reading width inside the wider panel.
const FIELD_WIDTH: f32 = 460.0;

/// Settings: a panel that floats over the app, dragged by its title bar. The app around it stays
/// in use and shows each change as it is made. Escape or ✕ closes it.
pub(super) fn settings_panel<'a>(app: &'a GitApp, tokens: DesignTokens) -> Element<'a, Message> {
    let reading = reading(&app.settings);
    let body = match app.settings_tab {
        SettingsTab::Appearance => appearance_tab(app, tokens, reading),
        SettingsTab::Git => git_tab(app.settings.git, &app.settings.editor_command, tokens, reading),
        SettingsTab::Changes => changes_tab(app, tokens, reading),
        SettingsTab::WorktreeTabs => worktree_tabs_tab(app, tokens, reading),
        SettingsTab::Agents => agents_tab(app, tokens, reading),
    };
    let place = app.settings_rect();
    let panel = column![
        title_bar(app, tokens, reading),
        hairline(tokens),
        tab_bar(app.settings_tab, tokens, reading),
        hairline(tokens),
        scrollable(container(body).padding([16.0, tokens.space.dialog_inset]).width(Length::Fill)).height(Length::Fill),
    ];
    let card = container(panel)
        .id(container::Id::new(PANEL_ID))
        .width(Length::Fixed(place.width))
        .height(Length::Fixed(place.height))
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_sidebar)),
            text_color: Some(tokens.text_primary),
            border: Border { color: tokens.border, width: 1.0, radius: tokens.radius.dialog.into() },
            shadow: tokens.shadow.popup,
        });
    container(opaque(card))
        .padding(Padding { top: place.y, left: place.x, ..Padding::ZERO })
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// The bar the panel is dragged by, and its ✕.
fn title_bar<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let held = app.settings_panel.drag.is_some();
    let title = row![
        grip(tokens),
        text("Settings").font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(tokens.text_primary) }),
    ]
    .spacing(tokens.space.cluster_gap)
    .align_y(Alignment::Center);
    let handle = mouse_area(
        container(title).padding([0.0, tokens.space.bar_inset]).width(Length::Fill).center_y(Length::Fill),
    )
    .on_press(Message::SettingsDragStarted)
    .interaction(if held { mouse::Interaction::Grabbing } else { mouse::Interaction::Grab });
    let close = icon_button(
        Icon::Close,
        CLOSE_TIP,
        CLOSE_TIP,
        app.tip_ready(CLOSE_TIP),
        Message::CloseSettings,
        true,
        false,
        tokens,
        reading,
    );
    container(row![handle, container(close).padding([0.0, 6.0])].align_y(Alignment::Center))
        .height(Length::Fixed(TITLE_BAR_HEIGHT))
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_chrome)),
            // Inside the card's hairline, so the corners stay concentric.
            border: Border { radius: iced::border::top(tokens.radius.dialog - 1.0), ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

/// Two columns of three dots: "take me here". The icon font has none.
fn grip<'a>(tokens: DesignTokens) -> Element<'a, Message> {
    let dot = move || {
        container(Space::new(Length::Fixed(2.0), Length::Fixed(2.0))).style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.text_muted)),
            ..container::Style::default()
        })
    };
    let dots = move || column![dot(), dot(), dot()].spacing(2);
    row![dots(), dots()].spacing(2).into()
}

/// The tabs, left to right; the one in front is underlined in the accent colour.
fn tab_bar<'a>(current: SettingsTab, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let tabs = SettingsTab::ALL.into_iter().map(|tab| {
        let on = tab == current;
        let ink = if on { tokens.text_primary } else { tokens.text_secondary };
        let underline = if on { tokens.accent_primary } else { Color::TRANSPARENT };
        let name = text(tab.label()).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(ink) });
        let marked = column![
            container(name).padding([6.0, 12.0]),
            container(horizontal_space().height(Length::Fixed(2.0))).width(Length::Fill).style(move |_theme: &Theme| {
                container::Style { background: Some(Background::Color(underline)), ..container::Style::default() }
            }),
        ]
        .width(Length::Shrink);
        button(marked)
            .padding(0)
            .on_press(Message::SettingsTabChosen(tab))
            .style(move |_theme, status| button::Style {
                background: matches!(status, button::Status::Hovered).then_some(Background::Color(tokens.bg_raised)),
                text_color: ink,
                border: Border { radius: tokens.radius.control.into(), ..Border::default() },
                shadow: Shadow::default(),
            })
            .into()
    });
    row(tabs).spacing(4).padding([0.0, 14.0]).into()
}

fn heading<'a>(value: &'static str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    text(value).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(tokens.text_secondary) }).into()
}

fn note<'a>(value: &'static str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    text(value)
        .font(reading.font)
        .size((reading.size - 2.0).max(11.0))
        .style(move |_| text::Style { color: Some(tokens.text_muted) })
        .into()
}

fn form(items: Vec<Element<'_, Message>>) -> Element<'_, Message> {
    iced::widget::Column::with_children(items).spacing(10).width(Length::Fixed(FIELD_WIDTH)).into()
}

fn appearance_tab<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let settings = &app.settings;
    let selected = UI_FONTS.iter().copied().find(|font| *font == settings.ui_font);
    let size = settings.ui_size.clamp(AppSettings::MIN_UI_SIZE, AppSettings::MAX_UI_SIZE);
    let diff_size = settings
        .diff_window_font_size
        .clamp(AppSettings::MIN_DIFF_WINDOW_FONT_SIZE, AppSettings::MAX_DIFF_WINDOW_FONT_SIZE);
    form(vec![
        heading("Font", tokens, reading),
        pick_list(UI_FONTS, selected, |font| Message::UiFontChosen(font.to_string())).text_size(reading.size).width(Length::Fill).into(),
        row![
            heading("Size", tokens, reading),
            slider(AppSettings::MIN_UI_SIZE..=AppSettings::MAX_UI_SIZE, size, Message::UiSizeChosen),
            text(size.to_string()).font(reading.mono).size(reading.size).style(move |_| text::Style { color: Some(tokens.text_primary) }),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .into(),
        row![
            heading(DIFF_WINDOW_TEXT_SIZE, tokens, reading),
            slider(
                AppSettings::MIN_DIFF_WINDOW_FONT_SIZE..=AppSettings::MAX_DIFF_WINDOW_FONT_SIZE,
                diff_size,
                Message::DiffWindowFontSizeChosen
            ),
            text(diff_size.to_string()).font(reading.mono).size(reading.size).style(move |_| text::Style { color: Some(tokens.text_primary) }),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .into(),
        heading("Header mark", tokens, reading),
        pick_list(MARK_CHOICES, Some(MarkChoice(settings.header_mark)), |choice| Message::HeaderMarkChosen(choice.0))
            .text_size(reading.size)
            .width(Length::Fill)
            .into(),
    ])
}

/// Pull, merge, fetch and push, whose controls each send the whole group with their one change;
/// then the editor command.
fn git_tab<'a>(git: GitBehaviour, editor_command: &'a str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let toggle = |label: &'static str, on: bool, set: fn(&mut GitBehaviour, bool)| {
        checkbox(label, on)
            .on_toggle(move |value| {
                let mut changed = git;
                set(&mut changed, value);
                Message::GitBehaviourChanged(changed)
            })
            .text_size(reading.size)
            .font(reading.font)
    };
    form(vec![
        heading("Pull", tokens, reading),
        pick_list(PULL_CHOICES, Some(PullChoice(git.pull_mode)), move |choice| {
            Message::GitBehaviourChanged(GitBehaviour { pull_mode: choice.0, ..git })
        })
        .text_size(reading.size)
        .width(Length::Fill)
        .into(),
        note(
            "Fast-forward only never starts a merge or a rebase: a diverged branch is refused. \
             Merge records a merge commit when the branch has diverged. Rebase replays your \
             commits onto the upstream. A conflict stops either one for you to resolve.",
            tokens,
            reading,
        ),
        heading("Merge", tokens, reading),
        toggle("Always create a merge commit (--no-ff) by default", git.merge_no_ff, |git, on| git.merge_no_ff = on).into(),
        note("How the box in the Merge dialog starts. Each merge can still change it.", tokens, reading),
        heading("Fetch", tokens, reading),
        toggle("Prune remote branches deleted on the remote (--prune)", git.fetch_prune, |git, on| git.fetch_prune = on)
            .into(),
        row![
            text("Fetch automatically")
                .font(reading.font)
                .size(reading.size)
                .style(move |_| text::Style { color: Some(tokens.text_primary) }),
            pick_list(fetch_choices(git.auto_fetch_minutes), Some(FetchEvery(git.auto_fetch_minutes)), move |choice| {
                Message::GitBehaviourChanged(GitBehaviour { auto_fetch_minutes: choice.0, ..git })
            })
            .text_size(reading.size),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .into(),
        note(
            "Fetches the tab in front while nothing else is running and no dialog is open. It never \
             covers the window, and Activity lists it only when it brought something or failed.",
            tokens,
            reading,
        ),
        heading("Push", tokens, reading),
        toggle(
            "After an amend or rebase, force push with lease without asking",
            git.push_rewritten_without_asking,
            |git, on| git.push_rewritten_without_asking = on,
        )
        .into(),
        note(
            "Only when Push already offers Force push: the branch diverged because you rewrote it \
             here. The lease still refuses if the remote moved since your last fetch. A branch that \
             is behind someone else's commits still has to pull first.",
            tokens,
            reading,
        ),
        heading(EDITOR_COMMAND, tokens, reading),
        row![
            text_input("The default program for the file", editor_command)
                .on_input(Message::EditorCommandChanged)
                .padding(6)
                .width(Length::Fill)
                .style(field_style(tokens)),
            pick_list(
                EDITOR_CHOICES,
                EDITOR_CHOICES.into_iter().find(|choice| choice.command == editor_command),
                |choice| Message::EditorCommandChosen(choice.command.to_string()),
            )
            .placeholder("Ready-made")
            .text_size(reading.size),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into(),
        note(
            "What the Diff window's Jump to Source (F4) runs: {file} is the file's full path, \
             {line} its line. Put a program's path in double quotes when it has spaces. Empty opens \
             plain text and source in their default program, without the line; other files need a command here.",
            tokens,
            reading,
        ),
    ])
}

fn changes_tab<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    form(vec![
        checkbox("Show unversioned files", app.settings.show_untracked)
            .on_toggle(Message::ShowUntrackedChanged)
            .text_size(reading.size)
            .font(reading.font)
            .into(),
        note(
            "When off, the changes list leaves Unversioned Files out and says how many it hid. \
             Select all, Shift-click and the arrow keys skip them. The Hide and Show links in the \
             list switch the same setting.",
            tokens,
            reading,
        ),
    ])
}

fn worktree_tabs_tab<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    form(vec![
        heading("Keep when leaving a tab", tokens, reading),
        pick_list(RETENTION_CHOICES, Some(RetentionChoice(app.settings.worktree_tab_retention)), |choice| {
            Message::WorktreeRetentionChosen(choice.0)
        })
        .text_size(reading.size)
        .width(Length::Fill)
        .into(),
    ])
}

fn agents_tab<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let settings = &app.settings;
    let mut items = vec![
        heading("Kilo API key", tokens, reading),
        note("From kilo.ai → API keys. Used by Suggest commit message.", tokens, reading),
        text_input("Paste your Kilo API key", &settings.agent_token)
            .secure(true)
            .on_input(Message::AgentTokenChanged)
            .padding(6)
            .width(Length::Fill)
            .style(field_style(tokens))
            .into(),
        heading("Model", tokens, reading),
        pick_list(
            model_choices(app),
            model_choices(app).into_iter().find(|model| model == &settings.agent_model),
            Message::AgentModelChosen,
        )
        .text_size(reading.size)
        .width(Length::Fill)
        .into(),
        command_button("Load models", Message::RefreshAgentModels, !app.agent_models_loading, tokens, reading),
    ];
    if let Some(error) = &app.agent_models_error {
        items.push(
            text(error.clone())
                .font(reading.font)
                .size(reading.size)
                .style(move |_| text::Style { color: Some(tokens.accent_primary) })
                .into(),
        );
    }
    form(items)
}

fn model_choices(app: &GitApp) -> Vec<String> {
    if !app.agent_models.is_empty() {
        return app.agent_models.clone();
    }
    let saved = app.settings.agent_model.trim();
    vec![if saved.is_empty() {
        AppSettings::DEFAULT_AGENT_MODEL.to_string()
    } else {
        saved.to_string()
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ready_made_editor_commands() {
        let choices = EDITOR_CHOICES.map(|choice| (choice.name, choice.command));
        // Rider by the name JetBrains Toolbox puts on PATH (`Rider.cmd`), not its `rider64.exe`.
        let wanted = [
            ("Rider", r#"rider --line {line} "{file}""#),
            ("VS Code", r#"code -g "{file}:{line}""#),
            ("Zed", r#"zed "{file}:{line}""#),
        ];
        assert_eq!(choices, wanted);
    }
}
