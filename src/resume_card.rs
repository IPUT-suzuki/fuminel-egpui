//! A wide card that goes back to what was being done: a small line that names it, over a line of it. It is not one of
//! EasyUI's components; it was drawn for Fuminel's library.

use std::rc::Rc;

use gpui::{
    App, ClickEvent, ElementId, FontWeight, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px,
};

use crate::focus::{accepts_click, focus_ring, is_focus_visible, keyed_focus};
use crate::overlay::child_id;
use crate::theme::ActiveTheme;

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A card that goes back to what was being done, as wide as its parent, and as high when that has a height.
#[derive(IntoElement)]
pub struct ResumeCard {
    id: ElementId,
    caption: SharedString,
    text: SharedString,
    lines: usize,
    on_click: Option<ClickHandler>,
}

impl ResumeCard {
    /// A card for what `caption` names, of which it shows `text`. Without a text, the caption stands alone.
    pub fn new(id: impl Into<ElementId>, caption: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            caption: caption.into(),
            text: text.into(),
            lines: 1,
            on_click: None,
        }
    }

    /// The most lines of the text to show (1 by default).
    pub fn lines(mut self, lines: usize) -> Self {
        self.lines = lines.max(1);
        self
    }

    /// Called when the card is clicked.
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ResumeCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let focus = keyed_focus(window, cx, child_id(&self.id, "focus"), true);
        let focused = is_focus_visible(&focus, window, cx);
        let radius = px(10.);
        div()
            .id(self.id)
            .relative()
            .flex_none()
            .size_full()
            .px(px(16.))
            .py(px(12.))
            .rounded(radius)
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface_raised)
            .cursor_pointer()
            .hover(|card| card.bg(theme.surface_hover))
            .track_focus(&focus)
            .when_some(self.on_click, |card, on_click| {
                card.on_click(move |event, window, cx| {
                    if accepts_click(&focus, event, cx) {
                        on_click(event, window, cx);
                    }
                })
            })
            .child(
                div()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(theme.text_secondary)
                    .child(self.caption),
            )
            .when(!self.text.is_empty(), |card| {
                card.child(
                    div()
                        .mt(px(2.))
                        .map(|text| match self.lines {
                            1 => text.truncate(),
                            lines => text.line_clamp(lines).text_ellipsis(),
                        })
                        .text_size(px(16.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_primary)
                        .child(self.text),
                )
            })
            .when(focused, |card| card.child(focus_ring(radius, theme.indicator_active)))
    }
}
