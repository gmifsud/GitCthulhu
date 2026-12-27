use crate::app::Message;
use crate::appearance::{font, FontRole};
use crate::icons::{self, Icon};
use crate::theme::DesignTokens;
use crate::dates::Dates;
use core_domain::{AppSettings, DateChoices};
use iced::widget::button::Status;
use iced::widget::text::Wrapping;
use iced::widget::{button, checkbox, column, container, pick_list, row, scrollable, slider, text};
// mouse_area + tooltip used by icon_button
use iced::{
    Alignment, Background, Border, Color, Element, Font, Length, Shadow, Theme,
};


/// The face and size chosen under Appearance. Hashes and paths stay monospace.
#[derive(Clone, Copy)]
pub(super) struct Reading {
    pub font: Font,
    pub mono: Font,
    pub size: f32,
    /// The size of what is in `mono`.
    pub mono_size: f32,
    pub dates: DateChoices,
}

impl Reading {
    pub(super) fn dates(&self) -> Dates {
        Dates::of(self.dates)
    }
}

/// iced's default line height is 1.3 × the font size.
const LINE_HEIGHT_FACTOR: f32 = 1.3;

/// Height of one text line at `size`, for cells that must stay on one line.
pub(super) fn one_line_height(size: f32) -> f32 {
    (size * LINE_HEIGHT_FACTOR).ceil() + 1.0
}

/// A text cell that never shows a second line.
///
/// `Wrapping::None` keeps the text on one line (iced_graphics 0.13.0 ignored it; the copy in
/// vendor/iced_graphics applies it). Text wider than its cell would then draw over what
/// follows, so the cell has a fixed height and clips: the overflow reads as truncation.
pub(super) fn one_line<'a>(
    content: impl Into<Element<'a, Message>>,
    size: f32,
    width: Length,
) -> Element<'a, Message> {
    container(content)
        .width(width)
        .height(Length::Fixed(one_line_height(size)))
        .align_y(iced::Alignment::Center)
        .clip(true)
        .into()
}

/// A name that is always shown whole: a worktree, branch, folder or repository. When it does
/// not fit on one line it wraps (between words, or inside a long word) and the row grows.
/// Never clipped or shortened: a cut-off name can pass for another and send work to the
/// wrong worktree.
pub(super) fn full_text<'a>(value: String, font: Font, size: f32, colour: Color) -> Element<'a, Message> {
    text(value)
        .font(font)
        .size(size)
        .wrapping(Wrapping::WordOrGlyph)
        .style(move |_| text::Style { color: Some(colour) })
        .into()
}

/// The fill behind text selected with the mouse: the Diff pane's.
pub(super) fn selection_wash(tokens: DesignTokens) -> Color {
    Color { a: 0.32, ..tokens.accent_primary }
}

/// Text the mouse can select and Ctrl+C can copy, drawn as `text` draws it. A right press on what
/// is selected opens a menu with Copy. Give it its wrapping, and say so when it is inside a button.
pub(super) fn select_text<'a>(value: impl Into<String>, font: Font, size: f32, colour: Color, tokens: DesignTokens) -> super::selectable::Selectable<'a, Message> {
    super::selectable::selectable(value, font, size, colour, selection_wash(tokens))
        .on_menu(|text| Message::OpenContextMenu { target: crate::context_menu::ContextTarget::Text { text } })
}

/// [`full_text`] that can be selected: always whole, wrapping when it does not fit.
pub(super) fn select_full_text<'a>(value: impl Into<String>, font: Font, size: f32, colour: Color, tokens: DesignTokens) -> Element<'a, Message> {
    select_text(value, font, size, colour, tokens).wrapping(Wrapping::WordOrGlyph).into()
}

/// A one-line label that can be selected: the `label_text` of the lists, cut where its cell ends.
pub(super) fn select_label<'a>(value: &str, colour: Color, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    one_line(select_text(value, reading.font, reading.size, colour, tokens), reading.size, Length::Shrink)
}

impl Reading {
    /// For the text of a diff.
    pub(super) fn for_code(self, settings: &AppSettings) -> Self {
        Self { mono: font(settings, FontRole::Code), mono_size: FontRole::Code.size(settings), ..self }
    }

