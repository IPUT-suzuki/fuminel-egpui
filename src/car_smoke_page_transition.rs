//! EasyUI's Car Smoke Page Transition (<https://easyui.site/components/car-smoke-page-transition>): pressing the
//! trigger sends a drifting supercar across the window, trailing tire smoke, skid marks and speed lines, and fades
//! the window to the background color, the moment to change the page.
//!
//! What easyui.site shows is copied as it is, though two parts of it look unintended:
//!
//! - The smoke's `<canvas>` is sized only when the window is resized, so it keeps the browser's default size,
//!   300 × 150, stretched over the window, while the smoke is placed in the window's CSS px: the smoke shows only
//!   while the car's rear wheel is within the first 300 px, stretched, near the bottom of the window.
//! - framer-motion gives the wheels' SVG groups `transform-box: fill-box`, so their `originX: "81px"` is measured
//!   from each wheel's top left corner: the wheels turn about points away from the car.
//!
//! # EasyUI との違い
//!
//! - 元は車を SVG で描き、その `<div>` を CSS で回す。GPUI は要素を回せないので、毎フレーム、その時の車の向き・車輪の
//!   回り方を書き込んだ SVG を作り、GPUI の SVG の描き方（resvg）で画像にして描く。SVG の画像は画面に出ている部分と、
//!   影が届く範囲だけを作る
//! - 車の影（CSS の `drop-shadow`）は、SVG の filter（`feDropShadow`）にすると 1 回 30〜55ms かかるので、車の画像の
//!   透明度を 4 × 4 画素ずつまとめ、3 回の box blur でぼかして、別の画像として車の下に描く。release の build で車と影を
//!   1 回 4〜8ms で作る。debug の build では resvg が遅く、1 回 0.3〜1 秒かかるので、車がとびとびに描かれる
//! - 車の SVG の `<div>` は、元は文字の行の中に置かれるので、SVG の下に文字の下がりの分の隙間ができ、回る中心が
//!   その分（数 px）下にある。ここでは SVG の中心で回す
//! - 煙の canvas は、元は 300 × 150 の画素に描いてから引き伸ばすので、ぼやける。ここでは同じ形と色を、引き伸ばした
//!   大きさで直に描くので、煙と線の縁がはっきりしている。煙の粒の `rotation` は、円の放射グラデーションの見た目を
//!   変えないので持たない
//! - 煙・あと・線の動きは、元と同じく描くたびに 1 歩進める（120 Hz の画面では 60 Hz の 2 倍の速さで動く。Chrome の元も同じ）
//! - 初めのボタンの `tracking-tight` は、`text::TrackedText` で字の間を詰める
//! - 押している間の `active:scale-95`、読み上げ用の `aria-*` は無い。`prefers-reduced-motion` で車を
//!   出さずに覆うだけにする働きも無い
//! - トリガーの中の要素に click の処理があると、その要素にフォーカスがあるときの Enter・Space で、車が走り出すのと一緒に
//!   その click も呼ばれる。元は `keydown` で `preventDefault` するので、中の `<button>` の click は起きない。GPUI は
//!   フォーカスのある要素の click を `keyup` で呼び、`keydown` の `prevent_default` を見ないため

use std::{f32::consts::PI, fmt::Write, rc::Rc, sync::Arc};
use web_time::Instant;

use gpui::{
    AnyElement, App, Bounds, Corners, ElementId, FontWeight, Hsla, IntoElement, KeyDownEvent, ParentElement, Pixels,
    Point, RenderImage, RenderOnce, Styled, Window, canvas, deferred, div, fill, point, prelude::*, px, rgb, size,
};

use crate::canvas_2d::{self, Ellipse, Gradient, Mesh, Mix, Rng, Stop, gradient_at, keyframes, radial_gradient, rgba};
use crate::focus::{focus_ring, is_focus_visible};
use crate::motion::Easing;
use crate::pressable::child_id;
use crate::tailwind::TailwindText;
use crate::tailwind::{BREAKPOINT_LG, BREAKPOINT_SM, TailwindShadow};
use crate::text::TrackedText;
use crate::theme::ActiveTheme;

const MAX_SMOKE_PARTICLES: usize = 160;
/// Smooth entry, a controlled slide in the middle, and an explosive launch.
const DRIFT_TRANSIT_EASE: Easing = Easing::CubicBezier(0.22, 1., 0.36, 1.);
/// The size of the smoke's `<canvas>`: the browser's default, which EasyUI never changes.
const CANVAS: (f32, f32) = (300., 150.);

/// Which way the car drives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum CarDirection {
    /// From the left edge of the window to the right.
    #[default]
    LeftToRight,
    /// From the right edge of the window to the left.
    RightToLeft,
}

/// How large the car is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum CarSize {
    /// 180 px wide.
    Sm,
    /// 310 px wide.
    #[default]
    Md,
    /// 420 px wide.
    Lg,
}

/// How much smoke the rear wheel makes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum SmokeDensity {
    /// No smoke, and no speed lines.
    Off,
    /// 2 puffs a frame.
    Low,
    /// 4 puffs a frame.
    #[default]
    Medium,
    /// 6 puffs a frame.
    High,
}

/// Where the car drives, from the top of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub enum CarVerticalPosition {
    /// The car's top at the middle of the window.
    #[default]
    Center,
    /// At 72% of the window's height.
    Bottom,
    /// At 30% of the window's height.
    Top,
    /// At this percent of the window's height.
    Percent(f32),
}

impl CarVerticalPosition {
    fn fraction(self) -> f32 {
        match self {
            Self::Center => 0.5,
            Self::Top => 0.3,
            Self::Bottom => 0.72,
            Self::Percent(percent) => percent / 100.,
        }
    }
}

/// The car's width and its scale for a window `viewport_width` px wide.
fn car_dimensions(car_size: CarSize, viewport_width: f32) -> (f32, f32) {
    let base = match car_size {
        CarSize::Sm => 180.,
        CarSize::Md => 310.,
        CarSize::Lg => 420.,
    };
    let scale = if px(viewport_width) < BREAKPOINT_SM {
        0.55
    } else if px(viewport_width) < BREAKPOINT_LG {
        0.8
    } else {
        1.
    };
    (base * scale, scale)
}

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// A trigger that sends a drifting car across the window and fades the window out behind it.
///
/// ```no_run
/// use egpui::CarSmokePageTransition;
/// # fn view() -> impl gpui::IntoElement {
/// CarSmokePageTransition::new("launch").on_transition_complete(|_, _| {
///     // change the page
/// })
/// # }
/// ```
#[derive(IntoElement)]
pub struct CarSmokePageTransition {
    id: ElementId,
    direction: CarDirection,
    car_duration: f32,
    car_delay: f32,
    car_size: CarSize,
    smoke_density: SmokeDensity,
    smoke_lifetime: f32,
    show_speed_lines: bool,
    page_transition_delay: f32,
    page_transition_duration: f32,
    reset_delay: f32,
    on_transition_complete: Option<Handler>,
    vertical_position: CarVerticalPosition,
    children: Vec<AnyElement>,
}

