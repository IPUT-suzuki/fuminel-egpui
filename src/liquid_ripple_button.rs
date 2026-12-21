//! EasyUI's Liquid Ripple Button (<https://easyui.site/components/liquid-ripple-button>).
//!
//! ## EasyUI との違い
//!
//! - hover の 1.02 倍と押したときの 0.97 倍は、地・枠・影・波・波紋・フォーカスの枠に掛けて中心を保って大きさを変え、
//!   文字とアイコンの大きさは変えていません
//! - 水面の光る線の 3 色のグラデーション（透明・`cyan-300/80`・透明）は、2 色のグラデーションを左右に 2 つ並べて
//!   描いています
//! - 文字の `drop-shadow-sm` は付けていません
//! - `tracking-tight` は、既定の文字（Water Ripple）に付けています。GPUI の字間は子に受け継がれないので、children の文に
//!   付けるには `TrackedText::new(文, -0.025)` を渡します
//! - 地の `overflow-hidden` は丸い角の形で中身を切りますが、GPUI の `overflow_hidden` は四角で切ります。波は丸い角の
//!   内側の形に合わせて `canvas` で描き、上半分の白い光りは上の角を丸めています。押したときの波紋の輪と水面の線の光りは、
//!   丸い角の外にも少し出ます
//! - `prefers-reduced-motion`（波と波紋を出さない）はありません

use web_time::Instant;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Hsla, IntoElement, MouseButton, ParentElement, PathBuilder,
    Pixels, Point, RenderOnce, Styled, Window, canvas, div, linear_color_stop, linear_gradient, point, prelude::*, px,
    radians, relative, rgb, rgba,
};

use crate::focus::{self, keyed_focus};
use crate::icon::{Icon, IconName};
use crate::layout::Measured;
use crate::motion::{self, Easing, Spring, Tween};
use crate::pointer::Pointer;
use crate::pressable::{self, OutlineTransition, TAP_KEYS, child_id};
use crate::tailwind::TailwindText;
use crate::tailwind::{CYAN_300, SKY_400, WHITE};
use crate::text::TrackedText;
use crate::theme::{ActiveTheme, shadow};

/// Tailwind's `tracking-tight`, in em.
const TRACKING_TIGHT: f32 = -0.025;

/// The look of a [`LiquidRippleButton`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum LiquidRippleButtonVariant {
    /// Light, with faint water and dark ripples.
    Primary,
    /// Raised and bordered, with bright water and glowing ripples.
    #[default]
    Secondary,
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A button with water flowing along its bottom half, rising when hovered, and rings spreading from where it is
/// pressed.
///
/// ```no_run
/// use egpui::{LiquidRippleButton, LiquidRippleButtonVariant};
/// use gpui::ParentElement as _;
/// # fn view() -> impl gpui::IntoElement {
/// LiquidRippleButton::new("generate")
///     .variant(LiquidRippleButtonVariant::Secondary)
///     .child("Generate preview")
/// # }
/// ```
#[derive(IntoElement)]
pub struct LiquidRippleButton {
    id: ElementId,
    variant: LiquidRippleButtonVariant,
    show_icon: bool,
    children: Vec<AnyElement>,
    on_click: Option<ClickHandler>,
}

