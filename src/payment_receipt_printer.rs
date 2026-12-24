//! EasyUI's Payment Receipt Printer (<https://easyui.site/components/payment-receipt-printer>).
//!
//! ## EasyUI との違い
//!
//! - The printer is drawn over the paper by laying it over the paper's slot, as GPUI has no `z-index`.
//! - The printer's three-stop gradient is drawn with its first and last stops, which differ from it by a shade at
//!   most; the highlight along its top and the line in its slot, which fade in and out, are two gradients each.
//! - The slot's inset shadow is a dark gradient along its top.
//! - The letter-spacing of the merchant's name, the line under it, the printer's name and the barcode's number is
//!   drawn by `text::TrackedText`, which paints each glyph after the spacing of the characters before it.
//! - `date` takes text: a `Date` is formatted by the caller. `className`, `printerClassName` and `receiptClassName`
//!   are not taken, nor `prefers-reduced-motion`.
//! - As in EasyUI, after printing the LED keeps looping from where its pulse stopped to full (framer-motion repeats
//!   the move back), and an item's `tag` is not drawn.
//! - The total's label and amount sit on one baseline (`items-baseline`) by the top margins
//!   `text::baseline_margins` gives: GPUI's text gives taffy no baseline, and `items_baseline()` lines the bottoms up.

use std::rc::Rc;
use web_time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, ClipboardItem, ElementId, Entity, FontWeight, Hsla, IntoElement,
    ParentElement, PathBuilder, Pixels, RenderOnce, SharedString, Styled, Task, Window, canvas, div, linear_color_stop,
    linear_gradient, point, prelude::*, px, relative, rgb, size, turns,
};

use crate::focus::{is_focus_visible, keyed_focus, outline_with_border};
use crate::icon::{Icon, IconName};
use crate::layout;
use crate::motion::{self, Easing, Spring, Tween};
use crate::pointer::Pointer;
use crate::showcase::child_id;
use crate::tailwind::TailwindShadow;
use crate::tailwind::TailwindText;
use crate::tailwind::{AMBER_400, EMERALD_400, EMERALD_500, EMERALD_600};
use crate::text::{self, TrackedText};
use crate::theme::{ActiveTheme, Theme, shadow};
use crate::truncate::TruncatedText;

/// Where the receipt is in its printing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ReceiptStatus {
    /// Not printed: the paper is inside the printer.
    Idle,
    /// The paper is coming out.
    Printing,
    /// Printed.
    Completed,
    /// Printed, as `Completed`.
    Success,
}

/// The paper's colors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum PaperTheme {
    /// Off-white paper with near-black text.
    #[default]
    Light,
    /// The theme's surface.
    Dark,
    /// Warm white paper.
    Cream,
}

/// An amount of money: text as written, or a number shown with the currency and two decimals.
#[derive(Clone, Debug, PartialEq)]
pub enum ReceiptAmount {
    /// Shown as written.
    Text(SharedString),
    /// Shown as `<currency><value with two decimals>`.
    Number(f64),
}

impl ReceiptAmount {
    /// The amount as shown with `currency`.
    pub fn format(&self, currency: &str) -> SharedString {
        match self {
            Self::Text(text) => text.clone(),
            Self::Number(value) => format!("{currency}{value:.2}").into(),
        }
    }

    /// Whether JavaScript would take it as true: text that is not empty, or a number that is not 0.
    fn is_shown(&self) -> bool {
        match self {
            Self::Text(text) => !text.is_empty(),
            Self::Number(value) => *value != 0. && !value.is_nan(),
        }
    }
}

impl From<&'static str> for ReceiptAmount {
    fn from(text: &'static str) -> Self {
        Self::Text(text.into())
    }
}

impl From<String> for ReceiptAmount {
    fn from(text: String) -> Self {
        Self::Text(text.into())
    }
}

impl From<SharedString> for ReceiptAmount {
    fn from(text: SharedString) -> Self {
        Self::Text(text)
    }
}

impl From<f64> for ReceiptAmount {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}

/// A line of the receipt.
#[derive(Clone, Debug)]
pub struct ReceiptItem {
    /// What was bought.
    pub name: SharedString,
    /// Its price.
    pub price: ReceiptAmount,
    /// How many, shown as `<n>x` when more than one.
    pub quantity: Option<u32>,
    /// A line under it, in italics.
    pub description: Option<SharedString>,
    /// A tag, which EasyUI does not draw.
    pub tag: Option<SharedString>,
}

impl ReceiptItem {
    /// `name` at `price`.
    pub fn new(name: impl Into<SharedString>, price: impl Into<ReceiptAmount>) -> Self {
        Self {
            name: name.into(),
            price: price.into(),
            quantity: None,
            description: None,
            tag: None,
        }
    }

    /// How many.
    pub fn quantity(mut self, quantity: u32) -> Self {
        self.quantity = Some(quantity);
        self
    }

    /// A line under it.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// A tag.
    pub fn tag(mut self, tag: impl Into<SharedString>) -> Self {
        self.tag = Some(tag.into());
        self
    }
}

