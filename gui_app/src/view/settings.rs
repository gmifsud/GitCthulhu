use std::borrow::Borrow;

use core_domain::{AccentChoice, AppSettings, ClockChoice, CodeTheme, DateChoices, DiffChoices, GitBehaviour, GraphDates, LineEnds, LookChoices, PullMode, RepositoryChoices, RepositoryKey, ThemeChoice, WordLine, WordLineStyle, WorktreeTabRetention, ZoneChoice};
use iced::widget::{
    button, checkbox, column, container, mouse_area, opaque, pick_list, row, scrollable, slider, stack, text,
    text_input, Column, PickList, Space,
};
use iced::{font, mouse, Alignment, Background, Border, Color, Element, Font, Length, Padding, Shadow, Theme};

use super::chrome::{
    command_button, field_style, glyph, hairline, icon_button, pick_menu_style, pick_style, reading, scroll_style, slider_style,
    tick_style, Reading,
};
use super::gate::gate;
use crate::app::{GitApp, Message};
use crate::appearance::{self, FontRole};
use crate::icons::Icon;
use crate::opening::version;
use crate::settings_panel::{found, Setting, SettingId, SettingsSection, PAGE_ID, PANEL_ID};
use crate::code_themes::mix;
use crate::theme::DesignTokens;

const TITLE_BAR_HEIGHT: f32 = 34.0;
const CLOSE_TIP: &str = "Close (Esc)";
const SEARCH: &str = "Search settings";
const LIST_WIDTH: f32 = 150.0;
/// Between settings, so a description never reads as belonging to the next one.
const SETTING_GAP: f32 = 22.0;
/// Over a section's heading, inside what is scrolled to: the page shows it clear of its edge.
const HEADING_GAP: f32 = 14.0;
/// The box a size is typed in.
const VALUE_WIDTH: f32 = 52.0;
/// The page's scroll bar, slim and clear of the panel's edge.
const SCROLL_BAR: f32 = 6.0;
const SCROLL_BAR_INSET: f32 = 4.0;
const READY_MADE_WIDTH: f32 = 130.0;
/// How far from the panel's ground to its text the panel's edge is, and the band of a heading.
const EDGE: f32 = 0.3;
const BAND: f32 = 0.1;
/// How much darker than a menu's the panel's shadow is.
const SHADOW_DEPTH: f32 = 1.3;
/// The bar before a section's name, and the band's inset over and under the name.
const BAND_BAR: f32 = 3.0;
const BAND_INSET: f32 = 6.0;
const ACCENT_WIDTH: f32 = 160.0;
const REPOSITORY_NOTE: &str = "Shared by all its worktrees. Names, signing and line endings are kept in \
    the repository's git config, so they hold in the terminal and in other programs too.";
const READING: &str = "Reading git's configuration…";
const NOT_SET: &str = "not set";
const COLUMNS: &str = "columns";
const CHARACTERS: &str = "characters";
const PER_CENT: &str = "%";
const PIXELS: &str = "px";
/// Each of the three drop-downs of the line under changed text.
const WORD_LINE_PICK: f32 = 104.0;
const LINE_SWATCH: f32 = 28.0;
const FOLLOW_UI_SIZE: &str = "Follow the UI size";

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

/// A choice with the words the drop-down shows for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Named<T>(T, &'static str);

impl<T> std::fmt::Display for Named<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.1)
    }
}

/// A choice for one repository; `None` is as everywhere, and says what that is.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Own<T>(Option<T>, String);

impl<T> std::fmt::Display for Own<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

/// `choices` under "As everywhere", which names the one that is `everywhere`.
fn own_choices<T: Copy + PartialEq>(choices: &[(T, &str)], everywhere: T) -> Vec<Own<T>> {
    let there = choices.iter().find(|choice| choice.0 == everywhere).map_or("", |choice| choice.1);
    let first = Own(None, as_everywhere(there));
    std::iter::once(first).chain(choices.iter().map(|(value, name)| Own(Some(*value), (*name).to_string()))).collect()
}

fn as_everywhere(what: &str) -> String {
    format!("As everywhere: {what}")
}

const ON_OR_OFF: [(bool, &str); 2] = [(true, "Yes"), (false, "No")];

/// What git calls each way of `core.autocrlf`, and what it does.
const LINE_ENDINGS: [(&str, &str); 3] = [
    ("true", "CRLF in the folder, LF in commits (true)"),
    ("input", "LF in commits, the folder as it is (input)"),
    ("false", "Left as they are (false)"),
];

/// Git's spellings of yes and no.
fn git_says_yes(value: &str) -> bool {
    ["true", "yes", "on", "1"].iter().any(|yes| value.eq_ignore_ascii_case(yes))
}

/// The `core.autocrlf` that `value` is one spelling of.
fn line_endings(value: &str) -> &'static str {
    if value.eq_ignore_ascii_case(LINE_ENDINGS[1].0) {
        LINE_ENDINGS[1].0
    } else {
        LINE_ENDINGS[if git_says_yes(value) { 0 } else { 2 }].0
    }
}

/// A git by its path; empty is the first on PATH.
#[derive(Debug, Clone, PartialEq, Eq)]
struct GitChoice(String);

impl std::fmt::Display for GitChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_empty() { "The first on PATH" } else { &self.0 })
    }
}

/// A number and what it counts; 0 is off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Count(u16, &'static str);

impl std::fmt::Display for Count {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            0 => f.write_str("Off"),
            count => write!(f, "{count} {}", self.1),
        }
    }
}

/// The numbers offered, plus one a hand-edited settings file holds.
fn counts(offered: impl IntoIterator<Item = u16>, current: u16, unit: &'static str) -> Vec<Count> {
    let mut choices: Vec<u16> = offered.into_iter().chain([current]).collect();
    choices.sort_unstable();
    choices.dedup();
    choices.into_iter().map(|count| Count(count, unit)).collect()
}

/// The one of `choices` that is `value`.
fn chosen<T: Copy + PartialEq>(choices: &[Named<T>], value: T) -> Option<Named<T>> {
    choices.iter().copied().find(|choice| choice.0 == value)
}

