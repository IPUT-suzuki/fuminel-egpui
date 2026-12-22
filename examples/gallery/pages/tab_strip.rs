use egpui::{ActiveTheme, Icon, IconButton, IconName, TabStrip, TabStripHandle, TabStripItem};
use gpui::{AnyView, App, AppContext as _, Context, Window, div, prelude::*, px};

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| TabStripPage {
        tabs: vec![1, 2, 3],
        next: 4,
        shown: 0,
        handle: TabStripHandle::new(),
    })
    .into()
}

struct TabStripPage {
    tabs: Vec<usize>,
    next: usize,
    shown: usize,
    handle: TabStripHandle,
}

impl Render for TabStripPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let tabs = self.tabs.iter().map(|number| {
            TabStripItem::new(("tab", *number), format!("Chapter {number}")).icon(Icon::new(IconName::FileText))
        });
        let strip = TabStrip::new("tabs", &self.handle)
            .tabs(tabs)
            .selected(self.shown)
            .on_select(cx.listener(|page, index: &usize, _, cx| {
                page.shown = *index;
                page.handle.reveal(*index);
                cx.notify();
            }))
            .on_close(cx.listener(|page, index: &usize, _, cx| {
                page.tabs.remove(*index);
                if *index < page.shown || page.shown == page.tabs.len() {
                    page.shown = page.shown.saturating_sub(1);
                }
                cx.notify();
            }))
            .trailing(
                IconButton::new("add", Icon::new(IconName::Plus), "New tab").on_click(cx.listener(|page, _, _, cx| {
                    page.tabs.push(page.next);
                    page.next += 1;
                    page.shown = page.tabs.len() - 1;
                    page.handle.reveal(page.shown);
                    cx.notify();
                })),
            );
        div()
            .w_full()
            .py_12()
            .child(div().h(px(36.)).bg(theme.surface_raised).child(strip))
            .child(div().h(px(120.)).bg(theme.bg))
    }
}