type Hook = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

#[derive(Clone)]
struct Hooks {
    duration: f32,
    on_print_start: Option<Hook>,
    on_print_complete: Option<Hook>,
}

/// A receipt printer: a status card, a printer whose paper comes out with the receipt, and buttons to print it again
/// and to copy the order number. It prints when shown.
///
/// ```no_run
/// use egpui::{PaymentReceiptPrinter, ReceiptItem};
/// # fn view() -> impl gpui::IntoElement {
/// PaymentReceiptPrinter::new("receipt").items([ReceiptItem::new("Pro License", "$200.00")])
/// # }
/// ```
#[derive(IntoElement)]
pub struct PaymentReceiptPrinter {
    id: ElementId,
    status: Option<ReceiptStatus>,
    merchant: SharedString,
    merchant_subtext: Option<SharedString>,
    merchant_logo: Option<AnyElement>,
    order_number: SharedString,
    date: Option<SharedString>,
    items: Vec<ReceiptItem>,
    item: Option<ReceiptItem>,
    subtotal: Option<ReceiptAmount>,
    tax: Option<ReceiptAmount>,
    discount: Option<ReceiptAmount>,
    total: ReceiptAmount,
    currency: SharedString,
    payment_method: SharedString,
    message: SharedString,
    auto_print: bool,
    print_duration: f32,
    show_status_card: bool,
    status_title: SharedString,
    status_subtitle: SharedString,
    show_actions: bool,
    show_barcode: bool,
    show_cut_effect: bool,
    paper_theme: PaperTheme,
    on_print_start: Option<Hook>,
    on_print_complete: Option<Hook>,
    on_replay: Option<Hook>,
}

impl PaymentReceiptPrinter {
    /// EasyUI's example receipt. `id` keeps the printing's state between frames.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            status: None,
            merchant: "EasyUI Store".into(),
            merchant_subtext: Some("Official Component Registry".into()),
            merchant_logo: None,
            order_number: "#4821".into(),
            date: None,
            items: Vec::new(),
            item: None,
            subtotal: None,
            tax: None,
            discount: None,
            total: "$200.00".into(),
            currency: "$".into(),
            payment_method: "Apple Pay •••• 4242".into(),
            message: "Thank you for your order!".into(),
            auto_print: true,
            print_duration: 2.4,
            show_status_card: true,
            status_title: "Payment Complete".into(),
            status_subtitle: "Receipt has been issued".into(),
            show_actions: true,
            show_barcode: true,
            show_cut_effect: true,
            paper_theme: PaperTheme::Light,
            on_print_start: None,
            on_print_complete: None,
            on_replay: None,
        }
    }

    /// Sets where the printing is, in place of the printer's own.
    pub fn status(mut self, status: ReceiptStatus) -> Self {
        self.status = Some(status);
        self
    }

    /// The merchant's name, at the receipt's top.
    pub fn merchant(mut self, merchant: impl Into<SharedString>) -> Self {
        self.merchant = merchant.into();
        self
    }

    /// The line under the merchant's name.
    pub fn merchant_subtext(mut self, subtext: impl Into<SharedString>) -> Self {
        self.merchant_subtext = Some(subtext.into());
        self
    }

    /// The merchant's logo, in place of a store icon.
    pub fn merchant_logo(mut self, logo: impl IntoElement) -> Self {
        self.merchant_logo = Some(logo.into_any_element());
        self
    }

    /// The order's number, which the copy button copies.
    pub fn order_number(mut self, order_number: impl Into<SharedString>) -> Self {
        self.order_number = order_number.into();
        self
    }

    /// When it was paid, as written; or `Aug 20, 2026 · 10:42 AM`.
    pub fn date(mut self, date: impl Into<SharedString>) -> Self {
        self.date = Some(date.into());
        self
    }

    /// The lines of the receipt.
    pub fn items(mut self, items: impl IntoIterator<Item = ReceiptItem>) -> Self {
        self.items = items.into_iter().collect();
        self
    }

    /// The only line, when `items` is not given.
    pub fn item(mut self, item: ReceiptItem) -> Self {
        self.item = Some(item);
        self
    }

    /// The subtotal.
    pub fn subtotal(mut self, subtotal: impl Into<ReceiptAmount>) -> Self {
        self.subtotal = Some(subtotal.into());
        self
    }

    /// The tax.
    pub fn tax(mut self, tax: impl Into<ReceiptAmount>) -> Self {
        self.tax = Some(tax.into());
        self
    }

    /// The discount, shown with a minus sign.
    pub fn discount(mut self, discount: impl Into<ReceiptAmount>) -> Self {
        self.discount = Some(discount.into());
        self
    }

    /// The total paid.
    pub fn total(mut self, total: impl Into<ReceiptAmount>) -> Self {
        self.total = total.into();
        self
    }

    /// The currency's sign, before numeric amounts.
    pub fn currency(mut self, currency: impl Into<SharedString>) -> Self {
        self.currency = currency.into();
        self
    }

    /// How it was paid.
    pub fn payment_method(mut self, payment_method: impl Into<SharedString>) -> Self {
        self.payment_method = payment_method.into();
        self
    }

    /// The line at the receipt's bottom.
    pub fn message(mut self, message: impl Into<SharedString>) -> Self {
        self.message = message.into();
        self
    }

    /// Prints when shown.
    pub fn auto_print(mut self, auto_print: bool) -> Self {
        self.auto_print = auto_print;
        self
    }

    /// How long the paper takes to come out, in seconds.
    pub fn print_duration(mut self, seconds: f32) -> Self {
        self.print_duration = seconds;
        self
    }

    /// Shows the status card above the printer.
    pub fn show_status_card(mut self, show: bool) -> Self {
        self.show_status_card = show;
        self
    }

    /// The status card's title.
    pub fn status_title(mut self, title: impl Into<SharedString>) -> Self {
        self.status_title = title.into();
        self
    }

    /// The status card's second line.
    pub fn status_subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.status_subtitle = subtitle.into();
        self
    }

    /// Shows the buttons under the printer.
    pub fn show_actions(mut self, show: bool) -> Self {
        self.show_actions = show;
        self
    }

    /// Shows the barcode.
    pub fn show_barcode(mut self, show: bool) -> Self {
        self.show_barcode = show;
        self
    }

    /// Cuts the paper's top and bottom in teeth.
    pub fn show_cut_effect(mut self, show: bool) -> Self {
        self.show_cut_effect = show;
        self
    }

    /// The paper's colors.
    pub fn paper_theme(mut self, paper_theme: PaperTheme) -> Self {
        self.paper_theme = paper_theme;
        self
    }

    /// Runs `handler` when the paper starts coming out.
    pub fn on_print_start(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_print_start = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` when the paper is out.
    pub fn on_print_complete(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_print_complete = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` when "Replay Print" is clicked.
    pub fn on_replay(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_replay = Some(Rc::new(handler));
        self
    }
}