impl CarSmokePageTransition {
    /// EasyUI's "Launch Transition →" button, and a medium car from the left.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            direction: CarDirection::default(),
            car_duration: 1350.,
            car_delay: 0.,
            car_size: CarSize::default(),
            smoke_density: SmokeDensity::default(),
            smoke_lifetime: 1400.,
            show_speed_lines: true,
            page_transition_delay: 900.,
            page_transition_duration: 400.,
            reset_delay: 350.,
            on_transition_complete: None,
            vertical_position: CarVerticalPosition::default(),
            children: Vec::new(),
        }
    }

    /// Which way the car drives.
    pub fn direction(mut self, direction: CarDirection) -> Self {
        self.direction = direction;
        self
    }

    /// How long (ms) the car takes to cross the window.
    pub fn car_duration(mut self, duration: f32) -> Self {
        self.car_duration = duration;
        self
    }

    /// How long (ms) the car waits before it moves.
    pub fn car_delay(mut self, delay: f32) -> Self {
        self.car_delay = delay;
        self
    }

    /// How large the car is.
    pub fn car_size(mut self, size: CarSize) -> Self {
        self.car_size = size;
        self
    }

    /// How much smoke the rear wheel makes.
    pub fn smoke_density(mut self, density: SmokeDensity) -> Self {
        self.smoke_density = density;
        self
    }

    /// How long (ms) a puff of smoke lasts.
    pub fn smoke_lifetime(mut self, lifetime: f32) -> Self {
        self.smoke_lifetime = lifetime;
        self
    }

    /// Whether streaks fly back from the car.
    pub fn show_speed_lines(mut self, show: bool) -> Self {
        self.show_speed_lines = show;
        self
    }

    /// When (ms after the car starts) the transition is complete, less 100 ms.
    pub fn page_transition_delay(mut self, delay: f32) -> Self {
        self.page_transition_delay = delay;
        self
    }

    /// How long (ms) the window takes to fade to the background color.
    pub fn page_transition_duration(mut self, duration: f32) -> Self {
        self.page_transition_duration = duration;
        self
    }

    /// How long (ms) the faded window stays before it clears.
    pub fn reset_delay(mut self, delay: f32) -> Self {
        self.reset_delay = delay;
        self
    }

    /// Called when the transition is complete: change the page here.
    pub fn on_transition_complete(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_transition_complete = Some(Rc::new(handler));
        self
    }

    /// Where the car drives.
    pub fn vertical_position(mut self, position: CarVerticalPosition) -> Self {
        self.vertical_position = position;
        self
    }
}

impl ParentElement for CarSmokePageTransition {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// A puff of smoke, in the canvas's pixels.
struct Smoke {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    size: f32,
    max_size: f32,
    opacity: f32,
    life: f32,
    max_life: f32,
}

/// A piece of a skid mark.
struct Skid {
    from: (f32, f32),
    to: (f32, f32),
    opacity: f32,
    width: f32,
}

/// A speed line, from its head at (`x`, `y`) back `length`.
struct SpeedLine {
    x: f32,
    y: f32,
    length: f32,
    vx: f32,
    opacity: f32,
    width: f32,
}

/// The car at a moment: its left edge, how far it is lowered, and its angles in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pose {
    pub x: f32,
    pub y_offset: f32,
    pub drift: f32,
    pub steer: f32,
    pub wheel: f32,
}

/// The times (ms after the press) of a transition, as `startTransition` sets them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Timeline {
    pub car_delay: f32,
    pub car_duration: f32,
    pub page_transition_delay: f32,
    pub page_transition_duration: f32,
    pub reset_delay: f32,
    pub start_x: f32,
    pub end_x: f32,
    pub scale: f32,
    pub ltr: bool,
    pub wheel_turn: f32,
}

impl Timeline {
    pub(crate) fn new(props: (&CarSmokePageTransition, f32), car_width: f32, scale: f32) -> Self {
        let (props, viewport_width) = props;
        let ltr = props.direction == CarDirection::LeftToRight;
        let start_x = if ltr { -car_width - 100. } else { viewport_width + 100. };
        let end_x = if ltr { viewport_width + 160. } else { -car_width - 160. };
        let travel = (end_x - start_x).abs();
        let circumference = 2. * PI * 14. * scale;
        Self {
            car_delay: props.car_delay,
            car_duration: props.car_duration,
            page_transition_delay: props.page_transition_delay,
            page_transition_duration: props.page_transition_duration,
            reset_delay: props.reset_delay,
            start_x,
            end_x,
            scale,
            ltr,
            wheel_turn: travel / circumference * 360. * if ltr { 1. } else { -1. } * 1.35,
        }
    }

    /// The car at `t` ms.
    pub(crate) fn pose(&self, t: f32) -> Pose {
        let p = ((t - self.car_delay) / self.car_duration.max(1.)).clamp(0., 1.);
        let sign = if self.ltr { 1. } else { -1. };
        let travel = DRIFT_TRANSIT_EASE.apply(p);
        let max_drift = -6.5 * sign;
        let s = self.scale;
        Pose {
            x: self.start_x + (self.end_x - self.start_x) * travel,
            y_offset: keyframes(
                &[0., -4. * s, 3. * s, 5. * s, -2. * s, 0.],
                Some(&[0., 0.2, 0.45, 0.68, 0.85, 1.]),
                Easing::EASE_IN_OUT,
                p,
            ),
            drift: keyframes(
                &[0., 0., max_drift, max_drift * 0.7, 1.5 * sign, 0.],
                Some(&[0., 0.22, 0.48, 0.7, 0.88, 1.]),
                Easing::EASE_IN_OUT,
                p,
            ),
            steer: keyframes(
                &[0., 14. * sign, 18. * sign, 6. * sign, 0.],
                Some(&[0., 0.26, 0.52, 0.74, 1.]),
                Easing::EASE_IN_OUT,
                p,
            ),
            wheel: self.wheel_turn * travel,
        }
    }

    /// When the transition is complete, and `onTransitionComplete` is called.
    pub(crate) fn complete_at(&self) -> f32 {
        self.car_delay + self.page_transition_delay + 100.
    }

    /// When the faded window starts to clear.
    fn reset_at(&self) -> f32 {
        self.complete_at() + self.reset_delay + self.page_transition_duration
    }

    /// When it is all over, and the trigger can be pressed again.
    pub(crate) fn end_at(&self) -> f32 {
        self.reset_at() + 350.
    }

    /// How opaque the background color over the window is at `t` ms.
    pub(crate) fn wipe(&self, t: f32) -> f32 {
        let fade_from = self.car_delay + self.car_duration * 0.65;
        let up = |t: f32| {
            if t < fade_from {
                0.
            } else {
                let k = (t - fade_from) / self.page_transition_duration.max(1.);
                Easing::CubicBezier(0.16, 1., 0.3, 1.).apply(k.clamp(0., 1.))
            }
        };
        let reset = self.reset_at();
        if t < reset {
            up(t)
        } else {
            up(reset) * (1. - Easing::EASE_IN.apply(((t - reset) / 350.).clamp(0., 1.)))
        }
    }
}

/// What the smoke's canvas reads from the props each frame.
#[derive(Clone, Copy)]
struct Smokes {
    ltr: bool,
    scale: f32,
    car_y: f32,
    density: f32,
    lifetime: f32,
    speed_lines: bool,
}

