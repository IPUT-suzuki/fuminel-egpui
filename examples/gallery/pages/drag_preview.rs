use egpui::{ActiveTheme, DragChip, DropHighlight, Icon, IconName};
use gpui::{AnyView, App, AppContext as _, Context, Window, div, prelude::*, px, relative};

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| DragPreviewPage).into()
}

struct DragPreviewPage;

impl Render for DragPreviewPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().w_full().py_12().flex().justify_center().child(
            div()
                .relative()
                .w(px(480.))
                .h(px(200.))
                .rounded(px(8.))
                .border_1()
                .border_color(cx.theme().border)
                .child(
                    DropHighlight::new()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right_0()
                        .w(relative(0.5)),
                )
                .child(
                    DragChip::new("The letter")
                        .icon(Icon::new(IconName::FileText))
                        .absolute()
                        .left(px(300.))
                        .top(px(80.)),
                ),
        )
    }
}
