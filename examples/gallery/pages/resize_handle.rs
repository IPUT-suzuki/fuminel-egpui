use egpui::{ActiveTheme, ResizeHandle};
use gpui::{AnyView, App, AppContext as _, Bounds, Context, Pixels, Window, canvas, div, prelude::*, px, relative};

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| ResizeHandlePage {
        ratio: 0.4,
        area: Bounds::default(),
    })
    .into()
}

struct ResizeHandlePage {
    ratio: f32,
    area: Bounds<Pixels>,
}

impl Render for ResizeHandlePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let page = cx.entity();
        div().w_full().py_12().flex().justify_center().child(
            div()
                .relative()
                .w(px(480.))
                .h(px(200.))
                .flex()
                .rounded(px(8.))
                .border_1()
                .border_color(theme.border)
                .child(
                    canvas(
                        move |bounds, _, cx| page.update(cx, |page, _| page.area = bounds),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .child(
                    div()
                        .w(relative(self.ratio))
                        .h_full()
                        .p_4()
                        .border_r_1()
                        .border_color(theme.border)
                        .child("Left"),
                )
                .child(div().flex_1().min_w_0().p_4().child("Right"))
                .child(
                    ResizeHandle::from_left("seam", relative(self.ratio)).on_drag(cx.listener(
                        |page, x: &Pixels, _, cx| {
                            page.ratio = ((*x - page.area.left()) / page.area.size.width).clamp(0.2, 0.8);
                            cx.notify();
                        },
                    )),
                ),
        )
    }
}
