//! Text the mouse can select and Ctrl+C can copy, and a guard for the clicks around it.
//!
//! iced 0.13 has no selectable text: its `text` is paint. [`Selectable`] draws a piece of text
//! exactly as `text` does and keeps a selection in the widget tree's own state, as a text input
//! keeps its cursor. Nothing is sent to the application while the pointer moves (ADR 0007);
//! the only message it ever sends is the one that opens the Copy menu.
//!
//! A selection lives in one piece of text. Every piece hears every press, so a press anywhere
//! else drops it: the window never shows two.
//!
//! Text is often inside something clickable (a parent commit's row, a changed file). The text
//! never takes the press, so a click still works. What makes a drag not a click is [`Steady`],
//! wrapped around the clickable thing: when the button comes up more than
//! [`crate::text_select::DRAG_START`] from where it went down, the content hears the release
//! with no pointer, so a button lets go without firing.
//!
//! Which characters a press or a drag covers is plain data in [`crate::text_select`]. This file
//! only asks the laid-out paragraph where things are.

use crate::text_select::{self, Grain, Held, Span};
use iced::advanced::graphics::text::cosmic_text::Cursor;
use iced::advanced::graphics::text::Paragraph;
use iced::advanced::text::{LineHeight, Shaping, Wrapping};
use iced::advanced::widget::{text, tree, Operation, Tree};
use iced::advanced::{clipboard, layout, mouse::click, overlay, renderer, Clipboard, Layout, Shell, Widget};
use iced::advanced::Renderer as _;
use iced::{alignment, event, keyboard, mouse, Background, Color, Element, Event, Font, Length, Point, Rectangle, Size, Vector};
use std::hash::{Hash, Hasher};

/// How the text is shaped. Not `Basic`, which the rest of the window uses: with it cosmic-text
/// 0.12 numbers each glyph from the start of its word, not of its line, so a point could not be
/// turned into a place in the text (`basic_shaping_cannot_place_a_point` holds this).
const SHAPING: Shaping = Shaping::Advanced;

/// A piece of text that can be selected with the mouse.
pub(super) struct Selectable<'a, Message> {
    content: String,
    font: Font,
    size: f32,
    colour: Color,
    wash: Color,
    wrapping: Wrapping,
    linked: bool,
    on_menu: Option<Box<dyn Fn(String) -> Message + 'a>>,
}

/// `content` drawn as `text` draws it, in `colour`, with what is selected on `wash`.
pub(super) fn selectable<'a, Message>(content: impl Into<String>, font: Font, size: f32, colour: Color, wash: Color) -> Selectable<'a, Message> {
    Selectable { content: content.into(), font, size, colour, wash, wrapping: Wrapping::None, linked: false, on_menu: None }
}

impl<'a, Message> Selectable<'a, Message> {
    /// How a line too long for its place is treated. One line, unless told otherwise.
    pub(super) fn wrapping(mut self, wrapping: Wrapping) -> Self {
        self.wrapping = wrapping;
        self
    }

    /// The text is inside something clickable: the pointer stays as that thing has it, a hand,
    /// where text by itself shows an I-beam.
    pub(super) fn linked(mut self) -> Self {
        self.linked = true;
        self
    }

    /// What a right press on the selection sends, given the selected text: the Copy menu.
    pub(super) fn on_menu(mut self, on_menu: impl Fn(String) -> Message + 'a) -> Self {
        self.on_menu = Some(Box::new(on_menu));
        self
    }

    fn key(&self) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.content.hash(&mut hasher);
        hasher.finish()
    }
}

struct State {
    paragraph: text::State<Paragraph>,
    /// Where each of the paragraph's lines begins in the content.
    starts: Vec<usize>,
    /// The content the selection was made in. Other text in this place starts afresh.
    key: u64,
    held: Held,
    last_click: Option<click::Click>,
}

/// Where each line of `content` begins, as `paragraph` split it.
fn starts_of(paragraph: &Paragraph, content: &str) -> Vec<usize> {
    text_select::line_starts(content, paragraph.buffer().lines.iter().map(|line| line.text().len()))
}

