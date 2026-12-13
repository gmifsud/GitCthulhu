//! Ctrl+P quick-open overlay: one field filtering branches, remotes, worktrees, tags,
//! stashes, changed files, loaded commits, and recent repositories.

use crate::app::{GitApp, Message, PALETTE_INPUT_ID, PALETTE_LIST_ID};
use crate::actions::availability;
use crate::palette::{PalettePurpose, PaletteTarget, COMMAND_SCOPE};
use crate::theme::DesignTokens;
use iced::widget::text::Wrapping;
use iced::widget::{button, column, container, mouse_area, row, scrollable, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Length, Shadow, Theme};

use super::chrome::{field_style, Reading};

const PALETTE_WIDTH: f32 = 640.0;
/// One font's letters, and the characters that tell a font for code from another.
const FONT_SAMPLE: &str = "The quick brown fox  0O 1lI  {} => != 0123456789";
const PALETTE_TOP: f32 = 56.0;
const LIST_HEIGHT: f32 = 380.0;
const BADGE_WIDTH: f32 = 64.0;
/// iced 0.13 can wrap `Wrapping::None` text in a narrow cell; rows clamp to one line.
const ROW_HEIGHT: f32 = 22.0;

/// Where to scroll the list so that the row at `selected` is in the middle of it, or as near as
/// the list's ends allow.
pub(crate) fn scroll_to_row(selected: usize) -> f32 {
    /// A row, its padding, and the gap to the next.
    const PITCH: f32 = ROW_HEIGHT + 2.0 * 4.0 + 1.0;
    (selected as f32 * PITCH - (LIST_HEIGHT - PITCH) / 2.0).max(0.0)
}

