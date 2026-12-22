use egpui::{Badge, PluginCard, StretchSwitch};
use gpui::{AnyView, App, AppContext as _, Context, Window, div, prelude::*, px, rgb};

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| PluginCardPage { on: true }).into()
}

struct PluginCardPage {
    on: bool,
}

impl Render for PluginCardPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().w_full().py_12().flex().justify_center().child(
            div()
                .w(px(760.))
                .grid()
                .grid_cols(2)
                .gap(px(8.))
                .child(
                    PluginCard::new("Notes")
                        .cover(div().size_full().bg(rgb(0xfdeeb0)))
                        .description("Keep short notes over the page.")
                        .control(StretchSwitch::new("notes").checked(self.on).on_change(cx.listener(
                            |page, on: &bool, _, cx| {
                                page.on = *on;
                                cx.notify();
                            },
                        ))),
                )
                .child(
                    PluginCard::new("Themes")
                        .cover(div().size_full().bg(rgb(0xd9e8ff)))
                        .badge(Badge::new("plus").text("Plus"))
                        .description("Change the colors of the whole screen, and of the page you write on.")
                        .control(StretchSwitch::new("themes").disabled(true)),
                ),
        )
    }
}