impl LiquidRippleButton {
    /// A secondary button with the droplets icon and the label "Water Ripple" until a child is given.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            variant: LiquidRippleButtonVariant::default(),
            show_icon: true,
            children: Vec::new(),
            on_click: None,
        }
    }

    /// The look of the button.
    pub fn variant(mut self, variant: LiquidRippleButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Whether the droplets icon is before the label.
    pub fn show_icon(mut self, show_icon: bool) -> Self {
        self.show_icon = show_icon;
        self
    }

    /// Runs `handler` when the button is clicked.
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl ParentElement for LiquidRippleButton {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// A ring spreading from where the button was pressed.
struct Ripple {
    /// Where, from the top left of the button's ground.
    at: Point<f32>,
    started: Instant,
}

/// The rings live this long (the outer one's duration).
const RIPPLE_SECONDS: f32 = 0.75;
const RIPPLE_EASE: Easing = Easing::CubicBezier(0.16, 1., 0.3, 1.);
/// EasyUI keeps the last 3 rings and adds the new one.
const MAX_RIPPLES: usize = 4;

fn hsla(color: u32) -> Hsla {
    rgb(color).into()
}

impl RenderOnce for LiquidRippleButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let primary = self.variant == LiquidRippleButtonVariant::Primary;
        let pointer = Pointer::of(window, cx, &id);
        let focus = keyed_focus(window, cx, child_id(&id, "focus"), true);
        let key_press = pressable::key_press(window, cx, &id, "key-press", &focus);
        let mut now = pointer.clone();
        now.pressed |= *key_press.read(cx);
        let focus_visible = focus::is_focus_visible(&focus, window, cx);
        let ground = Measured::new(window, cx, pressable::child_id(&id, "bounds"));
        let ripples = window.use_keyed_state(child_id(&id, "ripples"), cx, |_, _| Vec::<Ripple>::new());

        let scale = motion::animate(
            window,
            cx,
            child_id(&id, "scale"),
            now.pick(1., 1.02, 0.97),
            Spring::SNAPPY,
        );
        let hover_target = if now.hovered { 1. } else { 0. };
        let hover = motion::animate(window, cx, child_id(&id, "hover"), hover_target, Tween::tailwind(0.3));
        let water = motion::animate(
            window,
            cx,
            child_id(&id, "water"),
            if now.hovered { 0.65 } else { 0.5 },
            Tween::new(0.5, Easing::EASE_OUT),
        );

        let theme = cx.theme();
        let (radius, accent_ring) = (theme.rounded_xl(), theme.accent_ring);
        let (bg, border, text, shadows) = if primary {
            (
                motion::mix_css(hsla(0xfafafa), hsla(WHITE), hover),
                None,
                hsla(0x050505),
                vec![shadow(0., 2., 10., 0., rgba(0x0000004d).into())],
            )
        } else {
            (
                motion::mix_css(theme.surface_raised, theme.bg, hover),
                Some(motion::mix_css(hsla(0x3a3a3a), hsla(0x525252), hover)),
                theme.text_primary,
                vec![shadow(0., 4., 16., 0., rgba(0x00000066).into())],
            )
        };

        let started = Instant::now();
        let drawn: Vec<(Point<f32>, f32)> = ripples.update(cx, |ripples, _| {
            ripples.retain(|ripple| started.duration_since(ripple.started).as_secs_f32() < RIPPLE_SECONDS);
            ripples
                .iter()
                .map(|ripple| (ripple.at, started.duration_since(ripple.started).as_secs_f32()))
                .collect()
        });
        if !drawn.is_empty() {
            window.request_animation_frame();
        }

        let add_ripple = {
            let ripples = ripples.clone();
            let ground = ground.clone();
            move |position: Point<Pixels>, cx: &mut App| {
                let at = pressable::local(ground.bounds_or_default(cx), position);
                ripples.update(cx, |ripples, cx| {
                    ripples.push(Ripple {
                        at,
                        started: Instant::now(),
                    });
                    let extra = ripples.len().saturating_sub(MAX_RIPPLES);
                    ripples.drain(..extra);
                    cx.notify();
                });
            }
        };

        let started_at = *window
            .use_keyed_state(child_id(&id, "waves-started"), cx, |_, _| Instant::now())
            .read(cx);
        // `overflow-hidden` with `rounded-xl` cuts the water at the ground's inner corners; GPUI cuts only to a
        // rectangle, so the waves are drawn already cut.
        let inner_radius = f32::from(radius) - if primary { 0. } else { 1. };
        let waves = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(relative(water))
            .overflow_hidden()
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        window.request_animation_frame();
                        let seconds = started_at.elapsed().as_secs_f32();
                        let back = hsla(SKY_400).opacity(if primary { 0.2 } else { 0.35 });
                        let front = hsla(CYAN_300).opacity(if primary { 0.3 } else { 0.55 });
                        // The back wave slides right every 6s, the front one left every 4s.
                        for (path, color, offset) in [
                            (&BACK_WAVE, back, (seconds / 6.).fract() - 1.),
                            (&FRONT_WAVE, front, -(seconds / 4.).fract()),
                        ] {
                            paint_wave(bounds, path, offset, water, inner_radius, color, window);
                        }
                    },
                )
                .size_full(),
            )
            .child(glow_line());

        let sheen = div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(relative(0.5))
            .rounded_tl(px(inner_radius))
            .rounded_tr(px(inner_radius))
            .bg(linear_gradient(
                180.,
                linear_color_stop(hsla(WHITE).opacity(0.1), 0.),
                linear_color_stop(hsla(WHITE).opacity(0.), 1.),
            ));

        let rings = drawn.into_iter().flat_map(|(at, seconds)| {
            let outer = RIPPLE_EASE.apply(seconds / RIPPLE_SECONDS);
            let inner = RIPPLE_EASE.apply(seconds / 0.55);
            let outer_ring = ring(at, 4.5 * outer, 2., if primary { 0.6 } else { 0.95 } * (1. - outer))
                .border_color(if primary {
                    hsla(0x000000).opacity(0.5)
                } else {
                    hsla(CYAN_300)
                })
                .bg(if primary {
                    hsla(0x000000).opacity(0.2)
                } else {
                    hsla(SKY_400).opacity(0.3)
                })
                .when(!primary, |ring| {
                    ring.shadow(vec![shadow(0., 0., 20. * 4.5 * outer, 0., rgba(0x67e8f9cc).into())])
                });
            let inner_ring = (seconds < 0.55).then(|| {
                ring(at, 2.8 * inner, 1., if primary { 0.5 } else { 0.85 } * (1. - inner)).border_color(if primary {
                    hsla(0x000000).opacity(0.4)
                } else {
                    hsla(WHITE).opacity(0.8)
                })
            });
            [Some(outer_ring), inner_ring].into_iter().flatten()
        });

        let icon_color = motion::mix_css(text, hsla(CYAN_300), hover);
        let icon = self.show_icon.then(|| {
            div().opacity(motion::lerp(0.9, 1., hover)).child(
                Icon::new(IconName::Droplets)
                    .color(icon_color)
                    .scale(motion::lerp(1., 1.15, hover))
                    .rotate(radians(motion::lerp(0., 12., hover).to_radians())),
            )
        });
        let label: Vec<AnyElement> = if self.children.is_empty() {
            vec![TrackedText::new("Water Ripple", TRACKING_TIGHT).into_any_element()]
        } else {
            self.children
        };

        let element = div()
            .id(id.clone())
            .relative()
            .flex()
            .flex_none()
            .min_h_12()
            .items_center()
            .justify_center()
            // The border is drawn by the ground below; the padding makes room for it.
            .px(px(if primary { 24. } else { 25. }))
            .py(px(if primary { 12. } else { 13. }))
            .tw_text_sm()
            .font_weight(FontWeight::MEDIUM)
            .text_color(text)
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, {
                let add_ripple = add_ripple.clone();
                move |event, _, cx| add_ripple(event.position, cx)
            })
            .track_focus(&focus)
            // framer-motion presses the focused button on Enter with a `pointerdown` of no position (the viewport's
            // top left), where `onPointerDown` puts a ripple.
            .on_key_down(move |event, _, cx| {
                if TAP_KEYS.contains(&event.keystroke.key.as_str())
                    && !event.keystroke.modifiers.modified()
                    && !event.is_held
                {
                    add_ripple(Point::default(), cx);
                }
            });
        let element = pointer.track(element);
        let element = pressable::track_key_press(element, &key_press, TAP_KEYS);
        let element = match self.on_click {
            Some(on_click) => element.on_click(on_click),
            None => element,
        };
        element
            .child(
                pressable::scaled(scale)
                    .overflow_hidden()
                    .rounded(cx.theme().rounded_xl())
                    .bg(bg)
                    .when_some(border, |ground, border| ground.border_1().border_color(border))
                    .shadow(shadows)
                    .child(ground.probe())
                    .child(waves)
                    .child(sheen)
                    .children(rings),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap_2()
                    .children(icon)
                    .child(div().flex().items_center().children(label)),
            )
            // `.focus-ring`, moved by `transition-all duration-300`.
            .children(
                pressable::css_outline(
                    window,
                    cx,
                    child_id(&id, "outline"),
                    focus_visible,
                    radius,
                    1.,
                    1.,
                    accent_ring,
                    OutlineTransition::All(Tween::tailwind(0.3), text),
                )
                .map(|outline| pressable::scaled(scale).child(outline)),
            )
    }
}

