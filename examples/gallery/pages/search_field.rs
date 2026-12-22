use egpui::{SearchField, TextInput};
use gpui::{AnyView, App, AppContext as _, Context, Entity, Window, div, prelude::*, px};

pub fn build(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let input = cx.new(|cx| TextInput::new(window, cx).placeholder("Search").text_size(px(13.)));
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        SearchFieldPage { input }
    })
    .into()
}

struct SearchFieldPage {
    input: Entity<TextInput>,
}

impl Render for SearchFieldPage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w_full()
            .py_12()
            .flex()
            .justify_center()
            .child(div().w(px(220.)).child(SearchField::new(&self.input)))
    }
}