struct Run {
    start: Instant,
    timeline: Timeline,
    completed: bool,
    smoke: Vec<Smoke>,
    skids: Vec<Skid>,
    lines: Vec<SpeedLine>,
    last_wheel: Option<(f32, f32)>,
    /// The car's picture and its shadow's, and where in the window (CSS px) they go.
    pictures: Vec<(Arc<RenderImage>, Bounds<f32>)>,
    shadow_scratch: Vec<u8>,
}

impl Run {
    /// One frame of EasyUI's `renderCanvasFrame`, with the car at `pose`.
    fn step(&mut self, pose: Pose, smokes: Smokes, rng: &mut Rng) {
        let dir = if smokes.ltr { 1. } else { -1. };
        let scale = smokes.scale;
        // Where the rear tire touches the ground, the car turned about its middle.
        let rear_local_x = if smokes.ltr { 81. } else { 279. };
        let effective_y = smokes.car_y + pose.y_offset;
        let (center_x, center_y) = (pose.x + 180. * scale, effective_y + 60. * scale);
        let (sin, cos) = (pose.drift * PI / 180.).sin_cos();
        let (rel_x, rel_y) = ((rear_local_x - 150.) * scale, (82. - 50.) * scale);
        let wheel = (
            center_x + rel_x * cos - rel_y * sin,
            center_y + rel_x * sin + rel_y * cos,
        );

        let drifting = pose.drift.abs() > 1.2;
        if drifting {
            if let Some(last) = self.last_wheel {
                self.skids.push(Skid {
                    from: last,
                    to: wheel,
                    opacity: 0.55,
                    width: 5. * scale,
                });
            }
            self.last_wheel = Some(wheel);
        } else {
            self.last_wheel = None;
        }
        self.skids.retain_mut(|skid| {
            skid.opacity -= 0.006;
            skid.opacity > 0.
        });

        if smokes.density > 0. {
            let multiplier = if drifting { 1.8 } else { 1. };
            let count = ((smokes.density * multiplier).round() as usize)
                .min(MAX_SMOKE_PARTICLES.saturating_sub(self.smoke.len()));
            for _ in 0..count {
                let size = (10. + rng.next() * 18.) * scale;
                let life = smokes.lifetime * (0.8 + rng.next() * 0.5);
                let vx = -dir * (3.5 + rng.next() * 5.5) * scale;
                let vy = (-1.2 + (rng.next() * 2.4 - 1.2)) * scale;
                self.smoke.push(Smoke {
                    x: wheel.0 + (rng.next() * 14. - 7.) * scale,
                    y: wheel.1 + (rng.next() * 10. - 5.) * scale,
                    vx,
                    vy,
                    size,
                    max_size: size * (3.2 + rng.next() * 2.),
                    opacity: 0.75 + rng.next() * 0.25,
                    life,
                    max_life: life,
                });
            }
        }

        if smokes.speed_lines && smokes.density > 0. && self.lines.len() < 14 {
            let x = pose.x - if smokes.ltr { 50. } else { -50. } * scale;
            for _ in 0..2 {
                let offset = rng.next() * 70. - 35.;
                self.lines.push(SpeedLine {
                    x,
                    y: effective_y + offset * scale,
                    length: (40. + rng.next() * 80.) * scale,
                    vx: -dir * (14. + rng.next() * 10.) * scale,
                    opacity: 0.65 + rng.next() * 0.35,
                    width: (1.2 + rng.next() * 1.8) * scale,
                });
            }
        }
        self.lines.retain_mut(|line| {
            line.x += line.vx;
            line.opacity -= 0.022;
            line.opacity > 0.
        });

        self.smoke.retain_mut(|puff| {
            puff.x += puff.vx;
            puff.y += puff.vy;
            puff.life -= 16.67;
            let (_, opacity) = puff.now();
            puff.life > 0. && opacity > 0.01
        });
    }
}

impl Smoke {
    /// Its radius and opacity now.
    fn now(&self) -> (f32, f32) {
        let progress = 1. - (self.life / self.max_life).max(0.);
        (
            self.size + (self.max_size - self.size) * progress,
            self.opacity * (1. - progress.powf(1.8)),
        )
    }
}

/// A round-ended line from `from` to `to`, `width` wide, cut into `pieces` along its length: each piece a convex
/// polygon, the first with the round start and the last with the round end.
fn capsule(from: (f32, f32), to: (f32, f32), width: f32, pieces: usize) -> Vec<Vec<(f32, f32)>> {
    let half = width / 2.;
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let length = dx.hypot(dy);
    const CAP: usize = 8;
    if length < 1e-4 {
        return vec![
            (0..CAP * 2)
                .map(|i| {
                    let angle = i as f32 / (CAP * 2) as f32 * 2. * PI;
                    (from.0 + half * angle.cos(), from.1 + half * angle.sin())
                })
                .collect(),
        ];
    }
    let u = (dx / length * half, dy / length * half);
    let n = (-u.1, u.0);
    let at = |t: f32| (from.0 + dx * t, from.1 + dy * t);
    let shift = |p: (f32, f32), v: (f32, f32), k: f32| (p.0 + v.0 * k, p.1 + v.1 * k);
    (0..pieces)
        .map(|piece| {
            let (a, b) = (at(piece as f32 / pieces as f32), at((piece + 1) as f32 / pieces as f32));
            let mut polygon = vec![shift(a, n, 1.), shift(b, n, 1.)];
            if piece + 1 == pieces {
                // Round from +n through +u to -n.
                polygon.extend((1..CAP).map(|i| {
                    let (sin, cos) = (PI * i as f32 / CAP as f32).sin_cos();
                    (b.0 + n.0 * cos + u.0 * sin, b.1 + n.1 * cos + u.1 * sin)
                }));
            }
            polygon.extend([shift(b, n, -1.), shift(a, n, -1.)]);
            if piece == 0 {
                polygon.extend((1..CAP).map(|i| {
                    let (sin, cos) = (PI * i as f32 / CAP as f32).sin_cos();
                    (a.0 - n.0 * cos - u.0 * sin, a.1 - n.1 * cos - u.1 * sin)
                }));
            }
            polygon
        })
        .collect()
}

