//! The Initialise window: the folder that would become a repository and the name it would have,
//! with what git would do there, before anything is created.

use iced::widget::text::Wrapping;
use iced::widget::{column, container, row, text, text_input, Space};
use iced::{Alignment, Background, Border, Element, Length, Theme};

use super::chrome::{accent_button, command_button, field_style, Reading};
use crate::app::Message;
use crate::init_dialog::{FolderCheck, InitDialog, INIT_FOLDER_ID};
use crate::theme::DesignTokens;

const WIDTH: f32 = 600.0;
const SCRIM_ALPHA: f32 = 0.72;

/// What the folder holds, and that none of it is touched.
fn holds(entries: usize) -> String {
    match entries {
        0 => "The folder is empty. Git adds a hidden .git folder to it, and nothing else.".to_string(),
        1 => "Holds 1 item. It is not changed, added or committed: git only adds a hidden .git folder beside it.".to_string(),
        count => format!("Holds {count} items. None is changed, added or committed: git only adds a hidden .git folder beside them."),
    }
}

pub(super) fn init_dialog<'a>(dialog: &'a InitDialog, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let small = crate::appearance::step_down(reading.size, 1.0, 11.0);
    let label = |value: &'static str| {
        text(value).font(reading.font).size(small).style(move |_| text::Style { color: Some(tokens.text_secondary) })
    };
    let quiet = move |value: String, colour| {
        text(value).font(reading.font).size(small).wrapping(Wrapping::WordOrGlyph).style(move |_| text::Style { color: Some(colour) })
    };
    let running = dialog.running;

    let mut card = column![text("Initialise a repository")
        .font(reading.font)
        .size(reading.size + 3.0)
        .style(move |_| text::Style { color: Some(tokens.text_primary) })]
    .spacing(10);

    card = card.push(label("Folder: one that exists already. It becomes the repository, where it is"));
    let folder = text_input(r"D:\Repos\my-project", &dialog.folder)
        .id(text_input::Id::new(INIT_FOLDER_ID))
        .font(reading.mono)
        .size(reading.size)
        .padding([5, 8])
        .style(field_style(tokens));
    let folder = if running { folder } else { folder.on_input(Message::InitFolderChanged).on_submit(Message::StartInit) };
    card = card.push(
        row![folder.width(Length::Fill), command_button("Browse…", Message::InitBrowse, !running, tokens, reading)]
            .spacing(8)
            .align_y(Alignment::Center),
    );

    match &dialog.check {
        FolderCheck::Blank => card = card.push(quiet("Choose the folder to turn into a repository.".to_string(), tokens.text_muted)),
        FolderCheck::Missing => {
            card = card.push(quiet("No such folder. Nothing is made here: choose a folder that exists.".to_string(), tokens.removed));
        }
        FolderCheck::NotAFolder => card = card.push(quiet("That is a file, not a folder.".to_string(), tokens.removed)),
        FolderCheck::AlreadyRepository => {
            card = card.push(name_line(dialog.name(), tokens, reading));
            card = card.push(quiet(
                "This folder is a repository already, so there is nothing to initialise. It can be opened as it is.".to_string(),
                tokens.text_primary,
            ));
        }
        FolderCheck::Ready { entries, inside } => {
            card = card.push(label("Repository name: the folder's own"));
            card = card.push(name_line(dialog.name(), tokens, reading));
            card = card.push(quiet(holds(*entries), tokens.text_secondary));
            if let Some(outer) = inside {
                card = card.push(quiet(
                    format!(
                        "This folder is inside the repository {}. Initialising makes a second repository within it, and that one stops seeing the files in here.",
                        crate::session::shown_path(outer)
                    ),
                    tokens.accent_primary,
                ));
            }
            card = card.push(quiet("To undo it afterwards, delete that .git folder.".to_string(), tokens.text_muted));
        }
    }

    if running {
        card = card.push(quiet(format!("Initialising {}…", dialog.name()), tokens.text_primary));
    } else if let Some(error) = &dialog.error {
        card = card.push(quiet(error.clone(), tokens.removed));
    }

    let confirm = if dialog.check == FolderCheck::AlreadyRepository {
        accent_button("Open it", Message::InitOpenInstead, dialog.can_open(), tokens, reading)
    } else {
        accent_button("Initialise", Message::StartInit, dialog.can_start(), tokens, reading)
    };
    card = card.push(
        row![Space::with_width(Length::Fill), command_button("Close", Message::CancelInit, !running, tokens, reading), confirm]
            .spacing(8)
            .align_y(Alignment::Center),
    );

    container(
        container(card.padding(tokens.space.dialog_inset).width(Length::Fixed(WIDTH))).style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_sidebar)),
            text_color: Some(tokens.text_primary),
            border: Border { color: tokens.border, width: 1.0, radius: tokens.radius.dialog.into() },
            shadow: tokens.shadow.popup,
        }),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .center_x(Length::Fill)
    .center_y(Length::Fill)
    .style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(iced::Color { a: SCRIM_ALPHA, ..tokens.bg_app })),
        ..container::Style::default()
    })
    .into()
}

/// The name the repository will go by, large enough to be read before Initialise is pressed.
fn name_line<'a>(name: &'a str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    text(name)
        .font(reading.font)
        .size(reading.size + 6.0)
        .wrapping(Wrapping::WordOrGlyph)
        .style(move |_| text::Style { color: Some(tokens.text_primary) })
        .into()
}

#[cfg(test)]
mod tests {
    use super::holds;

    #[test]
    fn what_the_folder_holds_is_counted_and_said_to_be_left_alone() {
        assert!(holds(0).starts_with("The folder is empty."));
        assert!(holds(1).starts_with("Holds 1 item. It is not changed"));
        assert!(holds(14).starts_with("Holds 14 items. None is changed"));
    }
}
