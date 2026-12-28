//! A row of a list in a side panel: a 32px line that lights up under the pointer and keeps its ground while it is
//! selected, with buttons at its end. It is not one of EasyUI's components; it was drawn for Fuminel's writing screen.
//!
//! The children (an icon, a name) make the part that takes the press; [`Styled`] sets that part's indent, gap and text.
//! What [`ListRow::trailing`] adds stands beside it, so a press on a button does not press the row.
//!
//! A row takes the width of its list. One scrolled out of view keeps its height, its focus and its click, and lays out
//! nothing else, so a list may be long.

use std::rc::Rc;

use gpui::{
    AnyElement, App, BorderStyle, Bounds, ClickEvent, ContentMask, Corners, Div, Edges, Element, ElementId,
    FocusHandle, GlobalElementId, InspectorElementId, IntoElement, LayoutId, MouseButton, MouseDownEvent,
    ParentElement, Pixels, Refineable, SharedString, Stateful, Style, StyleRefinement, Styled, Window, canvas, div,
    fill, point, prelude::*, px, quad, size, transparent_black,
};

use crate::focus::{accepts_click, focus_ring, is_focus_visible, keyed_focus};
use crate::overlay::child_id;
use crate::theme::ActiveTheme;

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type PressHandler = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;

const HEIGHT: Pixels = px(32.);
/// How far the focus ring reaches out of the row, with room to spare.
const OUTSET: Pixels = px(8.);

/// A row of a list in a side panel.
pub struct ListRow {
    id: ElementId,
    selected: bool,
    style: StyleRefinement,
    children: Vec<AnyElement>,
    trailing: Vec<AnyElement>,
    on_click: Option<ClickHandler>,
    on_press: Option<PressHandler>,
    on_menu: Option<PressHandler>,
}

impl ListRow {
    /// An empty row.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            selected: false,
            style: StyleRefinement::default(),
            children: Vec::new(),
            trailing: Vec::new(),
            on_click: None,
            on_press: None,
            on_menu: None,
        }
    }

    /// Whether the row is the one shown elsewhere: it keeps its ground, and its text is in the primary color.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Connects this row to its parent in a tree. The line runs down at `left`, curves right by `arm` at
    /// the center and continues down if a sibling follows. Use a zero arm for a line from an ancestor.
    /// Lines span the 2px gap between rows without taking space or intercepting clicks.
    pub fn tree_line(self, left: Pixels, arm: Pixels, continues: bool) -> Self {
        self.child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, cx| {
                    let color = cx.theme().text_muted.opacity(0.52);
                    let x = bounds.left() + left;
                    let top = bounds.top() - px(2.);
                    let stroke = px(1.);
                    if continues {
                        window.paint_quad(fill(
                            Bounds::new(point(x, top), size(stroke, bounds.bottom() - top)),
                            color,
                        ));
                    }
                    if arm <= px(0.) {
                        return;
                    }
                    // The left and bottom edges form a single, smoothly rounded elbow.
                    let height = bounds.center().y + stroke - top;
                    let radius = cx.theme().rounded().min((arm + stroke) / 2.);
                    let elbow = quad(
                        Bounds::new(point(x, top), size(arm + stroke, height)),
                        Corners {
                            bottom_left: radius,
                            ..Default::default()
                        },
                        transparent_black(),
                        Edges {
                            left: stroke,
                            bottom: stroke,
                            ..Default::default()
                        },
                        color,
                        BorderStyle::Solid,
                    );
                    // Keep the translucent strokes from darkening where they meet.
                    let clip = continues.then(|| ContentMask {
                        bounds: Bounds::new(point(x + stroke, top), size(arm, height)),
                    });
                    window.with_content_mask(clip, |window| window.paint_quad(elbow));
                },
            )
            .absolute()
            .inset_0(),
        )
    }

    /// Adds an element at the row's end, such as an [`crate::IconButton`].
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing.push(element.into_any_element());
        self
    }

    /// Adds an element at the row's end that shows only while the mouse is over the row. Its room is kept when it does
    /// not, so that nothing moves.
    pub fn trailing_on_hover(mut self, element: impl IntoElement) -> Self {
        let element = div()
            .id(("on-hover", self.trailing.len()))
            .invisible()
            .group_hover(hover_group(&self.id), |element| element.visible())
            .child(element);
        self.trailing.push(element.into_any_element());
        self
    }

    /// Called when the row is clicked. A row without it, such as one whose name is being typed, takes no focus.
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// Called when the mouse goes down on the row, to begin a drag.
    pub fn on_press(mut self, handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_press = Some(Rc::new(handler));
        self
    }

    /// Called when the right button of the mouse goes down anywhere on the row, to open a [`crate::PopupMenu`].
    pub fn on_menu(mut self, handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_menu = Some(Rc::new(handler));
        self
    }
}

