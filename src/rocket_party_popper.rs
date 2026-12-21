//! EasyUI's Rocket Party Popper (<https://easyui.site/components/rocket-party-popper>): a small rocket on a launch
//! pad. Pressing it or the button below flies it up, bursts confetti from above it, and leaves a button to launch
//! again.
//!
//! # EasyUI との違い
//!
//! - 紙吹雪の `<canvas>` の代わりに、`gpui::canvas` の paint で、紙と丸を三角形に分けた path で描く。元と同じく、紙吹雪は
//!   画面の画素（CSS の px に devicePixelRatio を掛けた単位）で動かし、重力（1 フレームに 0.2）にだけ倍率を掛けない
//! - 元の canvas は、紙吹雪を出したときの大きさで絵を持ち、そのあと部品の高さが変わっても絵の大きさを変えない。そのため、
//!   打ち上げのあと部品が低くなると、紙吹雪は縦に縮んで見える。これも同じにしてある
//! - 紙吹雪は、元と同じく描くたびに 1 歩進める（120 Hz の画面では 60 Hz の 2 倍の速さで動く。Chrome の元も同じ）
//! - 打ち上げ台と「Launch again」の出入りの `scale`（0.98・0.95 から 1）は無く、不透明度だけを動かす
//! - ロケットの `scale`（1 から 1.1）は、中心を保って、箱・アイコン・炎の大きさを動かす。炎の `scale`・`scaleY` は、
//!   炎の場所の大きさを変えずに、描く大きさを変える
//! - 炎の `bg-gradient-to-b`（Tailwind v4 では oklab で色を混ぜる）は、sRGB で混ぜた色の帯で描く。`blur-[0.5px]` は無い
//! - ロケットの箱の `shadow-inner`（内側の影）と、押している間の `active:scale-[0.97]`、hover の色の変化の時間
//!   （`transition`）は無い
//! - 元は `title`・`description`・`metric` を使わず、そのまま `<div>` に渡す。`title` は、部品に重ねたポインターの横に出る
//!   説明（HTML の `title`）になるので、同じく出す。`description` と `metric` は何も出さない
//! - コールバックの `on_launch`・`on_reset` は、渡すものが無いので `Fn(&mut Window, &mut App)` にする
//! - `prefers-reduced-motion` で紙吹雪を出さない働きは無い

use std::{f32::consts::PI, rc::Rc, time::Duration};
use web_time::Instant;

use gpui::{
    Animation, AnimationExt, App, Bounds, ContentMask, ElementId, FocusHandle, FontWeight, IntoElement, ParentElement,
    Pixels, Point, RenderOnce, SharedString, Styled, Window, canvas, div, point, prelude::*, px, radians, rgb,
};

use crate::canvas_2d::{Mesh, Mix, Rng, Stop, faded, gradient_at, rgba};
use crate::focus::{focus_ring, is_focus_visible};
use crate::html_title;
use crate::icon::{Icon, IconName};
use crate::motion::{self, Easing, Spring, Tween};
use crate::tailwind::TailwindShadow;
use crate::tailwind::TailwindText;
use crate::tailwind::{AMBER_300, AMBER_400, ORANGE_500};
use crate::theme::ActiveTheme;

const CONFETTI_COLORS: [u32; 7] = [0xfafafa, 0x38bdf8, 0x34d399, 0xfbbf24, 0xf472b6, 0xa78bfa, 0xe4e4e7];

/// framer-motion's `ease: [0.4, 0, 0.2, 1]` of the launch.
const LAUNCH_EASE: Easing = Easing::CubicBezier(0.4, 0., 0.2, 1.);

type Callback = Rc<dyn Fn(&mut Window, &mut App)>;

