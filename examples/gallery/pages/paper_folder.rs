use egpui::{Icon, IconButton, IconName, PaperFolder, PaperFolderSwatch, PaperFolderTone};
use gpui::{AnyView, App, AppContext as _, Context, FontWeight, Window, div, prelude::*, px, rgb};

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| PaperFolderPage).into()
}

struct PaperFolderPage;

impl Render for PaperFolderPage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let folders = PaperFolderTone::ALL.into_iter().enumerate().map(|(index, tone)| {
            PaperFolder::new(("folder", index), tone)
                .text("The smell of the tide came up the stairs of the station before she had gone down them.")
                .on_click(|_, _, _| {})
                .action(IconButton::new(("menu", index), Icon::new(IconName::Ellipsis), "Menu").color(rgb(0xe6e6ea)))
                .child(
                    div()
                        .text_size(px(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("A Town by the Sea"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(PaperFolderSwatch::new(tone))
                        .child("12,345 words"),
                )
        });
        div()
            .w_full()
            .py_12()
            .flex()
            .flex_wrap()
            .justify_center()
            .gap(px(34.))
            .children(folders)
    }
}