const WORD_LINE_STYLES: [Named<WordLineStyle>; 3] =
    [Named(WordLineStyle::Solid, "Solid"), Named(WordLineStyle::Dashed, "Dashed"), Named(WordLineStyle::Dotted, "Dotted")];

const THEMES: [Named<ThemeChoice>; 10] = [
    Named(ThemeChoice::Dark, "Dark"),
    Named(ThemeChoice::Onyx, "Onyx grey"),
    Named(ThemeChoice::Charcoal, "Charcoal grey"),
    Named(ThemeChoice::Graphite, "Graphite grey"),
    Named(ThemeChoice::Iron, "Iron grey"),
    Named(ThemeChoice::Slate, "Slate grey"),
    Named(ThemeChoice::Smoke, "Smoke grey"),
    Named(ThemeChoice::Light, "Light"),
    Named(ThemeChoice::WarmLight, "Warm light"),
    Named(ThemeChoice::System, "As Windows"),
];
const ACCENTS: [Named<AccentChoice>; 5] = [
    Named(AccentChoice::Orange, "Orange"),
    Named(AccentChoice::Blue, "Blue"),
    Named(AccentChoice::Violet, "Violet"),
    Named(AccentChoice::Green, "Green"),
    Named(AccentChoice::Own, "My own colour"),
];
const ZONES: [Named<ZoneChoice>; 2] = [Named(ZoneChoice::Computer, "This computer's time"), Named(ZoneChoice::Utc, "UTC")];
const CLOCKS: [Named<ClockChoice>; 2] = [Named(ClockChoice::Hours24, "24 hours (15:18)"), Named(ClockChoice::AmPm, "AM and PM (3:18 PM)")];
const DOCK_PLACES: [Named<core_domain::DockPlace>; 3] = [
    Named(core_domain::DockPlace::Bar, "In the header"),
    Named(core_domain::DockPlace::Floating, "On a floating dock"),
    Named(core_domain::DockPlace::Hidden, "Hidden"),
];
const GRAPH_DATES: [Named<GraphDates>; 2] =
    [Named(GraphDates::DateAndTime, "Date and time"), Named(GraphDates::HowLongAgo, "How long ago (3 hours ago)")];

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

/// Settings: a panel that floats over the app, dragged by its title bar. The app around it stays
/// in use and shows each change as it is made. Escape or ✕ closes it.
pub(super) fn settings_panel<'a>(app: &'a GitApp, tokens: DesignTokens) -> Element<'a, Message> {
    let reading = reading(&app.settings);
    let place = app.settings_rect();
    let panel = column![
        title_bar(app, tokens, reading),
        hairline(tokens),
        container(search_box(&app.settings_panel.query, tokens, reading)).padding([tokens.space.cluster_gap, tokens.space.bar_inset]),
        hairline(tokens),
        row![section_list(app, tokens, reading), rule(tokens), page(app, tokens, reading)].height(Length::Fill),
    ];
    let card = container(panel)
        .id(container::Id::new(PANEL_ID))
        .width(Length::Fixed(place.width))
        .height(Length::Fixed(place.height))
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_sidebar)),
            text_color: Some(tokens.text_primary),
            border: Border { color: edge(tokens), width: 1.0, radius: tokens.radius.dialog.into() },
            shadow: panel_shadow(tokens),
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
pub(super) fn grip<'a>(tokens: DesignTokens) -> Element<'a, Message> {
    let dot = move || {
        container(Space::new(Length::Fixed(2.0), Length::Fixed(2.0))).style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.text_muted)),
            ..container::Style::default()
        })
    };
    let dots = move || column![dot(), dot(), dot()].spacing(2);
    row![dots(), dots()].spacing(2).into()
}

/// The line between the section list and the page.
fn rule<'a>(tokens: DesignTokens) -> Element<'a, Message> {
    container(Space::new(Length::Fixed(1.0), Length::Fill))
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.border)),
            ..container::Style::default()
        })
        .into()
}

fn search_box<'a>(query: &str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    text_input(SEARCH, query)
        .on_input(Message::SettingsSearchChanged)
        .icon(text_input::Icon {
            font: crate::icons::FONT,
            code_point: Icon::Search.codepoint(),
            size: Some(reading.size.into()),
            spacing: 8.0,
            side: text_input::Side::Left,
        })
        .font(reading.font)
        .size(reading.size)
        .padding([6.0, 8.0])
        .style(field_style(tokens))
        .into()
}

/// The sections, top to bottom: the one in front is marked, and one a search left nothing in is
/// dimmed.
fn section_list<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let panel = &app.settings_panel;
    let items = SettingsSection::ALL.into_iter().map(|section| {
        let held = found(&panel.query).any(|setting| setting.section == section);
        let front = held && section == panel.section;
        let ink = if front {
            tokens.text_primary
        } else if held {
            tokens.text_secondary
        } else {
            tokens.text_muted
        };
        let mark = if front { tokens.accent_primary } else { Color::TRANSPARENT };
        let bar = container(Space::new(Length::Fixed(2.0), Length::Fixed(reading.size + 12.0))).style(move |_theme: &Theme| {
            container::Style { background: Some(Background::Color(mark)), ..container::Style::default() }
        });
        let name = text(section.label()).font(reading.font).size(reading.size);
        button(row![bar, container(name).padding([4.0, 10.0])].align_y(Alignment::Center))
            .padding(0)
            .width(Length::Fill)
            .on_press(Message::SettingsSectionChosen(section))
            .style(move |_theme, status| button::Style {
                background: (front || matches!(status, button::Status::Hovered)).then_some(Background::Color(tokens.bg_raised)),
                text_color: ink,
                border: Border::default(),
                shadow: Shadow::default(),
            })
            .into()
    });
    container(Column::with_children(items)).width(Length::Fixed(LIST_WIDTH)).padding([tokens.space.cluster_gap, 0.0]).into()
}

