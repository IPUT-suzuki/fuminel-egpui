//! EasyUI's Payment Status (<https://easyui.site/components/payment-status>): a card of where a payment stands
//! (processing, verifying, succeeded, failed or refunded), with the transaction's details and its receipt when it went
//! through, and a way to try again when it failed.
//!
//! The parent says the [`PaymentLifecycleStatus`]; the card animates its badge when the status changes, and the
//! details (or the failed payment's buttons) leave before the next ones come, as `AnimatePresence mode="wait"` does.
//!
//! # EasyUI との違い
//!
//! - The spinners of `processing` and `verifying` are drawn with `canvas` (a faint ring and a bright quarter at its
//!   top, turning): GPUI cannot turn a `div`.
//! - The badges' `scale` (0.8 to 1) is drawn by changing their size, and their icon's, around their middle.
//! - Download, without [`PaymentStatus::on_download_receipt`], asks where to save `receipt-<id>.txt` (a browser saves
//!   it to its downloads by itself).
//! - `date` is text: GPUI has no `Date` to format.
//! - No `title` tooltips.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnimationExt, AnyElement, App, ClipboardItem, ElementId, Entity, FontWeight, Hsla, IntoElement, ParentElement,
    PathBuilder, Pixels, Refineable, RenderOnce, SharedString, StyleRefinement, Styled, Task, Window, canvas, div,
    point, prelude::*, px, rgb,
};

use crate::focus::{is_focus_visible, keyed_focus};
use crate::icon::{Icon, IconName};
use crate::layout;
use crate::motion::{self, Easing, Spring, Transition, Tween, lerp};
use crate::overlay::{Ring, arc_points, child_id, focus_rings};
use crate::tailwind::TailwindShadow;
use crate::tailwind::TailwindText;
use crate::tailwind::{BREAKPOINT_SM, EMERALD_400, EMERALD_500, ROSE_400, ROSE_500, SKY_400, WHITE};
use crate::text::TrackedText;
use crate::theme::{ActiveTheme, Theme, shadow};

/// Where a payment stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum PaymentLifecycleStatus {
    /// Being sent to the payment provider.
    #[default]
    Processing,
    /// Being checked.
    Verifying,
    /// Went through.
    Success,
    /// Was declined.
    Failed,
    /// Was paid back.
    Refunded,
}

impl PaymentLifecycleStatus {
    fn name(self) -> &'static str {
        match self {
            Self::Processing => "processing",
            Self::Verifying => "verifying",
            Self::Success => "success",
            Self::Failed => "failed",
            Self::Refunded => "refunded",
        }
    }
}

/// A line of a [`PaymentStatus`]'s receipt.
#[derive(Clone, Debug, PartialEq)]
pub struct PaymentReceiptItem {
    /// What was bought.
    pub name: SharedString,
    /// How many (none: not shown, counted as 1 in the downloaded receipt).
    pub quantity: Option<u32>,
    /// Its price, as text.
    pub price: SharedString,
}

impl PaymentReceiptItem {
    /// A line of one `name` at `price`.
    pub fn new(name: impl Into<SharedString>, price: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            quantity: Some(1),
            price: price.into(),
        }
    }

    /// How many.
    pub fn quantity(mut self, quantity: Option<u32>) -> Self {
        self.quantity = quantity;
        self
    }
}

/// The amount of a [`PaymentStatus`]: text, or a number shown with 2 decimals.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum PaymentAmount {
    /// Shown as it is, after the currency unless it starts with it.
    Text(SharedString),
    /// Shown after the currency with 2 decimals.
    Number(f64),
}

impl From<&'static str> for PaymentAmount {
    fn from(text: &'static str) -> Self {
        Self::Text(text.into())
    }
}

impl From<String> for PaymentAmount {
    fn from(text: String) -> Self {
        Self::Text(text.into())
    }
}

impl From<SharedString> for PaymentAmount {
    fn from(text: SharedString) -> Self {
        Self::Text(text)
    }
}

impl From<f64> for PaymentAmount {
    fn from(number: f64) -> Self {
        Self::Number(number)
    }
}

/// EasyUI's `formattedAmount`.
fn format_amount(amount: &PaymentAmount, currency: &str) -> String {
    match amount {
        PaymentAmount::Number(number) => format!("{currency}{number:.2}"),
        PaymentAmount::Text(text) if text.starts_with(currency) => text.to_string(),
        PaymentAmount::Text(text) => format!("{currency}{text}"),
    }
}

