//! A row that lights under the pointer, shows its small actions only there, and still lets a
//! press anywhere else on it start a drag.
//!
//! iced 0.13's stock widgets cannot do all three. A `button` keeps every press for itself, so a
//! drag could not start on it; and following the pointer through messages would send one per
//! row crossed and rebuild the window each time (ADR 0007). `HoverRow` reads the cursor while it
//! draws and while it handles an event, exactly as a button does inside, and keeps no state of
//! its own: nothing to message, nothing to go stale.
//!
//! Both layers are always in the widget tree and always diffed, whether or not the pointer is
//! over the row: iced keeps text cursors and scroll offsets by position, so a layer that came
//! and went with the pointer would lose them.

use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{layout, overlay, renderer, Clipboard, Layout, Shell, Widget};
use iced::widget::Space;
use iced::{event, mouse, Background, Border, Color, Element, Event, Length, Rectangle, Size, Vector};

use crate::sidebar::Landing;

/// The layers, by place in `layers` and in the widget tree.
const BASE: usize = 0;
const HOVER: usize = 1;

/// The landing line's height between the sidebar's rows; its ends are round.
pub(super) const LANDING_HEIGHT: f32 = 6.0;

pub(super) struct HoverRow<'a, Message, Theme = iced::Theme, Renderer = iced::Renderer> {
    /// `[base, hover]`.
    layers: [Element<'a, Message, Theme, Renderer>; 2],
    fill: Option<(Color, f32)>,
    still: bool,
    /// The side, the colour, the gap between rows and the line's height.
    landing: Option<(Landing, Color, f32, f32)>,
    /// Where each guide line is from the row's left, and their colour.
    guides: (Vec<f32>, Color),
}

/// A row holding `base`, which lights and shows nothing else until [`HoverRow::hover`] and
/// [`HoverRow::fill`] say so.
pub(super) fn hover_row<'a, Message: 'a>(base: impl Into<Element<'a, Message>>) -> HoverRow<'a, Message> {
    HoverRow::new(base)
}

impl<'a, Message: 'a, Theme: 'a, Renderer: renderer::Renderer + 'a> HoverRow<'a, Message, Theme, Renderer> {
    /// The same as [`hover_row`], for any theme and renderer (the tests' headless one).
    fn new(base: impl Into<Element<'a, Message, Theme, Renderer>>) -> Self {
        Self { layers: [base.into(), Space::new(0, 0).into()], fill: None, still: false, landing: None, guides: (Vec::new(), Color::TRANSPARENT) }
    }
}

impl<'a, Message, Theme, Renderer> HoverRow<'a, Message, Theme, Renderer> {
    /// What is shown over `base` while the pointer is over the row, laid out over the same
    /// bounds: it may be smaller and align itself, never larger. It hears events first.
    pub(super) fn hover(mut self, layer: impl Into<Element<'a, Message, Theme, Renderer>>) -> Self {
        self.layers[HOVER] = layer.into();
        self
    }

    /// The row's background while the pointer is over it.
    pub(super) fn fill(mut self, colour: Color, radius: f32) -> Self {
        self.fill = Some((colour, radius));
        self
    }

    /// Never lights or shows `hover`: for every row while a drag is on.
    pub(super) fn still(mut self, still: bool) -> Self {
        self.still = still;
        self
    }

    /// The line where a dragged row would land, on the edge this row shares with its neighbour.
    /// Rows are `gap` apart and the line is centred on that gap, so it lies over the rows' bare
    /// edges, clear of their text at every size but the largest. It is drawn past the row's own bounds; nothing moves.
    pub(super) fn landing(mut self, side: Option<Landing>, colour: Color, gap: f32, height: f32) -> Self {
        self.landing = side.map(|side| (side, colour, gap, height));
        self
    }

    /// A tree's guide lines: one upright hairline as high as the row at each of `places`, from the
    /// row's left. Rows that touch make whole lines of them. Painted, not laid out: a tree of
    /// hundreds of rows pays for no line widgets (ADR 0007).
    pub(super) fn guides(mut self, places: Vec<f32>, colour: Color) -> Self {
        self.guides = (places, colour);
        self
    }

    /// The pointer is over the row, and the row is not holding still.
    fn lit(&self, layout: Layout<'_>, cursor: mouse::Cursor) -> bool {
        !self.still && cursor.is_over(layout.bounds())
    }
}

