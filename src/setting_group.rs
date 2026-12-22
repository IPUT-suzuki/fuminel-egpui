//! Settings that belong together on a page: a heading, and a bordered card with one [`SettingRow`] to a line. It is not
//! one of EasyUI's components; it was drawn for Fuminel's settings page.

use gpui::{App, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px};

use crate::panel_text::PanelHeading;
use crate::setting_row::SettingRow;
use crate::theme::ActiveTheme;

/// Settings that belong together on a page.
#[derive(IntoElement)]
pub struct SettingGroup {
    name: SharedString,
    rows: Vec<SettingRow>,
}

impl SettingGroup {
    /// An empty group under this heading.
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            rows: Vec::new(),
        }
    }

    /// Adds a row. Here [`SettingRow::active`] draws no ground.
    pub fn row(mut self, row: SettingRow) -> Self {
        self.rows.push(row);
        self
    }

    /// Adds several rows.
    pub fn rows(mut self, rows: impl IntoIterator<Item = SettingRow>) -> Self {
        self.rows.extend(rows);
        self
    }
}

impl RenderOnce for SettingGroup {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let rows = self.rows.into_iter().enumerate().map(|(index, row)| {
            row.grouped(theme)
                .when(index > 0, |row| row.border_t_1().border_color(theme.border))
        });
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(PanelHeading::new(self.name))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(theme.border)
                    .children(rows),
            )
    }
}
