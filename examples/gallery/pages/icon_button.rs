use egpui::{Icon, IconButton, IconButtonSize, IconName};
use gpui::{AnyView, App, AppContext as _, Context, Window, div, prelude::*};

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| IconButtonPage { open: true }).into()
}

struct IconButtonPage {
    open: bool,
}

impl Render for IconButtonPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .py_12()
            .flex()
            .items_center()
            .justify_center()
            .gap_4()
            .child(IconButton::new("close", Icon::new(IconName::X), "Close").size(IconButtonSize::Sm))
            .child(
                div().w_40().flex().child(
                    IconButton::new("write", Icon::new(IconName::BookOpen), "Write")
                        .size(IconButtonSize::Lg)
                        .labeled(true),
                ),
            )
            .child(IconButton::new("add", Icon::new(IconName::Plus), "Add"))
            .child(
                IconButton::new("panel", Icon::new(IconName::PanelLeft), "Toggle the panel")
                    .size(IconButtonSize::Lg)
                    .selected(self.open)
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.open = !page.open;
                        cx.notify();
                    })),
            )
    }
}
