//! The workspace dialogs: New or Edit (name, colour, icon) and Rename of a row. The Delete
//! question is `confirm::confirm_delete_set`.

use core_domain::{SetColour, SetIcon, SetNameFault};
use iced::widget::{button, column, container, row, text, text_input, tooltip, Space};
use iced::{Alignment, Background, Border, Color, Element, Length, Shadow, Theme};

use super::chrome::{accent_button, command_button, field_style, glyph, Reading};
use super::confirm::{confirm_delete_set, heading, modal, note};
use crate::app::{GitApp, Message, SetPrompt, SET_NAME_ID};
use crate::theme::DesignTokens;

/// A colour's round button, in pixels across.
const SWATCH: f32 = 18.0;
/// An icon's square button, in pixels across.
const ICON_BOX: f32 = 24.0;
/// The ring round the chosen colour or icon.
const CHOSEN_EDGE: f32 = 2.0;
const PICK_GAP: f32 = 6.0;

/// Why a name was refused, in the words the dialog shows under the field.
pub(crate) fn name_fault_text(fault: SetNameFault, name: &str) -> String {
    match fault {
        SetNameFault::Empty => "Give it a name.".to_string(),
        SetNameFault::Reserved => "\"All\" is the whole list. Choose another name.".to_string(),
        SetNameFault::Taken => format!("There is already a workspace called {}.", name.trim()),
    }
}

fn colour_name(colour: SetColour) -> &'static str {
    match colour {
        SetColour::Violet => "Violet",
        SetColour::Gold => "Gold",
        SetColour::Teal => "Teal",
        SetColour::Blue => "Blue",
        SetColour::Green => "Green",
        SetColour::Pink => "Pink",
        SetColour::Coral => "Coral",
    }
}

fn icon_name(icon: SetIcon) -> &'static str {
    match icon {
        SetIcon::Bolt => "Bolt",
        SetIcon::Star => "Star",
        SetIcon::Folder => "Folder",
        SetIcon::Cloud => "Cloud",
        SetIcon::Tag => "Tag",
        SetIcon::Terminal => "Terminal",
        SetIcon::Target => "Target",
        SetIcon::Beaker => "Beaker",
        SetIcon::Globe => "Globe",
        SetIcon::Repo => "Repository",
    }
}

/// The dialog for the open `prompt`: New or Edit, Rename, or the Delete question.
pub(super) fn set_prompt_dialog<'a>(
    app: &GitApp,
    prompt: &'a SetPrompt,
    tokens: DesignTokens,
    reading: Reading,
) -> Option<Element<'a, Message>> {
    let fault = app.set_prompt_fault;
    Some(match prompt {
        SetPrompt::Edit { id, name, colour, icon, .. } => {
            edit_dialog(id.is_some(), name, *colour, *icon, fault, tokens, reading)
        }
        SetPrompt::RenameRow { set, name, .. } => {
            let set = app.settings.sidebar.set(*set)?;
            rename_dialog(&set.name, name, tokens, reading)
        }
        SetPrompt::Delete { id } => {
            let set = app.settings.sidebar.set(*id)?;
            confirm_delete_set(&set.name, set.items.len(), tokens, reading)
        }
    })
}

/// A line of the form: its label, then what is chosen.
fn form_row<'a>(
    label: &'static str,
    field: impl Into<Element<'a, Message>>,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    row![
        container(
            text(label)
                .font(reading.font)
                .size(reading.size)
                .style(move |_| text::Style { color: Some(tokens.text_secondary) })
        )
        .width(Length::Fixed(reading.size * 4.5)),
        field.into(),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

fn name_field<'a>(value: &str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    text_input("Name", value)
        .id(SET_NAME_ID)
        .on_input(Message::SetPromptName)
        .on_submit(Message::SetPromptSubmitted)
        .font(reading.font)
        .size(reading.size)
        .padding(6)
        .width(Length::Fill)
        .style(field_style(tokens))
        .into()
}

