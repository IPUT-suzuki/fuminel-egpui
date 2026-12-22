use egpui::{Icon, IconButton, IconName, PanelEmpty, PanelHeading, PanelNote};
use gpui::{AnyView, App, AppContext as _, Context, Window, div, prelude::*, px};

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| PanelTextPage).into()
}

struct PanelTextPage;

impl Render for PanelTextPage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w_full().py_12().flex().justify_center().child(
            div()
                .w(px(220.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(PanelHeading::new("Chapters").trailing(IconButton::new("add", Icon::new(IconName::Plus), "Add")))
                .child(PanelNote::new("Nothing here yet. Add a chapter to begin."))
                .child(
                    div()
                        .h(px(120.))
                        .child(PanelEmpty::new("Choose a chapter to open it here.")),
                ),
        )
    }
}