type Callback = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// A card of a payment's status. See the [module](self).
#[derive(IntoElement)]
pub struct PaymentStatus {
    id: ElementId,
    status: PaymentLifecycleStatus,
    amount: PaymentAmount,
    currency: SharedString,
    transaction_id: SharedString,
    date: SharedString,
    payment_method: SharedString,
    last4: SharedString,
    error_message: SharedString,
    refund_reason: SharedString,
    items: Vec<PaymentReceiptItem>,
    merchant_name: SharedString,
    on_retry: Option<Callback>,
    on_change_payment_method: Option<Callback>,
    on_download_receipt: Option<Callback>,
    on_view_receipt: Option<Callback>,
    style: StyleRefinement,
}

impl PaymentStatus {
    /// A card of EasyUI's sample payment, processing. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            status: PaymentLifecycleStatus::default(),
            amount: "$149.00".into(),
            currency: "$".into(),
            transaction_id: "tx_9842a8d11c7f".into(),
            date: "Today at 3:42 PM".into(),
            payment_method: "Apple Pay".into(),
            last4: "4242".into(),
            error_message: "Payment couldn't be completed. Your card issuer declined the request.".into(),
            refund_reason: "Refunded to original payment method within 3–5 business days.".into(),
            items: vec![
                PaymentReceiptItem::new("EasyUI Pro Team Plan", "$129.00"),
                PaymentReceiptItem::new("Priority Support Add-on", "$20.00"),
            ],
            merchant_name: "EasyUI Cloud".into(),
            on_retry: None,
            on_change_payment_method: None,
            on_download_receipt: None,
            on_view_receipt: None,
            style: StyleRefinement::default(),
        }
    }

    /// Where the payment stands.
    pub fn status(mut self, status: PaymentLifecycleStatus) -> Self {
        self.status = status;
        self
    }

    /// How much was paid ("$149.00").
    pub fn amount(mut self, amount: impl Into<PaymentAmount>) -> Self {
        self.amount = amount.into();
        self
    }

    /// The currency's code or sign, put before the amount ("$").
    pub fn currency(mut self, currency: impl Into<SharedString>) -> Self {
        self.currency = currency.into();
        self
    }

    /// The transaction's reference; its first 14 characters are shown.
    pub fn transaction_id(mut self, id: impl Into<SharedString>) -> Self {
        self.transaction_id = id.into();
        self
    }

    /// When it was paid, as text ("Today at 3:42 PM").
    pub fn date(mut self, date: impl Into<SharedString>) -> Self {
        self.date = date.into();
        self
    }

    /// How it was paid ("Apple Pay").
    pub fn payment_method(mut self, method: impl Into<SharedString>) -> Self {
        self.payment_method = method.into();
        self
    }

    /// The last 4 digits of the card or account ("4242"; empty: not shown).
    pub fn last4(mut self, last4: impl Into<SharedString>) -> Self {
        self.last4 = last4.into();
        self
    }

    /// What a failed payment says.
    pub fn error_message(mut self, message: impl Into<SharedString>) -> Self {
        self.error_message = message.into();
        self
    }

    /// What a refunded payment says.
    pub fn refund_reason(mut self, reason: impl Into<SharedString>) -> Self {
        self.refund_reason = reason.into();
        self
    }

    /// The receipt's lines.
    pub fn items(mut self, items: impl IntoIterator<Item = PaymentReceiptItem>) -> Self {
        self.items = items.into_iter().collect();
        self
    }

    /// Who was paid ("EasyUI Cloud").
    pub fn merchant_name(mut self, name: impl Into<SharedString>) -> Self {
        self.merchant_name = name.into();
        self
    }

    /// Runs on Try Again (failed).
    pub fn on_retry(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_retry = Some(Rc::new(handler));
        self
    }

    /// Runs on Change Payment Method (failed).
    pub fn on_change_payment_method(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_change_payment_method = Some(Rc::new(handler));
        self
    }

    /// Runs on Download in place of saving the receipt as text.
    pub fn on_download_receipt(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_download_receipt = Some(Rc::new(handler));
        self
    }

    /// Runs on View Receipt and Hide Details, after the receipt shows or hides.
    pub fn on_view_receipt(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_view_receipt = Some(Rc::new(handler));
        self
    }
}