struct PrinterState {
    status: ReceiptStatus,
    copied: bool,
    /// Counts the replays: each one brings a new sheet of paper.
    print_key: u32,
    printing: bool,
    /// Counts the LED's changes between pulsing and resting, which restart its animation.
    led_turns: u32,
    printing_since: Instant,
    /// The LED's opacity and scale when it stopped pulsing, which it loops from to full.
    led_from: (f32, f32),
    paper_height: Pixels,
    printer_height: Pixels,
    _timer: Option<Task<()>>,
    _delay: Option<Task<()>>,
    _copied_reset: Option<Task<()>>,
}

fn start_printing(state: &Entity<PrinterState>, hooks: &Hooks, window: &mut Window, cx: &mut App) {
    let weak = state.downgrade();
    let done = hooks.clone();
    let timer = window.spawn(cx, async move |cx| {
        cx.background_executor()
            .timer(Duration::from_secs_f32(done.duration.max(0.)))
            .await;
        cx.update(|window, cx| {
            if let Some(state) = weak.upgrade() {
                state.update(cx, |state, cx| {
                    state.status = ReceiptStatus::Completed;
                    cx.notify();
                });
            }
            if let Some(on_print_complete) = &done.on_print_complete {
                on_print_complete(window, cx);
            }
        })
        .ok();
    });
    state.update(cx, |state, cx| {
        state.status = ReceiptStatus::Printing;
        state._timer = Some(timer);
        cx.notify();
    });
    if let Some(on_print_start) = &hooks.on_print_start {
        on_print_start(window, cx);
    }
}

/// Runs `then` after `delay` in `window`.
fn after(
    delay: Duration,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(&mut Window, &mut App) + 'static,
) -> Task<()> {
    window.spawn(cx, async move |cx| {
        cx.background_executor().timer(delay).await;
        cx.update(then).ok();
    })
}

/// framer-motion's keyframes at `t` of their run, with only a duration: eased in and out between each two.
fn keyframes(values: &[f32], t: f32) -> f32 {
    motion::keyframes(values, t, Easing::EASE_IN_OUT)
}

/// The LED's opacity and scale at `t` of its 0.8s pulse. Its transition names no `ease`, so framer-motion eases out:
/// the scale each step, the opacity the whole run (measured on easyui.site's Dependency Trace ring, which is the same).
fn led_pulse(t: f32) -> (f32, f32) {
    (
        motion::opacity_keyframes(&[0.4, 1., 0.4], t, Easing::EASE_OUT),
        motion::keyframes(&[0.9, 1.1, 0.9], t, Easing::EASE_OUT),
    )
}

/// The serrated edge: teeth up along the paper's top (or down along its bottom), drawn in `color`.
fn teeth(bottom: bool, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let at = |x: f32, y: f32| {
                point(
                    bounds.origin.x + bounds.size.width * (x / 100.),
                    bounds.origin.y + bounds.size.height * (y / 10.),
                )
            };
            let mut path = PathBuilder::fill();
            let (base, tip) = if bottom { (0., 10.) } else { (10., 0.) };
            path.move_to(at(0., base));
            for step in 1..=20 {
                let x = step as f32 * 5.;
                path.line_to(at(x, if step % 2 == 1 { tip } else { base }));
            }
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .absolute()
    .left_0()
    .right_0()
    .h(px(6.))
    .map(|edge| {
        if bottom {
            edge.bottom(px(-6.))
        } else {
            edge.top(px(-6.))
        }
    })
}

