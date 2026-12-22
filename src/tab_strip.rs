//! A strip of tabs over a document, in the shape of Chrome's: the shown tab opens into the page under it, and each tab
//! has a button that closes it. It is not one of EasyUI's components; it was drawn for Fuminel's writing screen.
//! [`crate::AnimatedTabs`] is for a few fixed choices.
//!
//! The strip fills the box it is given (36px is the height it was drawn for) and paints no ground of its own; the page
//! under it is `theme.bg`. The caller owns the order of the tabs. To let them be dragged, it starts at
//! [`TabStrip::on_press`], asks the [`TabStripHandle`] where the pointer is, and shows the place with
//! [`TabStrip::drop_marker`].
//!
//! [`TabStrip::on_menu`] and [`TabStrip::on_add`] tell where to open a [`crate::PopupMenu`].

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Div, ElementId, Hsla, IntoElement, MouseButton, MouseDownEvent, PathBuilder, Pixels,
    Point, RenderOnce, ScrollHandle, SharedString, Window, canvas, div, point, prelude::*, px,
};

use crate::focus::{accepts_click, focus_visible, is_focus_visible, keyed_focus};
use crate::icon::{Icon, IconName};
use crate::icon_button::{IconButton, IconButtonSize};
use crate::overlay::child_id;
use crate::theme::{ActiveTheme, Theme};

/// How far the foot of the shown tab spreads to each side.
const FLARE: Pixels = px(10.);

type IndexHandler = Rc<dyn Fn(&usize, &mut Window, &mut App)>;
type PressHandler = Rc<dyn Fn(&usize, &MouseDownEvent, &mut Window, &mut App)>;
type AddHandler = Rc<dyn Fn(&Point<Pixels>, &mut Window, &mut App)>;

/// A tab of a [`TabStrip`].
pub struct TabStripItem {
    id: ElementId,
    label: SharedString,
    icon: Option<Icon>,
}

impl TabStripItem {
    /// A tab named `label`. Its `id` goes with what it shows, not with its place.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
        }
    }

    /// The icon before the label.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
}

/// Where the tabs of a [`TabStrip`] are, and how far they are scrolled. Keep one with each strip; clones share it.
#[derive(Clone, Default)]
pub struct TabStripHandle {
    scroll: ScrollHandle,
    reveal: Rc<Cell<Option<usize>>>,
    /// The bottom left corner of the button that adds a tab.
    add: Rc<Cell<Point<Pixels>>>,
}

impl TabStripHandle {
    /// A handle for a strip that is not drawn yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Scrolls to the tab at `index` when the strip is next drawn, if it is out of sight.
    pub fn reveal(&self, index: usize) {
        self.reveal.set(Some(index));
    }

    /// The tab drawn at `position`.
    pub fn tab_at(&self, position: Point<Pixels>) -> Option<usize> {
        if !self.scroll.bounds().contains(&position) {
            return None;
        }
        self.tabs().position(|tab| tab.contains(&position))
    }

    /// The place among the tabs where one dropped at `x` goes: the index of the tab it would come before.
    pub fn gap_at(&self, x: Pixels) -> usize {
        self.tabs().filter(|tab| tab.center().x < x).count()
    }

    /// The tabs' places in the window.
    fn tabs(&self) -> impl Iterator<Item = Bounds<Pixels>> {
        (0..self.scroll.children_count()).filter_map(|index| self.tab_bounds(index))
    }

    fn tab_bounds(&self, index: usize) -> Option<Bounds<Pixels>> {
        let mut bounds = self.scroll.bounds_for_item(index)?;
        bounds.origin += self.scroll.offset();
        Some(bounds)
    }

    /// Brings the tab asked for into sight with both ends of its foot, and tells whether the strip moved.
    fn settle(&self) -> bool {
        let Some(tab) = self.reveal.take().and_then(|index| self.tab_bounds(index)) else {
            return false;
        };
        let view = self.scroll.bounds();
        let mut offset = self.scroll.offset();
        let before = offset.x;
        if tab.right() + FLARE > view.right() {
            offset.x -= tab.right() + FLARE - view.right();
        } else if tab.left() - FLARE < view.left() {
            offset.x += view.left() - (tab.left() - FLARE);
        }
        self.scroll.set_offset(offset);
        offset.x != before
    }
}

/// A strip of tabs over a document.
#[derive(IntoElement)]
pub struct TabStrip {
    id: ElementId,
    handle: TabStripHandle,
    tabs: Vec<TabStripItem>,
    selected: usize,
    active: bool,
    drop_marker: Option<usize>,
    close_label: SharedString,
    trailing: Vec<AnyElement>,
    on_select: Option<IndexHandler>,
    on_close: Option<IndexHandler>,
    on_press: Option<PressHandler>,
    on_menu: Option<PressHandler>,
    add: Option<(SharedString, AddHandler)>,
}