    /// The same with its code at `size`: a diff zoomed on its own.
    pub(super) fn with_code_size(self, size: f32) -> Self {
        Self { mono_size: size, ..self }
    }

    /// For the commit graph's table, which keeps the window's two fonts and sizes until it is given
    /// its own.
    pub(super) fn for_graph(self, settings: &AppSettings) -> Self {
        let own = crate::appearance::installed().find(&settings.graph_font).map(|own| own.regular());
        let size = FontRole::Graph.own_size(settings).map(f32::from);
        Self {
            font: own.unwrap_or(self.font),
            mono: own.unwrap_or(self.mono),
            size: size.unwrap_or(self.size),
            mono_size: size.unwrap_or(self.mono_size),
            ..self
        }
    }
}

#[cfg(test)]
mod reading_tests {
    use super::*;

    #[test]
    fn diffs_and_the_graph_take_their_own_fonts_only_when_they_are_installed() {
        let fonts = crate::appearance::installed().fonts();
        let (code, graph) = (fonts[0].regular(), fonts[1].regular());
        let faces = |reading: Reading| (reading.font, reading.mono);
        for (code_font, graph_font) in [("", ""), ("Not installed here", "Not installed here")] {
            let unset = AppSettings { code_font: code_font.into(), graph_font: graph_font.into(), ..AppSettings::default() };
            let window = reading(&unset);
            assert_eq!(faces(window.for_code(&unset)), faces(window));
            assert_eq!(faces(window.for_graph(&unset)), faces(window));
        }
        let own = AppSettings { code_font: fonts[0].name.into(), graph_font: fonts[1].name.into(), ..AppSettings::default() };
        let window = reading(&own);
        assert_eq!(faces(window.for_code(&own)), (window.font, code), "its notes and buttons stay in the UI font");
        assert_eq!(faces(window.for_graph(&own)), (graph, graph));
        assert_eq!(window.mono, reading(&AppSettings::default()).mono, "hashes elsewhere stay as they were");
    }

    #[test]
    fn diffs_and_the_graph_take_their_own_sizes() {
        let sizes = |reading: Reading| (reading.size, reading.mono_size);
        let text = AppSettings { ui_size: 14, text_size: Some(11), ..AppSettings::default() };
        let window = reading(&text);
        assert_eq!(sizes(window), (14.0, 11.0));
        assert_eq!(sizes(window.for_graph(&text)), (14.0, 11.0), "its hashes and labels are in the text font");
        assert_eq!(sizes(window.for_code(&text)), (14.0, 14.0), "a diff follows the UI size, not the text size");
        let own = AppSettings { code_size: Some(9), graph_size: Some(8), ..text };
        assert_eq!(sizes(window.for_code(&own)), (14.0, 9.0), "its notes and buttons stay at the UI size");
        assert_eq!(sizes(window.for_graph(&own)), (8.0, 8.0));
        assert_eq!(sizes(compact(window)), (compact(window).size, crate::appearance::eased_down(11.0, 2.0)));
    }
}

pub(super) fn reading(settings: &AppSettings) -> Reading {
    Reading {
        font: font(settings, FontRole::Ui),
        mono: font(settings, FontRole::Text),
        size: FontRole::Ui.size(settings),
        mono_size: FontRole::Text.size(settings),
        dates: settings.dates,
    }
}

/// One icon from the bundled icon font.
pub(super) fn glyph<'a>(icon: Icon, size: f32, color: Color, _reading: &Reading) -> Element<'a, Message> {
    text(icon.codepoint())
        .font(icons::FONT)
        .size(size)
        .line_height(1.0)
        .style(move |_| text::Style {
            color: Some(color),
        })
        .into()
}