impl Styled for PaymentStatus {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Block {
    Details,
    Failed,
}

#[derive(Default)]
struct PaymentState {
    block: Option<Block>,
    receipt: bool,
    receipt_height: Pixels,
    copied: Option<Task<()>>,
}

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

/// A spinner of a `diameter` circle with a 1px border, `track` all round and `head` on its top quarter, turned by
/// `turn` (0 to 1).
fn paint_spinner(bounds: gpui::Bounds<Pixels>, turn: f32, track: Hsla, head: Hsla, window: &mut Window) {
    let center = bounds.center();
    let radius = bounds.size.width / 2. - px(0.5);
    let mut ring = PathBuilder::stroke(px(1.));
    ring.add_polygon(&arc_points(center, radius, 0., std::f32::consts::TAU), true);
    if let Ok(path) = ring.build() {
        window.paint_path(path, track);
    }
    let quarter = std::f32::consts::FRAC_PI_2;
    let mut top = PathBuilder::stroke(px(1.));
    top.add_polygon(
        &arc_points(
            center,
            radius,
            -3. * quarter / 2. + turn * std::f32::consts::TAU,
            quarter,
        ),
        false,
    );
    if let Ok(path) = top.build() {
        window.paint_path(path, head);
    }
}

/// The check mark `M20 6L9 17l-5-5` (24-unit box, 2.5 wide, round ends) drawn up to `drawn` (0 to 1) of its length.
fn paint_check(bounds: gpui::Bounds<Pixels>, drawn: f32, color: Hsla, window: &mut Window) {
    if drawn <= 0. {
        return;
    }
    let unit = bounds.size.width / 24.;
    let at = |x: f32, y: f32| bounds.origin + point(unit * x, unit * y);
    let corners = [(20., 6.), (9., 17.), (4., 12.)];
    let lengths = [(11f32 * 11. * 2.).sqrt(), (5f32 * 5. * 2.).sqrt()];
    let mut left = (lengths[0] + lengths[1]) * drawn.min(1.);
    let mut points = vec![at(corners[0].0, corners[0].1)];
    for (i, length) in lengths.iter().enumerate() {
        let (from, to) = (corners[i], corners[i + 1]);
        let part = (left / length).min(1.);
        points.push(at(lerp(from.0, to.0, part), lerp(from.1, to.1, part)));
        left -= length;
        if left <= 0. {
            break;
        }
    }
    let width = unit * 2.5;
    let mut line = PathBuilder::stroke(width);
    line.add_polygon(&points, false);
    if let Ok(path) = line.build() {
        window.paint_path(path, color);
    }
    for point in &points {
        let mut dot = PathBuilder::fill();
        dot.add_polygon(&arc_points(*point, width / 2., 0., std::f32::consts::TAU), true);
        if let Ok(path) = dot.build() {
            window.paint_path(path, color);
        }
    }
}

fn badge(
    status: PaymentLifecycleStatus,
    id: &ElementId,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let raised = |element: gpui::Div| {
        element
            .rounded_full()
            .bg(theme.surface_raised)
            .border_1()
            .border_color(theme.border)
            .flex()
            .items_center()
            .justify_center()
    };
    match status {
        PaymentLifecycleStatus::Processing | PaymentLifecycleStatus::Verifying => {
            let verifying = status == PaymentLifecycleStatus::Verifying;
            let (period, inset, track, head) = if verifying {
                (1., px(4.), hex(SKY_400).opacity(0.4), hex(SKY_400))
            } else {
                (1.2, px(0.), hex(WHITE).opacity(0.3), hex(WHITE))
            };
            let icon = if verifying {
                Icon::new(IconName::ShieldCheck).size(px(24.)).color(hex(SKY_400))
            } else {
                Icon::new(IconName::CreditCard).size(px(20.)).color(theme.text_subtle)
            };
            raised(div().relative().size(px(56.)))
                .child(div().absolute().inset(inset).with_animation(
                    child_id(id, ["spin-processing", "spin-verifying"][verifying as usize]),
                    gpui::Animation::new(Duration::from_secs_f32(period)).repeat(),
                    move |spinner, turn| {
                        spinner.child(
                            canvas(
                                |_, _, _| {},
                                move |bounds, _, window, _| paint_spinner(bounds, turn, track, head, window),
                            )
                            .size_full(),
                        )
                    },
                ))
                .child(icon)
                .into_any_element()
        }
        _ => {
            let scale = motion::animate_from(
                window,
                cx,
                child_id(
                    id,
                    ["badge-success", "badge-failed", "badge-refunded"][match status {
                        PaymentLifecycleStatus::Success => 0,
                        PaymentLifecycleStatus::Failed => 1,
                        _ => 2,
                    }],
                ),
                0.,
                1.,
                Spring::SNAPPY,
            );
            let size = 56. * lerp(0.8, 1., scale);
            let circle = div()
                .absolute()
                .left(px((56. - size) / 2.))
                .top(px((56. - size) / 2.))
                .size(px(size))
                .opacity(scale.clamp(0., 1.))
                .rounded_full()
                .border_1()
                .flex()
                .items_center()
                .justify_center();
            let icon_size = |base: f32| px(base * size / 56.);
            let circle = match status {
                PaymentLifecycleStatus::Success => {
                    let drawn = motion::animate_from(
                        window,
                        cx,
                        child_id(id, "check"),
                        0.,
                        1.,
                        Transition::from(Tween::new(0.4, Easing::EASE_OUT)).delay(0.1),
                    );
                    let color = hex(EMERALD_400);
                    circle
                        .bg(hex(EMERALD_500).opacity(0.1))
                        .border_color(hex(EMERALD_500).opacity(0.3))
                        .child(
                            canvas(
                                |_, _, _| {},
                                move |bounds, _, window, _| paint_check(bounds, drawn, color, window),
                            )
                            .size(icon_size(28.)),
                        )
                }
                PaymentLifecycleStatus::Failed => circle
                    .bg(hex(ROSE_500).opacity(0.1))
                    .border_color(hex(ROSE_500).opacity(0.3))
                    .child(
                        Icon::new(IconName::CircleAlert)
                            .size(icon_size(28.))
                            .color(hex(ROSE_400)),
                    ),
                _ => circle.bg(theme.surface_raised).border_color(theme.border).child(
                    Icon::new(IconName::RotateCcw)
                        .size(icon_size(24.))
                        .color(theme.text_subtle),
                ),
            };
            div().relative().size(px(56.)).child(circle).into_any_element()
        }
    }
}

/// `button` as a browser's `<button>` with `focus-ring`: a tab stop (kept under its `id`), outlined when a key moved
/// the focus to it. Its corners are `radius` and its border `border` wide.
fn focus_ring_button(
    button: gpui::Stateful<gpui::Div>,
    id: &ElementId,
    radius: Pixels,
    border: f32,
    window: &mut Window,
    cx: &mut App,
) -> gpui::Stateful<gpui::Div> {
    let focus = keyed_focus(window, cx, child_id(id, "focus"), true);
    let visible = is_focus_visible(&focus, window, cx);
    let ring = Ring::focus_ring(cx.theme());
    button
        .track_focus(&focus)
        .children(focus_rings(visible, radius, border, &[ring]))
}

/// A secondary button: raised, lighter on hover.
fn secondary_button(id: ElementId, theme: &Theme, window: &mut Window, cx: &mut App) -> gpui::Stateful<gpui::Div> {
    let button = div()
        .id(id.clone())
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme.rounded_lg())
        .bg(theme.surface_raised)
        .border_1()
        .border_color(theme.border)
        .hover(|style| {
            style
                .bg(theme.surface)
                .border_color(theme.border_hover)
                .text_color(theme.text_primary)
        })
        .tw_text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_secondary)
        .cursor_pointer();
    focus_ring_button(button, &id, theme.rounded_lg(), 1., window, cx)
}

