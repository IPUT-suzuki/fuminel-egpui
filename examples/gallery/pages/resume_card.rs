use egpui::ResumeCard;
use gpui::{AnyView, App, AppContext as _, Context, Window, div, prelude::*, px};

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| ResumeCardPage).into()
}

struct ResumeCardPage;

impl Render for ResumeCardPage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w_full().py_12().flex().justify_center().child(
            div().w(px(520.)).child(
                ResumeCard::new(
                    "resume",
                    "Continue: A Town by the Sea, chapter 3",
                    "“You are early,” said her aunt, tilting the parasol.",
                )
                .on_click(|_, _, _| {}),
            ),
        )
    }
}
