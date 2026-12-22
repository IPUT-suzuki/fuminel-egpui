//! One thing to set in a side panel: its name, a control at the end such as a [`crate::StretchSwitch`], and lines
//! under them that explain it. It is not one of EasyUI's components; it was drawn for Fuminel's writing screen.

use gpui::{AnyElement, App, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px};

use crate::icon::Icon;
use crate::theme::ActiveTheme;

/// One thing to set in a side panel.
#[derive(IntoElement)]
pub struct SettingRow {
    name: SharedString,
    icon: Option<Icon>,
    active: bool,
    control: Option<AnyElement>,
    descriptions: Vec<SharedString>,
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
    }
}