impl<Message, Theme, Renderer: renderer::Renderer> Widget<Message, Theme, Renderer>
    for HoverRow<'_, Message, Theme, Renderer>
{
    fn size(&self) -> Size<Length> {
        self.layers[BASE].as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.layers[BASE].as_widget().size_hint()
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }

    fn state(&self) -> tree::State {
        tree::State::None
    }

    fn children(&self) -> Vec<Tree> {
        self.layers.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.layers);
    }

    fn layout(&self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let base = self.layers[BASE].as_widget().layout(&mut tree.children[BASE], renderer, limits);
        let size = base.size();
        let hover = self.layers[HOVER].as_widget().layout(
            &mut tree.children[HOVER],
            renderer,
            &layout::Limits::new(Size::ZERO, size),
        );
        layout::Node::with_children(size, vec![base, hover])
    }

    fn operate(&self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        operation.container(None, layout.bounds(), &mut |operation| {
            self.layers.iter().zip(&mut tree.children).zip(layout.children()).for_each(
                |((layer, state), layout)| layer.as_widget().operate(state, layout, renderer, operation),
            );
        });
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
        let mut places = layout.children();
        let (base_place, hover_place) = (places.next().expect("a base"), places.next().expect("a hover layer"));
        let (base_tree, hover_tree) = tree.children.split_at_mut(HOVER);
        let lit = self.lit(layout, cursor);
        let [base, hover] = &mut self.layers;

        if lit {
            let status = hover.as_widget_mut().on_event(
                &mut hover_tree[0],
                event.clone(),
                hover_place,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
            if status == event::Status::Captured {
                return status;
            }
        } else {
            // Hidden, the hover layer still hears everything, with no pointer: a tip it was
            // showing goes, a button pressed there lets go, and none can take this as a click.
            // Its answer is not the base's concern.
            hover.as_widget_mut().on_event(
                &mut hover_tree[0],
                event.clone(),
                hover_place,
                mouse::Cursor::Unavailable,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
        base.as_widget_mut().on_event(&mut base_tree[0], event, base_place, cursor, renderer, clipboard, shell, viewport)
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let mut places = layout.children();
        let (base_place, hover_place) = (places.next().expect("a base"), places.next().expect("a hover layer"));
        if self.lit(layout, cursor) {
            let over = self.layers[HOVER].as_widget().mouse_interaction(
                &tree.children[HOVER],
                hover_place,
                cursor,
                viewport,
                renderer,
            );
            if over != mouse::Interaction::default() {
                return over;
            }
        }
        self.layers[BASE].as_widget().mouse_interaction(&tree.children[BASE], base_place, cursor, viewport, renderer)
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
        let mut places = layout.children();
        let (base_place, hover_place) = (places.next().expect("a base"), places.next().expect("a hover layer"));
        let lit = self.lit(layout, cursor);
        if let (true, Some((colour, radius))) = (lit, self.fill) {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: layout.bounds(),
                    border: Border { radius: radius.into(), ..Border::default() },
                    ..renderer::Quad::default()
                },
                Background::Color(colour),
            );
        }
        self.layers[BASE].as_widget().draw(&tree.children[BASE], renderer, theme, style, base_place, cursor, viewport);
        // Over the base's own fill, so a lit or selected row does not break the line.
        let (places, colour) = &self.guides;
        for place in places {
            let row = layout.bounds();
            renderer.fill_quad(
                renderer::Quad { bounds: Rectangle { x: row.x + place, width: 1.0, ..row }, ..renderer::Quad::default() },
                Background::Color(*colour),
            );
        }
        if lit {
            // In a layer of its own: within one layer every quad is drawn under every text, and a
            // button's background must cover the end of a long name.
            if let Some(shown) = layout.bounds().intersection(viewport) {
                renderer.with_layer(shown, |renderer| {
                    self.layers[HOVER]
                        .as_widget()
                        .draw(&tree.children[HOVER], renderer, theme, style, hover_place, cursor, viewport);
                });
            }
        }
        if let Some((side, colour, gap, height)) = self.landing {
            let row = layout.bounds();
            let middle = match side {
                Landing::Before => row.y - gap / 2.0,
                Landing::After => row.y + row.height + gap / 2.0,
            };
            let line = Rectangle { y: middle - height / 2.0, height, ..row };
            // Over the neighbour's background too, and cut where the list is.
            if let Some(shown) = line.expand(1.0).intersection(viewport) {
                renderer.with_layer(shown, |renderer| {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: line,
                            border: Border { radius: (height / 2.0).into(), ..Border::default() },
                            ..renderer::Quad::default()
                        },
                        Background::Color(colour),
                    );
                });
            }
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        overlay::from_children(&mut self.layers, tree, layout, renderer, translation)
    }
}