fn edit_dialog<'a>(
    editing: bool,
    name: &str,
    colour: SetColour,
    icon: SetIcon,
    fault: Option<SetNameFault>,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let mut card = column![
        heading(if editing { "Edit workspace" } else { "New workspace" }.to_string(), tokens, reading),
        form_row("Name", name_field(name, tokens, reading), tokens, reading),
    ];
    if let Some(fault) = fault {
        card = card.push(
            text(name_fault_text(fault, name))
                .font(reading.font)
                .size(reading.size)
                .style(move |_| text::Style { color: Some(tokens.vcs_conflicted) }),
        );
    }
    let swatches = SetColour::ALL.into_iter().fold(row![].spacing(PICK_GAP).align_y(Alignment::Center), |all, one| {
        all.push(swatch(one, one == colour, tokens, reading))
    });
    // The icons are drawn in the colour chosen above, as the chip will draw them.
    let ink = tokens.set_colour(colour);
    let icons = SetIcon::ALL.into_iter().fold(row![].spacing(PICK_GAP).align_y(Alignment::Center), |all, one| {
        all.push(icon_pick(one, one == icon, ink, tokens, reading))
    });
    card = card
        .push(form_row("Colour", swatches, tokens, reading))
        .push(form_row("Icon", icons, tokens, reading))
        .push(
            row![
                accent_button(if editing { "Save" } else { "Create" }, Message::SetPromptSubmitted, true, tokens, reading),
                command_button("Cancel", Message::SetPromptCancelled, true, tokens, reading),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    modal(card, tokens)
}

fn rename_dialog<'a>(set: &str, name: &str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let card = column![
        heading(format!("Rename in {set}"), tokens, reading),
        form_row("Name", name_field(name, tokens, reading), tokens, reading),
        note("Left empty, the row goes back to its folder's name. Nothing on disk is renamed.", tokens, reading),
        row![
            accent_button("Save", Message::SetPromptSubmitted, true, tokens, reading),
            command_button("Cancel", Message::SetPromptCancelled, true, tokens, reading),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ];
    modal(card, tokens)
}

/// The edge of a chosen button: `text_primary`, 2 px; the rest have none.
fn edge(chosen: bool, rest: Color, tokens: DesignTokens, radius: f32) -> Border {
    Border {
        color: if chosen { tokens.text_primary } else { rest },
        width: if chosen { CHOSEN_EDGE } else if rest == Color::TRANSPARENT { 0.0 } else { 1.0 },
        radius: radius.into(),
    }
}

fn swatch<'a>(colour: SetColour, chosen: bool, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let ink = tokens.set_colour(colour);
    let control = button(Space::new(Length::Fixed(SWATCH), Length::Fixed(SWATCH)))
        .padding(0)
        .width(Length::Fixed(SWATCH))
        .height(Length::Fixed(SWATCH))
        .on_press(Message::SetPromptColour(colour))
        .style(move |_theme: &Theme, status| {
            let hovered = matches!(status, button::Status::Hovered);
            button::Style {
                background: Some(Background::Color(ink)),
                text_color: tokens.text_primary,
                border: edge(chosen, if hovered { tokens.text_secondary } else { Color::TRANSPARENT }, tokens, SWATCH / 2.0),
                shadow: Shadow::default(),
            }
        });
    tipped(control.into(), colour_name(colour), tokens, reading)
}

fn icon_pick<'a>(
    icon: SetIcon,
    chosen: bool,
    ink: Color,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let face = container(glyph(crate::icons::set_icon(icon), reading.size + 1.0, ink, &reading))
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill);
    let control = button(face)
        .padding(0)
        .width(Length::Fixed(ICON_BOX))
        .height(Length::Fixed(ICON_BOX))
        .on_press(Message::SetPromptIcon(icon))
        .style(move |_theme: &Theme, status| {
            let hovered = matches!(status, button::Status::Hovered);
            button::Style {
                background: Some(Background::Color(if hovered { tokens.bg_raised } else { tokens.chip })),
                text_color: ink,
                border: edge(chosen, tokens.chip_border, tokens, tokens.radius.control),
                shadow: Shadow::default(),
            }
        });
    tipped(control.into(), icon_name(icon), tokens, reading)
}

/// `control` with its name as a tip under it.
fn tipped<'a>(
    control: Element<'a, Message>,
    label: &'static str,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    tooltip(
        control,
        container(text(label).font(reading.font).size(crate::appearance::step_down(reading.size, 1.0, 10.0)))
            .padding([4, 8])
            .style(move |_theme: &Theme| container::Style {
                background: Some(Background::Color(tokens.bg_app)),
                text_color: Some(tokens.text_primary),
                border: Border { color: tokens.border, width: 1.0, radius: tokens.radius.tooltip.into() },
                shadow: Shadow::default(),
            }),
        tooltip::Position::Bottom,
    )
    .into()
}