/// A rocket that bursts into confetti.
///
/// ```no_run
/// use egpui::RocketPartyPopper;
/// # fn view() -> impl gpui::IntoElement {
/// RocketPartyPopper::new("popper").title("Mission Accomplished")
/// # }
/// ```
#[derive(IntoElement)]
pub struct RocketPartyPopper {
    id: ElementId,
    title: Option<SharedString>,
    description: Option<SharedString>,
    metric: Option<SharedString>,
    trigger_label: SharedString,
    confetti_count: usize,
    default_launched: bool,
    on_launch: Option<Callback>,
    on_reset: Option<Callback>,
}

impl RocketPartyPopper {
    /// A rocket and a "Launch celebration" button that throw 50 pieces of confetti.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            title: None,
            description: None,
            metric: None,
            trigger_label: "Launch celebration".into(),
            confetti_count: 50,
            default_launched: false,
            on_launch: None,
            on_reset: None,
        }
    }

    /// Shown next to the pointer when it rests over the popper, as EasyUI passes it on as the HTML `title`.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Kept, but not shown: EasyUI does not show it either.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Kept, but not shown: EasyUI does not show it either.
    pub fn metric(mut self, metric: impl Into<SharedString>) -> Self {
        self.metric = Some(metric.into());
        self
    }

    /// The text of the launch button.
    pub fn trigger_label(mut self, label: impl Into<SharedString>) -> Self {
        self.trigger_label = label.into();
        self
    }

    /// How many pieces of confetti a launch throws.
    pub fn confetti_count(mut self, count: usize) -> Self {
        self.confetti_count = count;
        self
    }

    /// Starts as launched, with the "Launch again" button.
    pub fn default_launched(mut self, launched: bool) -> Self {
        self.default_launched = launched;
        self
    }

    /// Called when the rocket is launched.
    pub fn on_launch(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_launch = Some(Rc::new(handler));
        self
    }

    /// Called when "Launch again" is pressed.
    pub fn on_reset(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_reset = Some(Rc::new(handler));
        self
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Idle,
    Launching,
    Celebrating,
}

/// Which of the two faces is drawn: `AnimatePresence mode="wait"` shows the next one once the last has left.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Face {
    Launchpad,
    Celebration,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Rect,
    Circle,
    Strip,
}

/// A piece of confetti, in device pixels of the canvas's drawing.
struct Piece {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    width: f32,
    height: f32,
    color: u32,
    rotation: f32,
    v_rot: f32,
    wobble: f32,
    v_wobble: f32,
    life: f32,
    age: f32,
    shape: Shape,
}

struct Popper {
    status: Status,
    face: Face,
    /// Counts the faces shown, so that each starts its entrance afresh.
    shown: u32,
    launched_at: Instant,
    confetti: Vec<Piece>,
    /// The size (device pixels) of the canvas's drawing, set by a burst: it stays when the element's size changes.
    drawing: Option<(f32, f32)>,
    canvas: Bounds<Pixels>,
    scale: f32,
    rng: Rng,
    /// The two `<button>`s: tab stops.
    launch_focus: FocusHandle,
    again_focus: FocusHandle,
}

impl Popper {
    fn burst(&mut self, count: usize) {
        let scale = self.scale;
        let (width, height) = (f32::from(self.canvas.size.width), f32::from(self.canvas.size.height));
        self.drawing = Some(((width * scale).floor(), (height * scale).floor()));
        let (x, y) = (width / 2. * scale, 60. * scale);
        let rng = &mut self.rng;
        self.confetti = (0..count)
            .map(|_| {
                let angle = -PI / 2. + (rng.next() - 0.5) * (PI * 1.3);
                let speed = (4.8 + rng.next() * 7.5) * scale;
                let vx = angle.cos() * speed;
                let vy = angle.sin() * speed - 2.2 * scale;
                let width = (4. + rng.next() * 4.5) * scale;
                let height = (6. + rng.next() * 8.) * scale;
                let color = *rng.pick(&CONFETTI_COLORS);
                let rotation = rng.next() * 360.;
                let v_rot = (rng.next() - 0.5) * 10.;
                let wobble = rng.next() * PI;
                let v_wobble = 0.08 + rng.next() * 0.1;
                let life = 70. + rng.next() * 40.;
                let shape = *rng.pick(&[Shape::Rect, Shape::Circle, Shape::Strip]);
                Piece {
                    x,
                    y,
                    vx,
                    vy,
                    width,
                    height,
                    color,
                    rotation,
                    v_rot,
                    wobble,
                    v_wobble,
                    life,
                    age: 0.,
                    shape,
                }
            })
            .collect();
    }