/// Paints the smoke's canvas, stretched from its 300 × 150 pixels over the window.
fn paint_smoke(window: &mut Window, run: &Run, ltr: bool, dark: bool, viewport: (f32, f32)) {
    let (sx, sy) = (viewport.0 / CANVAS.0, viewport.1 / CANVAS.1);
    let place = |(x, y): (f32, f32)| point(px(x * sx), px(y * sy));
    // Whether a shape reaching `reach` from (x, y) shows on the canvas at all.
    let shows = |(x, y): (f32, f32), reach: f32| {
        x + reach >= 0. && x - reach <= CANVAS.0 && y + reach >= 0. && y - reach <= CANVAS.1
    };
    let fill_polygon = |window: &mut Window, polygon: &[(f32, f32)], color: Hsla| {
        let points: Vec<Point<Pixels>> = polygon.iter().copied().map(place).collect();
        let mut mesh = Mesh::new();
        mesh.fan(&points);
        mesh.paint(window, color);
    };

    for skid in run.skids.iter().rev() {
        let reach = (skid.to.0 - skid.from.0).abs().max((skid.to.1 - skid.from.1).abs()) + skid.width;
        if !shows(skid.from, reach) {
            continue;
        }
        let color = if dark {
            rgba(0x0a0a0f, skid.opacity * 0.9)
        } else {
            rgba(0x141419, skid.opacity * 0.7)
        };
        for polygon in capsule(skid.from, skid.to, skid.width, 1) {
            fill_polygon(window, &polygon, color.into());
        }
    }

    const PIECES: usize = 16;
    for line in run.lines.iter().rev() {
        let tail = (line.x + if ltr { -line.length } else { line.length }, line.y);
        if !shows((line.x, line.y), line.length + line.width) {
            continue;
        }
        let head = if dark {
            rgba(0xffffff, line.opacity)
        } else {
            rgba(0xe11d48, line.opacity * 0.7)
        };
        let stops: [Stop; 2] = [(0., head), (1., rgba(0xffffff, 0.))];
        for (piece, polygon) in capsule((line.x, line.y), tail, line.width, PIECES).iter().enumerate() {
            let color = gradient_at(&stops, (piece as f32 + 0.5) / PIECES as f32, Mix::Straight);
            if color.a > 0.002 {
                fill_polygon(window, polygon, color.into());
            }
        }
    }

    for puff in run.smoke.iter().rev() {
        let (radius, opacity) = puff.now();
        if !shows((puff.x, puff.y), radius) {
            continue;
        }
        let stops: Vec<Stop> = if dark {
            vec![
                (0., rgba(0xf5f5ff, opacity * 0.85)),
                (0.35, rgba(0xc8cddc, opacity * 0.5)),
                (0.7, rgba(0x8c91a5, opacity * 0.2)),
                (1., rgba(0x64697d, 0.)),
            ]
        } else {
            vec![
                (0., rgba(0x323241, opacity * 0.75)),
                (0.4, rgba(0x5a5f6e, opacity * 0.4)),
                (1., rgba(0xa0a5b4, 0.)),
            ]
        };
        radial_gradient(
            window,
            Ellipse {
                center: place((puff.x, puff.y)),
                radius_x: radius * sx,
                radius_y: radius * sy,
                angle: 0.,
            },
            0.08,
            1.,
            Gradient {
                stops: &stops,
                bands: 20,
                mix: Mix::Straight,
                alpha: 1.,
            },
        );
    }
}

/// Turns `p` about `center` by `degrees`, clockwise on the screen.
fn turn(p: (f32, f32), center: (f32, f32), degrees: f32) -> (f32, f32) {
    let (sin, cos) = (degrees * PI / 180.).sin_cos();
    let (dx, dy) = (p.0 - center.0, p.1 - center.1);
    (center.0 + dx * cos - dy * sin, center.1 + dx * sin + dy * cos)
}

/// The points (in the SVG's viewBox) the wheels turn about, as framer-motion's `transform-box: fill-box` puts them:
/// `originX: "81px"` from the top left corner of each wheel's box. The front wheel's outer group, which steers,
/// boxes the spinning group as it is turned.
pub(crate) fn wheel_origins(spin: f32) -> ((f32, f32), (f32, f32), (f32, f32)) {
    let rear = (62. + 81., 63. + 82.);
    let front_spin = (250. + 269., 63. + 82.);
    let corners = [(250., 63.), (288., 63.), (288., 101.), (250., 101.)].map(|p| turn(p, front_spin, spin));
    let left = corners.iter().map(|p| p.0).fold(f32::MAX, f32::min);
    let top = corners.iter().map(|p| p.1).fold(f32::MAX, f32::min);
    (rear, front_spin, (left + 269., top + 82.))
}

const DEFS: &str = r##"<linearGradient id="carPaint" x1="0%" y1="8%" x2="100%" y2="100%"><stop offset="0%" stop-color="#ff4b5f"/><stop offset="16%" stop-color="#ed1c32"/><stop offset="42%" stop-color="#c80f28"/><stop offset="68%" stop-color="#a9071d"/><stop offset="88%" stop-color="#760414"/><stop offset="100%" stop-color="#41020a"/></linearGradient>
<linearGradient id="carPaintShadow" x1="0%" y1="0%" x2="0%" y2="100%"><stop offset="0%" stop-color="rgba(255,255,255,0.22)"/><stop offset="38%" stop-color="rgba(255,255,255,0.04)"/><stop offset="100%" stop-color="rgba(0,0,0,0.42)"/></linearGradient>
<linearGradient id="carReflection" x1="0%" y1="0%" x2="100%" y2="0%"><stop offset="0%" stop-color="rgba(255,255,255,0)"/><stop offset="28%" stop-color="rgba(255,255,255,0.15)"/><stop offset="46%" stop-color="rgba(255,255,255,0.72)"/><stop offset="54%" stop-color="rgba(255,255,255,0.20)"/><stop offset="78%" stop-color="rgba(255,255,255,0.05)"/><stop offset="100%" stop-color="rgba(255,255,255,0)"/></linearGradient>
<linearGradient id="glass" x1="0%" y1="0%" x2="100%" y2="100%"><stop offset="0%" stop-color="#6f8ea5"/><stop offset="22%" stop-color="#182632"/><stop offset="54%" stop-color="#071018"/><stop offset="100%" stop-color="#020507"/></linearGradient>
<linearGradient id="glassReflection" x1="0%" y1="0%" x2="1" y2="1"><stop offset="0%" stop-color="rgba(255,255,255,0.48)"/><stop offset="22%" stop-color="rgba(255,255,255,0.10)"/><stop offset="52%" stop-color="rgba(255,255,255,0)"/><stop offset="84%" stop-color="rgba(255,255,255,0.16)"/><stop offset="1" stop-color="rgba(255,255,255,0)"/></linearGradient>
<linearGradient id="carbon" x1="0%" y1="0%" x2="0%" y2="100%"><stop offset="0%" stop-color="#34383d"/><stop offset="45%" stop-color="#14171a"/><stop offset="100%" stop-color="#050607"/></linearGradient>
<radialGradient id="tire" cx="42%" cy="34%" r="68%"><stop offset="0%" stop-color="#272b30"/><stop offset="62%" stop-color="#090a0c"/><stop offset="100%" stop-color="#020203"/></radialGradient>
<radialGradient id="rim" cx="36%" cy="30%" r="80%"><stop offset="0%" stop-color="#e9edf0"/><stop offset="38%" stop-color="#9da4aa"/><stop offset="70%" stop-color="#5b6268"/><stop offset="100%" stop-color="#262a2e"/></radialGradient>
<radialGradient id="hubGlow" cx="45%" cy="42%" r="55%"><stop offset="0%" stop-color="#fff4c4"/><stop offset="18%" stop-color="#ffc82e"/><stop offset="100%" stop-color="#9a3e00"/></radialGradient>
<linearGradient id="headlight" x1="0%" y1="0%" x2="100%" y2="0%"><stop offset="0%" stop-color="#ffffff" stop-opacity="0.98"/><stop offset="35%" stop-color="#dff5ff" stop-opacity="0.9"/><stop offset="78%" stop-color="#7ec8ff" stop-opacity="0.22"/><stop offset="100%" stop-color="#7ec8ff" stop-opacity="0"/></linearGradient>
<radialGradient id="tailLight"><stop offset="0%" stop-color="#fff1f2"/><stop offset="18%" stop-color="#ff425a"/><stop offset="62%" stop-color="#d10c2c"/><stop offset="100%" stop-color="#6a0011" stop-opacity="0"/></radialGradient>
<linearGradient id="roadReflection" x1="0%" y1="0%" x2="0%" y2="100%"><stop offset="0%" stop-color="rgba(255,255,255,0.16)"/><stop offset="100%" stop-color="rgba(255,255,255,0)"/></linearGradient>
<filter id="softBlur"><feGaussianBlur stdDeviation="3.5"/></filter>
<filter id="lightGlow"><feGaussianBlur stdDeviation="2.5"/></filter>
"##;

