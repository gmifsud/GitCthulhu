//! A layer's gate: what reaches the widgets behind it.
//!
//! iced 0.13's `Stack` stops a press that an upper layer takes, but every layer still hears the
//! pointer move. So a pane under a dialog lit its rows and opened its tips, and a tip is drawn
//! above every layer. `Gate` hides the pointer from its content over a covered area, withholds
//! keys from a widget that takes them when merely hovered, and can start a widget's private
//! state afresh, which is the only way to close a drop-down from outside.
//!
//! A gate stays in the tree whether or not it holds anything back: iced keeps scroll offsets and
//! text cursors by position, so wrapping a layer only sometimes would reset them.

use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{layout, overlay, renderer, Clipboard, Layout, Shell, Widget};
use iced::{event, mouse, Element, Event, Length, Rectangle, Size, Vector};

pub(super) struct Gate<'a, Message, Theme = iced::Theme, Renderer = iced::Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    covered: Option<Rectangle>,
    keys: bool,
    wheel: bool,
    epoch: u64,
}

/// Wrap `content`, holding nothing back yet.
pub(super) fn gate<'a, Message, Theme, Renderer>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Gate<'a, Message, Theme, Renderer> {
    Gate { content: content.into(), covered: None, keys: true, wheel: true, epoch: 0 }
}

#[derive(Debug, Default)]
struct State {
    /// A button went down on the content, outside the covered area, and is still held: a
    /// splitter or a scroll bar being dragged keeps following the pointer under the cover.
    held: bool,
    epoch: u64,
}

impl<Message, Theme, Renderer> Gate<'_, Message, Theme, Renderer> {
    /// The pointer as the content may see it.
    fn admitted(&self, state: &State, cursor: mouse::Cursor) -> mouse::Cursor {
        match self.covered {
            Some(area) if !state.held && cursor.is_over(area) => mouse::Cursor::Unavailable,
            _ => cursor,
        }
    }

    /// The pointer is hidden from the content while over this area.
    pub(super) fn covered(mut self, area: Option<Rectangle>) -> Self {
        self.covered = area;
        self
    }

    /// The content is given no key events.
    pub(super) fn without_keys(mut self) -> Self {
        self.keys = false;
        self
    }

    /// The content is given no turn of the wheel: iced's drop-down chooses the next option on
    /// Ctrl+wheel without being opened. What is around it still scrolls.
    pub(super) fn without_wheel(mut self) -> Self {
        self.wheel = false;
        self
    }

    /// When this number changes, the content's widget state starts afresh.
    pub(super) fn epoch(mut self, epoch: u64) -> Self {
        self.epoch = epoch;
        self
    }
}

impl<Message, Theme, Renderer: renderer::Renderer> Widget<Message, Theme, Renderer> for Gate<'_, Message, Theme, Renderer> {
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State { held: false, epoch: self.epoch })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.epoch != self.epoch {
            state.epoch = self.epoch;
            tree.children = self.children();
        } else {
            tree.diff_children(std::slice::from_ref(&self.content));
        }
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
        use iced::keyboard::Event::{KeyPressed, KeyReleased};

        if !self.keys && matches!(event, Event::Keyboard(KeyPressed { .. } | KeyReleased { .. })) {
            return event::Status::Ignored;
        }
        if !self.wheel && matches!(event, Event::Mouse(mouse::Event::WheelScrolled { .. })) {
            return event::Status::Ignored;
        }
        let state = tree.state.downcast_mut::<State>();
        let cursor = self.admitted(state, cursor);
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(_)) => state.held = cursor != mouse::Cursor::Unavailable,
            Event::Mouse(mouse::Event::ButtonReleased(_)) => state.held = false,
            _ => {}
        }
        self.content.as_widget_mut().on_event(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        )
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let cursor = self.admitted(tree.state.downcast_ref::<State>(), cursor);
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
        let cursor = self.admitted(tree.state.downcast_ref::<State>(), cursor);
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

impl<'a, Message, Theme, Renderer> From<Gate<'a, Message, Theme, Renderer>> for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: renderer::Renderer + 'a,
{
    fn from(gate: Gate<'a, Message, Theme, Renderer>) -> Self {
        Element::new(gate)
    }
}

// iced's null renderer, `()`, is only built with debug assertions.
#[cfg(all(test, debug_assertions))]
mod tests {
    use iced::advanced::clipboard;
    use iced::keyboard::{self, key};
    use iced::widget::{mouse_area, pick_list, slider, Space};
    use iced::{Point, Theme};

    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    enum Said {
        Entered,
        Left,
        Moved,
        Value(u8),
        Picked,
    }

    type Null<'a> = Element<'a, Said, Theme, ()>;

    const ROOM: Size = Size::new(200.0, 100.0);
    /// The right half of [`ROOM`].
    const RIGHT: Rectangle = Rectangle { x: 100.0, y: 0.0, width: 100.0, height: 100.0 };
    const IN_THE_OPEN: Point = Point::new(20.0, 8.0);
    const UNDER_COVER: Point = Point::new(150.0, 8.0);

    fn pad<'a>() -> Null<'a> {
        mouse_area(Space::new(Length::Fill, Length::Fill))
            .on_enter(Said::Entered)
            .on_exit(Said::Left)
            .on_move(|_| Said::Moved)
            .into()
    }