/// Branch control: symbol + name + chevron on a pill chip (wireframe `.chip.branch`).
pub(super) fn branch_chip<'a>(
    name: impl Into<String>,
    message: Message,
    enabled: bool,
    open: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let chevron = if open { Icon::ChevronDown } else { Icon::ChevronRight };
    let label = name.into();
    button(
        row![
            glyph(
                Icon::Branch,
                reading.size,
                if enabled {
                    tokens.accent_primary
                } else {
                    tokens.text_muted
                },
                &reading,
            ),
            // The whole branch name: it wraps inside the chip rather than being cut.
            full_text(
                label,
                reading.font,
                reading.size,
                if enabled { tokens.accent_primary } else { tokens.text_muted },
            ),
            glyph(
                chevron,
                crate::appearance::step_down(reading.size, 1.0, 10.0),
                tokens.text_muted,
                &reading,
            ),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([3, 10])
    .on_press_maybe(enabled.then_some(message))
    .style(move |_theme, status| {
        let hot = matches!(status, Status::Hovered | Status::Pressed);
        iced::widget::button::Style {
            background: Some(Background::Color(if hot && enabled {
                tokens.bg_raised
            } else {
                tokens.chip
            })),
            text_color: tokens.accent_primary,
            border: Border {
                color: if hot && enabled {
                    tokens.accent_primary
                } else {
                    tokens.chip_border
                },
                width: 1.0,
                radius: tokens.radius.capsule.into(),
            },
            shadow: Shadow::default(),
        }
    })
    .into()
}

/// The floating panel of a popup, a menu or a sheet: the chrome fill, the chip edge, the popup radius
/// and shadow.
pub(super) fn popup_panel_style(tokens: DesignTokens) -> container::Style {
    container::Style {
        background: Some(Background::Color(tokens.bg_chrome)),
        text_color: Some(tokens.text_primary),
        border: Border { color: tokens.chip_border, width: 1.0, radius: tokens.radius.popup.into() },
        shadow: tokens.shadow.popup,
    }
}

/// Between the two parts of a pane's title: what the pane is, and what it shows.
const TITLE_PARTS: &str = " · ";
/// Inside a pane's title badge: above and below, left and right.
const BADGE_PADDING: [f32; 2] = [1.0, 7.0];

pub(super) fn panel_style(tokens: DesignTokens, ruled: bool) -> container::Style {
    container::Style {
        background: Some(Background::Color(if ruled {
            tokens.bg_sidebar
        } else {
            tokens.bg_app
        })),
        text_color: Some(tokens.text_secondary),
        border: Border {
            color: tokens.border,
            width: if ruled { 1.0 } else { 0.0 },
            radius: tokens.radius.pane.into(),
        },
        shadow: Shadow::default(),
    }
}

/// `value` on one line with each count in it (↓3, ↑1) in its own colour: incoming blue,
/// outgoing violet. The words between take `ink`, or what is round them when it is `None`.
pub(super) fn counted<'a>(value: &str, ink: Option<Color>, counts: bool, font: Font, size: f32, tokens: DesignTokens) -> Element<'a, Message> {
    use crate::tracking::Flow;
    let mut line = row![].align_y(Alignment::Center);
    for (flow, piece) in crate::tracking::count_runs(value) {
        let colour = match flow {
            Some(Flow::Incoming) if counts => Some(tokens.incoming),
            Some(Flow::Outgoing) if counts => Some(tokens.outgoing),
            _ => ink,
        };
        let mut piece = text(piece.to_string()).font(font).size(size).wrapping(Wrapping::None);
        if let Some(colour) = colour {
            piece = piece.style(move |_| text::Style { color: Some(colour) });
        }
        line = line.push(piece);
    }
    line.into()
}

/// A hairline that stands: the edge between a rail and what is beside it.
pub(super) fn upright_hairline(tokens: DesignTokens) -> Element<'static, Message> {
    container(column![])
        .width(Length::Fixed(1.0))
        .height(Length::Fill)
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.border)),
            ..container::Style::default()
        })
        .into()
}

pub(super) fn hairline(tokens: DesignTokens) -> Element<'static, Message> {
    container(column![])
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.border)),
            text_color: None,
            border: Border::default(),
            shadow: Shadow::default(),
        })
        .into()
}

pub(super) fn compact(reading: Reading) -> Reading {
    Reading {
        size: crate::appearance::eased_down(reading.size, 2.0),
        mono_size: crate::appearance::eased_down(reading.mono_size, 2.0),
        ..reading
    }
}