const BODY: &str = r##"<ellipse cx="183" cy="96" rx="122" ry="5" fill="url(#roadReflection)" opacity="0.45"/>
<path d="M 20 80 C 16 75, 16 67, 20 60 L 31 51 C 43 48, 60 47, 82 45 C 100 41, 121 29, 145 23 C 166 18, 206 17, 228 23 C 248 28, 264 37, 281 45 L 314 51 C 330 54, 340 62, 338 70 L 330 81 L 298 81 C 294 70, 283 63, 269 63 C 254 63, 241 70, 237 81 L 111 81 C 107 69, 95 63, 81 63 C 66 63, 54 70, 49 81 L 22 81 Z" fill="url(#carPaint)" stroke="#5b0612" stroke-width="1.4"/>
<path d="M 22 68 C 65 58, 92 57, 125 51 C 163 44, 212 40, 280 48 C 301 51, 319 59, 337 67 L 330 79 L 299 79 C 293 69, 283 64, 269 64 C 253 64, 243 70, 238 80 L 111 80 C 105 69, 95 64, 81 64 C 66 64, 56 70, 50 80 L 22 80 Z" fill="url(#carPaintShadow)" opacity="0.78"/>
<path d="M 36 50 C 84 46, 118 39, 145 31 C 185 20, 226 25, 256 38 C 278 47, 301 50, 322 56" fill="none" stroke="url(#carReflection)" stroke-width="4.2" stroke-linecap="round" opacity="0.86"/>
<path d="M 44 66 C 98 60, 142 61, 194 57 C 234 54, 280 56, 316 66" fill="none" stroke="rgba(255,255,255,0.12)" stroke-width="1.2" stroke-linecap="round"/>
<path d="M 91 45 C 108 37, 128 28, 146 24 C 170 19, 205 19, 227 25 C 244 30, 259 38, 271 46 L 253 50 L 105 50 Z" fill="url(#glass)" stroke="rgba(255,255,255,0.22)" stroke-width="1"/>
<path d="M 170 23 L 164 49" stroke="rgba(0,0,0,0.58)" stroke-width="2.2"/>
<path d="M 95 45 C 122 35, 142 27, 159 24 L 151 48 Z" fill="url(#glassReflection)" opacity="0.7"/>
<path d="M 179 24 C 196 23, 219 27, 238 36 L 248 46 L 178 46 Z" fill="rgba(255,255,255,0.05)"/>
<path d="M 206 42 C 215 39, 224 40, 230 44 L 224 48 L 208 47 Z" fill="url(#carPaint)" stroke="#45030b" stroke-width="0.8"/>
<path d="M 211 43 L 222 43.5" stroke="rgba(255,255,255,0.42)" stroke-width="0.8" stroke-linecap="round"/>
<path d="M 130 52 C 117 56, 108 64, 102 75 L 111 75 C 116 65, 124 59, 137 55 Z" fill="#030405" stroke="#1e2226" stroke-width="1"/>
<path d="M 116 63 C 128 58, 139 56, 153 55" fill="none" stroke="#4d0a12" stroke-width="1.4"/>
<path d="M 167 48 L 160 75" stroke="rgba(0,0,0,0.34)" stroke-width="1.05"/>
<path d="M 171 48 C 186 47, 198 47, 208 48" fill="none" stroke="rgba(255,255,255,0.18)" stroke-width="0.8"/>
<path d="M 292 49 C 310 51, 323 56, 329 62 C 323 64, 309 63, 298 59 Z" fill="#11161b" stroke="#2e3941" stroke-width="0.7"/>
<path d="M 296 52 C 307 53, 317 56, 324 60" fill="none" stroke="url(#headlight)" stroke-width="2.3" stroke-linecap="round"/>
<ellipse cx="319" cy="58" rx="16" ry="8" fill="url(#tailLight)" opacity="0.12" filter="url(#lightGlow)"/>
<path d="M 25 56 C 34 54, 42 57, 47 63" fill="none" stroke="#ff314d" stroke-width="3" stroke-linecap="round"/>
<circle cx="31" cy="60" r="7" fill="url(#tailLight)" opacity="0.48"/>
<circle cx="31" cy="60" r="2.2" fill="#fff2f3" opacity="0.9"/>
<path d="M 18 81 L 51 81 M 111 81 L 238 81 M 298 81 L 333 81" stroke="url(#carbon)" stroke-width="5" stroke-linecap="round"/>
<path d="M 20 84 L 58 84 M 305 84 L 331 84" stroke="#07090b" stroke-width="2.2" stroke-linecap="round"/>
<path d="M 280 78 L 289 84 L 298 78 M 303 79 L 311 84 L 319 79" fill="none" stroke="#25292e" stroke-width="1.1"/>
"##;

const AFTER_WHEELS: &str = r##"<path d="M 58 77 C 63 65, 71 61, 81 61 C 92 61, 101 66, 106 77" fill="none" stroke="rgba(255,255,255,0.16)" stroke-width="1.2"/>
<path d="M 246 77 C 251 65, 259 61, 269 61 C 280 61, 289 66, 294 77" fill="none" stroke="rgba(255,255,255,0.16)" stroke-width="1.2"/>
<g opacity="0.82"><ellipse cx="16" cy="79" rx="8" ry="2.8" fill="#ff7a18" opacity="0.25" filter="url(#lightGlow)"/><circle cx="16" cy="79" r="1.6" fill="#ffd166"/><circle cx="13" cy="79" r="0.8" fill="#fff4c4"/></g>
"##;