fn save_receipt(text: String, transaction_id: &str, cx: &mut App) {
    let directory = std::env::var_os("HOME")
        .map(|home| std::path::PathBuf::from(home).join("Downloads"))
        .unwrap_or_else(|| ".".into());
    let path = cx.prompt_for_new_path(&directory, Some(&format!("receipt-{transaction_id}.txt")));
    cx.spawn(async move |_| {
        if let Ok(Ok(Some(path))) = path.await {
            std::fs::write(path, text).ok();
        }
    })
    .detach();
}

impl PaymentStatus {
    fn receipt_text(&self, amount: &str) -> String {
        let items: Vec<String> = self
            .items
            .iter()
            .map(|item| format!("- {} ({}x): {}", item.name, item.quantity.unwrap_or(1), item.price))
            .collect();
        format!(
            "RECEIPT - {}\nTransaction ID: {}\nDate: {}\nPayment Method: {} (•••• {})\nAmount: {}\nStatus: {}\nItems:\n{}\n",
            self.merchant_name,
            self.transaction_id,
            self.date,
            self.payment_method,
            self.last4,
            amount,
            self.status.name().to_uppercase(),
            items.join("\n"),
        )
    }

    fn details(
        &self,
        state: &Entity<PaymentState>,
        amount: &str,
        window: &mut Window,
        cx: &mut App,
        theme: &Theme,
    ) -> impl IntoElement + use<> {
        let id = &self.id;
        let (receipt_open, receipt_height, copied) = {
            let state = state.read(cx);
            (state.receipt, state.receipt_height, state.copied.is_some())
        };
        let row = |label: &'static str| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .py_1()
                .child(div().text_color(theme.text_secondary).child(label))
        };