pub(super) fn field_style(
    tokens: DesignTokens,
) -> impl Fn(&Theme, iced::widget::text_input::Status) -> iced::widget::text_input::Style {
    move |_theme, status| {
        let focused = matches!(status, iced::widget::text_input::Status::Focused);
        iced::widget::text_input::Style {
            background: Background::Color(tokens.bg_app),
            border: Border {
                color: if focused {
                    tokens.accent_primary
                } else {
                    tokens.chip_border
                },
                width: 1.0,
                radius: tokens.radius.control.into(),
            },
            icon: tokens.text_muted,
            placeholder: tokens.text_muted,
            value: tokens.text_primary,
            selection: tokens.accent_primary,
        }
    }
}

/// A tick box: the accent with a dark tick when on, a quiet field when off.
pub(super) fn tick_style(tokens: DesignTokens) -> impl Fn(&Theme, checkbox::Status) -> checkbox::Style {
    move |_theme, status| {
        // Its fill, its edge, and its words' ink when not the ink of where they are.
        let (fill, edge, ink) = match status {
            checkbox::Status::Active { is_checked: true } | checkbox::Status::Hovered { is_checked: true } => {
                (tokens.accent_primary, tokens.accent_primary, None)
            }
            checkbox::Status::Active { is_checked: false } => (tokens.bg_app, tokens.chip_border, None),
            checkbox::Status::Hovered { is_checked: false } => (tokens.bg_app, tokens.text_muted, None),
            checkbox::Status::Disabled { is_checked: true } => (tokens.chip_border, tokens.chip_border, Some(tokens.text_muted)),
            checkbox::Status::Disabled { is_checked: false } => (tokens.bg_app, tokens.chip_border, Some(tokens.text_muted)),
        };
        checkbox::Style {
            background: Background::Color(fill),
            icon_color: if fill == tokens.accent_primary { tokens.on_accent } else { Color::BLACK },
            border: Border { color: edge, width: 1.0, radius: tokens.radius.row.into() },
            text_color: ink,
        }
    }
}

/// A tick box with its words beside it.
pub(super) fn tick_box<'a>(
    label: impl Into<String>,
    on: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> checkbox::Checkbox<'a, Message> {
    checkbox(label, on)
        .size(reading.size + 1.0)
        .text_size(reading.size)
        .font(reading.font)
        .style(tick_style(tokens))
}

/// A slider: an accent rail up to a round accent handle, and a quiet one after it.
pub(super) fn slider_style(tokens: DesignTokens) -> impl Fn(&Theme, slider::Status) -> slider::Style {
    move |_theme, status| slider::Style {
        rail: slider::Rail {
            backgrounds: (Background::Color(tokens.accent_primary), Background::Color(tokens.chip_border)),
            width: 4.0,
            border: Border { radius: 2.0.into(), ..Border::default() },
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius: if matches!(status, slider::Status::Active) { 6.0 } else { 7.0 } },
            background: Background::Color(tokens.accent_primary),
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
        },
    }
}

/// A slim scroll bar on no rail, a step brighter under the pointer.
pub(super) fn scroll_style(tokens: DesignTokens) -> impl Fn(&Theme, scrollable::Status) -> scrollable::Style {
    move |_theme, status| {
        let hot = match status {
            scrollable::Status::Active => false,
            scrollable::Status::Hovered { is_vertical_scrollbar_hovered: on, .. }
            | scrollable::Status::Dragged { is_vertical_scrollbar_dragged: on, .. } => on,
        };
        let rail = scrollable::Rail {
            background: None,
            border: Border::default(),
            scroller: scrollable::Scroller {
                color: if hot { tokens.text_muted } else { tokens.chip_border },
                border: Border { radius: tokens.radius.row.into(), ..Border::default() },
            },
        };
        scrollable::Style { container: container::Style::default(), vertical_rail: rail, horizontal_rail: rail, gap: None }
    }
}