fn hover_group(id: &ElementId) -> SharedString {
    format!("{id}/hover").into()
}

impl ParentElement for ListRow {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for ListRow {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl IntoElement for ListRow {
    type Element = RowElement;

    fn into_element(self) -> RowElement {
        RowElement(Some(self))
    }
}

/// Builds the row once its place is known: whole when it is in view, bare when it is not.
#[doc(hidden)]
pub struct RowElement(Option<ListRow>);

impl Element for RowElement {
    type RequestLayoutState = ();
    type PrepaintState = Option<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.height = HEIGHT.into();
        style.flex_shrink = 0.;
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let row = self.0.take()?;
        let mut row = if window.content_mask().bounds.intersects(&bounds.dilate(OUTSET)) {
            row.whole(window, cx).into_any_element()
        } else {
            row.bare(window, cx).into_any_element()
        };
        row.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
        Some(row)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        row: &mut Option<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(row) = row {
            row.paint(window, cx);
        }
    }
}

/// The part that takes the press.
fn body(id: ElementId, focus: FocusHandle, on_click: Option<ClickHandler>) -> Stateful<Div> {
    div().id(id).h_full().when_some(on_click, |body, on_click| {
        body.track_focus(&focus).on_click(move |event, window, cx| {
            if accepts_click(&focus, event, cx) {
                on_click(event, window, cx);
            }
        })
    })
}

impl ListRow {
    fn focus(&self, window: &mut Window, cx: &mut App) -> FocusHandle {
        keyed_focus(window, cx, child_id(&self.id, "focus"), true)
    }

    /// What is left of the row out of view, for Tab to go through the list as if all of it were drawn.
    fn bare(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = self.focus(window, cx);
        div()
            .id(child_id(&self.id, "row"))
            .size_full()
            .child(body(self.id, focus, self.on_click))
    }

    fn whole(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let focus = self.focus(window, cx);
        let focused = is_focus_visible(&focus, window, cx);
        let radius = px(8.);
        let row = child_id(&self.id, "row");
        let group = hover_group(&self.id);
        let clickable = self.on_click.is_some();
        let mut body = body(self.id, focus, self.on_click)
            .relative()
            .flex_1()
            .min_w_0()
            .pl(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .text_color(if self.selected {
                theme.text_primary
            } else {
                theme.text_secondary
            })
            .when_some(self.on_press, |body, on_press| {
                body.on_mouse_down(MouseButton::Left, move |event, window, cx| on_press(event, window, cx))
            })
            .when(clickable, |body| body.cursor_pointer())
            .children(self.children);
        body.style().refine(&self.style);
        div()
            // GPUI redraws for a hover only what has an id.
            .id(row)
            .group(group)
            .relative()
            .size_full()
            .flex()
            .items_center()
            .rounded(radius)
            .map(|row| {
                if self.selected {
                    row.bg(theme.surface_hover)
                } else {
                    row.hover(|row| row.bg(theme.surface_hover.opacity(0.6)))
                }
            })
            .when_some(self.on_menu, |row, on_menu| {
                row.capture_any_mouse_down(|event, window, _| {
                    // The focus stays where it is, for the menu to give it back there.
                    if event.button == MouseButton::Right {
                        window.prevent_default();
                    }
                })
                .on_mouse_down(MouseButton::Right, move |event, window, cx| on_menu(event, window, cx))
            })
            .child(body)
            .children(self.trailing)
            .when(focused, |row| row.child(focus_ring(radius, theme.indicator_active)))
    }
}