    fn step(&mut self, drawing_height: f32) {
        for p in &mut self.confetti {
            p.x += p.vx;
            p.y += p.vy;
            p.vx *= 0.985;
            p.vy = p.vy * 0.985 + 0.2;
            p.rotation += p.v_rot;
            p.wobble += p.v_wobble;
            p.age += 1.;
        }
        self.confetti.retain(|p| p.age < p.life && p.y < drawing_height + 40.);
    }

    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let Some((drawing_width, drawing_height)) = self.drawing else {
            return;
        };
        // The drawing is stretched over the element as it is now, as a browser shows a canvas.
        let (sx, sy) = (
            f32::from(bounds.size.width) / drawing_width,
            f32::from(bounds.size.height) / drawing_height,
        );
        let at = |x: f32, y: f32| point(bounds.origin.x + px(x * sx), bounds.origin.y + px(y * sy));
        for p in &self.confetti {
            let progress = p.age / p.life;
            let alpha = if progress > 0.75 {
                1. - (progress - 0.75) / 0.25
            } else {
                1.
            };
            let (sin, cos) = (p.rotation * PI / 180.).sin_cos();
            let place = |x: f32, y: f32| at(p.x + x * cos - y * sin, p.y + x * sin + y * cos);
            let outline: Vec<Point<Pixels>> = if p.shape == Shape::Circle {
                (0..12)
                    .map(|i| {
                        let angle = i as f32 / 12. * PI * 2.;
                        place(angle.cos() * p.width / 2., angle.sin() * p.width / 2.)
                    })
                    .collect()
            } else {
                let (w, h) = (p.width / 2., p.height * p.wobble.sin() / 2.);
                vec![place(-w, -h), place(w, -h), place(w, h), place(-w, h)]
            };
            let mut mesh = Mesh::new();
            mesh.fan(&outline);
            mesh.paint(window, faded(rgba(p.color, 1.), alpha));
        }
    }
}

/// A `rounded-full` flame of `width` × `height` with the center at `center`, colored top to bottom by `stops`.
fn flame(window: &mut Window, center: Point<Pixels>, (width, height): (f32, f32), stops: &[Stop], opacity: f32) {
    if width <= 0. || height <= 0. {
        return;
    }
    let r = (width.min(height) / 2.).max(0.);
    let half_width = |y: f32| {
        if y < r {
            (r * r - (r - y) * (r - y)).max(0.).sqrt() * width / (2. * r)
        } else if y > height - r {
            (r * r - (y - (height - r)) * (y - (height - r))).max(0.).sqrt() * width / (2. * r)
        } else {
            width / 2.
        }
    };
    let top = center.y - px(height / 2.);
    let bands = (height.ceil() as usize).max(8);
    for band in 0..bands {
        let (y0, y1) = (
            height * band as f32 / bands as f32,
            height * (band + 1) as f32 / bands as f32,
        );
        let color = gradient_at(stops, (y0 + y1) / 2. / height, Mix::Premultiplied);
        let (w0, w1) = (half_width(y0), half_width(y1));
        let corner = |x: f32, y: f32| point(center.x + px(x), top + px(y));
        let mut mesh = Mesh::new();
        mesh.fan(&[corner(-w0, y0), corner(w0, y0), corner(w1, y1), corner(-w1, y1)]);
        mesh.paint(window, faded(color, opacity));
    }
}

