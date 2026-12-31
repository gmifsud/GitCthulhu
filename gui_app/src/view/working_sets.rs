//! The workspaces' parts of the window: the chips of the title row and the arrow's list, and the
//! dialogs: New or Edit (name, colour, icon) and Rename of a row. The Delete question is
//! `confirm::confirm_delete_set`.

use core_domain::{SetColour, SetIcon, SetNameFault};
use iced::widget::text::Wrapping;
use iced::widget::{
    button, column, container, mouse_area, opaque, responsive, row, scrollable, text, text_input, tooltip, Space,
};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding, Shadow, Size, Theme};

use super::chrome::{accent_button, command_button, field_style, glyph, one_line, one_line_height, popup_panel_style, Reading};
use super::confirm::{confirm_delete_set, heading, modal, note};
use super::context_overlay::menu_origin;
use super::history::hover_tip_whole;
use crate::app::{GitApp, Message, SetPrompt, SET_NAME_ID};
use crate::context_menu::ContextTarget;
use crate::icons::Icon;
use crate::sidebar::ChipRow;
use crate::theme::DesignTokens;

/// The widest a chip is drawn, in pixels: a longer name is cut with an ellipsis.
pub(crate) const MAX_CHIP: f32 = 180.0;
/// Between chips, and between the last of them and the arrow and the +.
const CHIP_GAP: f32 = 6.0;
/// Between a chip's edge and its icon, and its name and the other edge.
const CHIP_PAD_X: f32 = 8.0;
/// Between a chip's icon and its name.
const ICON_GAP: f32 = 6.0;
const CHIP_EDGE: f32 = 1.0;
/// The arrow's list: its width, and the tallest its rows grow before they scroll.
const LIST_WIDTH: f32 = 300.0;
const LIST_HEIGHT: f32 = 460.0;
const LIST_PAD: f32 = 6.0;
const LIST_ROW_PAD: f32 = 4.0;
const PENCIL_PAD: f32 = 4.0;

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
            let note = "Left empty, the row goes back to its folder's name. Nothing on disk is renamed.".to_string();
            rename_dialog(format!("Rename in {}", set.name), note, name, tokens, reading)
        }
        SetPrompt::RenameRepository { repository, name } => {
            let folder = crate::session::shown_path(repository);
            let note = format!("Only GitCthulhu shows this name. The folder stays {folder}, and nothing on disk is renamed. Left empty, it goes back to the folder's name.");
            rename_dialog(format!("Rename {}", core_domain::folder_name(repository)), note, name, tokens, reading)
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

fn rename_dialog<'a>(title: String, about: String, name: &str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let card = column![
        heading(title, tokens, reading),
        form_row("Name", name_field(name, tokens, reading), tokens, reading),
        note(about, tokens, reading),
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

// ---- The title row's chips ----

/// A chip as tall as a quiet button beside it, so the row does not grow and the branch row under it
/// does not move: one line of text and the button's own padding.
fn chip_height(reading: Reading) -> f32 {
    reading.size * 1.3 + 4.0
}

/// What a chip takes besides its name: the icon, its gap, the padding and the edge.
fn chip_fixed(reading: Reading) -> f32 {
    reading.size + ICON_GAP + CHIP_PAD_X * 2.0 + CHIP_EDGE * 2.0
}

/// `name` as a chip shows it when its whole width is `limit`: cut with an ellipsis if need be.
fn chip_name(name: &str, limit: f32, reading: Reading) -> String {
    crate::text_measure::ellipsize(name, reading.font, reading.size, limit - chip_fixed(reading))
}

/// A chip's width: the icon, its gap, the name cut to fit, the padding and the edge, never more
/// than [`MAX_CHIP`].
pub(crate) fn chip_width(name: &str, reading: Reading) -> f32 {
    let shown = chip_name(name, MAX_CHIP, reading);
    (chip_fixed(reading) + crate::text_measure::width(&shown, reading.font, reading.size)).min(MAX_CHIP)
}

/// Which chips are drawn, by index, in order. 0 ("All") and `picked` always are; the picked one takes
/// the place of the last that would fit. `widths` are whole chips; `room` is what the arrow and the
/// + leave.
pub(crate) fn fit_chips(widths: &[f32], picked: usize, room: f32, gap: f32) -> Vec<usize> {
    if widths.is_empty() {
        return Vec::new();
    }
    let picked = picked.min(widths.len() - 1);
    // What All and the picked one take, whatever else is shown.
    let mut used = widths[0];
    if picked != 0 {
        used += gap + widths[picked];
    }
    let mut shown = vec![0];
    for (index, width) in widths.iter().enumerate().skip(1) {
        if index == picked {
            shown.push(index);
        } else if used + gap + width <= room {
            used += gap + width;
            shown.push(index);
        } else {
            break;
        }
    }
    if picked != 0 && !shown.contains(&picked) {
        shown.push(picked);
    }
    shown
}

/// The chips, the arrow and the +, in the room the title row leaves them. The row is as high as a
/// chip and learns its width from `responsive`, so the wordmark and the buttons need no measuring.
pub(super) fn chips_row<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    // `responsive` fills the height it is given: the container holds it to a chip's.
    container(responsive(move |size: Size| chips_in(app, size.width, tokens, reading)))
        .width(Length::Fill)
        .height(Length::Fixed(chip_height(reading)))
        .into()
}