/// Every setting a search leaves, under its section's heading.
fn page<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let query = &app.settings_panel.query;
    let mut entries: Vec<Element<'a, Message>> = Vec::new();
    let mut section = None;
    for setting in found(query) {
        if section != Some(setting.section) {
            section = Some(setting.section);
            entries.push(section_heading(setting.section, tokens, reading));
            if setting.section == SettingsSection::Repository {
                entries.extend(repository_note(app, tokens, reading).map(|note| inset(note, tokens)));
            }
        }
        entries.push(inset(entry(app, setting, tokens, reading), tokens));
    }
    if entries.is_empty() {
        let nothing = format!("No settings match “{}”.", query.trim());
        entries.push(inset(container(words(nothing, tokens.text_muted, reading)).padding([HEADING_GAP, 0.0]), tokens));
    }
    // No inset of its own: a heading's band runs from edge to edge, and the rest is inset.
    let content = Column::with_children(entries)
        .spacing(SETTING_GAP)
        .width(Length::Fill)
        .padding(Padding { bottom: SETTING_GAP, ..Padding::ZERO });
    let bar = scrollable::Scrollbar::new().width(SCROLL_BAR).scroller_width(SCROLL_BAR).margin(SCROLL_BAR_INSET);
    let page = scrollable(content)
        .direction(scrollable::Direction::Vertical(bar))
        .style(scroll_style(tokens))
        .id(scrollable::Id::new(PAGE_ID))
        .on_scroll(|view| Message::SettingsScrolled {
            offset: view.absolute_offset().y,
            reach: (view.content_bounds().height - view.bounds().height).max(0.0),
        })
        .width(Length::Fill)
        .height(Length::Fill);
    // Ends above the card's round corner.
    container(page).padding(Padding { bottom: tokens.radius.dialog, ..Padding::ZERO }).into()
}

fn section_heading<'a>(section: SettingsSection, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let name = text(section.label())
        .font(strong(reading.font))
        .size(reading.size + 4.0)
        .style(move |_| text::Style { color: Some(tokens.text_primary) });
    let bar = container(Space::new(Length::Fixed(BAND_BAR), Length::Fixed(reading.size + 4.0))).style(move |_theme: &Theme| {
        container::Style { background: Some(Background::Color(tokens.accent_primary)), ..container::Style::default() }
    });
    // The name starts where the settings under it do.
    let lead = tokens.space.dialog_inset - BAND_BAR;
    let band = container(row![bar, container(name).padding(Padding { left: lead, ..Padding::ZERO })].align_y(Alignment::Center))
        .width(Length::Fill)
        .padding(Padding { top: BAND_INSET, right: tokens.space.dialog_inset, bottom: BAND_INSET, left: 0.0 })
        .style(move |_theme: &Theme| container::Style { background: Some(Background::Color(band(tokens))), ..container::Style::default() });
    container(band)
        .id(container::Id::new(section.anchor()))
        .padding(Padding { top: HEADING_GAP, ..Padding::ZERO })
        .into()
}

/// What is under a heading, clear of the page's sides.
fn inset<'a>(content: impl Into<Element<'a, Message>>, tokens: DesignTokens) -> Element<'a, Message> {
    container(content).padding([0.0, tokens.space.dialog_inset]).width(Length::Fill).into()
}

/// Which repository the section is about, where its settings are kept, and why git would not.
fn repository_note<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Option<Element<'a, Message>> {
    let shown = app.repository_settings.as_ref()?;
    let name = text(app.settings.sidebar.name_of(&shown.root))
        .font(strong(reading.font))
        .size(reading.size)
        .style(move |_| text::Style { color: Some(tokens.accent_primary) });
    let refused = shown.error.as_deref().map(|error| words(error, tokens.removed, reading));
    Some(column![name, note(REPOSITORY_NOTE, tokens, reading)].push_maybe(refused).spacing(4).into())
}

/// The panel's edge: its ground, part of the way to its text. Clearer than any line of the app
/// behind it, in a theme of any lightness.
fn edge(tokens: DesignTokens) -> Color {
    mix(tokens.bg_sidebar, tokens.text_primary, EDGE)
}

/// Behind a section's heading: the panel's ground, a step towards its text.
fn band(tokens: DesignTokens) -> Color {
    mix(tokens.bg_sidebar, tokens.text_primary, BAND)
}

/// Under the panel: wider and lower than a menu's, so the panel is seen to float over the app.
fn panel_shadow(tokens: DesignTokens) -> Shadow {
    let menu = tokens.shadow.popup;
    Shadow {
        color: Color { a: (menu.color.a * SHADOW_DEPTH).min(1.0), ..menu.color },
        offset: iced::Vector::new(0.0, menu.offset.y * 2.0),
        blur_radius: menu.blur_radius * 2.0,
    }
}

fn strong(font: Font) -> Font {
    appearance::weighted(font, font::Weight::Semibold)
}

fn words<'a>(value: impl text::IntoFragment<'a>, color: Color, reading: Reading) -> Element<'a, Message> {
    text(value).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(color) }).into()
}

/// A description, a step smaller than the title it sits under.
fn note<'a>(value: &'static str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    words(value, tokens.text_muted, Reading { size: crate::appearance::step_down(reading.size, 1.0, 11.0), ..reading })
}

/// One setting: its title, what it does, and its control. A tick box has what it does beside it.
fn entry<'a>(app: &'a GitApp, setting: &'static Setting, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let name = text(setting.name)
        .font(strong(reading.font))
        .size(reading.size)
        .style(move |_| text::Style { color: Some(tokens.text_primary) });
    let title = match setting.group {
        Some(group) => row![words(format!("{group}: "), tokens.text_secondary, reading), name],
        None => row![name],
    };
    let rest = match control(app, setting.id, tokens, reading) {
        Control::Below(control) => column![note(setting.about, tokens, reading), control].spacing(8),
        Control::Tick(on, flip) => column![tick(on, *flip, setting.about, tokens, reading)],
    };
    column![title, rest].spacing(4).width(Length::Fill).into()
}