impl RenderOnce for RocketPartyPopper {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let default_launched = self.default_launched;
        let popper = window.use_keyed_state(self.id.clone(), cx, |_, cx| Popper {
            status: if default_launched {
                Status::Celebrating
            } else {
                Status::Idle
            },
            face: if default_launched {
                Face::Celebration
            } else {
                Face::Launchpad
            },
            shown: 0,
            launched_at: Instant::now(),
            confetti: Vec::new(),
            drawing: None,
            canvas: Bounds::default(),
            scale: 1.,
            rng: Rng::new(),
            launch_focus: cx.focus_handle().tab_stop(true),
            again_focus: cx.focus_handle().tab_stop(true),
        });
        let theme = cx.theme().clone();
        let (status, face, shown, launched_at, launch_focus, again_focus) = {
            let popper = popper.read(cx);
            (
                popper.status,
                popper.face,
                popper.shown,
                popper.launched_at,
                popper.launch_focus.clone(),
                popper.again_focus.clone(),
            )
        };
        // Disabled while launching, the button leaves the tab order but keeps the focus and its outline, as in Chrome.
        let launch_visible = is_focus_visible(&launch_focus, window, cx);
        let again_visible = is_focus_visible(&again_focus, window, cx);
        let wanted = if status == Status::Celebrating {
            Face::Celebration
        } else {
            Face::Launchpad
        };
        let leaving = face != wanted;

        let launch: Callback = {
            let (popper, on_launch, count) = (popper.clone(), self.on_launch.clone(), self.confetti_count);
            Rc::new(move |window: &mut Window, cx: &mut App| {
                if popper.read(cx).status != Status::Idle {
                    return;
                }
                if let Some(on_launch) = &on_launch {
                    on_launch(window, cx);
                }
                popper.update(cx, |popper, cx| {
                    popper.status = Status::Launching;
                    popper.launched_at = Instant::now();
                    cx.notify();
                });
                let popper = popper.clone();
                cx.spawn(async move |cx| {
                    cx.background_executor().timer(Duration::from_millis(600)).await;
                    popper.update(cx, |popper, cx| {
                        popper.burst(count);
                        popper.status = Status::Celebrating;
                        cx.notify();
                    });
                })
                .detach();
            })
        };

