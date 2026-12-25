//! The search field of a side panel: a [`TextInput`] on a faint ground, with a button that clears it while it has
//! text. It is not one of EasyUI's components; it was drawn for Fuminel's writing screen.
//!
//! The caller keeps the [`TextInput`] and hears its events, so the field works with any list.

use gpui::{App, Entity, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px};

use crate::icon::{Icon, IconName};
use crate::icon_button::IconButton;
use crate::text_input::{InputFrame, TextInput};
use crate::theme::ActiveTheme;

/// The search field of a side panel.
#[derive(IntoElement)]
pub struct SearchField {
    input: Entity<TextInput>,
    clear_label: SharedString,
}

impl SearchField {
    /// A field that types into `input`.
    pub fn new(input: &Entity<TextInput>) -> Self {
        Self {
            input: input.clone(),
            clear_label: "Clear".into(),
        }
    }

    /// The tooltip of the button that clears the field ("Clear" by default).
    pub fn clear_label(mut self, label: impl Into<SharedString>) -> Self {
        self.clear_label = label.into();
        self
    }
}

impl RenderOnce for SearchField {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let typed = !self.input.read(cx).value().is_empty();
        let input = self.input.clone();
        div()
            .flex_none()
            .h(px(32.))
            .pl(px(8.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(8.))
            .bg(theme.surface_hover.opacity(0.6))
            .input_frame(&self.input, cx)
            .child(Icon::new(IconName::Search).size(px(14.)).color(theme.text_muted))
            .child(div().flex_1().min_w_0().child(self.input))
            .when(typed, |field| {
                field.child(
                    IconButton::new(
                        ("clear-search", input.entity_id()),
                        Icon::new(IconName::X),
                        self.clear_label,
                    )
                    .on_click(move |_, _, cx| input.update(cx, |input, cx| input.clear(cx))),
                )
            })
    }
}
