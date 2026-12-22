use egpui::WaveSlider;
use gpui::{AnyView, App, Context, Window, div, prelude::*};

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| WaveSliderPage).into()
}

struct WaveSliderPage;

impl Render for WaveSliderPage {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .justify_center()
            .px_5()
            .py_8()
            .child(WaveSlider::new("wave"))
    }
}