        let key = |name: &'static str| ElementId::from((self.id.clone(), format!("{name}-{shown}")));
        let content = match face {
            Face::Launchpad => {
                let exit = Tween::ease_in_out(0.18);
                let opacity = motion::animate_from(
                    window,
                    cx,
                    key("launchpad"),
                    0.,
                    if leaving { 0. } else { 1. },
                    if leaving { exit } else { Tween::FRAMER_DEFAULT },
                );
                if leaving && opacity == 0. {
                    self.change_face(&popper, wanted, window, cx);
                }
                let elapsed = launched_at.elapsed().as_secs_f32();
                let rocket = if status == Status::Launching {
                    if elapsed < 0.6 {
                        window.request_animation_frame();
                    }
                    let t = (elapsed / 0.58).min(1.);
                    let flame_t = (elapsed / 0.5).min(1.);
                    rocket(
                        &theme,
                        Flight {
                            launching: true,
                            y: motion::keyframes(&[-2., -170.], t, LAUNCH_EASE),
                            scale: motion::keyframes(&[1., 1.1], t, LAUNCH_EASE),
                            opacity: motion::opacity_keyframes(&[1., 1., 0.8, 0.], t, LAUNCH_EASE),
                            flame_scale: motion::keyframes(&[1., 1.3, 1.1], flame_t, Easing::EASE_IN_OUT),
                            // No `ease`: the Web Animations API's run of framer-motion takes `easeOut`.
                            flame_opacity: motion::opacity_keyframes(&[0.9, 1., 0.], flame_t, Easing::EASE_OUT),
                        },
                    )
                    .into_any_element()
                } else {
                    div()
                        .child(
                            rocket(
                                &theme,
                                Flight {
                                    launching: false,
                                    y: 0.,
                                    scale: 1.,
                                    opacity: 1.,
                                    flame_scale: 1.,
                                    flame_opacity: 1.,
                                },
                            )
                            .id("rocket")
                            .on_click({
                                let launch = launch.clone();
                                move |_, window, cx| launch(window, cx)
                            }),
                        )
                        .with_animation(
                            "bob",
                            Animation::new(Duration::from_secs_f32(2.2)).repeat(),
                            |rocket, delta| {
                                rocket.relative().top(px(motion::keyframes(
                                    &[0., -2.5, 0.],
                                    delta,
                                    Easing::EASE_IN_OUT,
                                )))
                            },
                        )
                        .into_any_element()
                };
                let launching = status == Status::Launching;
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .p_6()
                    .opacity(opacity)
                    .child(
                        div()
                            .relative()
                            .h_24()
                            .w_20()
                            .flex()
                            .items_end()
                            .justify_center()
                            .mb_4()
                            .child(
                                div()
                                    .absolute()
                                    .bottom_0()
                                    .left(px(12.))
                                    .w(px(56.))
                                    .h(px(6.))
                                    .rounded_full()
                                    .bg(theme.bg)
                                    .border_1()
                                    .border_color(theme.border),
                            )
                            .child(rocket),
                    )
                    .child(
                        div().pt_1().child(
                            div()
                                .id("launch")
                                .relative()
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_5()
                                .py(px(10.))
                                .rounded(theme.rounded_xl())
                                .bg(rgb(0xfafafa))
                                .text_color(rgb(0x050505))
                                .tw_text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .tw_shadow_sm()
                                .cursor_pointer()
                                .when(launching, |button| button.opacity(0.5))
                                .when(!launching, |button| {
                                    button
                                        .hover(|button| button.bg(gpui::white()))
                                        .track_focus(&launch_focus)
                                        .on_click({
                                            let launch = launch.clone();
                                            move |_, window, cx| launch(window, cx)
                                        })
                                })
                                // `.focus-ring:focus-visible`
                                .when(launch_visible, |button| {
                                    button.child(focus_ring(theme.rounded_xl(), theme.accent_ring))
                                })
                                .child(Icon::new(IconName::Sparkles).size(px(14.)).color(rgb(0x050505)))
                                .child(if launching {
                                    "Launching...".into()
                                } else {
                                    self.trigger_label.clone()
                                }),
                        ),
                    )
                    .into_any_element()
            }
            Face::Celebration => {
                let target = if leaving { 0. } else { 1. };
                let opacity = motion::animate_from(window, cx, key("celebration"), 0., target, Spring::GENTLE);
                if leaving && opacity == 0. {
                    self.change_face(&popper, wanted, window, cx);
                }
                let on_reset = self.on_reset.clone();
                let reset_popper = popper.clone();
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .py_4()
                    .opacity(opacity)
                    .child(
                        div()
                            .id("launch-again")
                            .relative()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_5()
                            .py(px(10.))
                            .rounded(theme.rounded_xl())
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .tw_text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_primary)
                            .tw_shadow_sm()
                            .cursor_pointer()
                            .track_focus(&again_focus)
                            .when(again_visible, |button| {
                                button.child(focus_ring(theme.rounded_xl(), theme.accent_ring))
                            })
                            .hover(|button| {
                                button
                                    .bg(rgb(0x262626))
                                    .border_color(theme.border_hover)
                                    .text_color(gpui::white())
                            })
                            .on_click(move |_, window, cx| {
                                reset_popper.update(cx, |popper, cx| {
                                    popper.status = Status::Idle;
                                    popper.confetti.clear();
                                    cx.notify();
                                });
                                if let Some(on_reset) = &on_reset {
                                    on_reset(window, cx);
                                }
                            })
                            .child(Icon::new(IconName::RotateCcw).size(px(14.)).color(gpui::white()))
                            .child("Launch again"),
                    )
                    .into_any_element()
            }
        };

        let confetti = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                let scale = window.scale_factor();
                let busy = popper.update(cx, |popper, _| {
                    popper.canvas = bounds;
                    popper.scale = scale;
                    let Some((_, drawing_height)) = popper.drawing else {
                        return false;
                    };
                    if popper.confetti.is_empty() {
                        return false;
                    }
                    popper.step(drawing_height);
                    window.with_content_mask(Some(ContentMask { bounds }), |window| popper.paint(bounds, window));
                    !popper.confetti.is_empty()
                });
                if busy {
                    window.request_animation_frame();
                }
            },
        )
        .absolute()
        .left(px(-80.))
        .right(px(-80.))
        .top(px(-128.))
        .bottom(px(-80.));

        let _ = (&self.description, &self.metric);
        div()
            .id(self.id.clone())
            .relative()
            .w_full()
            .max_w(px(512.))
            .mx_auto()
            .when_some(self.title.clone(), |root, title| {
                root.tooltip(html_title::tooltip(title))
            })
            .child(content)
            .child(confetti)
    }
}

