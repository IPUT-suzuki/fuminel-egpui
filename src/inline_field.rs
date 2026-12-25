//! The field a name turns into while it is changed in its place, such as in a [`crate::ListRow`]. It is not one of
//! EasyUI's components; it was drawn for Fuminel's writing screen.
//!
//! [`InlineField::floating`] draws it on a small card under the row instead, for a row with little room.
//!
//! The caller keeps the [`TextInput`] and hears its events: Enter and losing the focus end the change, Escape drops it.

use gpui::{App, Entity, IntoElement, RenderOnce, Window, deferred, div, prelude::*, px};

use crate::text_input::{InputFrame, TextInput};
use crate::theme::ActiveTheme;

/// The field a name turns into while it is changed.
#[derive(IntoElement)]
pub struct InlineField {
    input: Entity<TextInput>,
    floating: bool,
}

impl InlineField {
    /// A field that types into `input`.
    pub fn new(input: &Entity<TextInput>) -> Self {
        Self {
            input: input.clone(),
            floating: false,
        }
    }

    /// Draws the field on a card just under its parent, as wide as it is, over what comes after. The parent is
    /// `relative()`.
    pub fn floating(mut self) -> Self {
        self.floating = true;
        self
    }
}

impl RenderOnce for InlineField {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let input = self.input.clone();
        let field = div()
            .flex_1()
            .min_w_0()
            .px(px(4.))
            .rounded(px(4.))
            .border_1()
            .border_color(theme.indicator_active)
            .bg(theme.bg)
            .input_frame(&self.input, cx)
            // The Enter that ends the change is not typed into what takes the focus next.
            .on_key_down(move |event, _, cx| {
                if event.keystroke.key == "enter" && !input.read(cx).is_composing() {
                    cx.stop_propagation();
                }
            })
            .child(self.input);
        if !self.floating {
            return field.into_any_element();
        }
        let card = div()
            .absolute()
            .top_full()
            .left_0()
            .right_0()
            .mt(px(2.))
            .p(px(6.))
            .occlude()
            .rounded(px(8.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .shadow(theme.shadow_elevated.clone())
            .child(field.py(px(3.)));
        deferred(card).with_priority(1).into_any_element()
    }
}