fn chips_in<'a>(app: &'a GitApp, width: f32, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let chips = &app.sidebar.chips;
    let height = chip_height(reading);
    let control = control_width(reading);
    let room = width - 2.0 * (control + CHIP_GAP);
    let widths: Vec<f32> = chips.iter().map(|chip| chip_width(&chip.name, reading)).collect();
    let picked = chips.iter().position(|chip| chip.picked).unwrap_or(0);
    let shown = fit_chips(&widths, picked, room, CHIP_GAP);

    // All and the picked one do not fit together: the picked one's name is cut further.
    let taken: f32 = shown.iter().map(|&index| widths[index]).sum::<f32>() + CHIP_GAP * (shown.len() as f32 - 1.0);
    let squeezed = (picked != 0 && taken > room).then(|| (widths[picked] - (taken - room)).max(chip_fixed(reading)));

    let mut line = row![].spacing(CHIP_GAP).align_y(Alignment::Center);
    for index in shown {
        let limit = if index == picked { squeezed.unwrap_or(MAX_CHIP) } else { MAX_CHIP };
        line = line.push(chip(app, &chips[index], limit, tokens, reading));
    }
    line = line
        .push(control_button(Icon::ChevronDown, Message::SetListToggled, !app.opening, "Workspaces", app, tokens, reading))
        .push(control_button(Icon::Add, Message::AskNewSet { filing: None }, !app.opening, "New workspace", app, tokens, reading));
    container(line).width(Length::Fill).height(Length::Fixed(height)).align_y(Alignment::Center).into()
}

/// The arrow's and the +'s width: a glyph and its padding.
fn control_width(reading: Reading) -> f32 {
    reading.size + 2.0 * CHIP_PAD_X
}

/// No tip while a menu, the arrow's list or a drag is open: it would be drawn over them.
fn tips_allowed(app: &GitApp) -> bool {
    !(app.pointer_is_carrying() || app.context_menu.is_some() || app.set_list.is_some())
}

fn chip_tip<'a>(
    app: &GitApp,
    content: Element<'a, Message>,
    tip: String,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    if tips_allowed(app) {
        hover_tip_whole(content, tip, tooltip::Position::Bottom, tokens, reading)
    } else {
        content
    }
}

