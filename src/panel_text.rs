//! The small text of a panel: a [`PanelHeading`] over a group of rows, a [`PanelNote`] that explains or says there is
//! nothing yet, and a [`PanelEmpty`] in the middle of a pane with nothing in it. They are not EasyUI's components; they
//! were drawn for Fuminel's writing screen.

use gpui::{AnyElement, App, FontWeight, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px};

use crate::theme::ActiveTheme;

/// The heading of a group of rows, with room for buttons at its end.
#[derive(IntoElement)]
pub struct PanelHeading {
    text: SharedString,
    trailing: Vec<AnyElement>,
}

impl PanelHeading {
    /// A heading of this text.
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            trailing: Vec::new(),
        }
    }

    /// Adds an element at the heading's end, such as an [`crate::IconButton`].
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing.push(element.into_any_element());
        self
    }
}

impl RenderOnce for PanelHeading {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .flex_none()
            .pl(px(8.))
            .flex()
            .items_center()
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(cx.theme().text_secondary)
            .child(div().flex_1().min_w_0().truncate().child(self.text))
            .children(self.trailing)
    }
}

/// A line or two of quiet text.
#[derive(IntoElement)]
pub struct PanelNote {
    text: SharedString,
}

impl PanelNote {
    /// A note of this text.
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into() }
    }
}

impl RenderOnce for PanelNote {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .flex_none()
            .px(px(8.))
            .text_size(px(12.))
            .text_color(cx.theme().text_secondary)
            .child(self.text)
    }
}

/// A quiet line in the middle of a pane that has nothing in it. It fills the pane.
#[derive(IntoElement)]
pub struct PanelEmpty {
    text: SharedString,
}

impl PanelEmpty {
    /// An empty pane that says this.
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into() }
    }
}

impl RenderOnce for PanelEmpty {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .px(px(20.))
            .text_size(px(13.))
            .text_color(cx.theme().text_secondary)
            .child(self.text)
    }
}