pub(super) fn palette_overlay<'a>(
    app: &'a GitApp,
    tokens: DesignTokens,
    reading: Reading,
) -> Option<Element<'a, Message>> {
    let palette = app.palette.as_ref()?;
    let (items, ranked) = app.palette_results();
    let small = crate::appearance::step_down(reading.size, 2.0, 10.0);
    // Only the `>` scope has rows that can be unavailable; they read in muted ink.
    let command_context = palette
        .query
        .trim_start()
        .starts_with(COMMAND_SCOPE)
        .then(|| app.palette_action_context());

    let field = text_input(palette.purpose.placeholder(), &palette.query)
        .id(PALETTE_INPUT_ID)
        .on_input(Message::PaletteQueryChanged)
        .on_submit(Message::PaletteSubmit)
        .font(reading.font)
        .size(reading.size)
        .padding([6, 10])
        .style(field_style(tokens));

    // Clear of the scroll bar, which iced draws over the rows' ends.
    let mut list = column![].spacing(1).padding(iced::Padding { right: 12.0, ..iced::Padding::ZERO });
    for (position, &index) in ranked.iter().enumerate() {
        let item = &items[index];
        let selected = position == palette.selected;
        let label_colour = match (&item.target, &command_context) {
            (PaletteTarget::Command(id), Some(context)) if availability(*id, context).is_err() => {
                tokens.text_muted
            }
            _ => tokens.text_primary,
        };
        let line = row![
            container(
                text(item.kind.badge())
                    .font(reading.mono)
                    .size(small)
                    .style(move |_| text::Style {
                        color: Some(tokens.text_muted),
                    }),
            )
            .width(Length::Fixed(BADGE_WIDTH)),
            container(
                text(item.label.clone())
                    .font(reading.font)
                    .size(reading.size)
                    .wrapping(Wrapping::None)
                    .style(move |_| text::Style {
                        color: Some(label_colour),
                    }),
            )
            .width(Length::FillPortion(3))
            .clip(true),
            container(
                text(item.detail.clone())
                    .font(reading.mono)
                    .size(small)
                    .wrapping(Wrapping::None)
                    .style(move |_| text::Style {
                        color: Some(tokens.text_secondary),
                    }),
            )
            .width(Length::FillPortion(2))
            .align_x(Alignment::End)
            .clip(true),
        ]
        .spacing(8)
        .height(Length::Fixed(ROW_HEIGHT))
        .align_y(Alignment::Center);
        let line = container(line).height(Length::Fixed(ROW_HEIGHT)).clip(true);
        list = list.push(
            button(line)
                .width(Length::Fill)
                .padding([4, 8])
                .on_press(Message::PaletteActivate(position))
                .style(move |_theme, status| {
                    let hot = matches!(
                        status,
                        iced::widget::button::Status::Hovered
                            | iced::widget::button::Status::Pressed
                    );
                    iced::widget::button::Style {
                        background: Some(Background::Color(if selected {
                            tokens.border
                        } else if hot {
                            tokens.bg_raised
                        } else {
                            Color::TRANSPARENT
                        })),
                        text_color: tokens.text_primary,
                        border: Border {
                            color: if selected {
                                tokens.accent_primary
                            } else {
                                Color::TRANSPARENT
                            },
                            width: 1.0,
                            radius: tokens.radius.row.into(),
                        },
                        shadow: Shadow::default(),
                    }
                }),
        );
    }
    if ranked.is_empty() {
        list = list.push(
            container(
                text("No matches")
                    .font(reading.font)
                    .size(reading.size)
                    .style(move |_| text::Style {
                        color: Some(tokens.text_muted),
                    }),
            )
            .padding([6, 8]),
        );
    }

    let enter = if palette.purpose == PalettePurpose::Go { "open" } else { "pick" };
    let footer = text(format!("↑↓ move · Enter {enter} · Esc close   {}", palette.purpose.hint()))
        .font(reading.font)
        .size(small)
        .wrapping(Wrapping::None)
        .style(move |_| text::Style {
            color: Some(tokens.text_muted),
        });

    // The row under the highlight, drawn in its own font: one font is loaded, not all of them.
    let sample = matches!(palette.purpose, PalettePurpose::Font(_)).then(|| {
        let font = ranked.get(palette.selected).and_then(|&index| match &items[index].target {
            PaletteTarget::Font { role, name } => {
                let mut tried = app.settings.clone();
                role.choose(&mut tried, name);
                Some(crate::appearance::font(&tried, *role))
            }
            _ => None,
        });
        container(
            text(FONT_SAMPLE)
                .font(font.unwrap_or(reading.font))
                .size(reading.size + 3.0)
                .wrapping(Wrapping::None)
                .style(move |_| text::Style { color: Some(tokens.text_primary) }),
        )
        .padding([4, 8])
        .clip(true)
    });

    let panel = container(
        column![
            field,
            container(scrollable(list).id(scrollable::Id::new(PALETTE_LIST_ID)).height(Length::Shrink)).max_height(LIST_HEIGHT),
        ]
        .push_maybe(sample)
        .push(container(footer).clip(true))
        .spacing(8),
    )
    .padding(10)
    .width(Length::Fixed(PALETTE_WIDTH))
    .style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(tokens.bg_chrome)),
        text_color: Some(tokens.text_primary),
        border: Border {
            color: tokens.chip_border,
            width: 1.0,
            radius: tokens.radius.popup.into(),
        },
        shadow: tokens.shadow.popup,
    });

    // Clicking the dimmed backdrop closes the palette; clicks on the panel stay on it.
    // `PaletteMove(0)` changes nothing; it only stops a click on the panel's padding
    // from reaching the backdrop.
    let panel = mouse_area(panel).on_press(Message::PaletteMove(0));
    let backdrop = mouse_area(
        container(column![panel])
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(iced::Padding {
                top: PALETTE_TOP,
                ..iced::Padding::ZERO
            })
            .center_x(Length::Fill)
            .style(move |_theme: &Theme| container::Style {
                background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.35))),
                ..container::Style::default()
            }),
    )
    .on_press(Message::Escape);
    Some(backdrop.into())
}
