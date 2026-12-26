//! A row's part that narrows first.
//!
//! iced 0.13's `Row` lays its `Shrink` parts out in order, each taking what it wants of what is
//! left, so whatever comes last is the part pushed out of sight. A `Fill` part is laid out
//! after them, in what they left, but is then made exactly that wide, which throws the parts
//! after it to the far edge. `Yielding` asks to be laid out last, as `Fill` is, and then stays
//! as wide as its content: a name keeps its own width, the counts follow it, and when the row
//! is too narrow it is the name that is cut.

use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{layout, overlay, renderer, Clipboard, Layout, Shell, Widget};
use iced::{event, mouse, Element, Event, Length, Rectangle, Size, Vector};

pub(super) struct Yielding<'a, Message, Theme = iced::Theme, Renderer = iced::Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
}

/// Wrap `content`, whose width should be `Shrink` and which should clip what does not fit.
pub(super) fn yielding<'a, Message, Theme, Renderer>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Yielding<'a, Message, Theme, Renderer> {
    Yielding { content: content.into() }
}

impl<Message, Theme, Renderer: renderer::Renderer> Widget<Message, Theme, Renderer> for Yielding<'_, Message, Theme, Renderer> {
    fn size(&self) -> Size<Length> {
        // `Fill` only so that the row lays this out after its fixed parts.
        Size::new(Length::Fill, self.content.as_widget().size().height)
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn layout(&self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        // The row asks for all of what is left; the content is given up to that and no least.
        let up_to = layout::Limits::new(Size::ZERO, limits.max());
        self.content.as_widget().layout(&mut tree.children[0], renderer, &up_to)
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
        self.content.as_widget_mut().on_event(&mut tree.children[0], event, layout, cursor, renderer, clipboard, shell, viewport)
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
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

impl<'a, Message, Theme, Renderer> From<Yielding<'a, Message, Theme, Renderer>> for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: renderer::Renderer + 'a,
{
    fn from(yielding: Yielding<'a, Message, Theme, Renderer>) -> Self {
        Element::new(yielding)
    }
}

// iced's null renderer, `()`, is only built with debug assertions.
#[cfg(all(test, debug_assertions))]
mod tests {
    use iced::widget::{container, Row, Space};
    use iced::Theme;

    use super::*;

    type Null<'a> = Element<'a, (), Theme, ()>;

    const NAME: f32 = 200.0;
    const COUNTS: f32 = 50.0;
    const GAP: f32 = 4.0;

    /// Where the name and the counts of a row `room` wide end up: each one's left edge and width.
    fn laid_out(room: f32) -> [(f32, f32); 2] {
        let name: Null<'_> = container(Space::new(Length::Fixed(NAME), Length::Fixed(10.0))).clip(true).into();
        let counts: Null<'_> = Space::new(Length::Fixed(COUNTS), Length::Fixed(10.0)).into();
        let line: Null<'_> = Row::with_children([yielding(name).into(), counts]).spacing(GAP).width(Length::Fill).into();
        let mut tree = Tree::new(&line);
        let node = line.as_widget().layout(&mut tree, &(), &layout::Limits::new(Size::ZERO, Size::new(room, 100.0)));
        let part = |n: usize| (node.children()[n].bounds().x, node.children()[n].bounds().width);
        [part(0), part(1)]
    }

    #[test]
    fn with_room_the_name_keeps_its_width_and_the_counts_follow_it() {
        assert_eq!(laid_out(400.0), [(0.0, NAME), (NAME + GAP, COUNTS)]);
    }

    #[test]
    fn without_room_the_name_narrows_and_the_counts_stay_whole() {
        let room = 120.0;
        assert_eq!(laid_out(room), [(0.0, room - GAP - COUNTS), (room - COUNTS, COUNTS)]);
    }

    #[test]
    fn a_plain_row_would_push_the_counts_out_instead() {
        let name: Null<'_> = Space::new(Length::Fixed(NAME), Length::Fixed(10.0)).into();
        let counts: Null<'_> = Space::new(Length::Fixed(COUNTS), Length::Fixed(10.0)).into();
        let line: Null<'_> = Row::with_children([name, counts]).spacing(GAP).width(Length::Fill).into();
        let mut tree = Tree::new(&line);
        let node = line.as_widget().layout(&mut tree, &(), &layout::Limits::new(Size::ZERO, Size::new(120.0, 100.0)));
        assert!(node.children()[1].bounds().x >= 120.0, "the reason this widget exists");
    }
}
