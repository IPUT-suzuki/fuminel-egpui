//! A row of a list in a side panel: a 32px line that lights up under the pointer and keeps its ground while it is
//! selected, with buttons at its end. It is not one of EasyUI's components; it was drawn for Fuminel's writing screen.
//!
//! The children (an icon, a name) make the part that takes the press; [`Styled`] sets that part's indent, gap and text.
//! What [`ListRow::trailing`] adds stands beside it, so a press on a button does not press the row.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, IntoElement, MouseButton, MouseDownEvent, ParentElement, Refineable,
    RenderOnce, SharedString, StyleRefinement, Styled, Window, div, prelude::*, px,
};

use crate::focus::{accepts_click, focus_ring, is_focus_visible, keyed_focus};
use crate::overlay::child_id;
use crate::theme::ActiveTheme;

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type PressHandler = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;

/// A row of a list in a side panel.
#[derive(IntoElement)]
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

impl RenderOnce for ListRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let focus = keyed_focus(window, cx, child_id(&self.id, "focus"), true);
        let focused = is_focus_visible(&focus, window, cx);
        let radius = px(8.);
        let row = child_id(&self.id, "row");
        let group = hover_group(&self.id);
        let mut body = div()
            .id(self.id)
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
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
            .when_some(self.on_click, |body, on_click| {
                body.track_focus(&focus)
                    .cursor_pointer()
                    .on_click(move |event, window, cx| {
                        if accepts_click(&focus, event, cx) {
                            on_click(event, window, cx);
                        }
                    })
            })
            .children(self.children);
        body.style().refine(&self.style);
        div()
            // GPUI redraws for a hover only what has an id.
            .id(row)
            .group(group)
            .relative()
            .flex_none()
            .h(px(32.))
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