/// EasyUI's thermal barcode: bars (x, width) on a 160-wide grid.
const BARS: [(f32, f32); 36] = [
    (0., 3.),
    (5., 1.5),
    (9., 4.),
    (15., 2.),
    (19., 1.),
    (22., 3.),
    (27., 1.5),
    (31., 5.),
    (38., 2.),
    (42., 1.),
    (45., 4.),
    (51., 2.),
    (55., 1.5),
    (58., 3.),
    (63., 5.),
    (70., 1.5),
    (73., 3.),
    (78., 2.),
    (82., 4.),
    (88., 1.5),
    (92., 3.),
    (97., 1.),
    (100., 4.),
    (106., 2.),
    (110., 3.),
    (115., 1.5),
    (118., 5.),
    (125., 2.),
    (129., 1.),
    (132., 4.),
    (138., 2.),
    (142., 1.5),
    (145., 3.),
    (150., 2.),
    (154., 4.),
    (159., 1.),
];

fn barcode(color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let unit = bounds.size.width / 160.;
            for (x, width) in BARS {
                window.paint_quad(gpui::fill(
                    Bounds::new(
                        point(bounds.origin.x + unit * x, bounds.origin.y),
                        size(unit * width, bounds.size.height),
                    ),
                    color,
                ));
            }
        },
    )
    .size_full()
}

/// A line that fades in from its ends to `color` at its middle.
fn faded_line(color: Hsla) -> gpui::Div {
    let clear = color.opacity(0.);
    div()
        .flex()
        .child(div().flex_1().h_full().bg(linear_gradient(
            90.,
            linear_color_stop(clear, 0.),
            linear_color_stop(color, 1.),
        )))
        .child(div().flex_1().h_full().bg(linear_gradient(
            90.,
            linear_color_stop(color, 0.),
            linear_color_stop(clear, 1.),
        )))
}

impl RenderOnce for PaymentReceiptPrinter {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let hooks = Hooks {
            duration: self.print_duration,
            on_print_start: self.on_print_start.clone(),
            on_print_complete: self.on_print_complete.clone(),
        };
        let auto_print = self.auto_print;
        let state = window.use_keyed_state(id.clone(), cx, {
            let hooks = hooks.clone();
            move |window, cx| {
                let delay = auto_print.then(|| {
                    let this = cx.weak_entity();
                    cx.spawn_in(window, async move |_, cx| {
                        cx.background_executor().timer(Duration::from_millis(400)).await;
                        cx.update(|window, cx| {
                            if let Some(state) = this.upgrade() {
                                start_printing(&state, &hooks, window, cx);
                            }
                        })
                        .ok();
                    })
                });
                PrinterState {
                    status: if auto_print {
                        ReceiptStatus::Printing
                    } else {
                        ReceiptStatus::Idle
                    },
                    copied: false,
                    print_key: 0,
                    printing: false,
                    led_turns: 0,
                    printing_since: Instant::now(),
                    led_from: (1., 1.),
                    paper_height: px(0.),
                    printer_height: px(0.),
                    _timer: None,
                    _delay: delay,
                    _copied_reset: None,
                }
            }
        });

        let status = self.status.unwrap_or(state.read(cx).status);
        let printing = status == ReceiptStatus::Printing;
        let completed = matches!(status, ReceiptStatus::Completed | ReceiptStatus::Success);
        state.update(cx, |state, _| {
            if state.printing != printing {
                if printing {
                    state.printing_since = Instant::now();
                } else {
                    state.led_from = led_pulse((state.printing_since.elapsed().as_secs_f32() / 0.8).fract());
                }
                state.printing = printing;
                state.led_turns += 1;
            }
        });
        let (copied, print_key, led_turns, led_from, paper_height, printer_height) = {
            let state = state.read(cx);
            (
                state.copied,
                state.print_key,
                state.led_turns,
                state.led_from,
                state.paper_height,
                state.printer_height,
            )
        };

        let emerald = |value: u32| Hsla::from(rgb(value));

