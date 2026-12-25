//! EasyUI's OTP Card (<https://easyui.site/components/otp-card>): a card that asks for a one-time passcode, under a
//! turning sphere of digits that quickens as the code is typed and while it is checked.
//!
//! It is a view, as its boxes are an [`OTPInput`]. When every box is filled it shows
//! [`OTPCardStatus::Verifying`] and runs [`OTPCard::on_complete`]; the page answers with [`OTPCard::set_status`]:
//!
//! ```no_run
//! use egpui::{OTPCard, OTPCardStatus};
//! use gpui::{Context, Entity, Window, prelude::*};
//!
//! struct Verify {
//!     card: Entity<OTPCard>,
//! }
//!
//! impl Verify {
//!     fn new(cx: &mut Context<Self>) -> Self {
//!         let page = cx.weak_entity();
//!         let card = cx.new(|_| {
//!             OTPCard::new().length(6).on_complete(move |code, _, cx| {
//!                 let right = code == "123456";
//!                 page.update(cx, |page, cx| {
//!                     let status = if right { OTPCardStatus::Success } else { OTPCardStatus::Error };
//!                     page.card.update(cx, |card, cx| card.set_status(status, cx));
//!                 })
//!                 .ok();
//!             })
//!         });
//!         Self { card }
//!     }
//! }
//! # impl Render for Verify {
//! #     fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { self.card.clone() }
//! # }
//! ```
//!
//! With [`OTPCard::submit`] a full row of boxes waits for a button (or Enter), so that a pasted code is not sent before
//! it is read.
//!
//! # EasyUI との違い
//!
//! - `onComplete` の返り値（Promise）の代わりに、結果を [`OTPCard::set_status`] で伝える
//! - 確かめている間の `Verifying…` の行は無い。説明の文が同じことを伝え、行が出入りするとカードの高さが変わるため
//! - 球は、ポインターの向きに傾かない。数字の大きさは 1px 刻みにし、円をはみ出す数字は切らずに描かない
//! - 箱は、行に収まる幅まで縮む（元の 49px のままでは、6 桁で枠からはみ出す）。数字を入れたときの pop は無い
//! - 色は `Theme` の明暗に合わせる（`theme` と `successColor` は無い）

use std::{
    cell::{Cell, RefCell},
    f32::consts::PI,
    rc::Rc,
};

use gpui::{
    App, BorderStyle, Bounds, Context, Entity, FontId, FontWeight, GlyphId, Hsla, IntoElement, PathBuilder, Pixels,
    Render, SharedString, TextRun, WeakEntity, Window, canvas, div, point, prelude::*, px, quad, transparent_black,
};
use web_time::Instant;

use crate::button::{Button, ButtonSize, ButtonVariant};
use crate::canvas_2d::{Ellipse, Gradient, Mix, Rng, circle, hex, hexa, radial_gradient, rgba};
use crate::motion::{self, Easing};
use crate::otp_input::{OTPInput, OTPInputColors};
use crate::tailwind::{BREAKPOINT_SM, ROSE_500};
use crate::theme::{ActiveTheme, shadow};

type CodeHandler = Rc<dyn Fn(&str, &mut Window, &mut App) + 'static>;
type ClickHandler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

const SUCCESS: u32 = 0x22c55e;
/// How far the boxes move when the code is wrong, and for how many seconds.
const SHAKE: [f32; 7] = [0., -7., 7., -5., 5., -2., 0.];
const SHAKE_SECONDS: f32 = 0.36;

/// What an [`OTPCard`] shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum OTPCardStatus {
    /// Waiting for the code.
    #[default]
    Idle,
    /// The code is being checked: the boxes take nothing.
    Verifying,
    /// The code was right: the boxes take nothing.
    Success,
    /// The code was wrong, until a digit changes.
    Error,
}