        let short: String = self.transaction_id.chars().take(14).collect();
        let copy = {
            let state = state.clone();
            let transaction_id = self.transaction_id.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                cx.write_clipboard(
                    gpui::ClipboardKind::Standard,
                    ClipboardItem::new_string(transaction_id.to_string()),
                );
                let target = state.clone();
                let task = window.spawn(cx, async move |cx| {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                    target.update(cx, |state, cx| {
                        state.copied = None;
                        cx.notify();
                    });
                });
                state.update(cx, |state, cx| {
                    state.copied = Some(task);
                    cx.notify();
                });
            }
        };
        let copy_id = child_id(id, "copy-id");
        let copy_button = div()
            .id(copy_id.clone())
            .flex()
            .items_center()
            .gap_1()
            .font_family(theme.font_mono.clone())
            .text_color(theme.text_secondary)
            .hover(|style| style.text_color(theme.text_primary))
            .px_1p5()
            .py_0p5()
            .rounded(theme.rounded())
            .bg(theme.surface_raised)
            .border_1()
            .border_color(theme.border)
            .cursor_pointer()
            .on_click(copy)
            .child(format!("{short}..."))
            .child(if copied {
                Icon::new(IconName::Check).size(px(12.)).color(hex(EMERALD_400))
            } else {
                Icon::new(IconName::Copy).size(px(12.)).color(theme.text_subtle)
            });
        let copy_button = focus_ring_button(copy_button, &copy_id, theme.rounded(), 1., window, cx);

        let method = if self.last4.is_empty() {
            format!("{} ", self.payment_method)
        } else {
            format!("{} (•••• {})", self.payment_method, self.last4)
        };

        let view = {
            let state = state.clone();
            let on_view = self.on_view_receipt.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                state.update(cx, |state, cx| {
                    state.receipt = !state.receipt;
                    cx.notify();
                });
                if let Some(on_view) = &on_view {
                    on_view(window, cx);
                }
            }
        };
        let download = {
            let on_download = self.on_download_receipt.clone();
            let text = self.receipt_text(amount);
            let transaction_id = self.transaction_id.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| match &on_download {
                Some(on_download) => on_download(window, cx),
                None => save_receipt(text.clone(), &transaction_id, cx),
            }
        };
        let actions = div()
            .pt_4()
            .border_t_1()
            .border_color(theme.border)
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                secondary_button(child_id(id, "view-receipt"), theme, window, cx)
                    .flex_1()
                    .gap_1p5()
                    .px_3()
                    .py_2()
                    .on_click(view)
                    .child(Icon::new(IconName::Receipt).size(px(14.)).color(theme.text_subtle))
                    .child(if receipt_open { "Hide Details" } else { "View Receipt" }),
            )
            .child(
                secondary_button(child_id(id, "download"), theme, window, cx)
                    .flex_1()
                    .gap_1p5()
                    .px_3()
                    .py_2()
                    .on_click(download)
                    .child(Icon::new(IconName::Download).size(px(14.)).color(theme.text_subtle))
                    .child("Download"),
            );

        // `height: 0` to `auto`; the padding and the border stay (22px) when the height is below them.
        let receipt =
            motion::presence(window, cx, child_id(id, "receipt"), receipt_open, Spring::GENTLE).map(|shown| {
                let measure = layout::write_bounds(state, |state, bounds| {
                    layout::set(&mut state.receipt_height, bounds.size.height + px(2.))
                });
                let item_rows = self.items.iter().map(|item| {
                    let quantity = item
                        .quantity
                        .map(|quantity| format!("{quantity}x "))
                        .unwrap_or_default();
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .tw_text_xs()
                        .text_color(theme.text_secondary)
                        .child(format!("{quantity}{}", item.name))
                        .child(
                            div()
                                .font_family(theme.font_mono.clone())
                                .text_color(theme.text_primary)
                                .child(item.price.clone()),
                        )
                });
                let content = div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .pt_2()
                    .px_3()
                    .pb_3()
                    .flex()
                    .flex_col()
                    .child(measure)
                    .child(
                        div()
                            .mb_1()
                            .text_size(px(10.))
                            .font_family(theme.font_mono.clone())
                            .text_color(theme.text_subtle)
                            // `uppercase tracking-wider`
                            .child(TrackedText::new("ITEMIZED BREAKDOWN", 0.05)),
                    )
                    .child(div().flex().flex_col().gap_1p5().children(item_rows))
                    .child(
                        div()
                            .mt_1p5()
                            .pt_2()
                            .border_t_1()
                            .border_color(theme.border)
                            .flex()
                            .justify_between()
                            .font_weight(FontWeight::MEDIUM)
                            .tw_text_xs()
                            .text_color(theme.text_primary)
                            .child("Total Paid")
                            .child(div().font_family(theme.font_mono.clone()).child(amount.to_string())),
                    );
                div()
                    .relative()
                    .overflow_hidden()
                    .h((receipt_height * shown.max(0.)).max(px(22.)))
                    .opacity(shown.clamp(0., 1.))
                    .bg(theme.bg)
                    .rounded(theme.rounded_lg())
                    .border_1()
                    .border_color(theme.border)
                    .child(content)
            });

        div()
            .flex()
            .flex_col()
            .gap_2p5()
            .tw_text_xs()
            .child(row("Transaction ID").child(copy_button))
            .child(
                row("Date & Time").child(
                    div()
                        .font_family(theme.font_mono.clone())
                        .text_color(theme.text_primary)
                        .child(self.date.clone()),
                ),
            )
            .child(
                row("Payment Method").child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .text_color(theme.text_primary)
                        .child(Icon::new(IconName::CreditCard).size(px(14.)).color(theme.text_subtle))
                        .child(method),
                ),
            )
            .child(actions)
            .children(receipt)
    }

    fn failed_actions(&self, wide: bool, window: &mut Window, cx: &mut App, theme: &Theme) -> impl IntoElement + use<> {
        let on_retry = self.on_retry.clone();
        let on_change = self.on_change_payment_method.clone();
        let retry_id = child_id(&self.id, "retry");
        let retry = div()
            .id(retry_id.clone())
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .px_4()
            .py_2p5()
            .rounded(theme.rounded_lg())
            .bg(hex(0xfafafa))
            .hover(|style| style.bg(hex(WHITE)))
            .text_color(hex(0x050505))
            .font_weight(FontWeight::MEDIUM)
            .map(|button| if wide { button.tw_text_sm() } else { button.tw_text_xs() })
            .tw_shadow_xs()
            .cursor_pointer()
            .on_click(move |_, window, cx| {
                if let Some(on_retry) = &on_retry {
                    on_retry(window, cx);
                }
            })
            .child(Icon::new(IconName::RotateCcw).size(px(16.)).color(hex(0x050505)))
            .child("Try Again");
        let retry = focus_ring_button(retry, &retry_id, theme.rounded_lg(), 0., window, cx);
        div().flex().flex_col().gap_2().child(retry).child(
            secondary_button(child_id(&self.id, "change-method"), theme, window, cx)
                .w_full()
                .gap_2()
                .px_4()
                .py_2()
                .on_click(move |_, window, cx| {
                    if let Some(on_change) = &on_change {
                        on_change(window, cx);
                    }
                })
                .child("Change Payment Method")
                .child(Icon::new(IconName::ArrowRight).size(px(14.)).color(theme.text_subtle)),
        )
    }
}