impl<'a, Message, Theme, Renderer> From<HoverRow<'a, Message, Theme, Renderer>> for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: renderer::Renderer + 'a,
{
    fn from(row: HoverRow<'a, Message, Theme, Renderer>) -> Self {
        Element::new(row)
    }
}

// iced's null renderer, `()`, is only built with debug assertions.
#[cfg(all(test, debug_assertions))]
mod tests {
    use iced::advanced::clipboard;
    use iced::keyboard::{self, key};
    use iced::widget::{button, container, mouse_area, text_input, tooltip};
    use iced::{Point, Theme};

    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    enum Said {
        Base,
        Hover,
        Typed(String),
    }

    type Null<'a> = Element<'a, Said, Theme, ()>;

    const ROOM: Size = Size::new(300.0, 200.0);
    /// The row's size: its base's.
    const ROW: Size = Size::new(100.0, 40.0);
    const ON_THE_ROW: Point = Point::new(20.0, 20.0);
    const OFF_THE_ROW: Point = Point::new(150.0, 20.0);

    fn base<'a>() -> Null<'a> {
        mouse_area(Space::new(ROW.width, ROW.height)).on_press(Said::Base).into()
    }

    fn hover<'a>() -> Null<'a> {
        mouse_area(Space::new(Length::Fill, Length::Fill)).on_press(Said::Hover).into()
    }

    fn row<'a>() -> HoverRow<'a, Said, Theme, ()> {
        HoverRow::new(base()).hover(hover())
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

        fn has_overlay(&mut self, view: impl Into<Null<'static>>) -> bool {
            let mut view = view.into();
            self.0.diff(&view);
            let node = view.as_widget().layout(&mut self.0, &(), &layout::Limits::new(Size::ZERO, ROOM));
            let open = view.as_widget_mut().overlay(&mut self.0, Layout::new(&node), &(), Vector::ZERO).is_some();
            open
        }

        fn moved(&mut self, view: impl Into<Null<'static>>, at: Point) -> Vec<Said> {
            self.send(view, at, Event::Mouse(mouse::Event::CursorMoved { position: at })).0
        }
    }

    fn press() -> Event {
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
    }