/// How a setting is changed.
enum Control<'a> {
    /// A control on its own line, under the description.
    Below(Element<'a, Message>),
    /// A tick box: whether it is on, and what flips it.
    Tick(bool, Box<Message>),
}

/// The control of each setting. A new [`SettingId`] does not compile until it has one here.
fn control<'a>(app: &'a GitApp, id: SettingId, tokens: DesignTokens, reading: Reading) -> Control<'a> {
    let settings = &app.settings;
    let git = settings.git;
    let dates = settings.dates;
    let look = settings.look.clone();
    let diffs = settings.diffs;
    let own = app.repository_settings.as_ref();
    let own_config = |key: RepositoryKey| own.and_then(|shown| shown.config.as_ref()).map(|config| &config[key]);
    let own_text = |key: RepositoryKey, unset: &str| {
        let elsewhere = own_config(key).map(|value| as_everywhere(value.elsewhere.as_deref().unwrap_or(unset)));
        let shown = own.map_or("", |shown| shown.text(key));
        let control = field(elsewhere.as_deref().unwrap_or(READING), shown, tokens, reading);
        // Nothing can be typed until it is known what is there.
        Control::Below(match elsewhere {
            Some(_) => control
                .on_input(move |typed| Message::RepositorySettingTyped(key, typed))
                .on_submit(Message::RepositorySettingsDone)
                .into(),
            None => control.into(),
        })
    };
    let own_choices_of = |own: &crate::repository_settings::RepositorySettings| settings.choices_of(&own.root);
    let git_tick = |on: bool, set: fn(&mut GitBehaviour)| {
        let mut changed = git;
        set(&mut changed);
        Control::Tick(on, Box::new(Message::GitBehaviourChanged(changed)))
    };
    let pick = Pick { app, id, tokens, reading };
    match id {
        SettingId::Theme => Control::Below(pick.list(THEMES, chosen(&THEMES, look.theme), move |choice: Named<ThemeChoice>| {
            Message::LookChosen(LookChoices { theme: choice.0, ..look.clone() })
        })),
        SettingId::Accent => {
            let chosen_look = look.clone();
            let list = pick
                .unplaced(ACCENTS, chosen(&ACCENTS, look.accent), move |choice: Named<AccentChoice>| {
                    Message::LookChosen(LookChoices { accent: choice.0, ..chosen_look.clone() })
                })
                .width(Length::Fixed(ACCENT_WIDTH));
            let own = (look.accent == AccentChoice::Own).then(|| {
                field("Six digits, such as 2A74D8", &settings.look.own_accent, tokens, reading)
                    .on_input(move |own_accent| Message::LookChosen(LookChoices { own_accent, ..look.clone() }))
            });
            Control::Below(
                row![pick.gated(list)].push_maybe(own).spacing(tokens.space.cluster_gap).align_y(Alignment::Center).into(),
            )
        }
        SettingId::CodeTheme => {
            // Only those of the window's side: a dark code theme goes with a dark window. The
            // other side's choice is kept, and is back when the window's theme is.
            let light = tokens.is_light();
            let themes: Vec<Named<CodeTheme>> = CodeTheme::fitting(light).into_iter().map(|theme| Named(theme, theme.name())).collect();
            let now = chosen(&themes, look.code_theme(light));
            Control::Below(pick.list(themes, now, move |choice: Named<CodeTheme>| {
                Message::LookChosen(look.clone().with_code_theme(light, choice.0))
            }))
        }
        SettingId::UiFont => Control::Below(font_entry(app, id, FontRole::Ui, tokens, reading)),
        SettingId::TextFont => Control::Below(font_entry(app, id, FontRole::Text, tokens, reading)),
        SettingId::CodeFont => Control::Below(font_entry(app, id, FontRole::Code, tokens, reading)),
        SettingId::GraphFont => Control::Below(font_entry(app, id, FontRole::Graph, tokens, reading)),
        SettingId::TerminalFont => Control::Below(font_entry(app, id, FontRole::Terminal, tokens, reading)),
        SettingId::HeaderMark => Control::Below(pick.list(
            MARK_CHOICES,
            Some(MarkChoice(settings.header_mark)),
            |choice: MarkChoice| Message::HeaderMarkChosen(choice.0),
        )),
        SettingId::TimeZone => Control::Below(pick.list(ZONES, chosen(&ZONES, dates.zone), move |choice: Named<ZoneChoice>| {
            Message::DatesChosen(DateChoices { zone: choice.0, ..dates })
        })),
        SettingId::Clock => Control::Below(pick.list(CLOCKS, chosen(&CLOCKS, dates.clock), move |choice: Named<ClockChoice>| {
            Message::DatesChosen(DateChoices { clock: choice.0, ..dates })
        })),
        SettingId::SyncDock => Control::Below(pick.list(
            DOCK_PLACES,
            chosen(&DOCK_PLACES, settings.sync_dock),
            |choice: Named<core_domain::DockPlace>| Message::SyncDockPlaced(choice.0),
        )),
        SettingId::GraphDates => {
            Control::Below(pick.list(GRAPH_DATES, chosen(&GRAPH_DATES, dates.graph), move |choice: Named<GraphDates>| {
                Message::DatesChosen(DateChoices { graph: choice.0, ..dates })
            }))
        }
        SettingId::TabWidth => {
            let width = diffs.tab() as u16;
            Control::Below(pick.list(
                counts(DiffChoices::TAB_WIDTHS.map(u16::from), width, COLUMNS),
                Some(Count(width, COLUMNS)),
                move |choice: Count| Message::DiffsChosen(DiffChoices { tab_width: choice.0 as u8, ..diffs }),
            ))
        }
        SettingId::StaticScrollBars => {
            let stay = look.static_scroll_bars;
            Control::Tick(stay, Box::new(Message::LookChosen(LookChoices { static_scroll_bars: !stay, ..look.clone() })))
        }
        SettingId::LineEnds => {
            let ignored = diffs.line_ends == LineEnds::Ignore;
            let line_ends = if ignored { LineEnds::Show } else { LineEnds::Ignore };
            Control::Tick(ignored, Box::new(Message::DiffsChosen(DiffChoices { line_ends, ..diffs })))
        }
        SettingId::SummaryGuide => Control::Below(pick.list(
            counts(AppSettings::SUMMARY_GUIDES, settings.summary_guide, CHARACTERS),
            Some(Count(settings.summary_guide, CHARACTERS)),
            |choice: Count| Message::SummaryGuideChosen(choice.0),
        )),
        SettingId::Keys => Control::Below(super::keyboard::keyboard_list(app, tokens, reading)),
        SettingId::AddedLines | SettingId::RemovedLines => {
            let removed = id == SettingId::RemovedLines;
            let (typed, strength) =
                if removed { (&settings.look.removed_line, look.removed_line_strength) } else { (&settings.look.added_line, look.added_line_strength) };
            let typed_look = look.clone();
            let own = field(if removed { "The theme's red, or six digits" } else { "The theme's green, or six digits" }, typed, tokens, reading)
                .on_input(move |colour| {
                    let look = typed_look.clone();
                    Message::LookChosen(if removed { LookChoices { removed_line: colour, ..look } } else { LookChoices { added_line: colour, ..look } })
                });
            let strengths = pick
                .unplaced(counts(LookChoices::LINE_STRENGTHS.map(u16::from), u16::from(strength), PER_CENT), Some(Count(u16::from(strength), PER_CENT)), move |choice: Count| {
                    let (look, strength) = (look.clone(), choice.0 as u8);
                    Message::LookChosen(if removed { LookChoices { removed_line_strength: strength, ..look } } else { LookChoices { added_line_strength: strength, ..look } })
                })
                .width(Length::Fixed(ACCENT_WIDTH));
            // The line as it will be, with code's text on it.
            let (line, ink) = (tokens.change_line(removed), tokens.ink_on(None, removed));
            let swatch = container(text(if removed { "-" } else { "+" }).font(reading.mono).size(reading.mono_size).style(move |_| text::Style { color: Some(ink) }))
                .center_x(Length::Fixed(LINE_SWATCH * 2.0))
                .center_y(Length::Fixed(LINE_SWATCH))
                .style(move |_| container::Style { background: Some(line.into()), ..Default::default() });
            Control::Below(row![own, pick.gated(strengths), swatch].spacing(tokens.space.cluster_gap).align_y(Alignment::Center).into())
        }
        SettingId::ChangedText => {
            let line = look.word_line;
            let with = move |look: &LookChoices, word_line: WordLine| Message::LookChosen(LookChoices { word_line, ..look.clone() });
            let (for_width, for_style, for_strength) = (look.clone(), look.clone(), look.clone());
            let widths = pick
                .unplaced(counts(WordLine::WIDTHS.map(u16::from), u16::from(line.width), PIXELS), Some(Count(u16::from(line.width), PIXELS)), move |choice: Count| {
                    with(&for_width, WordLine { width: choice.0 as u8, ..line })
                })
                .width(Length::Fixed(WORD_LINE_PICK));
            let styles = pick
                .unplaced(WORD_LINE_STYLES, chosen(&WORD_LINE_STYLES, line.style), move |choice: Named<WordLineStyle>| with(&for_style, WordLine { style: choice.0, ..line }))
                .width(Length::Fixed(WORD_LINE_PICK));
            let strengths = pick
                .unplaced(counts(LookChoices::LINE_STRENGTHS.map(u16::from), u16::from(line.strength), PER_CENT), Some(Count(u16::from(line.strength), PER_CENT)), move |choice: Count| {
                    with(&for_strength, WordLine { strength: choice.0 as u8, ..line })
                })
                .width(Length::Fixed(WORD_LINE_PICK));
            // A changed word as it will be, on what went and on what came: drawn as the Diff pane draws it.
            let sample = |old_side: bool| {
                let ink = tokens.ink_on(None, old_side);
                let word = text(if old_side { "went" } else { "came" }).font(reading.mono).size(reading.mono_size).style(move |_| text::Style { color: Some(ink) });
                let word: Element<'a, Message> = match super::word_line::word_line(tokens.change_edge(old_side), tokens.word_line()) {
                    Some(under) => stack![container(word).center_y(Length::Fixed(LINE_SWATCH)), container(under).height(Length::Fill).align_y(Alignment::End)].into(),
                    None => container(word).center_y(Length::Fixed(LINE_SWATCH)).into(),
                };
                let behind = tokens.change_line(old_side);
                container(word)
                    .padding([0.0, tokens.space.cluster_gap])
                    .height(Length::Fixed(LINE_SWATCH))
                    .style(move |_| container::Style { background: Some(behind.into()), ..Default::default() })
            };
            Control::Below(
                row![pick.gated(widths), pick.gated(styles), pick.gated(strengths), sample(true), sample(false)]
                    .spacing(tokens.space.cluster_gap)
                    .align_y(Alignment::Center)
                    .into(),
            )
        }
        SettingId::IncomingCommits | SettingId::OutgoingCommits => {
            let out = id == SettingId::OutgoingCommits;
            let (typed, strength) =
                if out { (&settings.look.outgoing, look.outgoing_strength) } else { (&settings.look.incoming, look.incoming_strength) };
            let typed_look = look.clone();
            let own = field(if out { "The theme's violet, or six digits" } else { "The theme's blue, or six digits" }, typed, tokens, reading)
                .on_input(move |colour| {
                    let look = typed_look.clone();
                    Message::LookChosen(if out { LookChoices { outgoing: colour, ..look } } else { LookChoices { incoming: colour, ..look } })
                });
            let strengths = pick
                .unplaced(counts(LookChoices::FLOW_STRENGTHS.map(u16::from), u16::from(strength), PER_CENT), Some(Count(u16::from(strength), PER_CENT)), move |choice: Count| {
                    let (look, strength) = (look.clone(), choice.0 as u8);
                    Message::LookChosen(if out { LookChoices { outgoing_strength: strength, ..look } } else { LookChoices { incoming_strength: strength, ..look } })
                })
                .width(Length::Fixed(ACCENT_WIDTH));
            // A commit's row as it will be: the arrow in the colour, on the colour behind it.
            let flow = if out { crate::tracking::Flow::Outgoing } else { crate::tracking::Flow::Incoming };
            let (ink, behind) = (if out { tokens.outgoing } else { tokens.incoming }, tokens.washed(tokens.bg_sidebar, tokens.bg_sidebar, Some(flow)));
            let swatch = container(text(if out { "\u{2191}" } else { "\u{2193}" }).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(ink) }))
                .center_x(Length::Fixed(LINE_SWATCH * 2.0))
                .center_y(Length::Fixed(LINE_SWATCH))
                .style(move |_| container::Style { background: Some(behind.into()), ..Default::default() });
            Control::Below(row![own, pick.gated(strengths), swatch].spacing(tokens.space.cluster_gap).align_y(Alignment::Center).into())
        }
        SettingId::WrapCode => {
            let wraps = look.wrap_code;
            Control::Tick(wraps, Box::new(Message::LookChosen(LookChoices { wrap_code: !wraps, ..look.clone() })))
        }
        SettingId::PullMode => Control::Below(pick.list(
            PULL_CHOICES,
            Some(PullChoice(git.pull_mode)),
            move |choice: PullChoice| Message::GitBehaviourChanged(GitBehaviour { pull_mode: choice.0, ..git }),
        )),
        SettingId::MergeNoFf => git_tick(git.merge_no_ff, |git| git.merge_no_ff = !git.merge_no_ff),
        SettingId::FetchPrune => git_tick(git.fetch_prune, |git| git.fetch_prune = !git.fetch_prune),
        SettingId::AutoFetch => Control::Below(pick.list(
            fetch_choices(git.auto_fetch_minutes),
            Some(FetchEvery(git.auto_fetch_minutes)),
            move |choice: FetchEvery| Message::GitBehaviourChanged(GitBehaviour { auto_fetch_minutes: choice.0, ..git }),
        )),
        SettingId::ForcePush => git_tick(git.push_rewritten_without_asking, |git| {
            git.push_rewritten_without_asking = !git.push_rewritten_without_asking;
        }),
        SettingId::BranchFromRemote => git_tick(git.branch_from_remote_follows, |git| {
            git.branch_from_remote_follows = !git.branch_from_remote_follows;
        }),
        SettingId::EditorCommand => {
            let ready_made = pick
                .unplaced(
                    EDITOR_CHOICES,
                    EDITOR_CHOICES.into_iter().find(|choice| choice.command == settings.editor_command),
                    |choice: EditorChoice| Message::EditorCommandChosen(choice.command.to_string()),
                )
                .placeholder("Ready-made")
                .width(Length::Fixed(READY_MADE_WIDTH));
            Control::Below(
                row![
                    field("The default program for the file", &settings.editor_command, tokens, reading)
                        .on_input(Message::EditorCommandChanged),
                    pick.gated(ready_made),
                ]
                .spacing(tokens.space.cluster_gap)
                .align_y(Alignment::Center)
                .into(),
            )
        }
        SettingId::Terminal => {
            let shells = crate::jobs::shells_here();
            let ready_made = pick
                .unplaced(
                    shells,
                    shells.iter().find(|shell| shell.command == settings.terminal_command).cloned(),
                    |choice: crate::jobs::ShellChoice| Message::TerminalCommandChosen(choice.command),
                )
                .placeholder("Found here")
                .width(Length::Fixed(READY_MADE_WIDTH));
            Control::Below(
                row![
                    field("Found by itself", &settings.terminal_command, tokens, reading)
                        .on_input(Message::TerminalCommandChanged),
                    pick.gated(ready_made),
                ]
                .spacing(tokens.space.cluster_gap)
                .align_y(Alignment::Center)
                .into(),
            )
        }
        SettingId::StashOnSwitch => git_tick(git.stash_on_switch, |git| git.stash_on_switch = !git.stash_on_switch),
        SettingId::GitProgram => {
            let gits = app.gits.as_ref();
            let mut choices = vec![GitChoice(String::new())];
            choices.extend(gits.into_iter().flat_map(|gits| gits.here.iter().cloned().map(GitChoice)));
            let now = GitChoice(settings.git_program.clone());
            if !choices.contains(&now) {
                choices.push(now.clone());
            }
            let list = pick.list(choices, Some(now), |choice: GitChoice| Message::GitProgramPicked(Some(choice.0)));
            let browse = command_button("Browse…", Message::GitProgramBrowse, true, tokens, reading);
            let in_use = gits.map(|gits| match &gits.in_use {
                Ok(git) => words(format!("In use: {}, version {}", git.path, git.version), tokens.text_muted, reading),
                Err(why) => words(why.as_str(), tokens.removed, reading),
            });
            let gone = gits.and_then(|gits| gits.in_use.as_ref().ok()).is_some_and(|git| {
                !settings.git_program.is_empty() && !git.path.eq_ignore_ascii_case(&settings.git_program)
            });
            let gone = gone.then(|| words("The chosen git is not there any more.", tokens.removed, reading));
            let refused = gits.and_then(|gits| gits.refused.as_deref()).map(|why| words(why, tokens.removed, reading));
            Control::Below(
                column![row![list, browse].spacing(tokens.space.cluster_gap).align_y(Alignment::Center)]
                    .push_maybe(in_use)
                    .push_maybe(gone)
                    .push_maybe(refused)
                    .spacing(4)
                    .into(),
            )
        }
        SettingId::CloneFolder => Control::Below(
            row![
                field("Where the last clone went", &settings.clone_folder, tokens, reading).on_input(Message::CloneFolderChanged),
                command_button("Browse…", Message::CloneFolderBrowse, true, tokens, reading),
            ]
            .spacing(tokens.space.cluster_gap)
            .align_y(Alignment::Center)
            .into(),
        ),
        SettingId::OwnName => own_text(RepositoryKey::Name, NOT_SET),
        SettingId::OwnEmail => own_text(RepositoryKey::Email, NOT_SET),
        SettingId::OwnKey => own_text(RepositoryKey::SigningKey, "the one for your email"),
        SettingId::OwnSigning => {
            let value = own_config(RepositoryKey::SignCommits);
            let everywhere = value.and_then(|value| value.elsewhere.as_deref()).is_some_and(git_says_yes);
            let choices = own_choices(&ON_OR_OFF, everywhere);
            let now = value.map(|value| value.own.as_deref().map(git_says_yes));
            let now = now.and_then(|now| choices.iter().find(|choice| choice.0 == now).cloned());
            Control::Below(pick.list(choices, now, |choice: Own<bool>| {
                Message::RepositorySettingChosen(RepositoryKey::SignCommits, choice.0.map(|on| on.to_string()))
            }))
        }
        SettingId::OwnLineEndings => {
            let value = own_config(RepositoryKey::LineEndings);
            let everywhere = value.and_then(|value| value.elsewhere.as_deref()).map_or(LINE_ENDINGS[2].0, line_endings);
            let choices = own_choices(&LINE_ENDINGS, everywhere);
            let now = value.map(|value| value.own.as_deref().map(line_endings));
            let now = now.and_then(|now| choices.iter().find(|choice| choice.0 == now).cloned());
            Control::Below(pick.list(choices, now, |choice: Own<&'static str>| {
                Message::RepositorySettingChosen(RepositoryKey::LineEndings, choice.0.map(str::to_string))
            }))
        }
        SettingId::OwnPullMode => {
            let mine = own.map(own_choices_of).unwrap_or_default();
            let names = PULL_CHOICES.map(|choice| (choice.0, choice.to_string()));
            let choices = own_choices(&names.each_ref().map(|(mode, name)| (*mode, name.as_str())), git.pull_mode);
            let now = choices.iter().find(|choice| choice.0 == mine.pull_mode).cloned();
            Control::Below(pick.list(choices, now, move |choice: Own<PullMode>| {
                Message::RepositoryChoicesChosen(RepositoryChoices { pull_mode: choice.0, ..mine.clone() })
            }))
        }
        SettingId::OwnPrune => {
            let mine = own.map(own_choices_of).unwrap_or_default();
            let choices = own_choices(&ON_OR_OFF, git.fetch_prune);
            let now = choices.iter().find(|choice| choice.0 == mine.fetch_prune).cloned();
            Control::Below(pick.list(choices, now, move |choice: Own<bool>| {
                Message::RepositoryChoicesChosen(RepositoryChoices { fetch_prune: choice.0, ..mine.clone() })
            }))
        }
        SettingId::ChangeCheckboxes => {
            Control::Tick(settings.change_checkboxes, Box::new(Message::ChangeCheckboxesChanged(!settings.change_checkboxes)))
        }
        SettingId::ShowUnversioned => {
            Control::Tick(settings.show_untracked, Box::new(Message::ShowUntrackedChanged(!settings.show_untracked)))
        },
        SettingId::KeepTab => Control::Below(pick.list(
            RETENTION_CHOICES,
            Some(RetentionChoice(settings.worktree_tab_retention)),
            |choice: RetentionChoice| Message::WorktreeRetentionChosen(choice.0),
        )),
        SettingId::KiloKey => Control::Below(
            field("Paste your Kilo API key", &settings.agent_token, tokens, reading)
                .secure(true)
                .on_input(Message::AgentTokenChanged)
                .into(),
        ),
        SettingId::KiloModel => {
            let models = row![
                pick.list(app.model_options(), Some(&settings.agent_model), Message::AgentModelChosen),
                command_button("Load models", Message::RefreshAgentModels, !app.agent_models_loading, tokens, reading),
            ]
            .spacing(tokens.space.cluster_gap)
            .align_y(Alignment::Center);
            let error = app.agent_models_error.as_ref().map(|error| words(error.as_str(), tokens.accent_primary, reading));
            Control::Below(column![models].push_maybe(error).spacing(6).into())
        }
        SettingId::Version => Control::Below(words(version(), tokens.text_primary, Reading { font: reading.mono, size: reading.mono_size, ..reading })),
    }
}