/// The edge and fill of a chip or a control: the picked one has the raised fill and the accent edge,
/// as the open repository has in the sidebar.
fn chip_style(tokens: DesignTokens, status: button::Status, picked: bool, enabled: bool) -> button::Style {
    let hot = enabled && matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(Background::Color(if picked || hot { tokens.bg_raised } else { tokens.chip })),
        text_color: tokens.text_primary,
        border: Border {
            color: if picked { tokens.accent_primary } else { tokens.chip_border },
            width: CHIP_EDGE,
            radius: tokens.radius.capsule.into(),
        },
        shadow: Shadow::default(),
    }
}

/// The ink of a chip's icon and of its name. While a repository opens the chip is disabled, and
/// both are muted, as the arrow and the + are.
fn chip_inks(enabled: bool, colour: Option<core_domain::SetColour>, tokens: DesignTokens) -> (Color, Color) {
    if !enabled {
        return (tokens.text_muted, tokens.text_muted);
    }
    let icon = colour.map_or(tokens.text_secondary, |colour| tokens.set_colour(colour));
    (icon, tokens.text_primary)
}

fn chip<'a>(app: &GitApp, chip: &ChipRow, limit: f32, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let (ink, name_ink) = chip_inks(!app.opening, chip.colour, tokens);
    let shown = chip_name(&chip.name, limit, reading);
    let face = container(
        row![
            glyph(chip.icon, reading.size, ink, &reading),
            text(shown)
                .font(reading.font)
                .size(reading.size)
                .wrapping(Wrapping::None)
                .style(move |_| text::Style { color: Some(name_ink) }),
        ]
        .spacing(ICON_GAP)
        .align_y(Alignment::Center),
    )
    .height(Length::Fill)
    .align_y(Alignment::Center);
    let (picked, enabled) = (chip.picked, !app.opening);
    let control = button(face)
        .padding([0.0, CHIP_PAD_X])
        .height(Length::Fixed(chip_height(reading)))
        .on_press_maybe(enabled.then_some(Message::WorkingSetPicked(chip.id)))
        .style(move |_theme, status| chip_style(tokens, status, picked, enabled));
    let tip = format!("Switch to workspace: {}", chip.name);
    let drawn = chip_tip(app, control.into(), tip, tokens, reading);
    // All has no menu: it is not a workspace.
    match chip.id {
        Some(id) => mouse_area(drawn)
            .on_right_press(Message::OpenContextMenu { target: ContextTarget::Set { id } })
            .into(),
        None => drawn,
    }
}

/// The arrow and the +: a glyph on a chip.
fn control_button<'a>(
    icon: Icon,
    message: Message,
    enabled: bool,
    tip: &str,
    app: &GitApp,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let ink = if enabled { tokens.text_secondary } else { tokens.text_muted };
    let face = container(glyph(icon, reading.size, ink, &reading))
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill);
    let control = button(face)
        .padding(0)
        .width(Length::Fixed(control_width(reading)))
        .height(Length::Fixed(chip_height(reading)))
        .on_press_maybe(enabled.then_some(message))
        .style(move |_theme, status| chip_style(tokens, status, false, enabled));
    chip_tip(app, control.into(), tip.to_string(), tokens, reading)
}

// ---- The arrow's list ----

