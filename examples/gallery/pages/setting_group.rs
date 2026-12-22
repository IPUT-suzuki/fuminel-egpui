use egpui::{Button, ButtonSize, ButtonVariant, Icon, IconName, SettingGroup, SettingRow, StretchSwitch};
use gpui::{AnyView, App, AppContext as _, Context, Window, div, prelude::*, px};

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| SettingGroupPage { on: true }).into()
}

struct SettingGroupPage {
    on: bool,
}

impl Render for SettingGroupPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().w_full().py_12().flex().justify_center().child(
            div().w(px(520.)).child(
                SettingGroup::new("General")
                    .row(
                        SettingRow::new("Notes")
                            .icon(Icon::new(IconName::FileText))
                            .description("Keep short notes over the page.")
                            .control(StretchSwitch::new("notes").checked(self.on).on_change(cx.listener(
                                |page, on: &bool, _, cx| {
                                    page.on = *on;
                                    cx.notify();
                                },
                            ))),
                    )
                    .row(
                        SettingRow::new("Plan").description("Free, up to 100 MB").control(
                            Button::new("upgrade")
                                .label("Upgrade")
                                .size(ButtonSize::Sm)
                                .variant(ButtonVariant::Outline),
                        ),
                    ),
            ),
        )
    }
}
