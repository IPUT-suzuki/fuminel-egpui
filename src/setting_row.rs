//! One thing to set in a side panel: its name, a control at the end such as a [`crate::StretchSwitch`], and lines
//! under them that explain it. It is not one of EasyUI's components; it was drawn for Fuminel's writing screen.
//!
//! On a page of settings, put the rows in a [`crate::SettingGroup`].

use gpui::{AnyElement, App, Div, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px};

use crate::icon::Icon;
use crate::theme::{ActiveTheme, Theme};

/// One thing to set in a side panel.
#[derive(IntoElement)]
pub struct SettingRow {
    name: SharedString,
    icon: Option<Icon>,
    active: bool,
    control: Option<AnyElement>,
    descriptions: Vec<SharedString>,
    below: Option<AnyElement>,
}

impl SettingRow {
    /// A row for the setting of this name.
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            icon: None,
            active: false,
            control: None,
            descriptions: Vec::new(),
            below: None,
        }
    }

    /// The icon before the name.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Whether the setting is on: the row has a ground.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// The control at the end of the name's line.
    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }

    /// Adds a line under the name.
    pub fn description(mut self, text: impl Into<SharedString>) -> Self {
        self.descriptions.push(text.into());
        self
    }
}

impl SettingRow {
    /// An element under all the rest, as wide as the row, such as a slider that does not fit beside the name.
    pub fn below(mut self, element: impl IntoElement) -> Self {
        self.below = Some(element.into_any_element());
        self
    }

    /// The row as a line of a [`crate::SettingGroup`]: the control stands beside the name and all that explains it.
    pub(crate) fn grouped(self, theme: &Theme) -> Div {
        let secondary = theme.text_secondary;
        let line = div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(12.))
            .children(self.icon.map(|icon| icon.size(px(18.)).color(secondary)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(self.name)
                    .children(
                        self.descriptions
                            .into_iter()
                            .map(|text| div().text_size(px(12.)).text_color(secondary).child(text)),
                    ),
            )
            .children(self.control.map(|control| div().flex_none().child(control)));
        div()
            .w_full()
            .min_h(px(56.))
            .px(px(16.))
            .py(px(10.))
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(8.))
            .child(line)
            .children(self.below)
    }
}

impl RenderOnce for SettingRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let secondary = theme.text_secondary;
        div()
            .w_full()
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .rounded(px(8.))
            .when(self.active, |row| row.bg(theme.surface_hover))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .children(self.icon.map(|icon| icon.size(px(16.)).color(secondary)))
                    .child(div().flex_1().min_w_0().child(self.name))
                    .children(self.control),
            )
            .children(
                self.descriptions
                    .into_iter()
                    .map(|text| div().text_size(px(12.)).text_color(secondary).child(text)),
            )
            .children(self.below)
    }
}