/// The offset into the content of the character edge nearest `point`, which is measured from
/// the paragraph's top left. A point outside the text gives the nearest end of the nearest line.
fn offset_at(paragraph: &Paragraph, starts: &[usize], point: Point) -> usize {
    paragraph.buffer().hit(point.x, point.y).map_or(0, |cursor| text_select::offset_of(starts, cursor.line, cursor.index))
}

/// The boxes to fill behind the selected characters, one for each line on screen they are on,
/// measured from the paragraph's top left.
fn washes(paragraph: &Paragraph, starts: &[usize], span: Span) -> Vec<Rectangle> {
    let range = span.range();
    let (first, last) = (text_select::place(starts, range.start), text_select::place(starts, range.end));
    let (from, to) = (Cursor::new(first.0, first.1), Cursor::new(last.0, last.1));
    paragraph
        .buffer()
        .layout_runs()
        .filter_map(|run| {
            let (x, width) = run.highlight(from, to)?;
            (width > 0.0).then_some(Rectangle { x, y: run.line_top, width, height: run.line_height })
        })
        .collect()
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Selectable<'_, Message> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            paragraph: text::State::<Paragraph>::default(),
            starts: Vec::new(),
            key: self.key(),
            held: Held::default(),
            last_click: None,
        })
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        let key = self.key();
        if state.key != key {
            // Another commit's text is in this place now: the old selection points nowhere.
            state.key = key;
            state.held.clear();
            state.last_click = None;
        }
    }

    fn layout(&self, tree: &mut Tree, renderer: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        let state = tree.state.downcast_mut::<State>();
        let node = text::layout(
            &mut state.paragraph,
            renderer,
            limits,
            Length::Shrink,
            Length::Shrink,
            &self.content,
            LineHeight::default(),
            Some(self.size.into()),
            Some(self.font),
            alignment::Horizontal::Left,
            alignment::Vertical::Top,
            SHAPING,
            self.wrapping,
        );
        state.starts = starts_of(state.paragraph.0.raw(), &self.content);
        node
    }

    fn operate(&self, _tree: &mut Tree, _layout: Layout<'_>, _renderer: &iced::Renderer, _operation: &mut dyn Operation) {}

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) -> event::Status {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let State { paragraph, starts, held, last_click, .. } = state;
        let paragraph = paragraph.0.raw();
        let offset_under = |at: Point| offset_at(paragraph, starts, Point::new(at.x - bounds.x, at.y - bounds.y));
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                match cursor.position_over(bounds) {
                    Some(at) => {
                        let click = click::Click::new(at, mouse::Button::Left, *last_click);
                        let grain = match click.kind() {
                            click::Kind::Single => Grain::Char,
                            click::Kind::Double => Grain::Word,
                            click::Kind::Triple => Grain::All,
                        };
                        held.press(&self.content, at, offset_under(at), grain);
                        *last_click = Some(click);
                    }
                    None => {
                        held.clear();
                        *last_click = None;
                    }
                }
                // Never taken: whatever holds the text may be a button.
                event::Status::Ignored
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some(at) = cursor.position() {
                    held.drag(&self.content, at, || offset_under(at));
                }
                event::Status::Ignored
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                held.release();
                event::Status::Ignored
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                match (cursor.is_over(bounds), held.copied(&self.content), &self.on_menu) {
                    (true, Some(copied), Some(on_menu)) => {
                        shell.publish(on_menu(copied.to_string()));
                        event::Status::Captured
                    }
                    _ => event::Status::Ignored,
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => match key {
                keyboard::Key::Character(c) if modifiers.command() && c.as_str().eq_ignore_ascii_case("c") => match held.copied(&self.content) {
                    Some(copied) => {
                        clipboard.write(clipboard::Kind::Standard, copied.to_string());
                        event::Status::Captured
                    }
                    None => event::Status::Ignored,
                },
                keyboard::Key::Named(keyboard::key::Named::Escape) => {
                    held.clear();
                    event::Status::Ignored
                }
                _ => event::Status::Ignored,
            },
            _ => event::Status::Ignored,
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if !self.linked && cursor.is_over(layout.bounds()) {
            mouse::Interaction::Text
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let paragraph = state.paragraph.0.raw();
        let bounds = layout.bounds();
        if let Some(span) = state.held.span() {
            // Quads are drawn under the text of the same layer.
            for wash in washes(paragraph, &state.starts, span) {
                renderer.fill_quad(
                    renderer::Quad { bounds: wash + Vector::new(bounds.x, bounds.y), ..renderer::Quad::default() },
                    Background::Color(self.wash),
                );
            }
        }
        text::draw(renderer, style, layout, paragraph, text::Style { color: Some(self.colour) }, viewport);
    }
}

impl<'a, Message: 'a> From<Selectable<'a, Message>> for Element<'a, Message> {
    fn from(selectable: Selectable<'a, Message>) -> Self {
        Element::new(selectable)
    }
}

/// Something clickable whose click is given up when the pointer moved while the button was down.
pub(super) struct Steady<'a, Message, Theme = iced::Theme, Renderer = iced::Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
}