impl TabStrip {
    /// An empty strip, whose place `handle` keeps.
    pub fn new(id: impl Into<ElementId>, handle: &TabStripHandle) -> Self {
        Self {
            id: id.into(),
            handle: handle.clone(),
            tabs: Vec::new(),
            selected: 0,
            active: true,
            drop_marker: None,
            close_label: "Close".into(),
            trailing: Vec::new(),
            on_select: None,
            on_close: None,
            on_press: None,
            on_menu: None,
            add: None,
        }
    }

    /// The tabs, from the left.
    pub fn tabs(mut self, tabs: impl IntoIterator<Item = TabStripItem>) -> Self {
        self.tabs = tabs.into_iter().collect();
        self
    }

    /// The index of the shown tab.
    pub fn selected(mut self, index: usize) -> Self {
        self.selected = index;
        self
    }

    /// Whether the page under the strip is the one in use, among several side by side (`true` by default): the shown
    /// tab's label is in the primary color.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Draws a line before the tab at this index (after the last, at their count): where a dragged tab would go.
    pub fn drop_marker(mut self, index: Option<usize>) -> Self {
        self.drop_marker = index;
        self
    }

    /// The tooltip of the button that closes a tab ("Close" by default).
    pub fn close_label(mut self, label: impl Into<SharedString>) -> Self {
        self.close_label = label.into();
        self
    }

    /// Adds an element at the strip's right end, such as an [`IconButton`].
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing.push(element.into_any_element());
        self
    }

    /// Called with the index of a clicked tab.
    pub fn on_select(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    /// Called with the index of a tab whose close button is clicked. Without it, the tabs have no such button.
    pub fn on_close(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    /// Called when the mouse goes down on a tab, but not on its close button, to begin a drag.
    pub fn on_press(mut self, handler: impl Fn(&usize, &MouseDownEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_press = Some(Rc::new(handler));
        self
    }

    /// Called when the right button of the mouse goes down on a tab, to open a menu.
    pub fn on_menu(mut self, handler: impl Fn(&usize, &MouseDownEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_menu = Some(Rc::new(handler));
        self
    }

    /// Puts a button that adds a tab after the last one, with this tooltip. The handler is given the button's bottom
    /// left corner in the window, where a menu can open.
    pub fn on_add(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&Point<Pixels>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.add = Some((label.into(), Rc::new(handler)));
        self
    }

    fn marker(&self, index: usize, theme: &Theme) -> Option<Div> {
        (self.drop_marker == Some(index)).then(|| {
            div()
                .absolute()
                .left_0()
                .top(px(8.))
                .bottom(px(4.))
                .w(px(2.))
                .rounded(px(1.))
                .bg(theme.indicator_active)
        })
    }

    fn tab(&self, index: usize, item: TabStripItem, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = cx.theme().clone();
        let shown = index == self.selected;
        let focus = keyed_focus(window, cx, child_id(&item.id, "focus"), true);
        let focused = is_focus_visible(&focus, window, cx);
        let group = SharedString::from(format!("{}/hover", item.id));
        // The ground of a tab that is not shown, and the place of the focus outline.
        let inset = || {
            div()
                .absolute()
                .top(px(7.))
                .bottom(px(3.))
                .left(px(4.))
                .right(px(4.))
                .rounded(px(8.))
        };
        let close = self.on_close.clone().map(|on_close| {
            div()
                .flex_none()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    IconButton::new(
                        child_id(&item.id, "close"),
                        Icon::new(IconName::X),
                        self.close_label.clone(),
                    )
                    .size(IconButtonSize::Sm)
                    .on_click(move |_, window, cx| on_close(&index, window, cx)),
                )
        });
        div()
            .id(item.id)
            .group(group.clone())
            .track_focus(&focus)
            .relative()
            .flex_none()
            .h_full()
            .min_w(px(116.))
            .max_w(px(200.))
            .when_some(self.on_press.clone(), |tab, on_press| {
                tab.on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    on_press(&index, event, window, cx)
                })
            })
            .when_some(self.on_menu.clone(), |tab, on_menu| {
                tab.capture_any_mouse_down(|event, window, _| {
                    // The focus stays where it is, for the menu to give it back there.
                    if event.button == MouseButton::Right {
                        window.prevent_default();
                    }
                })
                .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                    on_menu(&index, event, window, cx)
                })
            })
            .when_some(self.on_select.clone(), |tab, on_select| {
                tab.on_click(move |event, window, cx| {
                    if accepts_click(&focus, event, cx) {
                        on_select(&index, window, cx);
                    }
                })
            })
            .map(|tab| {
                if shown {
                    let (face, line) = (theme.bg, theme.border);
                    tab.child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, _| paint_shown(bounds, face, line, window),
                        )
                        .absolute()
                        .size_full(),
                    )
                } else {
                    tab.child(inset().group_hover(group, |face| face.bg(theme.surface_hover.opacity(0.6))))
                        // The line between two tabs that are not shown.
                        .when(index + 1 != self.selected, |tab| {
                            tab.child(
                                div()
                                    .absolute()
                                    .right_0()
                                    .top(px(12.))
                                    .h(px(16.))
                                    .w(px(1.))
                                    .bg(theme.border),
                            )
                        })
                }
            })
            .child(
                div()
                    .relative()
                    .size_full()
                    .pt(px(4.))
                    .pl(px(12.))
                    .pr(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(13.))
                    .text_color(if shown && self.active {
                        theme.text_primary
                    } else {
                        theme.text_secondary
                    })
                    .children(item.icon.map(|icon| icon.size(px(14.)).color(theme.text_secondary)))
                    .child(div().flex_1().min_w_0().truncate().child(item.label))
                    .children(close),
            )
            .when(focused, |tab| {
                tab.child(inset().child(focus_visible(px(8.), theme.indicator_active)))
            })
            .children(self.marker(index, &theme))
            .into_any_element()
    }
}

