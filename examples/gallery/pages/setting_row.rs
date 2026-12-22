use egpui::{Icon, IconName, SettingRow, StretchSwitch};
use gpui::{AnyView, App, AppContext as _, Context, Window, div, prelude::*, px};

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| SettingRowPage { on: true }).into()
}

struct SettingRowPage {
    on: bool,
}

impl Render for SettingRowPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().w_full().py_12().flex().justify_center().child(
            div().w(px(240.)).child(
                SettingRow::new("Notes")
                    .icon(Icon::new(IconName::FileText))
                    .active(self.on)
                    .control(StretchSwitch::new("notes").checked(self.on).on_change(cx.listener(
                        |page, on: &bool, _, cx| {
                            page.on = *on;
                            cx.notify();
                        },
                    )))
                    .description("Keep short notes over the page."),
            ),
        )
    }
}