/// Wrap `content`, a button or a row of them, so that a drag across it is not a click on it.
pub(super) fn steady<'a, Message, Theme, Renderer>(content: impl Into<Element<'a, Message, Theme, Renderer>>) -> Steady<'a, Message, Theme, Renderer> {
    Steady { content: content.into() }
}

/// Where the left button went down, while it is down.
#[derive(Default)]
struct Pressed(Option<Point>);

impl<Message, Theme, Renderer: renderer::Renderer> Widget<Message, Theme, Renderer> for Steady<'_, Message, Theme, Renderer> {
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Pressed>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Pressed::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn layout(&self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget().layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(&self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.content.as_widget().operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) -> event::Status {
        let pressed = tree.state.downcast_mut::<Pressed>();
        let seen = match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                pressed.0 = cursor.position();
                cursor
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => match (pressed.0.take(), cursor.position()) {
                // With no pointer a pressed button lets go and takes nothing as a click.
                (Some(from), Some(to)) if text_select::is_drag(from, to) => mouse::Cursor::Unavailable,
                _ => cursor,
            },
            _ => cursor,
        };
        self.content.as_widget_mut().on_event(&mut tree.children[0], event, layout, seen, renderer, clipboard, shell, viewport)
    }

    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &Renderer) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout, renderer, translation)
    }
}

impl<'a, Message, Theme, Renderer> From<Steady<'a, Message, Theme, Renderer>> for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: renderer::Renderer + 'a,
{
    fn from(steady: Steady<'a, Message, Theme, Renderer>) -> Self {
        Element::new(steady)
    }
}

#[cfg(test)]
mod paragraph_tests {
    use super::*;
    use iced::advanced::text::{Paragraph as _, Text};

    const SIZE: f32 = 13.0;

    fn laid_out(content: &str, width: f32, wrapping: Wrapping) -> Paragraph {
        Paragraph::with_text(Text {
            content,
            bounds: Size::new(width, f32::INFINITY),
            size: SIZE.into(),
            line_height: LineHeight::default(),
            font: Font::MONOSPACE,
            horizontal_alignment: alignment::Horizontal::Left,
            vertical_alignment: alignment::Vertical::Top,
            shaping: SHAPING,
            wrapping,
        })
    }

    fn one_line(content: &str) -> Paragraph {
        laid_out(content, f32::INFINITY, Wrapping::None)
    }

