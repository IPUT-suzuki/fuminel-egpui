use egpui::{Icon, IconName, InlineField, ListRow, TextInput};
use gpui::{AnyView, App, AppContext as _, Context, Entity, Window, div, prelude::*, px};

pub fn build(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| InlineFieldPage {
        input: cx.new(|cx| {
            TextInput::new(window, cx)
                .default_value("The letter")
                .text_size(px(13.))
        }),
        floating: cx.new(|cx| TextInput::new(window, cx).default_value("Departure").text_size(px(13.))),
    })
    .into()
}

struct InlineFieldPage {
    input: Entity<TextInput>,
    floating: Entity<TextInput>,
}

impl Render for InlineFieldPage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w_full().py_12().flex().justify_center().child(
            div()
                .w(px(220.))
                .flex()
                .flex_col()
                .gap_8()
                .child(
                    ListRow::new("row")
                        .child(Icon::new(IconName::FileText).size(px(14.)))
                        .child(InlineField::new(&self.input)),
                )
                .child(
                    div()
                        .relative()
                        .child(
                            ListRow::new("floating")
                                .child(Icon::new(IconName::FileText).size(px(14.)))
                                .child("Departure"),
                        )
                        .child(InlineField::new(&self.floating).floating()),
                ),
        )
    }
}