/// The box and its words, level with the first line of them. A press on either flips it.
fn tick<'a>(on: bool, flip: Message, about: &'static str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let flipped = flip.clone();
    let mark = checkbox("", on).on_toggle(move |_| flipped.clone()).size(reading.size + 1.0).spacing(0).style(tick_style(tokens));
    let words = mouse_area(note(about, tokens, reading)).on_press(flip).interaction(mouse::Interaction::Pointer);
    row![mark, words].spacing(tokens.space.cluster_gap).into()
}

fn field<'a>(placeholder: &str, value: &str, tokens: DesignTokens, reading: Reading) -> iced::widget::TextInput<'a, Message> {
    text_input(placeholder, value).font(reading.font).size(reading.size).padding([6.0, 8.0]).width(Length::Fill).style(field_style(tokens))
}

/// A font and its size. Every font but the UI's can follow the UI size instead of having its own.
fn font_entry<'a>(app: &'a GitApp, id: SettingId, role: FontRole, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let size = role.size(&app.settings).round() as u8;
    let range = AppSettings::MIN_UI_SIZE..=AppSettings::MAX_UI_SIZE;
    let choose = move |size| Message::FontSizeChosen { role, size: Some(size) };
    let sizer = container(size_control(app, id, range, size, choose, tokens, reading)).width(Length::Fill);
    let follow = (role != FontRole::Ui).then(|| {
        let follows = role.own_size(&app.settings).is_none();
        let flip = Message::FontSizeChosen { role, size: follows.then_some(size) };
        container(tick(follows, flip, FOLLOW_UI_SIZE, tokens, reading)).width(Length::Shrink)
    });
    let sizes = row![sizer].push_maybe(follow).spacing(tokens.space.bar_inset).align_y(Alignment::Center);
    column![font_control(app, role, tokens, reading), sizes].spacing(6).into()
}

