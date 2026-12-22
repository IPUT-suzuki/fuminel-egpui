use egpui::{ActiveTheme, Icon, IconName, PopupMenu, PopupMenuItem};
use gpui::{
    AnyView, App, AppContext as _, Context, MouseButton, MouseDownEvent, Pixels, Point, SharedString, Window, div,
    prelude::*, px,
};

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| PopupMenuPage {
        menu: None,
        chosen: "Right-click here".into(),
    })
    .into()
}

struct PopupMenuPage {
    menu: Option<Point<Pixels>>,
    chosen: SharedString,
}

impl Render for PopupMenuPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = cx.entity();
        let item = |label: &'static str, icon: IconName| {
            let page = page.clone();
            PopupMenuItem::new(label).icon(Icon::new(icon)).on_select(move |_, cx| {
                page.update(cx, |page, cx| {
                    page.chosen = label.into();
                    cx.notify();
                })
            })
        };
        let menu = self.menu.map(|position| {
            PopupMenu::new("menu", position)
                .heading("This tab")
                .item(PopupMenuItem::new("Move").icon(Icon::new(IconName::Columns2)).submenu([
                    item("To the left", IconName::ArrowLeft),
                    item("To the right", IconName::ArrowRight),
                ]))
                .item(item("Copy to the right", IconName::Copy).disabled(true))
                .separator()
                .item(item("Pinned", IconName::Pin).checked(true))
                .item(item("Close", IconName::X))
                .on_close({
                    let page = page.clone();
                    move |_, cx| {
                        page.update(cx, |page, cx| {
                            page.menu = None;
                            cx.notify();
                        })
                    }
                })
        });
        div().w_full().py_12().flex().justify_center().children(menu).child(
            div()
                .w(px(480.))
                .h(px(200.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .border_1()
                .border_color(cx.theme().border)
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|page, event: &MouseDownEvent, _, cx| {
                        page.menu = Some(event.position);
                        cx.notify();
                    }),
                )
                .child(self.chosen.clone()),
        )
    }
}
