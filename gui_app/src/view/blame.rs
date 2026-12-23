//! A blamed file, drawn in the Diff pane in place of its diff: beside each block of lines, the
//! author, day and commit that last changed them.

use crate::app::{GitApp, Message};
use crate::blame::{blame_target, BlameMessage, BlameView, BlamedFile, BLAME_SCROLL_ID};
use crate::context_menu::ContextTarget;
use crate::dates::{calendar, full_date};
use crate::diff_view::ROW_HEIGHT;
use crate::icons::Icon;
use crate::selection::short_hash;
use crate::theme::DesignTokens;
use core_domain::BlameCommit;
use iced::widget::scrollable::{self, Direction, Scrollbar};
use iced::widget::text::Wrapping;
use iced::widget::tooltip::Position;
use iced::widget::{button, canvas, column, container, mouse_area, row, text, Space};
use iced::{Alignment, Background, Border, Color, Element, Font, Length, Shadow, Size, Theme};

use super::chrome::{command_button, labelled_button, Reading};
use super::history::{hover_tip, hover_tip_at, OVERSCAN_PX};
use super::history_scrollbar::{HistoryScrollbar, ScrolledTo, BAR_WIDTH};

const BLAME_LABEL: &str = "Blame";
const BLAME_TIP: &str = "Who last changed each line, and when";
const DIFF_TIP: &str = "Back to the diff (Esc)";
const BACK_LABEL: &str = "Back";
const NOT_COMMITTED: &str = "Not committed";
const AUTHOR_WIDTH: f32 = 120.0;
const GUTTER_GAP: f32 = 8.0;
/// Room after the end of the longest line.
const END_ROOM: f32 = 24.0;
/// As wide as a day gets.
const WIDEST_DAY: &str = "00 Mmm 0000";
/// As wide as a short id gets.
const WIDEST_ID: &str = "0000000";

/// The switch above the diff. Where a file cannot be blamed, its tip says why.
pub(super) fn blame_switch<'a>(app: &GitApp, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let session = app.session();
    let on = session.blame.is_some();
    let target = blame_target(session);
    let tip = match (on, target.as_ref()) {
        (true, _) => DIFF_TIP,
        (false, Ok(_)) => BLAME_TIP,
        (false, Err(why)) => why,
    };
    let enabled = on || target.is_ok();
    let switch = labelled_button(
        Icon::Account,
        BLAME_LABEL.to_string(),
        Message::Blame(BlameMessage::Toggle),
        enabled,
        on,
        tokens,
        reading,
    );
    hover_tip(switch, tip.to_string(), tokens, reading)
}

/// What the pane's title says while blame is on: the file, and which version of it.
pub(super) fn blame_title(view: &BlameView) -> String {
    let name = view.source.path.rsplit('/').next().unwrap_or(&view.source.path);
    match &view.source.at {
        Some(at) => format!("{BLAME_LABEL} · {name} as of {}", short_hash(at)),
        None => format!("{BLAME_LABEL} · {name}"),
    }
}

/// Back in time and what is being read, for the pane's head.
pub(super) fn blame_controls<'a>(view: &BlameView, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let mut controls = row![].spacing(GUTTER_GAP).align_y(Alignment::Center);
    let note = match view.sought() {
        Some(id) => Some(format!("Loading history back to {}…", short_hash(id))),
        None if view.reading => Some("Reading…".to_string()),
        None => None,
    };
    if let Some(note) = note {
        controls = controls.push(ink(note, reading.font, reading.size, tokens.text_muted));
    }
    if view.can_go_back() {
        controls = controls.push(command_button(BACK_LABEL, Message::Blame(BlameMessage::Back), true, tokens, reading));
    }
    controls.into()
}

pub(super) fn blame_pane<'a>(
    app: &'a GitApp,
    view: &'a BlameView,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let reading = reading.for_code(&app.settings);
    if let Some(error) = &view.error {
        return note(error.clone(), tokens, reading);
    }
    let Some(file) = view.file.as_deref() else {
        return note("Reading who changed each line…".to_string(), tokens, reading);
    };
    if file.blame.lines.is_empty() {
        return note("The file is empty.".to_string(), tokens, reading);
    }
    // A tip would cover the menu opened from under it.
    let tips = app.context_menu.is_none();
    iced::widget::responsive(move |size| lines(view, file, tips, size, tokens, reading)).into()
}

fn note<'a>(value: String, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    container(text(value).font(reading.font).size(reading.size).style(move |_| text::Style {
        color: Some(tokens.text_muted),
    }))
    .padding([4, 8])
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// The widths of what stands left of the code.
#[derive(Clone, Copy)]
struct Gutter {
    day: f32,
    id: f32,
    number: f32,
}

impl Gutter {
    fn of(file: &BlamedFile, reading: Reading) -> Self {
        let room = |sample: &str, font, size| crate::text_measure::room_for(sample, font, size);
        Self {
            day: room(WIDEST_DAY, reading.font, small(reading.size)),
            id: room(WIDEST_ID, reading.mono, small(reading.mono_size)),
            number: room(&file.blame.lines.len().to_string(), reading.mono, small(reading.mono_size)),
        }
    }

    /// The part that is about the commit.
    fn commit(self) -> f32 {
        AUTHOR_WIDTH + self.day + self.id + GUTTER_GAP * 4.0
    }

    fn all(self) -> f32 {
        self.commit() + self.number + GUTTER_GAP * 2.0
    }
}

fn small(size: f32) -> f32 {
    crate::appearance::step_down(size, 1.0, 11.0)
}

