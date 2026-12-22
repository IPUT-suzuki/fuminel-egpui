use egpui::{StickyNote, StickyNoteTone, fit_text};
use gpui::{AnyView, App, AppContext as _, Context, SharedString, Window, div, prelude::*, px, size};

const TEXT: &str = "The clock at the station stopped twelve years ago, on the day of the flood. ";

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| FitTextPage).into()
}

struct FitTextPage;

impl Render for FitTextPage {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let sizes = [(px(16.), px(24.)), (px(13.), px(20.)), (px(10.), px(15.))];
        let notes = [1, 2, 4].map(|times| {
            let text = SharedString::from(TEXT.repeat(times));
            let (font_size, line_height) =
                fit_text(&text, size(px(174.), px(134.)), &sizes, window).expect("there are sizes");
            StickyNote::new(("note", times), StickyNoteTone::Yellow)
                .w(px(200.))
                .h(px(160.))
                .p(px(12.))
                .text_size(font_size)
                .line_height(line_height)
                .child(text)
        });
        div().py_12().flex().justify_center().gap_4().children(notes)
    }
}