impl RenderOnce for TabStrip {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let items = std::mem::take(&mut self.tabs);
        let end = self.marker(items.len(), &theme);
        let tabs: Vec<_> = items
            .into_iter()
            .enumerate()
            .map(|(index, item)| self.tab(index, item, window, cx))
            .collect();
        let handle = self.handle.clone();
        let add = self.add.take().map(|(label, on_add)| {
            let (drawn, corner) = (self.handle.add.clone(), self.handle.add.clone());
            div()
                .relative()
                .flex_none()
                .h_full()
                .flex()
                .items_center()
                .child(
                    IconButton::new(child_id(&self.id, "add"), Icon::new(IconName::Plus), label)
                        .on_click(move |_, window, cx| on_add(&corner.get(), window, cx)),
                )
                .child(
                    canvas(move |bounds, _, _| drawn.set(bounds.bottom_left()), |_, _, _, _| ())
                        .absolute()
                        .size_full(),
                )
        });
        div()
            .relative()
            .size_full()
            .flex()
            // The line under the strip. The shown tab is drawn over it.
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(1.))
                    .bg(theme.border),
            )
            .child(
                div()
                    .id(self.id)
                    .min_w_0()
                    .h_full()
                    .px(FLARE)
                    .flex()
                    .overflow_x_scroll()
                    .track_scroll(&self.handle.scroll)
                    .children(tabs),
            )
            .child(div().relative().flex_none().h_full().ml(-FLARE).w(FLARE).children(end))
            .children(add)
            .child(div().flex_1())
            .child(
                div()
                    .flex_none()
                    .h_full()
                    .pr(px(6.))
                    .flex()
                    .items_center()
                    .children(self.trailing),
            )
            // The tabs have their places only once they are laid out.
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        if handle.settle() {
                            window.on_next_frame(|window, _| window.refresh());
                        }
                    },
                )
                .absolute()
                .size_0(),
            )
    }
}

/// The shape of the shown tab: round at the top, its foot spreading out to meet the line under the strip.
fn paint_shown(bounds: Bounds<Pixels>, face: Hsla, line: Hsla, window: &mut Window) {
    const ROUND: Pixels = px(10.);
    // Through the middle of the pixels, or a 1px line blurs.
    let half = px(0.5);
    let (left, right) = (bounds.left() + half, bounds.right() - half);
    let (top, bottom) = (bounds.top() + px(5.) + half, bounds.bottom() - half);
    let outline = |mut path: PathBuilder| {
        path.move_to(point(left - FLARE, bottom));
        path.curve_to(point(left, bottom - FLARE), point(left, bottom));
        path.line_to(point(left, top + ROUND));
        path.curve_to(point(left + ROUND, top), point(left, top));
        path.line_to(point(right - ROUND, top));
        path.curve_to(point(right, top + ROUND), point(right, top));
        path.line_to(point(right, bottom - FLARE));
        path.curve_to(point(right + FLARE, bottom), point(right, bottom));
        path
    };
    let mut fill = outline(PathBuilder::fill());
    // Over the line under the strip.
    fill.line_to(point(right + FLARE, bottom + half));
    fill.line_to(point(left - FLARE, bottom + half));
    fill.close();
    for (path, color) in [(fill, face), (outline(PathBuilder::stroke(px(1.))), line)] {
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }
}