/// A wheel about (`x`, 82) of the viewBox.
fn wheel(svg: &mut String, x: f32) {
    let c = |dx: f32| x + dx;
    let _ = write!(
        svg,
        r##"<circle cx="{x}" cy="82" r="19" fill="#020203" opacity="0.55"/><circle cx="{x}" cy="82" r="17" fill="url(#tire)"/><circle cx="{x}" cy="82" r="15.7" fill="none" stroke="#353a40" stroke-width="1"/><circle cx="{x}" cy="82" r="11.3" fill="url(#rim)"/><circle cx="{x}" cy="82" r="8.7" fill="#242a2f"/><circle cx="{x}" cy="82" r="8" fill="none" stroke="#cbd0d5" stroke-width="0.6" opacity="0.7"/><circle cx="{x}" cy="82" r="8.1" fill="none" stroke="#777f86" stroke-width="1" stroke-dasharray="1.8 1.8"/><path d="M {} 76 A 8 8 0 0 1 {} 74 L {x} 78 A 4 4 0 0 0 {} 79 Z" fill="#ffc62c" stroke="#8d4b00" stroke-width="0.5"/><g stroke="#e3e7ea" stroke-width="1.15" stroke-linecap="round">"##,
        c(-7.),
        c(-1.),
        c(-4.),
    );
    for (dx, dy) in [
        (0., -9.),
        (5.5, -7.2),
        (9., -4.),
        (9., 4.),
        (5.5, 7.2),
        (0., 9.),
        (-5.5, 7.2),
        (-9., 4.),
        (-9., -4.),
        (-5.5, -7.2),
    ] {
        let _ = write!(svg, r#"<path d="M {x} 82 L {} {}"/>"#, c(dx), 82. + dy);
    }
    let _ = write!(
        svg,
        r##"</g><circle cx="{x}" cy="82" r="2.8" fill="url(#hubGlow)" stroke="#5a4a16" stroke-width="0.6"/>"##
    );
}

/// Where and how the car is drawn this frame.
pub(crate) struct CarPlacement {
    /// The left and top of the SVG's box in the window, and its width and height.
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub ltr: bool,
    pub dark: bool,
}

/// The SVG document of the car at `pose`, covering `area` of the window (CSS px) at `scale` pixels to a CSS px.
pub(crate) fn car_svg(pose: Pose, car: &CarPlacement, area: Bounds<f32>, scale: f32) -> String {
    let (w, h) = (car.width, car.height);
    // `viewBox="0 0 360 120"` in a box w × h, as `preserveAspectRatio="xMidYMid meet"` fits it.
    let k = (w / 360.).min(h / 120.);
    let offset = ((w - 360. * k) / 2., (h - 120. * k) / 2.);
    let (rear, front_spin, front_steer) = wheel_origins(pose.wheel);
    let spin = pose.wheel % 360.;
    let shadow = if car.dark {
        "rgba(0,0,0,0.78)"
    } else {
        "rgba(0,0,0,0.30)"
    };
    let mirror = if car.ltr {
        String::new()
    } else {
        format!("translate({w} 0) scale(-1 1) ")
    };
    let mut svg = String::with_capacity(12_000);
    let _ = write!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="{} {} {} {}"><defs>{DEFS}</defs>"#,
        (area.size.width * scale).round(),
        (area.size.height * scale).round(),
        area.origin.x,
        area.origin.y,
        area.size.width,
        area.size.height,
    );
    let _ = write!(
        svg,
        r#"<g transform="translate({} {}) rotate({} {} {})"><g transform="{mirror}translate({} {}) scale({k})"><ellipse cx="180" cy="103" rx="158" ry="9" fill="{shadow}" filter="url(#softBlur)"/>{BODY}<g transform="rotate({spin} {} {})">"#,
        car.left,
        car.top,
        pose.drift,
        w / 2.,
        h / 2.,
        offset.0,
        offset.1,
        rear.0,
        rear.1,
    );
    wheel(&mut svg, 81.);
    let _ = write!(
        svg,
        r#"</g><g transform="rotate({} {} {})"><g transform="rotate({spin} {} {})">"#,
        pose.steer, front_steer.0, front_steer.1, front_spin.0, front_spin.1,
    );
    wheel(&mut svg, 269.);
    let _ = write!(svg, "</g></g>{AFTER_WHEELS}</g></g></svg>");
    svg
}

