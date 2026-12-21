//! A single GPUI window renders the same examples as the desktop gallery.
#[path = "../../examples/gallery/pages/mod.rs"]
mod pages;

use egpui::{ActiveTheme, Theme};
use gpui::{
    AnyView, App, AsyncApp, Context, FocusHandle, WeakEntity, Window, WindowOptions, div, prelude::*, px, relative,
};
use std::cell::RefCell;
use wasm_bindgen::prelude::*;

thread_local! {
    static APP: RefCell<Option<(AsyncApp, WeakEntity<Stage>)>> = const { RefCell::new(None) };
}

struct Stage {
    index: usize,
    demo: Option<AnyView>,
    focus: FocusHandle,
    painted: js_sys::Function,
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = &pages::PAGES[self.index];
        let fresh = self.demo.is_none();
        let demo = self.demo.get_or_insert_with(|| (page.build)(window, cx)).clone();
        let theme = cx.theme().clone();
        let root = div()
            .size_full()
            .font_family(theme.font_sans.clone())
            .line_height(relative(1.5))
            .text_color(theme.text_primary)
            .bg(gpui::rgb(if theme.is_dark() { 0x18181b } else { 0xf1f1f2 }));
        let compact = window.viewport_size().width < egpui::tailwind::BREAKPOINT_SM;
        if fresh {
            let painted = self.painted.clone();
            window.on_next_frame(move |_, _| {
                let _ = painted.call2(&JsValue::NULL, &page.slug.into(), &page.name.into());
            });
        }
        egpui::focus::root(root, &self.focus, cx).child(
            div().id(page.slug).size_full().overflow_y_scroll().child(
                div()
                    .relative()
                    .min_h(window.viewport_size().height)
                    .p(px(if compact { 8. } else { 32. }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(page.slug != "morphing-mega-menu", |el| el.overflow_hidden())
                    .child(div().w_full().flex().items_center().justify_center().child(demo)),
            ),
        )
    }
}

fn index(slug: &str) -> usize {
    pages::PAGES.iter().position(|p| p.slug == slug).unwrap_or(0)
}
fn theme(dark: bool) -> Theme {
    if dark { Theme::dark() } else { Theme::light() }
}

#[wasm_bindgen]
pub fn show(slug: &str, dark: bool, reset: bool) {
    if let Some((app, view)) = APP.with_borrow(Clone::clone) {
        app.update(|cx| {
            cx.set_global(theme(dark));
            let _ = view.update(cx, |stage, cx| {
                let next = index(slug);
                if reset || stage.index != next {
                    stage.index = next;
                    stage.demo = None;
                }
                cx.notify();
            });
            cx.refresh_windows();
        });
    }
}

#[wasm_bindgen]
pub fn start(slug: String, dark: bool, painted: js_sys::Function) {
    gpui_platform::web_init();
    gpui_platform::single_threaded_web()
        .with_assets(egpui::Assets)
        .run(move |cx: &mut App| {
            egpui::init(cx);
            let client = gpui_platform_web::FetchHttpClient::new(cx.foreground_executor().to_send())
                .with_credentials(gpui_platform_web::FetchCredentials::Omit);
            cx.set_http_client(std::sync::Arc::new(client));
            cx.set_global(theme(dark));
            let app = cx.to_async();
            let opening = cx.open_window(WindowOptions::default(), move |window, cx| {
                let focus = cx.focus_handle();
                window.focus(&focus, cx);
                let stage = cx.new(|cx| {
                    cx.on_focus_lost(window, |stage: &mut Stage, window, cx| window.focus(&stage.focus, cx))
                        .detach();
                    Stage {
                        index: index(&slug),
                        demo: None,
                        focus,
                        painted,
                    }
                });
                APP.set(Some((app, stage.downgrade())));
                stage
            });
            cx.spawn(async move |_| {
                opening.await.expect("Open GPUI preview");
            })
            .detach();
        });
}