/// A drop-down, drawn like [`field_style`]'s text input: its edge is the accent while it is open.
pub(super) fn pick_style(tokens: DesignTokens) -> impl Fn(&Theme, pick_list::Status) -> pick_list::Style {
    move |_theme, status| pick_list::Style {
        text_color: tokens.text_primary,
        placeholder_color: tokens.text_muted,
        handle_color: tokens.text_secondary,
        background: Background::Color(tokens.bg_app),
        border: Border {
            color: match status {
                pick_list::Status::Opened => tokens.accent_primary,
                pick_list::Status::Hovered => tokens.text_muted,
                pick_list::Status::Active => tokens.chip_border,
            },
            width: 1.0,
            radius: tokens.radius.control.into(),
        },
    }
}

/// The list under an open drop-down.
pub(super) fn pick_menu_style(tokens: DesignTokens) -> impl Fn(&Theme) -> iced::overlay::menu::Style {
    move |_theme| iced::overlay::menu::Style {
        background: Background::Color(tokens.bg_raised),
        border: Border { color: tokens.chip_border, width: 1.0, radius: tokens.radius.control.into() },
        text_color: tokens.text_primary,
        // As on every accent fill.
        selected_text_color: tokens.on_accent,
        selected_background: Background::Color(tokens.accent_primary),
    }
}

/// The multi-line text editor, drawn like [`field_style`]'s text input.
pub(super) fn editor_style(
    tokens: DesignTokens,
) -> impl Fn(&Theme, iced::widget::text_editor::Status) -> iced::widget::text_editor::Style {
    move |_theme, status| {
        let focused = matches!(status, iced::widget::text_editor::Status::Focused);
        iced::widget::text_editor::Style {
            background: Background::Color(tokens.bg_app),
            border: Border {
                color: if focused {
                    tokens.accent_primary
                } else {
                    tokens.chip_border
                },
                width: 1.0,
                radius: tokens.radius.control.into(),
            },
            icon: tokens.text_muted,
            placeholder: tokens.text_muted,
            value: tokens.text_primary,
            selection: tokens.accent_primary,
        }
    }
}

/// Text input drawn inside a chrome shell that already owns the border.
pub(super) fn embedded_field_style(
    tokens: DesignTokens,
) -> impl Fn(&Theme, iced::widget::text_input::Status) -> iced::widget::text_input::Style {
    move |_theme, _status| iced::widget::text_input::Style {
        background: Background::Color(Color::TRANSPARENT),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: tokens.radius.joined.into(),
        },
        icon: tokens.text_muted,
        placeholder: tokens.text_muted,
        value: tokens.text_primary,
        selection: tokens.accent_primary,
    }
}

pub(super) fn command_button<'a>(
    label: impl iced::widget::text::IntoFragment<'a>,
    message: Message,
    enabled: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    button(text(label).font(reading.font).size(reading.size).wrapping(iced::widget::text::Wrapping::None))
        .padding([2, 6])
        .on_press_maybe(enabled.then_some(message))
        .style(move |_theme, status| bordered_button(tokens, status, enabled, false))
        .into()
}

/// The letter for how a file changed (A, M, D, R, C or U), in that change's colour. Every
/// letter takes the same room, so the names beside them line up.
pub(super) fn kind_badge<'a>(kind: core_domain::ChangeKind, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let ink = tokens.change_ink(kind);
    iced::widget::container(
        iced::widget::text(crate::changes::kind_mark(kind).0)
            .font(reading.mono)
            .size(reading.mono_size - 1.0)
            .style(move |_| iced::widget::text::Style { color: Some(ink) }),
    )
    .width(Length::Fixed(reading.size))
    .center_x(Length::Fixed(reading.size))
    .into()
}