/// A ring of `width` px (before `scale`), 96px across at `scale` 1, centered on `at`.
fn ring(at: Point<f32>, scale: f32, width: f32, opacity: f32) -> gpui::Div {
    let size = 96. * scale;
    div()
        .absolute()
        .left(px(at.x - size / 2.))
        .top(px(at.y - size / 2.))
        .size(px(size))
        .rounded_full()
        .border(px(width * scale))
        .opacity(opacity.max(0.))
}

/// The outline of a wave in its 2000 × 100 box, as `(control, end)` of quadratic Béziers after a start point: EasyUI's
/// `M … Q … T … T … T …` with each `T`'s control point reflected from the one before.
struct WavePath {
    start: (f32, f32),
    curves: [((f32, f32), (f32, f32)); 4],
}

impl WavePath {
    /// The outline's height at `x` in its box. Each control point is halfway across its curve, so `x` moves evenly
    /// along it.
    fn y_at(&self, x: f32) -> f32 {
        let mut from = self.start;
        for ((_, control_y), to) in self.curves {
            if x <= to.0 {
                let t = ((x - from.0) / (to.0 - from.0)).clamp(0., 1.);
                return (1. - t).powi(2) * from.1 + 2. * t * (1. - t) * control_y + t * t * to.1;
            }
            from = to;
        }
        from.1
    }
}