impl RenderOnce for PaymentStatus {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let wide = window.viewport_size().width >= BREAKPOINT_SM;
        let amount = format_amount(&self.amount, &self.currency);
        let status = self.status;
        let state = window.use_keyed_state(child_id(&id, "state"), cx, |_, _| PaymentState::default());

        let (title, text): (&str, SharedString) = match status {
            PaymentLifecycleStatus::Processing => (
                "Processing Payment",
                "Securely communicating with payment provider...".into(),
            ),
            PaymentLifecycleStatus::Verifying => (
                "Verifying Transaction",
                "Confirming token authorization and anti-fraud checks...".into(),
            ),
            PaymentLifecycleStatus::Success => (
                "Payment Successful",
                format!("Your purchase with {} is confirmed.", self.merchant_name).into(),
            ),
            PaymentLifecycleStatus::Failed => ("Payment Couldn't Be Completed", self.error_message.clone()),
            PaymentLifecycleStatus::Refunded => ("Payment Refunded", self.refund_reason.clone()),
        };

        // `AnimatePresence mode="wait"`: the block on show leaves before the wanted one comes.
        let wanted = match status {
            PaymentLifecycleStatus::Success | PaymentLifecycleStatus::Refunded => Some(Block::Details),
            PaymentLifecycleStatus::Failed => Some(Block::Failed),
            _ => None,
        };
        let current = state.update(cx, |state, _| {
            if state.block.is_none() {
                state.block = wanted;
            }
            state.block
        });
        let block = current.and_then(|block| {
            let key = child_id(&id, if block == Block::Details { "details" } else { "failed" });
            match motion::presence(window, cx, key, Some(block) == wanted, Spring::GENTLE) {
                Some(shown) => Some((block, shown)),
                None => {
                    state.update(cx, |state, _| state.block = wanted);
                    window.request_animation_frame();
                    None
                }
            }
        });
        let block = block.map(|(block, shown)| {
            let content = match block {
                Block::Details => self.details(&state, &amount, window, cx, &theme).into_any_element(),
                Block::Failed => self.failed_actions(wide, window, cx, &theme).into_any_element(),
            };
            div()
                .relative()
                .top(px(12. * (1. - shown)))
                .opacity(shown.clamp(0., 1.))
                .mt_6()
                .pt_5()
                .border_t_1()
                .border_color(theme.border)
                .child(content)
        });

