//! One plugin in a grid of them: a small picture, its name, what it does, and a control at the end such as a
//! [`crate::StretchSwitch`]. It is not one of EasyUI's components; it was drawn for Fuminel's settings page.

use gpui::{AnyElement, App, FontWeight, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px};

use crate::theme::ActiveTheme;

/// One plugin in a grid of them. It is as wide and as high as its cell.
#[derive(IntoElement)]
pub struct PluginCard {
    name: SharedString,
    cover: Option<AnyElement>,
    badge: Option<AnyElement>,
    descriptions: Vec<SharedString>,
    control: Option<AnyElement>,
}

impl PluginCard {
    /// A card for the plugin of this name.
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            cover: None,
            badge: None,
            descriptions: Vec::new(),
            control: None,
        }
    }

    /// The picture at the start, in a frame of 72 × 48 pixels that cuts off the rest.
    pub fn cover(mut self, cover: impl IntoElement) -> Self {
        self.cover = Some(cover.into_any_element());
        self
    }

    /// An element after the name, such as a [`crate::Badge`].
    pub fn badge(mut self, badge: impl IntoElement) -> Self {
        self.badge = Some(badge.into_any_element());
        self
    }

    /// Adds a paragraph under the name.
    pub fn description(mut self, text: impl Into<SharedString>) -> Self {
        self.descriptions.push(text.into());
        self
    }

    /// The control at the end.
    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }
}

impl RenderOnce for PluginCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let secondary = theme.text_secondary;
        div()
            .size_full()
            .p(px(12.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(12.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface_raised)
            .children(self.cover.map(|cover| {
                div()
                    .flex_none()
                    .w(px(72.))
                    .h(px(48.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.surface)
                    .overflow_hidden()
                    .child(cover)
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(div().min_w_0().truncate().child(self.name))
                            .children(self.badge),
                    )
                    .children(
                        self.descriptions
                            .into_iter()
                            .map(|text| div().text_size(px(12.)).text_color(secondary).child(text)),
                    ),
            )
            .children(self.control.map(|control| div().flex_none().child(control)))
    }
}