const BACK_WAVE: WavePath = WavePath {
    start: (0., 30.),
    curves: [
        ((250., 70.), (500., 30.)),
        ((750., -10.), (1000., 30.)),
        ((1250., 70.), (1500., 70.)),
        ((1750., 70.), (2000., 30.)),
    ],
};

const FRONT_WAVE: WavePath = WavePath {
    start: (0., 45.),
    curves: [
        ((250., 10.), (500., 45.)),
        ((750., 80.), (1000., 45.)),
        ((1250., 10.), (1500., 10.)),
        ((1750., 10.), (2000., 45.)),
    ],
};

/// Paints `path`, stretched over twice the width of `water` (the water's bounds) and moved left by `offset` widths,
/// inside the ground's rounded inner edge: the water fills `fill` of the ground's height and the inner corners have
/// `radius`.
fn paint_wave(
    water: gpui::Bounds<Pixels>,
    path: &WavePath,
    offset: f32,
    fill: f32,
    radius: f32,
    color: Hsla,
    window: &mut Window,
) {
    let (width, height): (f32, f32) = (water.size.width.into(), water.size.height.into());
    if width <= 0. || height <= 0. || fill <= 0. {
        return;
    }
    let ground_top = height - height / fill;
    let radius = radius.clamp(0., width / 2.).min(height / fill / 2.);
    let surface = |x: f32| path.y_at((x / width - offset) / 2. * 2000.) / 100. * height;
    // How far the rounded corners cut into the ground at `x`, from its top and from its bottom.
    let corner = |x: f32| {
        let from_edge = x.min(width - x);
        if from_edge >= radius {
            0.
        } else {
            radius - (radius * radius - (radius - from_edge).powi(2)).max(0.).sqrt()
        }
    };
    let steps = width.ceil().max(1.) as usize;
    let xs = (0..=steps).map(|step| (step as f32 / steps as f32) * width);
    let at = |x: f32, y: f32| water.origin + point(px(x), px(y));
    let mut builder = PathBuilder::fill();
    for (index, x) in xs.clone().enumerate() {
        let top = surface(x).max(ground_top + corner(x));
        if index == 0 {
            builder.move_to(at(x, top));
        } else {
            builder.line_to(at(x, top));
        }
    }
    for x in xs.rev() {
        builder.line_to(at(x, height - corner(x)));
    }
    builder.close();
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

/// The glowing line along the water's surface: transparent at both ends, `cyan-300/80` in the middle.
fn glow_line() -> impl IntoElement {
    let glow = hsla(CYAN_300).opacity(0.8);
    let clear = hsla(CYAN_300).opacity(0.);
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(1.))
        .flex()
        .shadow(vec![shadow(0., 0., 8., 0., rgba(0x67e8f9cc).into())])
        .child(div().flex_1().h_full().bg(linear_gradient(
            90.,
            linear_color_stop(clear, 0.),
            linear_color_stop(glow, 1.),
        )))
        .child(div().flex_1().h_full().bg(linear_gradient(
            90.,
            linear_color_stop(glow, 0.),
            linear_color_stop(clear, 1.),
        )))
}

#[cfg(test)]
mod tests {
    use super::BACK_WAVE;

    #[test]
    fn the_wave_outline_passes_its_points() {
        assert_eq!(BACK_WAVE.y_at(0.), 30.);
        assert_eq!(BACK_WAVE.y_at(500.), 30.);
        assert_eq!(BACK_WAVE.y_at(1500.), 70.);
        // Halfway along a curve: a quarter of each end and half of the control point.
        assert_eq!(BACK_WAVE.y_at(250.), 50.);
        assert_eq!(BACK_WAVE.y_at(750.), 10.);
    }
}