    #[test]
    fn a_point_finds_the_character_under_it_and_the_ends_of_the_line() {
        let content = "17cb0bd kimdelmote";
        let paragraph = one_line(content);
        let starts = starts_of(&paragraph, content);
        let width = paragraph.min_bounds().width;
        let each = width / content.len() as f32;
        assert_eq!(offset_at(&paragraph, &starts, Point::new(0.0, 5.0)), 0);
        assert_eq!(offset_at(&paragraph, &starts, Point::new(-40.0, 5.0)), 0);
        // A little into the eighth character is before it; most of the way through is after.
        assert_eq!(offset_at(&paragraph, &starts, Point::new(each * 7.2, 5.0)), 7);
        assert_eq!(offset_at(&paragraph, &starts, Point::new(each * 7.8, 5.0)), 8);
        assert_eq!(offset_at(&paragraph, &starts, Point::new(width + 200.0, 5.0)), content.len());
        // Above and below the text are its first and last lines.
        assert_eq!(offset_at(&paragraph, &starts, Point::new(0.0, -30.0)), 0);
        assert_eq!(offset_at(&paragraph, &starts, Point::new(width + 200.0, 300.0)), content.len());
    }

    #[test]
    fn basic_shaping_cannot_place_a_point() {
        let content = "17cb0bd kimdelmote";
        let basic = Paragraph::with_text(Text {
            content,
            bounds: Size::INFINITY,
            size: SIZE.into(),
            line_height: LineHeight::default(),
            font: Font::MONOSPACE,
            horizontal_alignment: alignment::Horizontal::Left,
            vertical_alignment: alignment::Vertical::Top,
            shaping: Shaping::Basic,
            wrapping: Wrapping::None,
        });
        let run = basic.buffer().layout_runs().next().expect("a line");
        // The second word's first letter claims to be the text's first. When this fails, a newer
        // cosmic-text has put it right and `SHAPING` may follow the rest of the window.
        assert_eq!(run.glyphs[8].start, 0);
        let advanced = one_line(content);
        let run = advanced.buffer().layout_runs().next().expect("a line");
        assert_eq!(run.glyphs[8].start, 8);
        // The two take the same room, so selectable text sits where plain text did.
        assert!((basic.min_bounds().width - advanced.min_bounds().width).abs() < 0.01);
        assert!((basic.min_bounds().height - advanced.min_bounds().height).abs() < 0.01);
    }

    #[test]
    fn a_point_on_a_later_line_counts_the_line_ends_before_it() {
        let content = "Merge branch\r\n\r\ninto migrations";
        let paragraph = one_line(content);
        let starts = starts_of(&paragraph, content);
        assert_eq!(starts, vec![0, 14, 16]);
        let line = paragraph.min_bounds().height / 3.0;
        assert_eq!(offset_at(&paragraph, &starts, Point::new(0.0, line * 2.5)), 16);
        assert_eq!(offset_at(&paragraph, &starts, Point::new(9000.0, line * 2.5)), content.len());
        assert_eq!(offset_at(&paragraph, &starts, Point::new(9000.0, line * 0.5)), 12);
    }

    #[test]
    fn the_wash_covers_the_selected_characters_only() {
        let content = "17cb0bd kimdelmote";
        let paragraph = one_line(content);
        let starts = starts_of(&paragraph, content);
        let bounds = paragraph.min_bounds();
        let each = bounds.width / content.len() as f32;
        let boxes = washes(&paragraph, &starts, Span { anchor: 7, caret: 0 });
        assert_eq!(boxes.len(), 1);
        assert!(boxes[0].x.abs() < 0.5, "{boxes:?}");
        assert!((boxes[0].width - each * 7.0).abs() < 1.0, "{boxes:?} against {each}");
        assert!((boxes[0].height - bounds.height).abs() < 0.5, "{boxes:?}");
        assert!(washes(&paragraph, &starts, Span { anchor: 3, caret: 3 }).is_empty());
    }

