use std::time::Duration;

use egpui::{ActiveTheme, OTPCard, OTPCardStatus, TailwindText};
use gpui::{AnyView, App, Context, Entity, Window, div, prelude::*, px};

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(OTPCardPage::new).into()
}

struct OTPCardPage {
    card: Entity<OTPCard>,
}

impl OTPCardPage {
    fn new(cx: &mut Context<Self>) -> Self {
        let page = cx.weak_entity();
        let card = cx.new(|_| {
            OTPCard::new()
                .on_complete(move |code, _, cx| {
                    let status = match code {
                        "11111" => OTPCardStatus::Success,
                        _ => OTPCardStatus::Error,
                    };
                    page.update(cx, |_, cx| {
                        cx.spawn(async move |page, cx| {
                            cx.background_executor().timer(Duration::from_millis(900)).await;
                            page.update(cx, |page, cx| {
                                page.card.update(cx, |card, cx| card.set_status(status, cx));
                            })
                        })
                        .detach();
                    })
                    .ok();
                })
                .on_help(|_, _| {})
        });
        Self { card }
    }
}

impl Render for OTPCardPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w_full()
            .py(px(32.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(12.))
            .child(div().w(px(356.)).child(self.card.clone()))
            .child(
                div()
                    .tw_text_xs()
                    .text_color(cx.theme().text_secondary)
                    .child("Try 11111 for success or 22222 for error"),
            )
    }
}