/// Compact symbol control for working-area toolbars.
///
/// Always wraps in `tooltip` so the hover target is never remounted when the
/// two-second tip becomes ready (that remount was clearing hover and flickering).
#[allow(clippy::too_many_arguments)]
pub(super) fn icon_button<'a>(
    icon: Icon,
    title: impl Into<String>,
    tip_key: impl Into<String>,
    tip_ready: bool,
    message: Message,
    enabled: bool,
    accent: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let title = title.into();
    let tip_key = tip_key.into();
    let size = reading.size + 1.0;
    let ink = if accent && enabled {
        tokens.text_primary
    } else if enabled {
        tokens.text_secondary
    } else {
        tokens.text_muted
    };
    let control = button(glyph(icon, size, ink, &reading))
        .padding([3, 5])
        .on_press_maybe(enabled.then_some(message))
        .style(move |_theme, status| bordered_button(tokens, status, enabled, accent));

    with_tip(control, title, tip_key, tip_ready, tokens, reading)
}

/// `control` with a tip that says `title` once the pointer has rested on it.
pub(super) fn with_tip<'a>(
    control: impl Into<Element<'a, Message>>,
    title: String,
    tip_key: String,
    tip_ready: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    use iced::widget::{mouse_area, tooltip};

    let sensed = mouse_area(control)
        .on_enter(Message::IconTipEnter {
            key: tip_key.clone(),
            title: title.clone(),
        })
        .on_exit(Message::IconTipLeave { key: tip_key });

    let tip: Element<'a, Message> = if tip_ready {
        container(
            text(title)
                .font(reading.font)
                .size(crate::appearance::step_down(reading.size, 1.0, 10.0)),
        )
        .padding([4, 8])
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_app)),
            text_color: Some(tokens.text_primary),
            border: Border {
                color: tokens.border,
                width: 1.0,
                radius: tokens.radius.tooltip.into(),
            },
            shadow: Shadow::default(),
        })
        .into()
    } else {
        // Keep a zero-size tip so the outer `tooltip` wrapper never swaps away.
        container(text("").size(1.0))
            .width(Length::Fixed(0.0))
            .height(Length::Fixed(0.0))
            .into()
    };

    tooltip(sensed, tip, tooltip::Position::Bottom)
        .gap(4)
        .into()
}

/// Borderless control for Open… / Settings — matches the wireframe `.cmd.quiet`.
pub(super) fn quiet_button<'a>(
    label: &'a str,
    message: Message,
    enabled: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    button(text(label).font(reading.font).size(reading.size))
        .padding([2, 6])
        .on_press_maybe(enabled.then_some(message))
        .style(move |_theme, status| {
            let hot = matches!(status, Status::Hovered | Status::Pressed);
            iced::widget::button::Style {
                background: Some(Background::Color(Color::TRANSPARENT)),
                text_color: if !enabled {
                    tokens.text_muted
                } else if hot {
                    tokens.text_primary
                } else {
                    tokens.text_secondary
                },
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: tokens.radius.control.into(),
                },
                shadow: Shadow::default(),
            }
        })
        .into()
}

/// A pane's title as its badge shows it: what the pane is in capitals, what it shows as it is.
fn badge_label(title: &str) -> String {
    match title.split_once(TITLE_PARTS) {
        Some((pane, shown)) => format!("{}{TITLE_PARTS}{shown}", pane.to_uppercase()),
        None => title.to_uppercase(),
    }
}

pub(super) fn pane_title<'a>(
    label: impl Into<String>,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let label = text(badge_label(&label.into()))
        .font(reading.font)
        .size(crate::appearance::step_down(reading.size, 2.0, 11.0))
        .style(move |_| text::Style {
            color: Some(tokens.text_muted),
        });
    container(label)
        .padding(BADGE_PADDING)
        .style(move |_| container::Style {
            border: Border { color: tokens.border, width: 1.0, radius: tokens.radius.control.into() },
            ..container::Style::default()
        })
        .into()
}

pub(super) fn accent_button<'a>(
    label: impl Into<String>,
    message: Message,
    enabled: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    button(text(label.into()).font(reading.font).size(reading.size))
        .padding([2, 8])
        .on_press_maybe(enabled.then_some(message))
        .style(move |_theme, status| bordered_button(tokens, status, enabled, true))
        .into()
}