        // 1 · The status card.
        let status_card = self.show_status_card.then(|| {
            let shown = motion::animate_from(window, cx, child_id(&id, "card"), 0., 1., Spring::SNAPPY);
            let dot = div().size_2().rounded_full();
            let dot = if printing {
                dot.bg(rgb(AMBER_400))
                    .with_animation(
                        child_id(&id, "ping"),
                        Animation::new(Duration::from_secs(1)).repeat(),
                        |dot, delta| {
                            // Tailwind's `ping`: twice as large and gone by 75%, held to the end.
                            let t = Easing::CubicBezier(0., 0., 0.2, 1.).apply((delta / 0.75).min(1.));
                            let grow = px(8. * t / 2.);
                            dot.size(px(8. * (1. + t))).m(-grow).opacity(1. - t)
                        },
                    )
                    .into_any_element()
            } else {
                dot.bg(if completed { rgb(EMERALD_400) } else { rgb(0x555555) })
                    .into_any_element()
            };
            div()
                .relative()
                .top(px(-10. * (1. - shown)))
                .opacity(shown.clamp(0., 1.))
                .w(relative(0.96 + 0.04 * shown))
                .mb_3()
                .p_3()
                .rounded(theme.rounded_xl())
                .bg(theme.surface)
                .border_1()
                .border_color(theme.border)
                .tw_shadow_md()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2p5()
                        .min_w_0()
                        .child(
                            div()
                                .flex_none()
                                .size_7()
                                .rounded_full()
                                .bg(emerald(EMERALD_500).opacity(0.1))
                                .border_1()
                                .border_color(emerald(EMERALD_500).opacity(0.3))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(Icon::new(IconName::Check).size(px(14.)).color(emerald(EMERALD_400))),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .child(
                                    div()
                                        .tw_text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text_primary)
                                        .truncate()
                                        .child(TruncatedText::new(self.status_title.clone())),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.))
                                        .text_color(theme.text_secondary)
                                        .truncate()
                                        .child(TruncatedText::new(self.status_subtitle.clone())),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap_1p5()
                        .child(div().size_2().flex().items_center().justify_center().child(dot))
                        .child(
                            div()
                                .text_size(px(10.))
                                .font_family(theme.font_mono.clone())
                                .text_color(theme.text_subtle)
                                .child(if printing {
                                    "Printing"
                                } else if completed {
                                    "Ready"
                                } else {
                                    "Idle"
                                }),
                        ),
                )
        });

        // 2 · The printer.
        let led = div().size_1p5().rounded_full();
        let led = if printing {
            led.bg(rgb(EMERALD_400))
                .shadow(vec![shadow(0., 0., 8., 0., gpui::rgba(0x34d399cc).into())])
        } else if completed {
            led.bg(rgb(EMERALD_500))
                .shadow(vec![shadow(0., 0., 5., 0., gpui::rgba(0x34d39966).into())])
        } else {
            led.bg(rgb(0x444444))
        };
        let led_style = |led: gpui::Div, (opacity, scale): (f32, f32)| {
            let grow = px(6. * (scale - 1.) / 2.);
            led.size(px(6. * scale)).m(-grow).opacity(opacity)
        };
        let led: AnyElement = if printing || led_from != (1., 1.) {
            led.with_animation(
                child_id(&id, format!("led-{led_turns}")),
                Animation::new(Duration::from_millis(800)).repeat(),
                move |led, delta| {
                    let values = if printing {
                        led_pulse(delta)
                    } else {
                        let t = Easing::EASE_IN_OUT.apply(delta);
                        (motion::lerp(led_from.0, 1., t), motion::lerp(led_from.1, 1., t))
                    };
                    led_style(led, values)
                },
            )
            .into_any_element()
        } else {
            led.into_any_element()
        };
        let highlight_line = faded_line(Hsla::from(rgb(0xffffff)).opacity(0.1));
        let printer_body = div()
            .relative()
            .rounded(theme.rounded_2xl())
            .bg(linear_gradient(
                180.,
                linear_color_stop(rgb(0x141414), 0.),
                linear_color_stop(rgb(0x0b0b0b), 1.),
            ))
            .border_1()
            .border_color(theme.border)
            .p(px(14.))
            .shadow(vec![shadow(0., 12., 28., 0., gpui::rgba(0x00000099).into())])
            .child(highlight_line.absolute().left_3().right_3().top_0().h(px(1.)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pb_2()
                    .mb_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .size_5()
                                    .rounded(theme.rounded_md())
                                    .bg(theme.surface)
                                    .border_1()
                                    .border_color(theme.border)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(Icon::new(IconName::Printer).size(px(12.)).color(theme.text_secondary)),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_family(theme.font_mono.clone())
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text_primary)
                                    .child(TrackedText::new("POS-8000", -0.025)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .py_0p5()
                            .rounded_full()
                            .bg(theme.bg)
                            .border_1()
                            .border_color(theme.border)
                            .child(div().size_1p5().flex().items_center().justify_center().child(led))
                            .child(
                                div()
                                    .text_size(px(9.))
                                    .font_family(theme.font_mono.clone())
                                    .text_color(theme.text_subtle)
                                    .child(if printing {
                                        "FEED"
                                    } else if completed {
                                        "ONLINE"
                                    } else {
                                        "STANDBY"
                                    }),
                            ),
                    ),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .h_3()
                    .rounded_full()
                    .bg(theme.bg)
                    .border_1()
                    .border_color(theme.border)
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    // `shadow-[inset_0_2px_4px_rgba(0,0,0,0.6)]`
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .h(px(5.))
                            .bg(linear_gradient(
                                180.,
                                linear_color_stop(gpui::rgba(0x00000099), 0.),
                                linear_color_stop(gpui::rgba(0x00000000), 1.),
                            )),
                    )
                    .child(faded_line(rgb(0x1f1f1f).into()).w(relative(0.75)).h(px(1.))),
            )
            .child(layout::write_bounds(&state, |state, bounds| {
                layout::set(&mut state.printer_height, bounds.size.height)
            }));
        let printer_body = if printing {
            printer_body
                .with_animation(
                    child_id(&id, format!("shake-{led_turns}")),
                    Animation::new(Duration::from_millis(180)).repeat(),
                    |body, delta| {
                        body.left(px(keyframes(&[0., -0.6, 0.6, -0.4, 0.4, 0.], delta)))
                            .top(px(keyframes(&[0., -0.2, 0.2, 0.], delta)))
                    },
                )
                .into_any_element()
        } else {
            printer_body.into_any_element()
        };

        // 3 · The paper.
        let paper_shown = motion::animate_from(
            window,
            cx,
            child_id(&id, format!("paper-{print_key}")),
            0.,
            if printing || completed { 1. } else { 0. },
            Tween::new(self.print_duration, Easing::CubicBezier(0.16, 1., 0.3, 1.)),
        );
        let (paper_bg, ink, paper_border, paper_shadow, teeth_color) = match self.paper_theme {
            PaperTheme::Dark => (
                theme.surface,
                theme.text_primary,
                theme.border,
                0.6,
                rgb(0x0e0e0e).into(),
            ),
            PaperTheme::Cream => (
                rgb(0xfdfbf7).into(),
                rgb(0x1f1c18).into(),
                rgb(0xeae3d9).into(),
                0.4,
                rgb(0xfdfbf7).into(),
            ),
            _ => (
                rgb(0xf9f9f8).into(),
                rgb(0x111111).into(),
                rgb(0xe2e2e0).into(),
                0.4,
                rgb(0xf9f9f8).into(),
            ),
        };
        let logo = self
            .merchant_logo
            .take()
            .unwrap_or_else(|| Icon::new(IconName::Store).size(px(14.)).color(ink).into_any_element());
        let paper = receipt(&self, &theme, ink, logo)
            .relative()
            .top(-paper_height * (1. - paper_shown))
            .opacity(motion::lerp(0.4, 1., paper_shown))
            .w(relative(0.92))
            .rounded_b(theme.rounded_md())
            .px_5()
            .pt_5()
            .pb_6()
            .border_1()
            .border_color(paper_border)
            .bg(paper_bg)
            .text_color(ink)
            .font_family(theme.font_mono.clone())
            .text_left()
            .shadow(vec![shadow(
                0.,
                15.,
                35.,
                0.,
                Hsla::from(rgb(0x000000)).opacity(paper_shadow),
            )])
            .when(self.show_cut_effect, |paper| {
                paper.child(teeth(false, teeth_color)).child(teeth(true, teeth_color))
            })
            .child(layout::write_bounds(&state, |state, bounds| {
                layout::set(&mut state.paper_height, bounds.size.height)
            }));

        let chassis = div()
            .w_full()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .w_full()
                    .relative()
                    .mt((printer_height - px(6.)).max(px(0.)))
                    .overflow_hidden()
                    .pt_1()
                    .pb_4()
                    .flex()
                    .justify_center()
                    .child(paper),
            )
            .child(div().absolute().top_0().left_0().right_0().child(printer_body));

        // 4 · The buttons.
        let actions = self.show_actions.then(|| {
            let shown = motion::animate_from(window, cx, child_id(&id, "actions"), 0., 1., Spring::SNAPPY);
            let replay = {
                let state = state.clone();
                let hooks = hooks.clone();
                let on_replay = self.on_replay.clone();
                move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                    if printing {
                        return;
                    }
                    let hooks = hooks.clone();
                    let starter = state.clone();
                    let delay = after(Duration::from_millis(150), window, cx, move |window, cx| {
                        start_printing(&starter, &hooks, window, cx)
                    });
                    state.update(cx, |state, cx| {
                        state.print_key += 1;
                        state.status = ReceiptStatus::Idle;
                        state._delay = Some(delay);
                        cx.notify();
                    });
                    if let Some(on_replay) = &on_replay {
                        on_replay(window, cx);
                    }
                }
            };
            let copy = {
                let state = state.clone();
                let order_number = self.order_number.clone();
                move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                    cx.write_clipboard(
                        gpui::ClipboardKind::Standard,
                        ClipboardItem::new_string(order_number.to_string()),
                    );
                    let reset = state.clone();
                    let task = after(Duration::from_secs(2), window, cx, move |_, cx| {
                        reset.update(cx, |state, cx| {
                            state.copied = false;
                            cx.notify();
                        })
                    });
                    state.update(cx, |state, cx| {
                        state.copied = true;
                        state._copied_reset = Some(task);
                        cx.notify();
                    });
                }
            };
            let replay_icon = Icon::new(IconName::RotateCcw).size(px(14.)).color(theme.text_secondary);
            let replay_icon = if printing {
                replay_icon
                    .with_animation(
                        child_id(&id, "spin"),
                        Animation::new(Duration::from_secs(1)).repeat(),
                        |icon, delta| icon.rotate(turns(delta)),
                    )
                    .into_any_element()
            } else {
                replay_icon.into_any_element()
            };
            let (copy_icon, copy_label) = if copied {
                (
                    Icon::new(IconName::CircleCheck)
                        .size(px(14.))
                        .color(emerald(EMERALD_400)),
                    div().text_color(emerald(EMERALD_400)).child("Copied"),
                )
            } else {
                (
                    Icon::new(IconName::Copy).size(px(14.)).color(theme.text_subtle),
                    div().child("Copy Order"),
                )
            };
            div()
                .relative()
                .top(px(10. * (1. - shown)))
                .opacity(shown.clamp(0., 1.))
                .mt_3()
                .flex()
                .items_center()
                .justify_center()
                .gap_2()
                .w_full()
                .child(action_button(
                    window,
                    cx,
                    child_id(&id, "replay"),
                    printing,
                    &theme,
                    replay_icon,
                    div().child("Replay Print"),
                    replay,
                ))
                .child(action_button(
                    window,
                    cx,
                    child_id(&id, "copy"),
                    false,
                    &theme,
                    copy_icon.into_any_element(),
                    copy_label,
                    copy,
                ))
        });

        div()
            .w_full()
            .max_w(px(360.))
            .mx_auto()
            .flex()
            .flex_col()
            .items_center()
            .font_family(theme.font_sans.clone())
            .children(status_card)
            .child(chassis)
            .children(actions)
    }
}