/// The font in use, drawn in itself. A press looks another up among all that are installed.
fn font_control<'a>(app: &'a GitApp, role: FontRole, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let chosen = role.chosen(&app.settings);
    let missing = appearance::installed().missing(&app.settings, role);
    let name = if chosen.is_empty() { role.default_label() } else { chosen };
    let face = text(name)
        .font(appearance::font(&app.settings, role))
        .size(reading.size)
        .width(Length::Fill)
        .style(move |_| text::Style { color: Some(tokens.text_primary) });
    let find = glyph(Icon::Search, reading.size, tokens.text_secondary, &reading);
    let field = button(row![face, find].align_y(Alignment::Center))
        .width(Length::Fill)
        .padding([6.0, 8.0])
        .on_press(Message::OpenFontPicker(role))
        .style(move |_theme, status| button::Style {
            background: Some(Background::Color(tokens.bg_app)),
            text_color: tokens.text_primary,
            border: Border {
                color: if matches!(status, button::Status::Active) { tokens.chip_border } else { tokens.text_muted },
                width: 1.0,
                radius: tokens.radius.control.into(),
            },
            shadow: Shadow::default(),
        });
    let gone = missing.then(|| {
        words(format!("{chosen} is not installed, so another font stands in for it."), tokens.accent_primary, reading)
    });
    column![field].push_maybe(gone).spacing(6).into()
}