fn lines<'a>(
    view: &'a BlameView,
    file: &'a BlamedFile,
    tips: bool,
    size: Size,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let gutter = Gutter::of(file, reading);
    let longest = crate::text_measure::room_for(&file.blame.lines[file.longest].text, reading.mono, reading.mono_size);
    let content = (gutter.all() + longest + END_ROOM).max(size.width - BAR_WIDTH);
    let (first, last) = view.window(OVERSCAN_PX, size.height);
    let count = file.blame.lines.len();
    let mut rows = column![Space::with_height(Length::Fixed(first as f32 * ROW_HEIGHT))].width(Length::Fixed(content));
    for at in first..last {
        let named = view.names_block(at, size.height);
        rows = rows.push(line(file, at, named, tips, gutter, tokens, reading));
    }
    rows = rows.push(Space::with_height(Length::Fixed((count - last) as f32 * ROW_HEIGHT)));
    // Its own upright bar, as a long file's built-in one is too small to grab. None along the
    // bottom: Shift with the wheel, or a touchpad, moves long lines sideways.
    let unseen = || Scrollbar::new().width(0).scroller_width(0);
    let list = scrollable::Scrollable::with_direction(
        rows,
        Direction::Both { vertical: unseen(), horizontal: unseen() },
    )
    .id(scrollable::Id::new(BLAME_SCROLL_ID))
    .width(Length::Fill)
    .height(Length::Fill)
    .on_scroll(|viewport| {
        Message::Blame(BlameMessage::Scrolled {
            x: viewport.absolute_offset().x,
            offset: viewport.absolute_offset().y,
        })
    });
    let on_scroll =
        |to: ScrolledTo| Message::Blame(BlameMessage::ScrollTo(to.offset));
    let bar = canvas(HistoryScrollbar { content: view.content(), scroll: view.offset, tokens, on_scroll })
        .width(Length::Fixed(BAR_WIDTH))
        .height(Length::Fill);
    row![list, bar].width(Length::Fill).height(Length::Fill).into()
}

fn line<'a>(
    file: &'a BlamedFile,
    at: usize,
    named: bool,
    tips: bool,
    gutter: Gutter,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let blamed = &file.blame.lines[at];
    let number = container(ink((at + 1).to_string(), reading.mono, small(reading.mono_size), tokens.text_muted))
        .width(Length::Fixed(gutter.number + GUTTER_GAP * 2.0))
        .align_x(Alignment::End)
        .padding([0.0, GUTTER_GAP]);
    row![
        who(file, at, named, tips, gutter, tokens, reading),
        number,
        ink(blamed.text.as_str(), reading.mono, reading.mono_size, tokens.text_primary),
    ]
    .height(Length::Fixed(ROW_HEIGHT))
    .align_y(Alignment::Center)
    .into()
}

/// Who wrote the line at `at`: said where it is `named`, to be pressed on every line of a block.
fn who<'a>(
    file: &'a BlamedFile,
    at: usize,
    named: bool,
    tips: bool,
    gutter: Gutter,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    // Every other block is darker, so that where one ends is seen.
    let shade = if file.blocks[at].is_multiple_of(2) { tokens.bg_raised } else { tokens.bg_sidebar };
    let place = file.blame.lines[at].commit;
    let Some((place, commit)) = place.and_then(|place| Some((place, file.blame.commits.get(place)?))) else {
        let label = if named { NOT_COMMITTED } else { "" };
        return cell(ink(label, reading.font, small(reading.size), tokens.accent_primary), gutter.commit())
            .style(move |_theme: &Theme| container::Style {
                background: Some(Background::Color(shade)),
                ..container::Style::default()
            })
            .into();
    };
    let label: Element<'a, Message> = if named { facts(commit, gutter, tokens, reading) } else { Space::new(0, 0).into() };
    let pressed = button(cell(label, gutter.commit()))
        .padding(0)
        .on_press(Message::Blame(BlameMessage::Pick(place)))
        .style(move |_theme, status| {
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(Background::Color(if hot { tokens.border } else { shade })),
                text_color: tokens.text_secondary,
                border: Border::default(),
                shadow: Shadow::default(),
            }
        });
    let sensed = mouse_area(pressed)
        .on_right_press(Message::OpenContextMenu { target: ContextTarget::Blamed(commit.clone()) });
    if !tips {
        return sensed.into();
    }
    let tip =
        format!("{}\n{}, {}\n{}", commit.subject, commit.author, full_date(commit.timestamp), short_hash(&commit.id));
    hover_tip_at(sensed.into(), tip, Position::Right, tokens, reading)
}

fn cell<'a>(content: Element<'a, Message>, width: f32) -> iced::widget::Container<'a, Message> {
    container(content)
        .width(Length::Fixed(width))
        .height(Length::Fixed(ROW_HEIGHT))
        .align_y(Alignment::Center)
        .padding([0.0, GUTTER_GAP])
        .clip(true)
}

fn facts<'a>(commit: &BlameCommit, gutter: Gutter, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let size = small(reading.size);
    let author = crate::text_measure::ellipsize(&commit.author, reading.font, size, AUTHOR_WIDTH);
    row![
        container(ink(author, reading.font, size, tokens.text_secondary)).width(Length::Fixed(AUTHOR_WIDTH)),
        container(ink(calendar(commit.timestamp), reading.font, size, tokens.text_muted)).width(Length::Fixed(gutter.day)),
        container(ink(short_hash(&commit.id).to_string(), reading.mono, small(reading.mono_size), tokens.text_muted)).width(Length::Fixed(gutter.id)),
    ]
    .spacing(GUTTER_GAP)
    .into()
}

fn ink<'a>(value: impl text::IntoFragment<'a>, font: Font, size: f32, color: Color) -> Element<'a, Message> {
    text(value).font(font).size(size).wrapping(Wrapping::None).style(move |_| text::Style { color: Some(color) }).into()
}