        let mut card = div()
            .id(id.clone())
            .w_full()
            .max_w(px(448.))
            .mx_auto()
            .rounded(theme.rounded_2xl())
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .p(if wide { px(28.) } else { px(24.) })
            .font_family(theme.font_sans.clone())
            .shadow(vec![shadow(0., 12., 30., -10., gpui::rgba(0x00000099).into())]);
        card.style().refine(&self.style);
        card.child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .text_center()
                .child(div().mb_5().child(badge(status, &id, &theme, window, cx)))
                .child(
                    div()
                        .map(|title| if wide { title.tw_text_xl() } else { title.tw_text_lg() })
                        .line_height(px(28.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        // `tracking-tight`
                        .child(TrackedText::new(title, -0.025).wrap()),
                )
                .child(
                    div()
                        .mt_1()
                        .max_w(px(320.))
                        .map(|text| if wide { text.tw_text_sm() } else { text.tw_text_xs() })
                        .text_color(theme.text_secondary)
                        .child(text),
                )
                .child(
                    div()
                        .mt_4()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .px(px(14.))
                        .py_1()
                        .rounded_full()
                        .bg(theme.surface_raised)
                        .border_1()
                        .border_color(theme.border)
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_family(theme.font_mono.clone())
                                .text_color(theme.text_subtle)
                                .child("Total"),
                        )
                        .child(
                            div()
                                .tw_text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .font_family(theme.font_mono.clone())
                                .text_color(theme.text_primary)
                                .child(amount.clone()),
                        ),
                ),
        )
        .children(block)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_get_the_currency_once() {
        assert_eq!(format_amount(&"$149.00".into(), "$"), "$149.00");
        assert_eq!(format_amount(&"149.00".into(), "$"), "$149.00");
        assert_eq!(format_amount(&128.5.into(), "€"), "€128.50");
    }
}
