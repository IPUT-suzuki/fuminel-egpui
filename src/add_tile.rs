//! A dashed place among a list's own things, with a raised button in its middle that makes a new one. It is not one of
//! EasyUI's components; it was drawn for Fuminel's library.

use std::rc::Rc;

use gpui::{
    App, ClickEvent, ElementId, FontWeight, Hsla, IntoElement, Pixels, RenderOnce, SharedString, Window, div,
    prelude::*, px, rgb,
};

use crate::focus::{accepts_click, focus_ring, is_focus_visible, keyed_focus};
use crate::icon::{Icon, IconName};
use crate::motion::{Tween, animate, lerp};
use crate::overlay::child_id;
use crate::theme::{ActiveTheme, shadow};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A dashed place as large as its parent, with a raised button in its middle. All of it takes the click, and the
/// button rises under the pointer.
#[derive(IntoElement)]
pub struct AddTile {
    id: ElementId,
    label: SharedString,
    radius: Pixels,
    on_click: Option<ClickHandler>,
}

impl AddTile {
    /// A place whose button says `label`.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            radius: px(10.),
            on_click: None,
        }
    }

    /// The corners of the dashed line (10px by default): those of the things beside it.
    pub fn radius(mut self, radius: Pixels) -> Self {
        self.radius = radius;
        self
    }

    /// Called when the place or its button is clicked.
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for AddTile {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let focus = keyed_focus(window, cx, child_id(&self.id, "focus"), true);
        let focused = is_focus_visible(&focus, window, cx);
        let hovered = window.use_keyed_state(child_id(&self.id, "hovered"), cx, |_, _| false);
        let over = *hovered.read(cx);
        let target = if over || focused { 1. } else { 0. };
        let rise = animate(window, cx, child_id(&self.id, "rise"), target, Tween::ease_in_out(0.18));
        let (ground, dark) = (theme.surface_raised, theme.is_dark());
        let shade = |alpha: f32| Hsla::from(rgb(0x000000)).opacity(if dark { alpha * 3. } else { alpha });
        let button = div()
            .relative()
            .top(px(-2. * rise))
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(10.))
            .pr(px(14.))
            .h(px(34.))
            .rounded(px(10.))
            .border_1()
            .border_color(theme.border)
            .bg(if dark { theme.surface_hover } else { theme.bg })
            .shadow(vec![
                shadow(0., 1., 2., 0., shade(0.08)),
                shadow(
                    0.,
                    lerp(4., 8., rise),
                    lerp(12., 20., rise),
                    0.,
                    shade(lerp(0.1, 0.16, rise)),
                ),
            ])
            .whitespace_nowrap()
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.text_primary)
            .child(Icon::new(IconName::Plus).size(px(14.)).color(theme.text_secondary))
            .child(self.label);
        div()
            .id(self.id)
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(self.radius)
            .border(px(1.5))
            .border_dashed()
            .border_color(theme.text_muted.opacity(if over { 0.9 } else { 0.5 }))
            .when(over, |tile| tile.bg(ground))
            .cursor_pointer()
            .track_focus(&focus)
            .on_hover(move |&over, _, cx| {
                hovered.update(cx, |hovered, cx| {
                    *hovered = over;
                    cx.notify();
                })
            })
            .when_some(self.on_click, |tile, on_click| {
                tile.on_click(move |event, window, cx| {
                    if accepts_click(&focus, event, cx) {
                        on_click(event, window, cx);
                    }
                })
            })
            .child(button)
            .when(focused, |tile| {
                tile.child(focus_ring(self.radius, theme.indicator_active))
            })
    }
}
