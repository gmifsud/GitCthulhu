//! Ctrl+P quick-open overlay: one field filtering branches, remotes, worktrees, tags,
//! stashes, changed files, loaded commits, and recent repositories.

use crate::app::{GitApp, Message, PALETTE_INPUT_ID, PALETTE_LIST_ID};
use crate::actions::availability;
use crate::palette::{PalettePurpose, PaletteTarget, COMMAND_SCOPE};
use crate::theme::DesignTokens;
use iced::widget::text::Wrapping;
use iced::widget::{button, column, container, mouse_area, row, scrollable, text, text_input, Space};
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

/// A row, its padding, and the gap to the next.
const ROW_PITCH: f32 = ROW_HEIGHT + 2.0 * 4.0 + 1.0;
/// Rows built above and below the view, so a fast scroll shows no gap.
const OVERSCAN_ROWS: usize = 5;

/// Where to scroll a list of `count` rows so that the one at `selected` is in the middle, or as
/// near as the list's ends allow.
pub(crate) fn scroll_to_row(selected: usize, count: usize) -> f32 {
    let reach = (count as f32 * ROW_PITCH - LIST_HEIGHT).max(0.0);
    (selected as f32 * ROW_PITCH - (LIST_HEIGHT - ROW_PITCH) / 2.0).clamp(0.0, reach)
}

/// The rows to build of a list of `count` scrolled to `scroll`: those in view and a few more.
/// Every installed font can be listed, and the window is built again after every message.
fn rows_in_view(count: usize, scroll: f32) -> std::ops::Range<usize> {
    let room = (LIST_HEIGHT / ROW_PITCH).ceil() as usize + 1 + OVERSCAN_ROWS;
    let first = ((scroll / ROW_PITCH) as usize).min(count.saturating_sub(room - OVERSCAN_ROWS));
    first.saturating_sub(OVERSCAN_ROWS)..(first + room).min(count)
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

    // The kind and organisation lists say whose they are asking for.
    let kind_placeholder = palette.kind_of.as_deref().and_then(|repository| {
        let name = core_domain::folder_name(repository);
        match palette.purpose {
            PalettePurpose::Kind => Some(format!("Which kind is {name}?")),
            PalettePurpose::Organisation => Some(format!("Which organisation is {name}?")),
            _ => None,
        }
    });
    let field = text_input(kind_placeholder.as_deref().unwrap_or_else(|| palette.purpose.placeholder()), &palette.query)
        .id(PALETTE_INPUT_ID)
        .on_input(Message::PaletteQueryChanged)
        .on_submit(Message::PaletteSubmit)
        .font(reading.font)
        .size(reading.size)
        .padding([6, 10])
        .style(field_style(tokens));

    // Clear of the scroll bar, which iced draws over the rows' ends.
    let mut list = column![].spacing(1).padding(iced::Padding { right: 12.0, ..iced::Padding::ZERO });
    let built = rows_in_view(ranked.len(), palette.scroll);
    let gap = |rows: usize| Space::with_height(Length::Fixed(rows as f32 * ROW_PITCH));
    list = list.push(gap(built.start));
    for (position, &index) in ranked.iter().enumerate().take(built.end).skip(built.start) {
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
    list = list.push(gap(ranked.len() - built.end));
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
            container(scrollable(list)
                .id(scrollable::Id::new(PALETTE_LIST_ID))
                .on_scroll(|view| Message::PaletteScrolled(view.absolute_offset().y))
                .height(Length::Shrink)).max_height(LIST_HEIGHT),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_rows_near_the_view_are_built() {
        assert_eq!(rows_in_view(5, 0.0), 0..5);
        let top = rows_in_view(420, 0.0);
        assert!(top.start == 0 && top.len() < 25, "{top:?}");
        let middle = rows_in_view(420, scroll_to_row(200, 420));
        assert!(middle.contains(&195) && middle.contains(&205) && middle.len() < 30, "{middle:?}");
        let end = rows_in_view(420, scroll_to_row(419, 420));
        assert!(end.end == 420 && end.len() < 25, "{end:?}");
        assert!(rows_in_view(0, 900.0).is_empty());
        assert_eq!(rows_in_view(3, 900.0), 0..3, "a list that became short");
    }
}