    #[test]
    fn a_selection_over_wrapped_and_broken_lines_has_a_box_for_each_line_on_screen() {
        let content = "one two three four five six\nseven";
        // Narrow enough to wrap the first line more than once.
        let paragraph = laid_out(content, 80.0, Wrapping::WordOrGlyph);
        let starts = starts_of(&paragraph, content);
        let runs = paragraph.buffer().layout_runs().count();
        assert!(runs >= 4, "the first line should wrap: {runs} lines on screen");
        let boxes = washes(&paragraph, &starts, text_select::all(content));
        assert_eq!(boxes.len(), runs);
        assert!(boxes.windows(2).all(|pair| pair[0].y < pair[1].y), "{boxes:?}");
        assert!(boxes.iter().all(|wash| wash.x + wash.width <= 80.5), "{boxes:?}");
        // The start of a wrapped line is found by where it is drawn, not by its place in the text.
        let third = boxes[2];
        let hit = offset_at(&paragraph, &starts, Point::new(0.0, third.y + third.height / 2.0));
        assert!(hit > 0 && hit < 27 && content.is_char_boundary(hit), "{hit}");
        assert!(content[..hit].ends_with(' '), "a wrapped line starts after a space: {:?}", &content[..hit]);
    }
}

// iced's null renderer, `()`, is only built with debug assertions.
#[cfg(all(test, debug_assertions))]
mod steady_tests {
    use super::*;
    use iced::widget::{button, Space};
    use iced::Theme;

    #[derive(Debug, Clone, PartialEq)]
    struct Clicked;

    const ROOM: Size = Size::new(300.0, 200.0);
    const ON: Point = Point::new(20.0, 10.0);

    /// Send `events`, each with the pointer where it says, to a steady button; what it said.
    fn run(events: &[(Event, Option<Point>)]) -> Vec<Clicked> {
        let mut element: Element<'_, Clicked, Theme, ()> = steady(button(Space::new(100.0, 30.0)).on_press(Clicked)).into();
        let mut tree = Tree::new(&element);
        let node = element.as_widget().layout(&mut tree, &(), &layout::Limits::new(Size::ZERO, ROOM));
        let mut said = Vec::new();
        for (event, at) in events {
            let mut shell = Shell::new(&mut said);
            let cursor = at.map_or(mouse::Cursor::Unavailable, mouse::Cursor::Available);
            element.as_widget_mut().on_event(
                &mut tree,
                event.clone(),
                Layout::new(&node),
                cursor,
                &(),
                &mut clipboard::Null,
                &mut shell,
                &Rectangle::with_size(ROOM),
            );
        }
        said
    }

    const DOWN: Event = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    const UP: Event = Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));

    fn moved(to: Point) -> (Event, Option<Point>) {
        (Event::Mouse(mouse::Event::CursorMoved { position: to }), Some(to))
    }

    #[test]
    fn a_press_and_release_in_place_is_a_click() {
        assert_eq!(run(&[(DOWN, Some(ON)), (UP, Some(ON))]), vec![Clicked]);
        let near = Point::new(ON.x + 3.0, ON.y);
        assert_eq!(run(&[(DOWN, Some(ON)), moved(near), (UP, Some(near))]), vec![Clicked]);
    }

    #[test]
    fn a_drag_across_the_button_is_not_a_click() {
        let along = Point::new(ON.x + 40.0, ON.y);
        assert_eq!(run(&[(DOWN, Some(ON)), moved(along), (UP, Some(along))]), vec![]);
    }

    #[test]
    fn after_a_drag_the_button_has_let_go() {
        let along = Point::new(ON.x + 40.0, ON.y);
        let off = Point::new(250.0, 150.0);
        // A release over it that began elsewhere must not finish the abandoned press.
        assert_eq!(run(&[(DOWN, Some(ON)), moved(along), (UP, Some(along)), (DOWN, Some(off)), (UP, Some(ON))]), vec![]);
        // And the next real click works.
        assert_eq!(run(&[(DOWN, Some(ON)), moved(along), (UP, Some(along)), (DOWN, Some(ON)), (UP, Some(ON))]), vec![Clicked]);
    }

    #[test]
    fn a_drag_that_ends_on_the_button_but_began_elsewhere_is_not_a_click() {
        let off = Point::new(250.0, 150.0);
        assert_eq!(run(&[(DOWN, Some(off)), moved(ON), (UP, Some(ON))]), vec![]);
    }
}
