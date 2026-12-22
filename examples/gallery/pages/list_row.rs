use egpui::{ActiveTheme, Icon, IconButton, IconName, ListRow};
use gpui::{AnyView, App, AppContext as _, Context, Window, div, prelude::*, px};

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| ListRowPage { selected: 0 }).into()
}

struct ListRowPage {
    selected: usize,
}

impl Render for ListRowPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().text_muted;
        let rows = ["Opening", "The letter", "Departure"]
            .into_iter()
            .enumerate()
            .map(|(index, name)| {
                let selected = index == self.selected;
                ListRow::new(("row", index))
                    .selected(selected)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.selected = index;
                        cx.notify();
                    }))
                    .child(Icon::new(IconName::FileText).size(px(14.)).color(muted))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .map(|row| {
                        let add = IconButton::new("add", Icon::new(IconName::Plus), "Add");
                        if selected {
                            row.trailing(add)
                        } else {
                            row.trailing_on_hover(add)
                        }
                    })
            });
        div().w_full().py_12().flex().justify_center().child(
            div()
                .w(px(220.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .text_size(px(13.))
                .children(rows),
        )
    }
}