impl RocketPartyPopper {
    /// Shows `face` once the face before it has left.
    fn change_face(&self, popper: &gpui::Entity<Popper>, face: Face, window: &mut Window, cx: &mut App) {
        popper.update(cx, |popper, _| {
            popper.face = face;
            popper.shown += 1;
        });
        window.request_animation_frame();
    }
}

/// Where the rocket is in its flight.
struct Flight {
    launching: bool,
    y: f32,
    scale: f32,
    opacity: f32,
    flame_scale: f32,
    flame_opacity: f32,
}

/// The rocket and its flame: the flame of its flight while `flight` moves, or the flickering one on the pad.
fn rocket(theme: &crate::theme::Theme, flight: Flight) -> gpui::Div {
    let s = flight.scale;
    let flying = flight.launching;
    // The flame's room: `w-3.5 h-8 -mt-1` in flight, `w-2 h-3 -mt-0.5` on the pad.
    let (flame_width, flame_height, overlap) = if flying { (14., 32., 4.) } else { (8., 12., 2.) };
    let height = 48. + flame_height - overlap;
    let flame_box = div()
        .w(px(flame_width * s))
        .h(px(flame_height * s))
        .mt(px(-overlap * s));
    let flame_box = if flying {
        let (scale, opacity) = (flight.flame_scale, flight.flame_opacity);
        flame_box.child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let stops = [
                        (0., rgba(AMBER_300, 1.)),
                        (0.5, rgba(ORANGE_500, 1.)),
                        (1., rgba(0, 0.)),
                    ];
                    let size = (
                        f32::from(bounds.size.width) * scale,
                        f32::from(bounds.size.height) * scale,
                    );
                    flame(window, bounds.center(), size, &stops, opacity);
                },
            )
            .size_full(),
        )
    } else {
        flame_box.child(div().size_full().with_animation(
            "flicker",
            Animation::new(Duration::from_secs_f32(1.2)).repeat(),
            |room, delta| {
                let scale_y = motion::keyframes(&[0.8, 1.2, 0.8], delta, Easing::EASE_IN_OUT);
                let opacity = motion::opacity_keyframes(&[0.4, 0.7, 0.4], delta, Easing::EASE_IN_OUT);
                room.child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _| {
                            let stops = [(0., rgba(AMBER_400, 0.7)), (1., rgba(0, 0.))];
                            let size = (f32::from(bounds.size.width), f32::from(bounds.size.height) * scale_y);
                            flame(window, bounds.center(), size, &stops, opacity);
                        },
                    )
                    .size_full(),
                )
            },
        ))
    };

    div()
        .relative()
        .top(px(flight.y + (s - 1.) * height / 2.))
        .flex()
        .flex_col()
        .items_center()
        .cursor_pointer()
        .opacity(flight.opacity)
        .child(
            div()
                .id("body")
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .size(px(48. * s))
                .rounded(px(19.6 * s))
                .bg(theme.bg)
                .border_1()
                .border_color(theme.border)
                .hover(|body| body.border_color(theme.border_hover))
                .child(
                    Icon::new(IconName::Rocket)
                        .size(px(24. * s))
                        .stroke_width(1.75)
                        .rotate(radians(-PI / 4.))
                        .color(theme.text_primary),
                ),
        )
        .child(flame_box)
}
