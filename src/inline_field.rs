//! The field a name turns into while it is changed in its place, such as in a [`crate::ListRow`]. It is not one of
//! EasyUI's components; it was drawn for Fuminel's writing screen.
//!
//! The caller keeps the [`TextInput`] and hears its events: Enter and losing the focus end the change, Escape drops it.

use gpui::{App, Entity, IntoElement, RenderOnce, Window, div, prelude::*, px};

use crate::text_input::TextInput;
use crate::theme::ActiveTheme;

/// The field a name turns into while it is changed.
#[derive(IntoElement)]
pub struct InlineField {
    input: Entity<TextInput>,
}

impl InlineField {
    /// A field that types into `input`.
    pub fn new(input: &Entity<TextInput>) -> Self {
        Self { input: input.clone() }
    }
}

impl RenderOnce for InlineField {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .flex_1()
            .min_w_0()
            .px(px(4.))
            .rounded(px(4.))
            .border_1()
            .border_color(theme.indicator_active)
            .bg(theme.bg)
            .child(self.input)
    }
}