    fn typed(text: &str) -> Event {
        let key = keyboard::Key::Character(text.into());
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            text: Some(text.into()),
        })
    }

    fn release() -> Event {
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
    }

    #[test]
    fn a_tooltip_in_the_hover_layer_goes_when_the_pointer_leaves() {
        let tipped = || {
            let tip = tooltip(
                button(Space::new(Length::Fill, Length::Fill)).on_press(Said::Hover).width(Length::Fill),
                "a tip",
                tooltip::Position::Top,
            );
            HoverRow::new(base()).hover(tip)
        };
        let mut window = Window::new(&tipped().into());
        window.moved(tipped(), ON_THE_ROW);
        assert!(window.has_overlay(tipped()), "the tip shows over the hover button");
        window.moved(tipped(), OFF_THE_ROW);
        assert!(!window.has_overlay(tipped()), "the pointer left the row, so the tip goes");

        window.moved(tipped(), ON_THE_ROW);
        assert!(window.has_overlay(tipped()));
        window.moved(tipped().still(true), ON_THE_ROW);
        assert!(!window.has_overlay(tipped().still(true)), "a drag begins with the pointer still over the button");
    }

    #[test]
    fn a_hover_button_pressed_then_released_off_the_row_does_nothing() {
        let pair = || {
            HoverRow::new(button(Space::new(ROW.width, ROW.height)).on_press(Said::Base))
                .hover(button(Space::new(Length::Fill, Length::Fill)).on_press(Said::Hover).width(Length::Fill).height(Length::Fill))
        };
        let mut window = Window::new(&pair().into());
        assert_eq!(window.send(pair(), ON_THE_ROW, press()).0, [], "a button publishes on release");
        window.moved(pair(), OFF_THE_ROW);
        assert_eq!(window.send(pair(), OFF_THE_ROW, release()).0, [], "released away from the button: no click");

        // A drag is on, so the hover layer is hidden: the base's button is clicked once.
        assert_eq!(window.send(pair().still(true), ON_THE_ROW, press()).0, []);
        assert_eq!(window.send(pair().still(true), ON_THE_ROW, release()).0, [Said::Base]);
    }

    #[test]
    fn the_hover_layer_takes_presses_only_under_the_pointer() {
        let mut window = Window::new(&row().into());
        assert_eq!(window.send(row(), ON_THE_ROW, press()), (vec![Said::Hover], event::Status::Captured));
        assert_eq!(
            window.send(row().still(true), ON_THE_ROW, press()),
            (vec![Said::Base], event::Status::Captured),
            "a row holding still shows no hover layer, so the base takes the press"
        );
    }

    #[test]
    fn a_press_outside_reaches_neither_layer() {
        let mut window = Window::new(&row().into());
        assert_eq!(window.send(row(), OFF_THE_ROW, press()), (vec![], event::Status::Ignored));
    }

    #[test]
    fn the_row_is_as_big_as_its_base() {
        // A hover layer that asks for far more than the base's room.
        let greedy = || HoverRow::new(base()).hover(Space::new(900, 900));
        let element: Null<'_> = greedy().into();
        let mut tree = Tree::new(&element);
        let node = element.as_widget().layout(&mut tree, &(), &layout::Limits::new(Size::ZERO, ROOM));
        assert_eq!(node.size(), ROW);
        let hover_node = &node.children()[HOVER];
        assert!(
            hover_node.size().width <= ROW.width && hover_node.size().height <= ROW.height,
            "the hover layer is held to the row: {:?}",
            hover_node.size()
        );
        assert_eq!(element.as_widget().size(), base().as_widget().size());
    }

    #[test]
    fn widget_state_survives_the_pointer_leaving() {
        let field = || {
            HoverRow::new(text_input("", "ab").on_input(Said::Typed).width(ROW.width))
                .hover(Space::new(Length::Fill, Length::Fill))
        };
        let mut window = Window::new(&field().into());
        // Focus the field while the pointer is over it.
        window.send(field(), ON_THE_ROW, press());
        assert_eq!(window.send(field(), ON_THE_ROW, typed("c")).0, [Said::Typed("cab".into())]);

        // The pointer leaves and comes back, the window being rebuilt each time.
        window.moved(field(), OFF_THE_ROW);
        window.moved(field(), ON_THE_ROW);
        window.moved(field(), OFF_THE_ROW);
        let (said, _) = window.send(field(), OFF_THE_ROW, typed("d"));
        assert!(
            matches!(said.as_slice(), [Said::Typed(_)]),
            "the field is still focused, though the pointer is away: its state was kept by position"
        );
    }

    /// A renderer that remembers the quads it was asked to fill, which `()` throws away, and how
    /// many layers deep each one was.
    #[derive(Default)]
    struct Recorder {
        quads: Vec<Rectangle>,
        depths: Vec<usize>,
        depth: usize,
        layers: Vec<Rectangle>,
    }

    impl renderer::Renderer for Recorder {
        fn start_layer(&mut self, bounds: Rectangle) {
            self.depth += 1;
            self.layers.push(bounds);
        }

        fn end_layer(&mut self) {
            self.depth -= 1;
        }

        fn start_transformation(&mut self, _transformation: iced::Transformation) {}

        fn end_transformation(&mut self) {}

        fn clear(&mut self) {}

        fn fill_quad(&mut self, quad: renderer::Quad, _background: impl Into<Background>) {
            self.quads.push(quad.bounds);
            self.depths.push(self.depth);
        }
    }

    fn quads_drawn(still: bool, cursor: mouse::Cursor) -> Vec<Rectangle> {
        let row = HoverRow::new(Space::new(ROW.width, ROW.height))
            .hover(Space::new(Length::Fill, Length::Fill))
            .fill(Color::WHITE, 4.0)
            .still(still);
        drawn(row, cursor).quads
    }

    fn drawn(row: HoverRow<'_, Said, Theme, Recorder>, cursor: mouse::Cursor) -> Recorder {
        drawn_in(row, cursor, Rectangle::with_size(ROOM))
    }

    fn drawn_in(row: HoverRow<'_, Said, Theme, Recorder>, cursor: mouse::Cursor, viewport: Rectangle) -> Recorder {
        let element: Element<'_, Said, Theme, Recorder> = row.into();
        let mut tree = Tree::new(&element);
        let mut recorder = Recorder::default();
        let node = element.as_widget().layout(&mut tree, &recorder, &layout::Limits::new(Size::ZERO, ROOM));
        let style = renderer::Style { text_color: Color::BLACK };
        element.as_widget().draw(
            &tree,
            &mut recorder,
            &Theme::Dark,
            &style,
            Layout::new(&node),
            cursor,
            &viewport,
        );
        recorder
    }

    #[test]
    fn the_hover_layer_is_drawn_over_the_bases_text() {
        // iced draws a layer's quads under all of that layer's text, so a button's background
        // hides the end of a long name only from a layer above the base's.
        let patch = container(Space::new(Length::Fill, Length::Fill)).style(|_| container::background(Color::WHITE));
        let seen = drawn(
            HoverRow::new(Space::new(ROW.width, ROW.height)).hover(patch),
            mouse::Cursor::Available(ON_THE_ROW),
        );
        assert_eq!(seen.quads, [Rectangle::with_size(ROW)]);
        assert_eq!(seen.depths, [1]);
    }

    #[test]
    fn nothing_is_drawn_outside_the_list_a_row_is_scrolled_out_of() {
        // iced does not cut a layer to the one around it, so each must be cut to the list here.
        let bare = || HoverRow::new(Space::new(ROW.width, ROW.height));
        let lower_half = Rectangle { x: 0.0, y: 20.0, width: ROOM.width, height: 100.0 };
        let hovered = drawn_in(bare().hover(Space::new(1, 1)), mouse::Cursor::Available(Point::new(20.0, 30.0)), lower_half);
        assert_eq!(hovered.layers, [Rectangle { x: 0.0, y: 20.0, width: ROW.width, height: 20.0 }]);

        let above = bare().landing(Some(Landing::Before), Color::WHITE, 2.0, 6.0);
        assert!(drawn_in(above, mouse::Cursor::Unavailable, lower_half).layers.is_empty(), "its line is out of the list");
        let below = bare().landing(Some(Landing::After), Color::WHITE, 2.0, 6.0);
        for layer in drawn_in(below, mouse::Cursor::Unavailable, Rectangle { height: 20.0, ..lower_half }).layers {
            assert!(layer.y >= 20.0 && layer.y + layer.height <= 40.0, "{layer:?}");
        }
    }

    #[test]
    fn the_landing_line_lies_on_the_gap_between_rows() {
        let line = |side| {
            let row = HoverRow::new(Space::new(ROW.width, ROW.height)).still(true).landing(Some(side), Color::WHITE, 2.0, 6.0);
            drawn(row, mouse::Cursor::Unavailable).quads
        };
        // Rows are 2 px apart, so the 6 px line takes the gap and 2 px of each row's edge, which
        // hold no text.
        assert_eq!(line(Landing::Before), [Rectangle { x: 0.0, y: -4.0, width: ROW.width, height: 6.0 }]);
        assert_eq!(line(Landing::After), [Rectangle { x: 0.0, y: 38.0, width: ROW.width, height: 6.0 }]);
        let none = HoverRow::new(Space::new(ROW.width, ROW.height)).landing(None, Color::WHITE, 2.0, 6.0);
        assert!(drawn(none, mouse::Cursor::Unavailable).quads.is_empty());
    }

    #[test]
    fn the_fill_is_drawn_only_under_the_pointer() {
        let row_bounds = Rectangle::with_size(ROW);
        assert_eq!(quads_drawn(false, mouse::Cursor::Available(ON_THE_ROW)), [row_bounds]);
        assert_eq!(quads_drawn(false, mouse::Cursor::Available(OFF_THE_ROW)), []);
        assert_eq!(quads_drawn(false, mouse::Cursor::Unavailable), []);
        assert_eq!(quads_drawn(true, mouse::Cursor::Available(ON_THE_ROW)), [], "a row holding still never lights");
    }
}
