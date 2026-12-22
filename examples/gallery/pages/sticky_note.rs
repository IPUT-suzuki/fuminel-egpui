use egpui::{
    ActiveTheme, StickyNote, StickyNotePile, StickyNotePileEdge, StickyNoteSide, StickyNoteSwatch, StickyNoteTab,
    StickyNoteTone,
};
use gpui::{AnyView, App, AppContext as _, Context, Window, div, prelude::*, px};

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| StickyNotePage {
        tone: StickyNoteTone::Yellow,
        open: false,
    })
    .into()
}

struct StickyNotePage {
    tone: StickyNoteTone,
    open: bool,
}

impl Render for StickyNotePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().w_full().py_12().flex().justify_center().child(
            div()
                .relative()
                .w(px(520.))
                .h(px(260.))
                .overflow_hidden()
                .border_1()
                .border_color(cx.theme().border)
                .child(
                    StickyNoteTab::new("tab", self.tone, StickyNoteSide::Left, "The letter")
                        .open(self.open)
                        .on_press(cx.listener(|page, _, _, cx| {
                            page.open = !page.open;
                            cx.notify();
                        }))
                        .absolute()
                        .top(px(24.)),
                )
                .child(
                    StickyNote::new("note", self.tone)
                        .absolute()
                        .left(px(180.))
                        .top(px(40.))
                        .w(px(208.))
                        .h(px(176.))
                        .p(px(12.))
                        .gap(px(8.))
                        .shadow_md()
                        .child("Take one from the pile.")
                        .child(StickyNoteSwatch::new(self.tone)),
                )
                .child(
                    StickyNotePile::new("pile", StickyNotePileEdge::Right)
                        .on_press({
                            let page = cx.entity();
                            move |&index, _, _, cx| {
                                page.update(cx, |page, cx| {
                                    page.tone = StickyNoteTone::ALL[index];
                                    cx.notify();
                                });
                            }
                        })
                        .absolute()
                        .right_0()
                        .top(px(43.)),
                ),
        )
    }
}