/// The fill of a section's header: between a raised surface and the hairlines, so it is plain to
/// see on a panel, on the chrome and beside a lit row, and muted text still reads on it.
fn header_fill(tokens: DesignTokens) -> Color {
    let (raised, line) = (tokens.bg_raised, tokens.border);
    let step = |from: f32, to: f32| from + (to - from) * 0.4;
    Color { r: step(raised.r, line.r), g: step(raised.g, line.g), b: step(raised.b, line.b), a: 1.0 }
}

/// The band behind a collapsible section's header (the sidebar's two sections, Explorer groups,
/// Changes sections), so the header reads as the top of the section it folds. A group inside a
/// section has no band: see [`group_header_style`].
pub(super) fn section_header_band_style(tokens: DesignTokens) -> container::Style {
    container::Style {
        background: Some(Background::Color(header_fill(tokens))),
        border: Border { radius: tokens.radius.row.into(), ..Border::default() },
        ..container::Style::default()
    }
}

/// The header's own button: clear at rest so the band shows, a step lighter on hover and press.
pub(super) fn section_header_style(tokens: DesignTokens, status: Status) -> iced::widget::button::Style {
    fold_button_style(tokens, status, tokens.border)
}

/// The button of a group's header inside a section: nothing behind it at rest, raised on hover and
/// press as a row is.
pub(super) fn group_header_style(tokens: DesignTokens, status: Status) -> iced::widget::button::Style {
    fold_button_style(tokens, status, tokens.bg_raised)
}

fn fold_button_style(tokens: DesignTokens, status: Status, lit: Color) -> iced::widget::button::Style {
    let hot = matches!(status, Status::Hovered | Status::Pressed);
    iced::widget::button::Style {
        background: hot.then_some(Background::Color(lit)),
        text_color: tokens.text_primary,
        border: Border { radius: tokens.radius.row.into(), ..Border::default() },
        shadow: Shadow::default(),
    }
}

/// A disabled control that explains itself: `reason` as a tooltip under it on hover. An
/// enabled control, or one with no reason, is drawn as it is.
pub(super) fn with_reason<'a>(
    drawn: Element<'a, Message>,
    reason: Option<&'static str>,
    enabled: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    match reason {
        Some(reason) if !enabled => iced::widget::tooltip(
            drawn,
            container(text(reason).font(reading.font).size(crate::appearance::step_down(reading.size, 1.0, 11.0)))
                .padding([4, 8])
                .style(move |_theme: &Theme| container::Style {
                    background: Some(Background::Color(tokens.bg_raised)),
                    text_color: Some(tokens.text_primary),
                    border: Border {
                        color: tokens.border,
                        width: 1.0,
                        radius: tokens.radius.tooltip.into(),
                    },
                    shadow: Shadow::default(),
                }),
            iced::widget::tooltip::Position::Bottom,
        )
        .into(),
        _ => drawn,
    }
}

/// Bordered "icon Label" button; `accent` fills it for the primary command.
pub(super) fn labelled_button<'a>(
    icon: Icon,
    label: String,
    message: Message,
    enabled: bool,
    accent: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    padded_button(icon, label, BUTTON_PADDING, message, enabled, accent, tokens, reading)
}

/// Inside a button's border, above and below, then left and right.
const BUTTON_PADDING: [f32; 2] = [2.0, 6.0];

/// [`labelled_button`] with its own room inside: the top bar's main actions are taller.
#[allow(clippy::too_many_arguments)]
pub(super) fn padded_button<'a>(
    icon: Icon,
    label: String,
    padding: [f32; 2],
    message: Message,
    enabled: bool,
    accent: bool,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let ink = if !enabled {
        tokens.text_muted
    } else if accent {
        tokens.on_accent
    } else {
        tokens.text_secondary
    };
    button(
        row![glyph(icon, reading.size, ink, &reading), counted(&label, None, enabled && !accent, reading.font, reading.size, tokens)]
            .spacing(5)
            .align_y(Alignment::Center),
    )
        .padding(padding)
        .on_press_maybe(enabled.then_some(message))
        .style(move |_theme, status| bordered_button(tokens, status, enabled, accent))
        .into()
}