    /// The widget tree of one window, kept while the widgets are rebuilt, as iced keeps it.
    struct Window(Tree);

    impl Window {
        fn new(first: &Null<'_>) -> Self {
            Self(Tree::new(first))
        }

        fn send(&mut self, view: impl Into<Null<'static>>, at: Point, event: Event) -> (Vec<Said>, event::Status) {
            let mut view = view.into();
            self.0.diff(&view);
            let node = view.as_widget().layout(&mut self.0, &(), &layout::Limits::new(Size::ZERO, ROOM));
            let mut said = Vec::new();
            let status = view.as_widget_mut().on_event(
                &mut self.0,
                event,
                Layout::new(&node),
                mouse::Cursor::Available(at),
                &(),
                &mut clipboard::Null,
                &mut Shell::new(&mut said),
                &Rectangle::with_size(ROOM),
            );
            (said, status)
        }

        fn moved(&mut self, view: impl Into<Null<'static>>, at: Point) -> Vec<Said> {
            self.send(view, at, Event::Mouse(mouse::Event::CursorMoved { position: at })).0
        }

        fn has_overlay(&mut self, view: impl Into<Null<'static>>) -> bool {
            let mut view = view.into();
            self.0.diff(&view);
            let node = view.as_widget().layout(&mut self.0, &(), &layout::Limits::new(Size::ZERO, ROOM));
            let open = view.as_widget_mut().overlay(&mut self.0, Layout::new(&node), &(), Vector::ZERO).is_some();
            open
        }
    }

    fn press() -> Event {
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
    }

    fn release() -> Event {
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
    }

    fn arrow_down() -> Event {
        let key = keyboard::Key::Named(key::Named::ArrowDown);
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: key::Physical::Code(key::Code::ArrowDown),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            text: None,
        })
    }

    #[test]
    fn a_covered_pointer_never_enters() {
        let half = || gate(pad()).covered(Some(RIGHT));
        let mut window = Window::new(&half().into());
        assert_eq!(window.moved(half(), UNDER_COVER), []);
        assert!(window.moved(half(), IN_THE_OPEN).contains(&Said::Entered));
    }

    #[test]
    fn covering_the_pointer_leaves() {
        let mut window = Window::new(&gate(pad()).into());
        assert!(window.moved(gate(pad()), UNDER_COVER).contains(&Said::Entered));
        assert_eq!(window.moved(gate(pad()).covered(Some(RIGHT)), UNDER_COVER), [Said::Left]);
    }

    #[test]
    fn a_drag_begun_outside_keeps_its_pointer() {
        let half = || gate(pad()).covered(Some(RIGHT));
        let mut window = Window::new(&half().into());
        window.moved(half(), IN_THE_OPEN);
        window.send(half(), IN_THE_OPEN, press());
        assert!(window.moved(half(), UNDER_COVER).contains(&Said::Moved), "a splitter follows the pointer");

        window.send(half(), UNDER_COVER, release());
        assert_eq!(window.moved(half(), UNDER_COVER), [Said::Left]);
        assert_eq!(window.moved(half(), UNDER_COVER), []);
    }

    #[test]
    fn keys_are_withheld() {
        let bar = || slider(0..=10, 5u8, Said::Value);
        let mut window = Window::new(&gate(bar()).into());
        assert_eq!(window.send(gate(bar()), IN_THE_OPEN, arrow_down()), (vec![Said::Value(4)], event::Status::Captured));
        assert_eq!(window.send(gate(bar()).without_keys(), IN_THE_OPEN, arrow_down()), (vec![], event::Status::Ignored));
        let (said, _) = window.send(gate(bar()).without_keys(), IN_THE_OPEN, press());
        assert!(!said.is_empty(), "the mouse still works it");
    }

    #[test]
    fn the_wheel_is_withheld() {
        let list = || pick_list(["a", "b"], Some("a"), |_| Said::Picked).width(Length::Fill);
        let wheel = || Event::Mouse(mouse::Event::WheelScrolled { delta: mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 } });
        let ctrl = || Event::Keyboard(keyboard::Event::ModifiersChanged(keyboard::Modifiers::COMMAND));
        let mut window = Window::new(&gate(list()).into());
        window.send(gate(list()), IN_THE_OPEN, ctrl());
        assert_eq!(window.send(gate(list()), IN_THE_OPEN, wheel()).0, [Said::Picked], "iced picks the next one");
        assert_eq!(window.send(gate(list()).without_wheel(), IN_THE_OPEN, wheel()), (vec![], event::Status::Ignored));
    }

    #[test]
    fn a_new_epoch_starts_the_content_afresh() {
        let list = |epoch| gate(pick_list(["a", "b"], Some("a"), |_| Said::Picked).width(Length::Fill)).epoch(epoch);
        let mut window = Window::new(&list(0).into());
        window.send(list(0), IN_THE_OPEN, press());
        assert!(window.has_overlay(list(0)), "open, and a rebuild keeps it open");
        assert!(!window.has_overlay(list(1)));
        window.send(list(1), IN_THE_OPEN, press());
        assert!(window.has_overlay(list(1)), "it opens again");
    }
}