/// A button under the printer: its colors move with the pointer over 150ms, and it fades when `disabled`, leaving the
/// tab order.
#[allow(clippy::too_many_arguments)]
fn action_button(
    window: &mut Window,
    cx: &mut App,
    key: ElementId,
    disabled: bool,
    theme: &Theme,
    icon: AnyElement,
    label: gpui::Div,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let pointer = Pointer::new(window, cx, child_id(&key, "pointer"));
    let focus = keyed_focus(window, cx, child_id(&key, "focus"), true);
    let focus_shown = !disabled && is_focus_visible(&focus, window, cx);
    let hovered = motion::animate(
        window,
        cx,
        child_id(&key, "hover"),
        if pointer.hovered && !disabled { 1. } else { 0. },
        Tween::TAILWIND,
    );
    let opacity = motion::animate(
        window,
        cx,
        child_id(&key, "disabled"),
        if disabled { 0.4 } else { 1. },
        Tween::TAILWIND,
    );
    let button = div()
        .id(key)
        .relative()
        .flex()
        .items_center()
        .gap_1p5()
        .px_3()
        .py_1p5()
        .rounded(theme.rounded_lg())
        .bg(motion::mix_css(theme.surface, theme.surface_raised, hovered))
        .border_1()
        .border_color(motion::mix_css(theme.border, theme.border_hover, hovered))
        .tw_text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(motion::mix_css(theme.text_secondary, theme.text_primary, hovered))
        .opacity(opacity)
        .map(|button| {
            if disabled {
                button.cursor_not_allowed()
            } else {
                button.cursor_pointer().track_focus(&focus).on_click(on_click)
            }
        })
        .child(icon)
        .child(label)
        // `focus-ring`
        .when(focus_shown, |button| {
            button.child(outline_with_border(theme.rounded_lg(), 1., 1., 1., theme.accent_ring))
        });
    pointer.track(button)
}

