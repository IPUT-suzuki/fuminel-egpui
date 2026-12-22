use egpui::tailwind::{GREEN_500, NEUTRAL_400, ORANGE_500, RED_500};
use egpui::{Badge, StatusDot};
use gpui::{AnyView, App, AppContext as _, Context, Hsla, Window, div, prelude::*, rgb};

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| StatusDotPage).into()
}

struct StatusDotPage;

impl Render for StatusDotPage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let color = |hex: u32| -> Hsla { rgb(hex).into() };
        let badge = |text: &'static str, dot: StatusDot| Badge::new(text).dot_element(dot).text(text);
        div()
            .py_12()
            .flex()
            .items_center()
            .justify_center()
            .gap_4()
            .child(badge(
                "Syncing",
                StatusDot::new("syncing", color(ORANGE_500)).beat(color(ORANGE_500).opacity(0.25)),
            ))
            .child(badge(
                "Saving",
                StatusDot::new("saving", color(GREEN_500)).beat(color(NEUTRAL_400)),
            ))
            .child(badge("Saved", StatusDot::new("saved", color(GREEN_500))))
            .child(badge("Offline", StatusDot::new("offline", color(RED_500))))
    }
}