/// The texts of an [`OTPCard`] in each status, as [`OTPCard::texts`] changes them. They start as EasyUI's.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct OTPCardTexts {
    /// The heading.
    pub title: SharedString,
    /// What is under the heading.
    pub description: SharedString,
    /// What is under the heading while the code is checked.
    pub verifying: SharedString,
    /// The heading when the code was right.
    pub success_title: SharedString,
    /// What is under the heading when the code was right.
    pub success: SharedString,
    /// What is under the heading when the code was wrong.
    pub error: SharedString,
    /// The link that empties the boxes when the code was right.
    pub again: SharedString,
    /// The link that empties the boxes when the code was wrong.
    pub retry: SharedString,
    /// The question at the foot.
    pub help: SharedString,
    /// The link after the question. Without [`OTPCard::on_help`] neither is drawn.
    pub help_link: SharedString,
}

impl Default for OTPCardTexts {
    fn default() -> Self {
        Self {
            title: "Enter the code".into(),
            description: "We sent you a code to your email, please enter to verify your address.".into(),
            verifying: "Checking your verification code...".into(),
            success_title: "Code verified".into(),
            success: "Your email address has been confirmed.".into(),
            error: "That code did not match. Please try again.".into(),
            again: "Enter another code".into(),
            retry: "Clear & retry".into(),
            help: "Need Help?".into(),
            help_link: "Contact us".into(),
        }
    }
}

/// A card that asks for a one-time passcode.
pub struct OTPCard {
    length: usize,
    texts: OTPCardTexts,
    status: OTPCardStatus,
    submit: Option<SharedString>,
    help_disabled: bool,
    orb_size: f32,
    /// Made when first needed, as [`OTPCard::length`] is known by then.
    input: Option<Entity<OTPInput>>,
    /// The status and whether the theme is dark, as the boxes take their colors from them.
    look: Rc<Cell<(OTPCardStatus, bool)>>,
    orb: Rc<RefCell<Orb>>,
    failed: Option<Instant>,
    on_complete: Option<CodeHandler>,
    on_help: Option<ClickHandler>,
}

impl Default for OTPCard {
    fn default() -> Self {
        Self::new()
    }
}

impl OTPCard {
    /// Five empty boxes under a sphere of 260 digits, 204px wide.
    pub fn new() -> Self {
        Self {
            length: 5,
            texts: OTPCardTexts::default(),
            status: OTPCardStatus::Idle,
            submit: None,
            help_disabled: false,
            orb_size: 204.,
            input: None,
            look: Rc::default(),
            orb: Rc::new(RefCell::new(Orb::new(260))),
            failed: None,
            on_complete: None,
            on_help: None,
        }
    }

    /// How many boxes (3 to 8).
    pub fn length(mut self, length: usize) -> Self {
        self.length = length.clamp(3, 8);
        self
    }

    /// Changes the texts.
    pub fn texts(mut self, edit: impl FnOnce(&mut OTPCardTexts)) -> Self {
        edit(&mut self.texts);
        self
    }

    /// How many digits the sphere has (80 to 420).
    pub fn digit_count(mut self, count: usize) -> Self {
        self.orb = Rc::new(RefCell::new(Orb::new(count.clamp(80, 420))));
        self
    }

    /// Adds a button named `label` that checks the code, in place of checking it as soon as every box is filled. It
    /// takes a click, or Enter in a box, when every box is filled.
    pub fn submit(mut self, label: impl Into<SharedString>) -> Self {
        self.submit = Some(label.into());
        self
    }