/// The receipt's text: the merchant, the order, the items, the totals, the barcode and the message, in `ink`.
fn receipt(printer: &PaymentReceiptPrinter, theme: &Theme, ink: Hsla, logo: AnyElement) -> gpui::Div {
    // easyui.site's own CSS sets every `<p>` and `<h3>` in Geist, over the receipt's mono.
    let paragraph = || div().font_family(theme.font_sans.clone());
    let rule = ink.opacity(0.25);
    let section = || div().border_b_1().border_dashed().border_color(rule);
    let pair = |label: &'static str, value: gpui::Div| {
        div()
            .flex()
            .justify_between()
            .items_center()
            .child(div().opacity(0.6).child(label))
            .child(value)
    };
    let currency = printer.currency.clone();
    let items: Vec<ReceiptItem> = if !printer.items.is_empty() {
        printer.items.clone()
    } else if let Some(item) = &printer.item {
        vec![item.clone()]
    } else {
        vec![
            ReceiptItem::new("EasyUI Pro Subscription", "$200.00")
                .quantity(1)
                .tag("Annual"),
        ]
    };
    fn shown(amount: &Option<ReceiptAmount>) -> Option<&ReceiptAmount> {
        amount.as_ref().filter(|amount| amount.is_shown())
    }
    let notch = |left: bool| {
        div()
            .absolute()
            .top(px(112.))
            .map(|notch| {
                if left {
                    notch.left(px(-8.))
                } else {
                    notch.right(px(-8.))
                }
            })
            .size(px(14.))
            .rounded_full()
            .bg(theme.bg)
            .border_color(theme.border)
            .map(|notch| if left { notch.border_r_1() } else { notch.border_l_1() })
    };
    div()
        .child(notch(true))
        .child(notch(false))
        .child(
            section()
                .pb_3()
                .flex()
                .flex_col()
                .items_center()
                .child(
                    div()
                        .size_7()
                        .rounded_full()
                        .bg(ink.opacity(0.05))
                        .mb_1p5()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(logo),
                )
                .child(
                    text::tracked(&printer.merchant.to_uppercase(), 12., 0.05)
                        .font_family(theme.font_sans.clone())
                        .tw_text_xs()
                        .font_weight(FontWeight::BOLD),
                )
                .children(printer.merchant_subtext.clone().map(|subtext| {
                    paragraph()
                        .text_size(px(9.))
                        .opacity(0.6)
                        .mt_0p5()
                        .child(TrackedText::new(subtext, -0.025))
                })),
        )
        .child(
            section()
                .py_2p5()
                .text_size(px(10.))
                .flex()
                .flex_col()
                .gap_1()
                .child(pair(
                    "ORDER NO:",
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(printer.order_number.clone()),
                ))
                .child(pair(
                    "DATE:",
                    div().child(printer.date.clone().unwrap_or("Aug 20, 2026 · 10:42 AM".into())),
                ))
                .child(pair(
                    "PAYMENT:",
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .opacity(0.7)
                                .child(Icon::new(IconName::CreditCard).size(px(10.)).color(ink)),
                        )
                        .child(printer.payment_method.clone()),
                )),
        )
        .child(
            section()
                .py_3()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_size(px(9.))
                        .font_weight(FontWeight::BOLD)
                        .opacity(0.6)
                        .child("ITEM")
                        .child("PRICE"),
                )
                .children(items.iter().map(|item| {
                    let quantity = match item.quantity {
                        Some(quantity) if quantity > 1 => format!("{quantity}x "),
                        _ => String::new(),
                    };
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .items_baseline()
                                .gap_2()
                                .text_size(px(10.))
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(TruncatedText::new(format!("{quantity}{}", item.name))),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(item.price.format(&currency)),
                                ),
                        )
                        .children(
                            item.description.clone().map(|description| {
                                paragraph().text_size(px(9.)).opacity(0.6).italic().child(description)
                            }),
                        )
                })),
        )
        .child(
            section()
                .py_2p5()
                .text_size(px(10.))
                .flex()
                .flex_col()
                .gap_1()
                .children(shown(&printer.subtotal).map(|subtotal| {
                    div()
                        .flex()
                        .justify_between()
                        .opacity(0.7)
                        .child("SUBTOTAL:")
                        .child(subtotal.format(&currency))
                }))
                .children(shown(&printer.discount).map(|discount| {
                    div()
                        .flex()
                        .justify_between()
                        .text_color(rgb(if theme.is_dark() { EMERALD_400 } else { EMERALD_600 }))
                        .child("DISCOUNT:")
                        .child(format!("-{}", discount.format(&currency)))
                }))
                .children(shown(&printer.tax).map(|tax| {
                    div()
                        .flex()
                        .justify_between()
                        .opacity(0.7)
                        .child("TAX (0%):")
                        .child(tax.format(&currency))
                }))
                .child({
                    // `items-baseline` (GPUI aligns the bottoms): the label in `text-xs` and the total in `text-sm`,
                    // both in JetBrains Mono.
                    let [label, total] =
                        text::baseline_margins([text::mono_baseline(12., 16.), text::mono_baseline(14., 20.)]);
                    div()
                        .flex()
                        .justify_between()
                        .items_start()
                        .tw_text_xs()
                        .font_weight(FontWeight::BOLD)
                        .pt_1()
                        .border_t_1()
                        .border_color(ink.opacity(0.15))
                        .child(div().mt(label).child("TOTAL:"))
                        .child(div().mt(total).tw_text_sm().child(printer.total.format(&currency)))
                }),
        )
        .when(printer.show_barcode, |receipt| {
            receipt.child(
                div()
                    .pt_3()
                    .pb_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(div().w_full().max_w(px(200.)).h_7().opacity(0.8).child(barcode(ink)))
                    .child(
                        text::tracked(&format!("* {} *", printer.order_number.replacen('#', "", 1)), 8., 0.1)
                            .text_size(px(8.))
                            .opacity(0.6)
                            .mt_1(),
                    ),
            )
        })
        .child(
            div()
                .pt_2()
                .flex()
                .flex_col()
                .items_center()
                .text_size(px(9.))
                .opacity(0.7)
                .child(
                    paragraph()
                        .font_weight(FontWeight::MEDIUM)
                        .child(printer.message.clone()),
                )
                .child(
                    paragraph()
                        .text_size(px(8.))
                        .opacity(0.5)
                        .mt_0p5()
                        .child("AUTH #99824 · EASYUI ECOSYSTEM"),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::ReceiptAmount;

    #[test]
    fn formats_numeric_amounts_with_two_decimals() {
        assert_eq!(ReceiptAmount::from(20.).format("$"), "$20.00");
        assert_eq!(ReceiptAmount::from("€5").format("$"), "€5");
    }
}