/// The row of one chip in the arrow's list: its icon, name and number of rows, and a pencil.
fn list_row<'a>(app: &GitApp, chip: &ChipRow, name_room: f32, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let ink = chip.colour.map_or(tokens.text_secondary, |colour| tokens.set_colour(colour));
    let small = crate::appearance::step_down(reading.size, 2.0, 10.0);
    let shown = crate::text_measure::ellipsize(&chip.name, reading.font, reading.size, name_room);
    let (picked, enabled) = (chip.picked, !app.opening);
    let main = button(
        row![
            glyph(chip.icon, reading.size, ink, &reading),
            one_line(
                text(shown).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(tokens.text_primary) }),
                reading.size,
                Length::Fill,
            ),
            text(chip.rows.to_string()).font(reading.font).size(small).style(move |_| text::Style { color: Some(tokens.text_muted) }),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([LIST_ROW_PAD, 8.0])
    .width(Length::Fill)
    .on_press_maybe(enabled.then_some(Message::WorkingSetPicked(chip.id)))
    .style(move |_theme, status| list_row_style(tokens, status, picked, enabled));
    // All has no pencil; its slot is kept so the counts line up.
    let end: Element<'a, Message> = match chip.id {
        Some(id) => button(glyph(Icon::Edit, reading.size, tokens.text_secondary, &reading))
            .padding(PENCIL_PAD)
            .on_press(Message::AskEditSet(id))
            .style(move |_theme, status| list_row_style(tokens, status, false, true))
            .into(),
        None => Space::new(Length::Fixed(pencil_width(reading)), Length::Shrink).into(),
    };
    row![main, end].spacing(2).align_y(Alignment::Center).into()
}

fn pencil_width(reading: Reading) -> f32 {
    reading.size + PENCIL_PAD * 2.0
}

fn list_row_style(tokens: DesignTokens, status: button::Status, picked: bool, enabled: bool) -> button::Style {
    let hot = enabled && matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(Background::Color(if picked || hot { tokens.bg_raised } else { Color::TRANSPARENT })),
        text_color: tokens.text_primary,
        border: Border {
            color: if picked { tokens.accent_primary } else { Color::TRANSPARENT },
            width: if picked { CHIP_EDGE } else { 0.0 },
            radius: tokens.radius.row.into(),
        },
        shadow: Shadow::default(),
    }
}