/// A size: its slider, and a box to type it in. iced's slider takes every key while merely
/// hovered, so it is given none: the arrows are the list's.
fn size_control<'a>(
    app: &'a GitApp,
    id: SettingId,
    range: std::ops::RangeInclusive<u8>,
    value: u8,
    on_change: impl Fn(u8) -> Message + 'a,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let value = value.clamp(*range.start(), *range.end());
    let number = text_input("", &app.settings_panel.size_shown(id, value))
        .on_input(move |typed| Message::SettingsSizeTyped(id, typed))
        .on_submit(Message::SettingsSizeSubmitted)
        .font(reading.mono)
        .size(reading.mono_size)
        .padding([4.0, 8.0])
        .width(Length::Fixed(VALUE_WIDTH))
        .style(field_style(tokens));
    let bar = gate(slider(range, value, on_change).style(slider_style(tokens))).without_keys();
    row![Element::from(bar), number].spacing(tokens.space.bar_inset).align_y(Alignment::Center).into()
}

/// Makes a setting's drop-down. Its list is an iced overlay, drawn over every layer, so the app
/// is told while it is open and can shut it.
#[derive(Clone, Copy)]
struct Pick<'a> {
    app: &'a GitApp,
    id: SettingId,
    tokens: DesignTokens,
    reading: Reading,
}

