use web_time::{Duration, SystemTime, UNIX_EPOCH};

use egpui::MoneyCard;
use egpui::money_card::{Avatar, Transaction, default_contacts, default_user};
use gpui::{AnyView, App, Context, Entity, SharedString, Window, div, prelude::*, px, rgb};

use super::{page, section};

pub fn build(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| MoneyCardPage::new(window, cx)).into()
}

struct MoneyCardPage {
    demo: Entity<MoneyCard>,
    wired: Entity<MoneyCard>,
    balance: f64,
    transactions: Vec<Transaction>,
    next_id: u64,
}

/// `round2`
fn round2(value: f64) -> f64 {
    (value * 100.).round() / 100.
}

/// January 17th of this year at 20:12 (in UTC: the gallery cannot tell the local time zone).
fn january_17() -> SystemTime {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    // The first second of this year in UTC, from the days since 1970.
    let mut year_start = 0u64;
    let mut year = 1970u64;
    loop {
        let leap = (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
        let length = if leap { 366 } else { 365 } * 86_400;
        if year_start + length > now {
            break;
        }
        year_start += length;
        year += 1;
    }
    UNIX_EPOCH + Duration::from_secs(year_start + 16 * 86_400 + 20 * 3600 + 12 * 60)
}

impl MoneyCardPage {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // easyui.site's demo (`money-card.demo.tsx`): the defaults.
        let demo = cx.new(|cx| MoneyCard::new(window, cx));

        // `MoneyCardDemo` at the end of `MoneyCard.tsx`: the page owns the balance and the transactions.
        let transactions = vec![Transaction::new("t0", "Dribbble Pro", january_17(), -60.).icon(Avatar::Ball)];
        let page = cx.entity().downgrade();
        let (on_send, on_request) = (page.clone(), page);
        let wired = cx.new(|cx| {
            MoneyCard::new(window, cx)
                .user(default_user())
                .balance(52002.5)
                .contacts(default_contacts())
                .transactions(transactions.clone())
                .payment_link(Some("pay.example/ana"))
                .on_send(move |request, _, cx| {
                    let (page, request) = (on_send.clone(), request.clone());
                    cx.spawn(async move |cx| {
                        // API call simulation
                        cx.background_executor().timer(Duration::from_millis(900)).await;
                        page.update(cx, |page, cx| {
                            if request.amount > page.balance {
                                return Err(SharedString::from("Insufficient funds"));
                            }
                            let title = format!("To {}", request.contact.name);
                            page.record(title, request.contact.avatar.clone(), -request.amount, cx);
                            Ok(())
                        })
                        .unwrap_or(Ok(()))
                    })
                })
                .on_request(move |request, _, cx| {
                    let (page, request) = (on_request.clone(), request.clone());
                    cx.spawn(async move |cx| {
                        cx.background_executor().timer(Duration::from_millis(700)).await;
                        let (later, request) = (page.clone(), request.clone());
                        cx.spawn(async move |cx| {
                            cx.background_executor().timer(Duration::from_millis(2600)).await;
                            later
                                .update(cx, |page, cx| {
                                    let title = format!("From {}", request.contact.name);
                                    page.record(title, request.contact.avatar.clone(), request.amount, cx);
                                })
                                .ok();
                        })
                        .detach();
                        Ok(())
                    })
                })
        });
        Self {
            demo,
            wired,
            balance: 52002.5,
            transactions,
            next_id: 1,
        }
    }

    /// `record`: a transaction at the top, and the balance after it.
    fn record(&mut self, title: String, icon: Avatar, amount: f64, cx: &mut Context<Self>) {
        self.balance = round2(self.balance + amount);
        let id = format!("tx-{}", self.next_id);
        self.next_id += 1;
        self.transactions
            .insert(0, Transaction::new(id, title, SystemTime::now(), amount).icon(icon));
        let (balance, transactions) = (self.balance, self.transactions.clone());
        self.wired.update(cx, |card, cx| {
            card.set_balance(balance, cx);
            card.set_transactions(transactions, cx);
        });
    }
}

impl Render for MoneyCardPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        page()
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .py_6()
                    .child(self.demo.clone()),
            )
            .child(section(
                "MoneyCardDemo: the wiring example in MoneyCard.tsx (sends, and requests paid 2.6s later)",
                cx,
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(0xf0f0f1))
                    .p(px(32.))
                    .child(self.wired.clone()),
            ))
    }
}