/// The list the arrow opens: All and every workspace, then "New workspace…", over a backdrop that
/// closes it. Placed at the pointer, inside the window.
pub(super) fn set_list_overlay<'a>(app: &'a GitApp, tokens: DesignTokens, reading: Reading) -> Option<Element<'a, Message>> {
    let (x, y) = app.set_list?;
    let small = crate::appearance::step_down(reading.size, 2.0, 10.0);
    // What a row leaves its name: the panel's and the row's padding, the icon, the gaps, the count
    // and the pencil.
    let beside = LIST_PAD * 2.0 + 16.0 + reading.size + 8.0 * 2.0 + 2.0 + pencil_width(reading) + 8.0;
    let mut list = column![].spacing(1);
    for chip in &app.sidebar.chips {
        let count = crate::text_measure::width(&chip.rows.to_string(), reading.font, small);
        list = list.push(list_row(app, chip, LIST_WIDTH - beside - count, tokens, reading));
    }
    let new = button(
        row![
            glyph(Icon::Add, reading.size, tokens.text_secondary, &reading),
            one_line(
                text("New workspace…").font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(tokens.text_primary) }),
                reading.size,
                Length::Fill,
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([LIST_ROW_PAD, 8.0])
    .width(Length::Fill)
    .on_press_maybe((!app.opening).then_some(Message::AskNewSet { filing: None }))
    .style(move |_theme, status| list_row_style(tokens, status, false, !app.opening));

    let panel = container(
        column![container(scrollable(list).height(Length::Shrink)).max_height(LIST_HEIGHT), new].spacing(4),
    )
    .padding(LIST_PAD)
    .width(Length::Fixed(LIST_WIDTH))
    .style(move |_theme: &Theme| popup_panel_style(tokens));

    let row_height = one_line_height(reading.size) + LIST_ROW_PAD * 2.0 + 1.0;
    let rows = app.sidebar.chips.len() as f32;
    let height = (rows * row_height).min(LIST_HEIGHT) + row_height + LIST_PAD * 2.0 + 4.0 + 2.0;
    let (left, top) = menu_origin((x, y), app.window_size(), Size::new(LIST_WIDTH, height));

    // A press anywhere else closes it; the panel takes its own presses.
    Some(
        mouse_area(
            container(opaque(panel))
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(Padding { top, right: 0.0, bottom: 0.0, left }),
        )
        .on_press(Message::SetListToggled)
        .on_right_press(Message::SetListToggled)
        .on_scroll(|_| Message::SetListToggled)
        .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chip_is_muted_while_a_repository_opens() {
        let tokens = DesignTokens::deep_focus();
        let (icon, name) = chip_inks(true, Some(core_domain::SetColour::Violet), tokens);
        assert_eq!((icon, name), (tokens.set_colour(core_domain::SetColour::Violet), tokens.text_primary));
        assert_eq!(chip_inks(true, None, tokens).0, tokens.text_secondary);
        for colour in [None, Some(core_domain::SetColour::Violet)] {
            assert_eq!(chip_inks(false, colour, tokens), (tokens.text_muted, tokens.text_muted), "greyed while opening");
        }
    }

    #[test]
    fn a_chips_tip_has_room_for_the_whole_name() {
        let reading = Reading { font: iced::Font::DEFAULT, mono: iced::Font::MONOSPACE, size: 18.0, mono_size: 18.0, dates: Default::default() };
        let size = crate::appearance::step_down(reading.size, 1.0, 10.0);
        let short = "Switch to workspace: CIM";
        let natural = crate::text_measure::width(short, reading.mono, size);
        assert!(super::super::history::whole_tip_width(short, reading) >= natural + 16.0, "a short tip fits on one line with its padding");
        // The longest a chip's tip gets: the prefix and a name of `MAX_SET_NAME` wide letters, at the
        // largest size. It must not wrap, so no part of the name can be cut.
        let widest = format!("Switch to workspace: {}", "W".repeat(core_domain::MAX_SET_NAME));
        let natural = crate::text_measure::width(&widest, reading.mono, size);
        assert!(super::super::history::whole_tip_width(&widest, reading) >= natural + 16.0, "{natural}");
        let absurd = "n".repeat(400);
        assert_eq!(super::super::history::whole_tip_width(&absurd, reading), super::super::history::WHOLE_TIP_MAX, "a longer one wraps");
    }

    #[test]
    fn the_chips_that_fit() {
        let widths = [50.0, 100.0, 100.0, 100.0];
        assert_eq!(fit_chips(&widths, 1, 400.0, 10.0), vec![0, 1, 2, 3], "all of them");
        assert_eq!(fit_chips(&widths, 1, 270.0, 10.0), vec![0, 1, 2]);
        assert_eq!(fit_chips(&widths, 3, 270.0, 10.0), vec![0, 1, 3], "the picked one takes the last one's place");
        assert_eq!(fit_chips(&widths, 2, 60.0, 10.0), vec![0, 2], "All and the picked one, though they do not fit");
        assert_eq!(fit_chips(&widths, 0, 60.0, 10.0), vec![0]);
    }

    #[test]
    fn a_long_name_never_pushes_the_buttons_out() {
        let reading = Reading { font: iced::Font::DEFAULT, mono: iced::Font::MONOSPACE, size: 14.0, mono_size: 14.0, dates: Default::default() };
        let long = "A workspace named at far too great a length".repeat(2);
        assert!(long.chars().count() >= 40);
        for size in [12.0, 14.0, 18.0] {
            let reading = Reading { size, ..reading };
            // Not `chip_width`, which is clamped: what the cut name itself takes must fit.
            let cut = chip_name(&long, MAX_CHIP, reading);
            let natural = chip_fixed(reading) + crate::text_measure::width(&cut, reading.font, size);
            assert!(natural <= MAX_CHIP, "{natural} at size {size}");
            assert!(cut.ends_with('…') && cut.chars().count() < long.chars().count(), "cut at size {size}");
            assert!(chip_width(&long, reading) <= MAX_CHIP);
        }
        assert!(chip_width("CIM", reading) < chip_width(&long, reading), "a short name takes less");
    }
}