/// The box (in the SVG box's CSS px, before the drift turns it) that the car covers at `pose`, wheels included.
pub(crate) fn car_extent(pose: Pose, car: &CarPlacement) -> Bounds<f32> {
    let (w, h) = (car.width, car.height);
    let k = (w / 360.).min(h / 120.);
    let offset = ((w - 360. * k) / 2., (h - 120. * k) / 2.);
    let (rear, front_spin, front_steer) = wheel_origins(pose.wheel);
    let rear_center = turn((81., 82.), rear, pose.wheel);
    let front_center = turn(turn((269., 82.), front_spin, pose.wheel), front_steer, pose.steer);
    // The body with its blurred shadow and glows, and a wheel 20 units about each center.
    let mut boxes = vec![(-10., 8., 370., 126.)];
    for center in [rear_center, front_center] {
        boxes.push((center.0 - 20., center.1 - 20., center.0 + 20., center.1 + 20.));
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (a, b, c, d) in boxes {
        for (x, y) in [(a, b), (c, d)] {
            let x = offset.0 + x * k;
            let x = if car.ltr { x } else { w - x };
            let y = offset.1 + y * k;
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
    }
    Bounds::new(point(x0, y0), size(x1 - x0, y1 - y0))
}

/// How many pixels of the car's picture, across and down, one pixel of its shadow covers.
const SHADOW_CELL: usize = 4;

/// The sizes of three box blurs that together blur as a Gaussian of `sigma` does.
pub(crate) fn boxes_for_gauss(sigma: f32) -> [usize; 3] {
    let n = 3.;
    let ideal = (12. * sigma * sigma / n + 1.).sqrt();
    let mut lower = ideal.floor() as i32;
    if lower % 2 == 0 {
        lower -= 1;
    }
    let lower = lower.max(1);
    let l = lower as f32;
    let m = ((12. * sigma * sigma - n * l * l - 4. * n * l - 3. * n) / (-4. * l - 4.)).round() as i32;
    [0, 1, 2].map(|i| if i < m { lower as usize } else { lower as usize + 2 })
}

/// One box blur of `radius` along rows (`horizontal`) or columns of a `width` × `height` grid.
fn box_blur(values: &mut [f32], scratch: &mut [f32], (width, height): (usize, usize), radius: usize, horizontal: bool) {
    let (lines, length) = if horizontal { (height, width) } else { (width, height) };
    let at = |line: usize, i: usize| if horizontal { line * width + i } else { i * width + line };
    let scale = 1. / (2 * radius + 1) as f32;
    for line in 0..lines {
        let mut sum = 0.;
        for i in 0..=radius.min(length - 1) {
            sum += values[at(line, i)];
        }
        for i in 0..length {
            scratch[at(line, i)] = sum * scale;
            if i + radius + 1 < length {
                sum += values[at(line, i + radius + 1)];
            }
            if i >= radius {
                sum -= values[at(line, i - radius)];
            }
        }
    }
    values.copy_from_slice(scratch);
}

/// CSS's `drop-shadow` of a picture (straight BGRA, `size` pixels), black, blurred by `sigma` pixels, `opacity`
/// opaque, as a BMP in `out` at one pixel for [`SHADOW_CELL`] × [`SHADOW_CELL`] of the picture: GPUI smooths it as
/// it draws it larger. Gives how many of its pixels it reaches past the picture on each side.
pub(crate) fn shadow_bmp(
    bgra: &[u8],
    (width, height): (usize, usize),
    sigma: f32,
    opacity: f32,
    out: &mut Vec<u8>,
) -> usize {
    let sigma = sigma / SHADOW_CELL as f32;
    let pad = (sigma * 3.).ceil() as usize + 1;
    let (cols, rows) = (
        width.div_ceil(SHADOW_CELL) + pad * 2,
        height.div_ceil(SHADOW_CELL) + pad * 2,
    );
    let mut alpha = vec![0f32; cols * rows];
    let share = 1. / (SHADOW_CELL * SHADOW_CELL) as f32 / 255.;
    for y in 0..height {
        let row = (y / SHADOW_CELL + pad) * cols + pad;
        for x in 0..width {
            alpha[row + x / SHADOW_CELL] += bgra[(y * width + x) * 4 + 3] as f32 * share;
        }
    }
    let mut scratch = vec![0f32; cols * rows];
    for size in boxes_for_gauss(sigma) {
        let radius = (size - 1) / 2;
        box_blur(&mut alpha, &mut scratch, (cols, rows), radius, true);
        box_blur(&mut alpha, &mut scratch, (cols, rows), radius, false);
    }
    let pixels = canvas_2d::bmp(out, cols, rows);
    for (pixel, a) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(alpha) {
        pixel[3] = (a * opacity * 255.).round().clamp(0., 255.) as u8;
    }
    pad
}

#[derive(Default)]
struct State {
    run: Option<Run>,
    rng: Option<Rng>,
}

impl RenderOnce for CarSmokePageTransition {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| State::default());
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let viewport = window.viewport_size();
        let viewport = (f32::from(viewport.width), f32::from(viewport.height));
        let (car_width, scale) = car_dimensions(self.car_size, viewport.0);
        let running = state.read(cx).run.is_some();

        let trigger = if self.children.is_empty() {
            let small = px(viewport.0) >= BREAKPOINT_SM;
            div()
                .flex()
                .items_center()
                .gap_2()
                .rounded(theme.rounded_xl())
                .px_6()
                .py_3()
                .bg(theme.text_primary)
                .text_color(theme.bg)
                .font_weight(FontWeight::MEDIUM)
                .map(|button| {
                    if small {
                        button.tw_text_sm()
                    } else {
                        button.tw_text_xs()
                    }
                })
                .tw_shadow_md()
                .cursor_pointer()
                .hover(|button| button.opacity(0.9))
                // `tracking-tight`: -0.025em of 14px, which the 12px arrow takes in px.
                .child(TrackedText::new("Launch Transition", -0.025))
                .child(
                    div()
                        .font_family(theme.font_mono.clone())
                        .tw_text_xs()
                        .opacity(0.6)
                        .child(TrackedText::px("→", px(-0.35))),
                )
                .into_any_element()
        } else {
            div().flex().children(self.children.drain(..)).into_any_element()
        };

        let timeline = Timeline::new((&self, viewport.0), car_width, scale);
        let start = {
            let state = state.clone();
            Rc::new(move |cx: &mut App| {
                state.update(cx, |state, cx| {
                    if state.run.is_some() {
                        return;
                    }
                    state.run = Some(Run {
                        start: Instant::now(),
                        timeline,
                        completed: false,
                        smoke: Vec::new(),
                        skids: Vec::new(),
                        lines: Vec::new(),
                        last_wheel: None,
                        pictures: Vec::new(),
                        shadow_scratch: Vec::new(),
                    });
                    cx.notify();
                });
            })
        };
        // The trigger is a `<span role="button" tabIndex={0}>`: a tab stop, started by Enter and Space on `keydown`
        // (also from a button inside it), and by a click. Enter and Space give a `<span>` no click of its own.
        let focus = window
            .use_keyed_state(child_id(&self.id, "focus"), cx, |_, cx| {
                cx.focus_handle().tab_stop(true)
            })
            .read(cx)
            .clone();
        let focus_visible = is_focus_visible(&focus, window, cx);
        let on_key_down = {
            let (state, start) = (state.clone(), start.clone());
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let key = event.keystroke.key.as_str();
                if (key == "enter" || key == "space") && state.read(cx).run.is_none() {
                    window.prevent_default();
                    start(cx);
                }
            }
        };
        let on_click = move |event: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            if !event.is_keyboard() {
                start(cx);
            }
        };

        let overlay = running.then(|| {
            let smokes = Smokes {
                ltr: self.direction == CarDirection::LeftToRight,
                scale,
                car_y: CANVAS.1 * self.vertical_position.fraction(),
                density: match self.smoke_density {
                    SmokeDensity::Off => 0.,
                    SmokeDensity::Low => 2.,
                    SmokeDensity::Medium => 4.,
                    SmokeDensity::High => 6.,
                },
                lifetime: self.smoke_lifetime,
                speed_lines: self.show_speed_lines,
            };
            let car_height = car_width * 100. / 300. * 1.12;
            let top = viewport.1 * self.vertical_position.fraction();
            let on_complete = self.on_transition_complete.clone();
            let state = state.clone();
            deferred(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, cx| {
                        let now = Instant::now();
                        let device = window.scale_factor();
                        let (finished, completed, stale, pictures) = state.update(cx, |state, cx| {
                            let rng = state.rng.get_or_insert_with(Rng::new);
                            let Some(run) = &mut state.run else {
                                return (true, false, Vec::new(), Vec::new());
                            };
                            let t = now.saturating_duration_since(run.start).as_secs_f32() * 1000.;
                            let pose = run.timeline.pose(t);
                            run.step(pose, smokes, rng);
                            let completed = !run.completed && t >= run.timeline.complete_at();
                            run.completed |= completed;
                            if t >= run.timeline.end_at() {
                                let stale = std::mem::take(&mut run.pictures);
                                state.run = None;
                                cx.notify();
                                return (true, completed, stale, Vec::new());
                            }
                            paint_smoke(window, run, smokes.ltr, dark, viewport);

                            // The car, if any of it is in the window.
                            let car = CarPlacement {
                                left: pose.x,
                                top: top + pose.y_offset,
                                width: car_width,
                                height: car_height,
                                ltr: smokes.ltr,
                                dark,
                            };
                            let extent = car_extent(pose, &car);
                            let (blur, drop, opacity) = if dark { (11., 24., 0.68) } else { (10., 18., 0.28) };
                            let corners = [
                                (extent.origin.x, extent.origin.y),
                                (extent.origin.x + extent.size.width, extent.origin.y),
                                (extent.origin.x, extent.origin.y + extent.size.height),
                                (
                                    extent.origin.x + extent.size.width,
                                    extent.origin.y + extent.size.height,
                                ),
                            ]
                            .map(|p| {
                                let p = turn(p, (car_width / 2., car_height / 2.), pose.drift);
                                (p.0 + car.left, p.1 + car.top)
                            });
                            // Past the window only as far as the shadow of what is past it could reach in.
                            let margin = 3. * blur + drop;
                            let x0 = corners.iter().map(|p| p.0).fold(f32::MAX, f32::min).max(-margin);
                            let y0 = corners.iter().map(|p| p.1).fold(f32::MAX, f32::min).max(-margin);
                            let x1 = corners
                                .iter()
                                .map(|p| p.0)
                                .fold(f32::MIN, f32::max)
                                .min(viewport.0 + margin);
                            let y1 = corners
                                .iter()
                                .map(|p| p.1)
                                .fold(f32::MIN, f32::max)
                                .min(viewport.1 + margin);
                            let mut pictures = Vec::new();
                            if x1 > x0 && y1 > y0 {
                                let snap = |v: f32, up: bool| {
                                    if up {
                                        (v * device).ceil() / device
                                    } else {
                                        (v * device).floor() / device
                                    }
                                };
                                let (x0, y0, x1, y1) =
                                    (snap(x0, false), snap(y0, false), snap(x1, true), snap(y1, true));
                                let area = Bounds::new(point(x0, y0), size(x1 - x0, y1 - y0));
                                let svg = car_svg(pose, &car, area, device);
                                if let Some(picture) = canvas_2d::svg_image(&svg, cx)
                                    && let Some(pixels) = picture.as_bytes(0)
                                {
                                    let picture_size = picture.size(0);
                                    let (width, height) =
                                        (picture_size.width.0 as usize, picture_size.height.0 as usize);
                                    let pad = shadow_bmp(
                                        pixels,
                                        (width, height),
                                        blur * device,
                                        opacity,
                                        &mut run.shadow_scratch,
                                    );
                                    if let Some(shadow) = canvas_2d::bmp_image(run.shadow_scratch.clone(), cx) {
                                        // CSS's `drop-shadow(0 <drop>px ...)` is cast in the car's turned frame.
                                        let (sin, cos) = (pose.drift * PI / 180.).sin_cos();
                                        let cell = SHADOW_CELL as f32 / device;
                                        let shadow_size = shadow.size(0);
                                        let bounds = Bounds::new(
                                            point(
                                                x0 - drop * sin - pad as f32 * cell,
                                                y0 + drop * cos - pad as f32 * cell,
                                            ),
                                            size(shadow_size.width.0 as f32 * cell, shadow_size.height.0 as f32 * cell),
                                        );
                                        pictures.push((shadow, bounds));
                                    }
                                    pictures.push((picture, area));
                                }
                            }
                            let stale = std::mem::replace(&mut run.pictures, pictures);
                            (false, completed, stale, run.pictures.clone())
                        });
                        for stale in stale {
                            window.drop_image(stale.0).ok();
                        }
                        for (picture, area) in pictures {
                            let bounds = Bounds::new(
                                point(px(area.origin.x), px(area.origin.y)),
                                size(px(area.size.width), px(area.size.height)),
                            );
                            window
                                .paint_image(bounds, bounds, Corners::default(), picture, 0, false)
                                .ok();
                        }
                        if !finished {
                            let t = state
                                .read(cx)
                                .run
                                .as_ref()
                                .map_or(0., |run| now.saturating_duration_since(run.start).as_secs_f32() * 1000.);
                            let wipe = state.read(cx).run.as_ref().map_or(0., |run| run.timeline.wipe(t));
                            if wipe > 0. {
                                let color: Hsla = rgb(if dark { 0x050505 } else { 0xfafafa }).into();
                                window.paint_quad(fill(
                                    Bounds::new(point(px(0.), px(0.)), size(px(viewport.0), px(viewport.1))),
                                    color.opacity(wipe),
                                ));
                            }
                            window.request_animation_frame();
                        }
                        if completed && let Some(on_complete) = on_complete.clone() {
                            window.on_next_frame(move |window, cx| on_complete(window, cx));
                        }
                    },
                )
                .absolute()
                .size_0(),
            )
        });

        div()
            .id(self.id.clone())
            .relative()
            .flex()
            .child(
                div()
                    .id("trigger")
                    .relative()
                    .flex()
                    .cursor_pointer()
                    .rounded(theme.rounded())
                    .track_focus(&focus)
                    .on_key_down(on_key_down)
                    .on_click(on_click)
                    .child(trigger)
                    // `focus-ring rounded`
                    .when(focus_visible, |trigger| {
                        trigger.child(focus_ring(theme.rounded(), theme.accent_ring))
                    }),
            )
            .children(overlay)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheels_turn_about_the_corners_of_their_boxes() {
        assert_eq!(wheel_origins(0.), ((143., 145.), (519., 145.), (519., 145.)));
        // Measured on easyui.site: with the front wheel's inner group at -42.41°, the outer group turns about
        // (534.1, 322.3).
        let (_, _, steer) = wheel_origins(-42.41);
        assert!(
            (steer.0 - 534.1).abs() < 0.2 && (steer.1 - 322.3).abs() < 0.2,
            "{steer:?}"
        );
    }

    #[test]
    fn the_car_crosses_and_the_window_fades_on_time() {
        let props = CarSmokePageTransition::new("car");
        let timeline = Timeline::new((&props, 1280.), 310., 1.);
        assert_eq!(timeline.pose(0.).x, -410.);
        assert_eq!(timeline.pose(1350.).x, 1440.);
        assert!((timeline.pose(1350. * 0.48).drift + 6.5).abs() < 1e-3);
        assert!((timeline.pose(1350. * 0.52).steer - 18.).abs() < 1e-3);
        assert_eq!(timeline.complete_at(), 1000.);
        assert_eq!(timeline.end_at(), 2100.);
        assert_eq!(timeline.wipe(1350. * 0.65 - 1.), 0.);
        assert!((timeline.wipe(1350. * 0.65 + 400.) - 1.).abs() < 1e-3);
        assert!((timeline.wipe(1750.) - 1.).abs() < 1e-3);
        assert!(timeline.wipe(2100.) < 1e-3);
    }

    #[test]
    fn three_boxes_blur_as_the_gaussian() {
        for sigma in [2., 5.5, 11.] {
            // A box of w pixels spreads with a variance of (w² - 1) / 12.
            let variance: f32 = boxes_for_gauss(sigma).iter().map(|&w| (w * w - 1) as f32 / 12.).sum();
            assert!((variance.sqrt() - sigma).abs() < 0.5, "{sigma}: {}", variance.sqrt());
        }
    }

    #[test]
    fn the_shadow_of_an_opaque_square_is_solid_in_its_middle() {
        let (width, height) = (64, 64);
        let picture = vec![255u8; width * height * 4];
        let mut out = Vec::new();
        let pad = shadow_bmp(&picture, (width, height), 4., 0.5, &mut out);
        let cols = width / SHADOW_CELL + pad * 2;
        let middle = (cols / 2) * cols + cols / 2;
        assert_eq!(out[canvas_2d::BMP_HEADER + middle * 4 + 3], 128);
        assert_eq!(out[canvas_2d::BMP_HEADER + 3], 0);
    }

    #[test]
    fn a_capsule_is_cut_along_its_length_with_round_ends() {
        let pieces = capsule((0., 0.), (10., 0.), 2., 2);
        let span = |piece: &Vec<(f32, f32)>| {
            let xs = piece.iter().map(|p| p.0);
            (xs.clone().fold(f32::MAX, f32::min), xs.fold(f32::MIN, f32::max))
        };
        let (first, last) = (span(&pieces[0]), span(&pieces[1]));
        assert!((first.0 + 1.).abs() < 0.05 && (first.1 - 5.).abs() < 1e-4);
        assert!((last.0 - 5.).abs() < 1e-4 && (last.1 - 11.).abs() < 0.05);
    }
}