pub(super) fn bordered_button(
    tokens: DesignTokens,
    status: Status,
    enabled: bool,
    accent: bool,
) -> iced::widget::button::Style {
    let hot = matches!(status, Status::Hovered | Status::Pressed);
    let background = if accent && enabled {
        tokens.accent_primary
    } else if hot && enabled {
        tokens.border
    } else {
        tokens.bg_app
    };
    iced::widget::button::Style {
        background: Some(Background::Color(background)),
        text_color: if enabled {
            if accent {
                tokens.on_accent
            } else {
                tokens.text_primary
            }
        } else {
            tokens.text_muted
        },
        border: Border {
            color: if enabled && (accent || hot) {
                tokens.accent_primary
            } else {
                tokens.border
            },
            width: 1.0,
            radius: tokens.radius.control.into(),
        },
        shadow: Shadow::default(),
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_under_the_pointer_is_outlined_in_the_accent() {
        let tokens = DesignTokens::deep_focus();
        let border = |status, enabled| bordered_button(tokens, status, enabled, false).border.color;
        assert_eq!(border(Status::Active, true), tokens.border);
        assert_eq!(border(Status::Hovered, true), tokens.accent_primary);
        assert_eq!(border(Status::Pressed, true), tokens.accent_primary);
        assert_eq!(border(Status::Hovered, false), tokens.border, "one that does nothing does not light up");
    }

    #[test]
    fn a_panes_title_is_a_label_in_capitals() {
        assert_eq!(badge_label("Diff · 3"), "DIFF · 3");
        assert_eq!(badge_label("Explorer"), "EXPLORER");
        assert_eq!(badge_label("Blame · Basket.cs as of 3e9f84b"), "BLAME · Basket.cs as of 3e9f84b", "a name stays as it is");
    }

    #[test]
    fn a_section_header_stands_out_from_its_panel_and_still_shows_hover() {
        let tokens = DesignTokens::deep_focus();
        // WCAG relative luminance.
        let part = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        let luma = |c: Color| 0.2126 * part(c.r) + 0.7152 * part(c.g) + 0.0722 * part(c.b);
        let contrast = |a: Color, b: Color| (luma(a).max(luma(b)) + 0.05) / (luma(a).min(luma(b)) + 0.05);
        let band = header_fill(tokens);
        assert_eq!(section_header_band_style(tokens).background, Some(Background::Color(band)));
        for ground in [tokens.bg_sidebar, tokens.bg_chrome, tokens.bg_raised] {
            assert!(luma(band) > luma(ground), "lighter than every ground it is drawn on or beside");
        }
        assert!(contrast(band, tokens.bg_sidebar) > 1.15, "plain to see on a panel");
        assert!(contrast(band, tokens.text_muted) >= 4.5, "its count still reads");
        let hovered = section_header_style(tokens, Status::Hovered);
        assert_eq!(hovered.background, Some(Background::Color(tokens.border)));
        assert!(luma(tokens.border) > luma(band), "hover is lighter still");
        assert_eq!(group_header_style(tokens, Status::Active).background, None);
        assert_eq!(group_header_style(tokens, Status::Hovered).background, Some(Background::Color(tokens.bg_raised)));
        let resting = section_header_style(tokens, Status::Active);
        assert_eq!(resting.background, None, "at rest the band shows through");
    }
}

#[cfg(test)]
mod tick_tests {
    use super::*;

    #[test]
    fn a_tick_box_is_the_accent_only_while_it_is_on_and_can_be_used() {
        let tokens = DesignTokens::deep_focus();
        let style = |status| tick_style(tokens)(&Theme::Dark, status);
        let fill = |status| style(status).background;
        assert_eq!(fill(checkbox::Status::Active { is_checked: true }), Background::Color(tokens.accent_primary));
        assert_eq!(fill(checkbox::Status::Active { is_checked: false }), Background::Color(tokens.bg_app));
        assert_ne!(fill(checkbox::Status::Disabled { is_checked: true }), Background::Color(tokens.accent_primary));
        assert_eq!(style(checkbox::Status::Disabled { is_checked: false }).text_color, Some(tokens.text_muted));
        assert_eq!(style(checkbox::Status::Active { is_checked: true }).text_color, None, "the words keep their place's ink");
    }
}
