use egpui::AddTile;
use gpui::{AnyView, App, AppContext as _, Context, Window, div, prelude::*, px};

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| AddTilePage { made: 0 }).into()
}

struct AddTilePage {
    made: usize,
}

impl Render for AddTilePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w_full()
            .py_12()
            .flex()
            .flex_col()
            .items_center()
            .gap_4()
            .child(
                div()
                    .w(px(232.))
                    .h(px(204.))
                    .child(
                        AddTile::new("add", "New work")
                            .radius(px(24.))
                            .on_click(cx.listener(|page, _, _, cx| {
                                page.made += 1;
                                cx.notify();
                            })),
                    ),
            )
            .child(format!("{} made", self.made))
    }
}