impl<'a> Pick<'a> {
    fn list<T, L, V>(self, options: L, selected: Option<V>, on_choose: impl Fn(T) -> Message + 'a) -> Element<'a, Message>
    where
        T: ToString + PartialEq + Clone + 'a,
        L: Borrow<[T]> + 'a,
        V: Borrow<T> + 'a,
    {
        self.gated(self.unplaced(options, selected, on_choose).width(Length::Fill))
    }

    fn unplaced<T, L, V>(self, options: L, selected: Option<V>, on_choose: impl Fn(T) -> Message + 'a) -> PickList<'a, T, L, V, Message>
    where
        T: ToString + PartialEq + Clone + 'a,
        L: Borrow<[T]> + 'a,
        V: Borrow<T> + 'a,
    {
        pick_list(options, selected, move |choice| Message::SettingsChosen(Box::new(on_choose(choice))))
            .font(self.reading.font)
            .text_size(self.reading.size)
            .padding([6.0, 8.0])
            .on_open(Message::SettingsMenuOpened(self.id))
            .on_close(Message::SettingsMenuClosed(self.id))
            .style(pick_style(self.tokens))
            .menu_style(pick_menu_style(self.tokens))
    }

    fn gated(self, list: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        gate(list).without_wheel().epoch(self.app.settings_panel.menu_epoch).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::themes::{contrast, READABLE};

    /// Every theme there is to choose, as Windows being either.
    fn every_theme() -> impl Iterator<Item = DesignTokens> {
        THEMES.into_iter().flat_map(|theme| {
            let look = LookChoices { theme: theme.0, ..Default::default() };
            [false, true].map(|system_light| DesignTokens::for_look(&look, system_light))
        })
    }

    #[test]
    fn the_dark_greys_are_offered_between_dark_and_the_greys() {
        let names = THEMES.map(|theme| theme.1);
        assert_eq!(names[..7], ["Dark", "Onyx grey", "Charcoal grey", "Graphite grey", "Iron grey", "Slate grey", "Smoke grey"]);
        assert_eq!(THEMES.map(|theme| theme.0)[1..5], ThemeChoice::DARK_GREYS);
    }

    #[test]
    fn the_panels_edge_stands_off_the_app_behind_it_in_every_theme() {
        for tokens in every_theme() {
            let theme = tokens.theme;
            for behind in [tokens.bg_app, tokens.bg_sidebar, tokens.bg_chrome, tokens.bg_raised, tokens.diff_bg] {
                let stands = contrast(edge(tokens), behind);
                assert!(stands >= 1.5, "{theme:?}: {stands:.2}");
                assert!(stands > contrast(tokens.border, behind), "{theme:?}: clearer than the app's own lines");
            }
            let depth = panel_shadow(tokens);
            assert!(depth.blur_radius > tokens.shadow.popup.blur_radius && depth.color.a >= tokens.shadow.popup.color.a, "{theme:?}");
        }
    }

    #[test]
    fn a_sections_heading_is_on_a_band_one_can_see_and_read_in_every_theme() {
        for tokens in every_theme() {
            let theme = tokens.theme;
            let seen = contrast(band(tokens), tokens.bg_sidebar);
            assert!(seen >= 1.15, "{theme:?}: {seen:.2}");
            assert!(contrast(tokens.text_primary, band(tokens)) >= READABLE, "{theme:?}");
            // The bar before the name is a mark, not text.
            assert!(contrast(tokens.accent_primary, band(tokens)) >= 3.0, "{theme:?}");
        }
    }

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
