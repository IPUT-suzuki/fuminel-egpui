//! What shows while something is dragged: a [`DragChip`] that follows the pointer, and a [`DropHighlight`] over the
//! place it would land. They are not EasyUI's components; they were drawn for Fuminel's writing screen.
//!
//! [`Styled`] places both: `absolute()`, with a `left` and a `top`.

use gpui::{App, Div, IntoElement, RenderOnce, SharedString, StyleRefinement, Styled, Window, div, prelude::*, px};

use crate::icon::Icon;
use crate::theme::ActiveTheme;

/// The name of the dragged thing on a small raised card.
#[derive(IntoElement)]
pub struct DragChip {
    base: Div,
    icon: Option<Icon>,
    label: SharedString,
}

impl DragChip {
    /// A chip with this name.
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            base: div(),
            icon: None,
            label: label.into(),
        }
    }

    /// The icon before the name.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
}

impl Styled for DragChip {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl RenderOnce for DragChip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        self.base
            .max_w(px(200.))
            .h(px(30.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(8.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg)
            .shadow_md()
            .text_size(px(13.))
            .children(self.icon.map(|icon| icon.size(px(14.)).color(theme.text_secondary)))
            .child(div().min_w_0().truncate().child(self.label))
    }
}

/// A faint tint over the place the dragged thing would land.
#[derive(IntoElement)]
pub struct DropHighlight {
    base: Div,
}

impl DropHighlight {
    /// A tint with no place yet.
    pub fn new() -> Self {
        Self { base: div() }
    }
}

impl Default for DropHighlight {
    fn default() -> Self {
        Self::new()
    }
}

impl Styled for DropHighlight {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl RenderOnce for DropHighlight {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = cx.theme().indicator_active;
        self.base
            .rounded(px(8.))
            .border_2()
            .border_color(color.opacity(0.6))
            .bg(color.opacity(0.1))
    }
}