    /// Runs `handler` with the code when every box is filled, or when [`OTPCard::submit`]'s button is pressed.
    pub fn on_complete(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_complete = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` when the link at the foot is clicked.
    pub fn on_help(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_help = Some(Rc::new(handler));
        self
    }

    /// Changes the texts of a card already drawn.
    pub fn set_texts(&mut self, edit: impl FnOnce(&mut OTPCardTexts), cx: &mut Context<Self>) {
        edit(&mut self.texts);
        cx.notify();
    }

    /// How wide the sphere is, in px (130 to 260).
    pub fn set_orb_size(&mut self, size: f32, cx: &mut Context<Self>) {
        let size = size.clamp(130., 260.);
        if self.orb_size != size {
            self.orb_size = size;
            cx.notify();
        }
    }

    /// Whether the link at the foot does nothing.
    pub fn set_help_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.help_disabled = disabled;
        cx.notify();
    }

    /// What the card shows.
    pub fn status(&self) -> OTPCardStatus {
        self.status
    }

    /// Shows how the check went. The boxes keep the code, and do not take the focus back ([`OTPCard::clear`],
    /// [`OTPCard::focus`]).
    pub fn set_status(&mut self, status: OTPCardStatus, cx: &mut Context<Self>) {
        self.status = status;
        self.failed = (status == OTPCardStatus::Error).then(Instant::now);
        let locked = matches!(status, OTPCardStatus::Verifying | OTPCardStatus::Success);
        if let Some(input) = &self.input {
            input.update(cx, |input, cx| input.set_disabled(locked, cx));
        }
        cx.notify();
    }

    /// Empties the boxes, whatever the status.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        if let Some(input) = &self.input {
            input.update(cx, |input, cx| input.set_value("", cx));
        }
        cx.notify();
    }

    /// Moves the focus to the first empty box.
    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input(window, cx).update(cx, |input, cx| input.focus(window, cx));
    }

    fn input(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<OTPInput> {
        if let Some(input) = &self.input {
            return input.clone();
        }
        let look = self.look.clone();
        let length = self.length;
        // The handlers run while the boxes are being updated, and the card may disable them.
        let (changing, completing, submitting) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
        let input = cx.new(|cx| {
            OTPInput::new(window, cx)
                .length(length)
                .focus_outline(false)
                .colors(move |colors| {
                    let (status, dark) = look.get();
                    paint_boxes(colors, status, dark);
                })
                .metrics(|metrics| {
                    metrics.fill = true;
                    metrics.box_height = 58.;
                    metrics.radius = Some(11.);
                    metrics.font_size = 20.;
                    metrics.disabled_opacity = 1.;
                })
                .on_change(move |_, _, cx| {
                    let card = changing.clone();
                    cx.defer(move |cx| {
                        card.update(cx, |card, cx| card.typed(cx)).ok();
                    });
                })
                .on_complete(move |_, window, cx| {
                    let card = completing.clone();
                    window.defer(cx, move |window, cx| {
                        let waits = card.update(cx, |card, _| {
                            card.orb.borrow_mut().push(1.);
                            card.submit.is_some()
                        });
                        if waits.is_ok_and(|waits| !waits) {
                            Self::check(&card, window, cx);
                        }
                    });
                })
                .on_submit(move |_, window, cx| {
                    let card = submitting.clone();
                    window.defer(cx, move |window, cx| Self::check(&card, window, cx));
                })
        });
        self.input.insert(input).clone()
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        self.orb.borrow_mut().push(0.55);
        if self.status == OTPCardStatus::Error {
            self.status = OTPCardStatus::Idle;
        }
        cx.notify();
    }

    /// The code, when every box is filled and it is not being checked.
    fn ready(&self, cx: &App) -> Option<String> {
        let code = self.input.as_ref()?.read(cx).code();
        let waits = matches!(self.status, OTPCardStatus::Idle | OTPCardStatus::Error);
        (waits && code.chars().count() == self.length).then_some(code)
    }

    fn check(card: &WeakEntity<Self>, window: &mut Window, cx: &mut App) {
        let checked = card.update(cx, |card, cx| {
            let (code, handler) = (card.ready(cx)?, card.on_complete.clone()?);
            card.set_status(OTPCardStatus::Verifying, cx);
            Some((code, handler))
        });
        if let Ok(Some((code, handler))) = checked {
            handler(&code, window, cx);
        }
    }

    fn sphere(&self, dark: bool, cx: &App) -> impl IntoElement + use<> {
        let orb = self.orb.clone();
        let (status, still) = (self.status, cx.reduce_motion());
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let mut orb = orb.borrow_mut();
                if !still {
                    orb.step(status);
                    window.request_animation_frame();
                }
                orb.paint(bounds, status, dark, window);
            },
        )
        .flex_none()
        .size(px(self.orb_size))
    }
}

/// The colors of the boxes in a status.
fn paint_boxes(colors: &mut OTPInputColors, status: OTPCardStatus, dark: bool) {
    let (ground, text, border, focused) = match dark {
        true => (hexa(0x070709, 0.8), 0xffffff, hexa(0xffffff, 0.16), 0xffffff),
        false => (hex(0xfafafb), 0x111113, hexa(0x000000, 0.15), 0x111113),
    };
    colors.background = ground;
    (colors.text, colors.border, colors.border_focused) = match status {
        OTPCardStatus::Error => (hex(ROSE_500), hex(ROSE_500).opacity(0.8), hex(ROSE_500)),
        OTPCardStatus::Success => (hex(SUCCESS), hex(SUCCESS), hex(SUCCESS)),
        _ => (hex(text), border, hex(focused)),
    };
}

impl Render for OTPCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = cx.theme().is_dark();
        self.look.set((self.status, dark));
        let input = self.input(window, cx);
        let wide = window.viewport_size().width >= BREAKPOINT_SM;
        let status = self.status;
        let texts = self.texts.clone();
        let (ground, line, text, muted) = match dark {
            true => (0x050506, hexa(0xffffff, 0.09), 0xf4f4f5, 0x7a7a82),
            false => (0xffffff, hexa(0x000000, 0.08), 0x111113, 0x71717a),
        };
        let shadows = match dark {
            true => vec![shadow(0., 28., 70., -24., hexa(0x000000, 0.92))],
            false => vec![
                shadow(0., 2., 10., 0., hexa(0x0f0f14, 0.05)),
                shadow(0., 26., 60., -28., hexa(0x0f0f14, 0.18)),
            ],
        };
        let (title, subtitle) = match status {
            OTPCardStatus::Idle => (texts.title, texts.description),
            OTPCardStatus::Verifying => (texts.title, texts.verifying),
            OTPCardStatus::Success => (texts.success_title, texts.success),
            OTPCardStatus::Error => (texts.title, texts.error),
        };
        let shift = self
            .failed
            .map(|failed| failed.elapsed().as_secs_f32() / SHAKE_SECONDS)
            .filter(|t| *t < 1. && !cx.reduce_motion())
            .map_or(0., |t| {
                window.request_animation_frame();
                motion::keyframes(&SHAKE, t, Easing::EASE_OUT)
            });
        let filled = !input.read(cx).code().is_empty();
        let reset = match status {
            OTPCardStatus::Success => Some(texts.again),
            // A page that empties the boxes itself needs no link for it.
            OTPCardStatus::Error if filled => Some(texts.retry),
            _ => None,
        };
        let link = |id: &'static str, label: SharedString| {
            Button::new(id)
                .label(label)
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Link)
        };
        let gap = if wide { 10. } else { 8. };
        let boxes = self.length as f32;
        div()
            .w_full()
            .max_w(px(356.))
            .rounded(px(28.))
            .border_1()
            .border_color(line)
            .bg(hex(ground))
            .shadow(shadows)
            .text_color(hex(text))
            .child(
                div()
                    .w_full()
                    .px(px(if wide { 28. } else { 24. }))
                    .pt(px(30.))
                    .pb(px(if wide { 28. } else { 24. }))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(self.sphere(dark, cx))
                    .child(
                        div()
                            .mt(px(28.))
                            .w_full()
                            .text_center()
                            .text_size(px(if wide { 31. } else { 28. }))
                            .line_height(px(if wide { 38.75 } else { 35. }))
                            .child(title),
                    )
                    .child(
                        div()
                            .mt(px(8.))
                            .w_full()
                            .max_w(px(260.))
                            // Two lines, so that the card keeps its height when the text changes.
                            .min_h(px(37.7))
                            .text_center()
                            .text_size(px(13.))
                            .line_height(px(18.85))
                            .text_color(match status {
                                OTPCardStatus::Error => hex(ROSE_500),
                                _ => hex(muted),
                            })
                            .child(subtitle),
                    )
                    .child(
                        div()
                            .relative()
                            .left(px(shift))
                            .mt(px(24.))
                            .w_full()
                            .max_w(px(boxes * 49. + (boxes - 1.) * gap))
                            .child(input),
                    )
                    .children(reset.map(|label| {
                        div()
                            .mt(px(16.))
                            .child(
                                link("otp-card-reset", label).on_click(cx.listener(|card, _, window, cx| {
                                    card.set_status(OTPCardStatus::Idle, cx);
                                    card.clear(cx);
                                    card.focus(window, cx);
                                })),
                            )
                    }))
                    .children(self.submit.clone().map(|label| {
                        let card = cx.weak_entity();
                        div().mt(px(20.)).w_full().flex().flex_col().child(
                            Button::new("otp-card-submit")
                                .label(label)
                                .disabled(self.ready(cx).is_none())
                                .on_click(move |_, window, cx| Self::check(&card, window, cx)),
                        )
                    }))
                    .children(self.on_help.clone().map(|handler| {
                        div()
                            .mt(px(24.))
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_center()
                            .gap(px(4.))
                            .text_size(px(12.))
                            .text_color(hex(muted))
                            .child(texts.help)
                            .child(
                                link("otp-card-help", texts.help_link)
                                    .disabled(self.help_disabled)
                                    .on_click(move |_, window, cx| handler(window, cx)),
                            )
                    })),
            )
    }
}

/// A digit on one of the shells of the sphere.
struct Digit {
    theta: f32,
    phi: f32,
    shell: f32,
    twist: f32,
    speed: f32,
    size: f32,
    digit: usize,
    /// The seconds until it becomes another digit.
    changes_in: f32,
}

/// A digit's glyph, and its width at a font size of 1.
type Glyph = (FontId, GlyphId, f32);

/// The turning sphere.
struct Orb {
    digits: Vec<Digit>,
    angle: f32,
    elapsed: f32,
    /// What typing adds to the speed and the light, from 1 down to 0.
    impulse: f32,
    last: Option<Instant>,
    /// 0 to 9, normal and semibold.
    glyphs: Option<[Vec<Glyph>; 2]>,
    rng: Rng,
}

/// A digit as it is seen: where it is, how near, and its size and opacity.
struct Seen {
    x: f32,
    y: f32,
    z: f32,
    size: f32,
    alpha: f32,
    digit: usize,
}

impl Orb {
    fn new(count: usize) -> Self {
        let mut rng = Rng::new();
        let golden = PI * (3. - 5_f32.sqrt());
        let digits = (0..count)
            .map(|i| {
                let shell = if i % 5 == 0 {
                    0.38 + rng.next() * 0.24
                } else if i % 3 == 0 {
                    0.64 + rng.next() * 0.18
                } else {
                    0.8 + rng.next() * 0.17
                };
                Digit {
                    theta: golden * i as f32 + (i % 6) as f32 * 0.42 + (rng.next() - 0.5) * 0.22,
                    phi: (1. - 2. * (i as f32 + 0.5) / count as f32).acos(),
                    shell,
                    twist: 0.85 + rng.next() * 0.55,
                    speed: 0.72 + rng.next() * 0.62,
                    size: 0.82 + rng.next() * 0.42,
                    digit: (rng.next() * 10.) as usize % 10,
                    changes_in: 0.25 + rng.next() * 2.2,
                }
            })
            .collect();
        Self {
            digits,
            angle: 0.,
            elapsed: 0.,
            impulse: 0.,
            last: None,
            glyphs: None,
            rng,
        }
    }

    fn push(&mut self, impulse: f32) {
        self.impulse = (self.impulse + impulse).min(1.);
    }

    /// Moves on by the time since the last frame.
    fn step(&mut self, status: OTPCardStatus) {
        let now = Instant::now();
        let last = self.last.replace(now).unwrap_or(now);
        let dt = (now - last).as_secs_f32().clamp(0.001, 0.05);
        self.elapsed += dt;
        self.impulse *= (-4.5 * dt).exp();
        let rate = match status {
            OTPCardStatus::Idle => 0.62,
            OTPCardStatus::Verifying => 2.15,
            OTPCardStatus::Success => 0.28,
            OTPCardStatus::Error => 1.3,
        };
        self.angle += dt * (rate + self.impulse * 1.45);
        let changing = match status {
            OTPCardStatus::Verifying => 2.8,
            _ => 1. + self.impulse * 2.2,
        };
        for digit in &mut self.digits {
            digit.changes_in -= dt * changing;
            if digit.changes_in <= 0. {
                digit.digit = (digit.digit + 1 + (self.rng.next() * 7.) as usize) % 10;
                digit.changes_in = 0.28 + self.rng.next() * 1.9;
            }
        }
    }

    /// Where each digit is seen in a sphere of `radius` round (0, 0), the farthest first.
    fn seen(&self, radius: f32, dark: bool) -> Vec<Seen> {
        const FOV: f32 = 2.6;
        let (sin_x, cos_x) = (0.42 + (self.elapsed * 0.42).sin() * 0.22).sin_cos();
        let (sin_z, cos_z) = ((self.elapsed * 0.28).cos() * 0.24).sin_cos();
        let mut seen: Vec<Seen> = self
            .digits
            .iter()
            .filter_map(|digit| {
                let (sin_phi, height) = digit.phi.sin_cos();
                // Turning each height by its own angle draws the digits out into ribbons.
                let theta = digit.theta + self.angle * digit.speed + height * digit.twist * 1.85;
                let x = sin_phi * theta.cos() * digit.shell;
                let y = height * digit.shell;
                let z = sin_phi * theta.sin() * digit.shell;
                let (y, z) = (y * cos_x - z * sin_x, y * sin_x + z * cos_x);
                let (x, y) = (x * cos_z - y * sin_z, x * sin_z + y * cos_z);
                let scale = radius * 0.94 * FOV / (FOV - z);
                let (x, y) = (x * scale, y * scale);
                let depth = ((z + 1.) * 0.5).clamp(0., 1.);
                let out = x.hypot(y) / radius;
                let rim = (1.06 - out.powf(4.2) * 0.45).clamp(0.22, 1.);
                let size = ((5.4 + depth.powf(1.35) * 6.8) * digit.size).round();
                if x.hypot(y) + size * 0.4 > radius {
                    return None;
                }
                let light = match dark {
                    true => 0.14 + depth.powf(1.7) * 0.84,
                    false => 0.14 + depth.powf(1.55) * 0.78,
                };
                let alpha = (light * rim + self.impulse * depth * 0.16).clamp(0.08, 0.98);
                Some(Seen {
                    x,
                    y,
                    z,
                    size,
                    alpha,
                    digit: digit.digit,
                })
            })
            .collect();
        seen.sort_by(|a, b| a.z.total_cmp(&b.z));
        seen
    }

    fn paint(&mut self, bounds: Bounds<Pixels>, status: OTPCardStatus, dark: bool, window: &mut Window) {
        let center = bounds.center();
        let radius = f32::from(bounds.size.width) / 2.;
        let color = match status {
            OTPCardStatus::Success => SUCCESS,
            OTPCardStatus::Error => 0xf43f5e,
            _ if dark => 0xffffff,
            _ => 0x111113,
        };
        let stops = match dark {
            true => [
                (0., rgba(color, 0.075 + self.impulse * 0.08)),
                (0.55, rgba(color, 0.018)),
                (1., rgba(0x000000, 0.26)),
            ],
            false => [
                (0., rgba(color, 0.045 + self.impulse * 0.05)),
                (0.7, rgba(color, 0.)),
                (1., rgba(color, 0.06)),
            ],
        };
        let glow = Gradient {
            stops: &stops,
            bands: 24,
            mix: Mix::Straight,
            alpha: 1.,
        };
        radial_gradient(window, Ellipse::circle(center, radius), 0.04, 1., glow);

        let seen = self.seen(radius, dark);
        let glyphs = self.glyphs.get_or_insert_with(|| {
            [FontWeight::NORMAL, FontWeight::SEMIBOLD]
                .map(|weight| (0..10).map(|digit| shape(digit, weight, window)).collect())
        });
        for digit in seen {
            let (font, glyph, width) = glyphs[usize::from(digit.z > 0.25)][digit.digit];
            // A digit is about 0.72 of the font size high.
            let at = point(
                center.x + px(digit.x - width * digit.size / 2.),
                center.y + px(digit.y + digit.size * 0.36),
            );
            let _ = window.paint_glyph(at, font, glyph, px(digit.size), hexa(color, digit.alpha));
        }

        let pulse = 0.85 + 0.2 * (self.elapsed * 2.8).sin();
        circle(
            window,
            center,
            (1.9 + self.impulse * 1.1) * pulse,
            hexa(color, if dark { 0.92 } else { 0.78 }),
        );

        let rim = match status {
            OTPCardStatus::Success | OTPCardStatus::Error => 0.9,
            _ if dark => 0.68 + self.impulse * 0.25,
            _ => 0.28 + self.impulse * 0.22,
        };
        let width = match status {
            OTPCardStatus::Verifying | OTPCardStatus::Success => 1.5,
            _ => 1.,
        };
        window.paint_quad(quad(
            bounds,
            px(radius),
            transparent_black(),
            px(width),
            hexa(color, rim),
            BorderStyle::Solid,
        ));
        if status == OTPCardStatus::Verifying {
            sweep(
                center,
                radius + 3.5,
                self.elapsed * 3.4,
                hexa(color, if dark { 0.9 } else { 0.75 }),
                window,
            );
        }
    }
}

/// The arc that goes round the sphere while the code is checked.
fn sweep(center: gpui::Point<Pixels>, radius: f32, from: f32, color: Hsla, window: &mut Window) {
    const STEPS: usize = 24;
    let at = |step: usize| {
        let angle = from + PI * 0.55 * step as f32 / STEPS as f32;
        point(center.x + px(angle.cos() * radius), center.y + px(angle.sin() * radius))
    };
    let mut path = PathBuilder::stroke(px(1.6));
    path.move_to(at(0));
    for step in 1..=STEPS {
        path.line_to(at(step));
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// The glyph of a digit in the font of the text around it.
fn shape(digit: usize, weight: FontWeight, window: &mut Window) -> Glyph {
    const SIZE: f32 = 16.;
    let text = SharedString::from(digit.to_string());
    let mut font = window.text_style().font();
    font.weight = weight;
    let run = TextRun {
        len: text.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(text, px(SIZE), &[run], None);
    let run = &line.runs[0];
    (run.font_id, run.glyphs[0].id, f32::from(line.width) / SIZE)
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;

    #[test]
    fn every_digit_seen_is_inside_the_rim_and_the_nearest_is_last() {
        let mut orb = Orb::new(260);
        orb.angle = 4.;
        orb.elapsed = 9.;
        let seen = orb.seen(100., false);
        assert!(seen.len() > 200);
        assert!(seen.iter().all(|digit| digit.x.hypot(digit.y) < 100.));
        assert!(seen.is_sorted_by(|a, b| a.z <= b.z));
    }

    // A code that is pasted is only sent once the user asks for it.
    #[gpui::test]
    fn with_a_button_a_full_code_waits_for_enter(cx: &mut TestAppContext) {
        let sent = Rc::new(RefCell::new(Vec::new()));
        let (card, mut cx) = cx.add_window_view(|_, _| {
            let sent = sent.clone();
            OTPCard::new()
                .length(3)
                .submit("Next")
                .on_complete(move |code, _, _| sent.borrow_mut().push(code.to_owned()))
        });
        let cx = &mut cx;
        cx.run_until_parked_with_frame();
        card.update_in(cx, |card, window, cx| card.focus(window, cx));
        cx.simulate_input("12");
        cx.simulate_keystrokes("enter");
        cx.simulate_input("3");
        assert!(sent.borrow().is_empty());
        assert_eq!(card.read_with(cx, |card, _| card.status()), OTPCardStatus::Idle);
        cx.simulate_keystrokes("enter");
        assert_eq!(*sent.borrow(), ["123"]);
        assert_eq!(card.read_with(cx, |card, _| card.status()), OTPCardStatus::Verifying);
    }
}
