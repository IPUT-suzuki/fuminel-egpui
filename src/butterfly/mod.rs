//! EasyUI's Butterfly (<https://easyui.site/components/butterfly>).
//!
//! ## EasyUI との違い
//!
//! - SVG と `<pre>` は `canvas` に描く。3 色の `linearGradient` の線は、色の境目で切って 2 色ずつのグラデーションで描く
//! - `vector-effect: non-scaling-stroke` の線の太さは、窓の上の px のまま描く。線の端（`strokeLinecap="round"`）は丸くない
//! - ASCII の字は、字の場所を -35° と揺れの分だけ回して置き、字そのものは回さない（GPUI の字は回せない）
//! - ASCII の `background-clip: text` のグラデーションは、字ごとに、字の中心の位置の 1 色にした
//! - 画面の外や裏のタブで止まる動き（`IntersectionObserver`・`visibilitychange`）と、`prefers-reduced-motion` で止まる
//!   動きは無い
//! - `aria_label` は読み上げ用で、GPUI には読み上げが無いので使わない
//!
//! easyui.site と同じに写したところ（EasyUI の不具合に見えるが、そのままにした）:
//!
//! - 動き出すと、左の線の翼は、外側の `scale(-1 1)` と内側の `scale(-s …)` で 2 回反転して右側に描かれる
//! - 触角は、`transform` 属性の `rotate(a 98 78)` に CSS の `transform-origin: 98px 78px` が重なり、(196, 156) の
//!   周りで回る（右は (204, 156)）

mod ascii;

use web_time::{Duration, Instant};

use gpui::{
    App, Bounds, ElementId, Font, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels,
    RenderOnce, StatefulInteractiveElement, Styled, Window, canvas, div, px,
};

use crate::canvas_2d;
use crate::theme::ActiveTheme;
use crate::vector::{self, Affine, Linear, P, Paint};

/// The wing outlines, right-hand side: x is the distance from the body axis, y is down (0 to 200).
const X_SCALE: f32 = 0.88;

const fn scaled<const N: usize>(points: [P; N], dy: f32) -> [P; N] {
    let mut out = points;
    let mut i = 0;
    while i < N {
        out[i] = (points[i].0 * X_SCALE, points[i].1 + dy);
        i += 1;
    }
    out
}

const FORE: [P; 13] = scaled(
    [
        (2., 90.),
        (14., 70.),
        (32., 48.),
        (56., 28.),
        (80., 14.),
        (96., 16.),
        (100., 30.),
        (96., 50.),
        (86., 68.),
        (70., 82.),
        (50., 92.),
        (28., 98.),
        (10., 98.),
    ],
    4.,
);
const HIND: [P; 13] = scaled(
    [
        (2., 100.),
        (22., 100.),
        (46., 104.),
        (68., 116.),
        (84., 134.),
        (88., 154.),
        (80., 172.),
        (64., 182.),
        (48., 176.),
        (42., 160.),
        (30., 146.),
        (14., 132.),
        (4., 118.),
    ],
    2.,
);
const FORE_ROOT: P = (2. * X_SCALE, 98.);
const HIND_ROOT: P = (2. * X_SCALE, 108.);
const FORE_VEINS: [P; 5] = scaled([(92., 26.), (96., 44.), (86., 66.), (66., 84.), (40., 96.)], 4.);
const HIND_VEINS: [P; 4] = scaled([(80., 140.), (84., 160.), (66., 178.), (36., 152.)], 2.);
/// A spot: center x, center y, radius.
type Spot = (f32, f32, f32);
const FORE_SPOTS: [Spot; 2] = [(70. * X_SCALE, 50., 7.), (54. * X_SCALE, 72., 4.)];
const HIND_SPOTS: [Spot; 2] = [(62. * X_SCALE, 142., 9.), (44. * X_SCALE, 130., 4.)];

struct Ocellus {
    cx: f32,
    cy: f32,
    r: f32,
    inner: Option<f32>,
    pupil: Option<f32>,
}

struct ApicalSpot {
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    rot: f32,
}

struct WingDetail {
    cell: &'static str,
    cell_veins: &'static [&'static str],
    veins: &'static [&'static str],
    band: &'static str,
    scallops: &'static [&'static str],
    pearls: &'static [Spot],
    ocelli: &'static [Ocellus],
    apical_spots: &'static [ApicalSpot],
}

const FORE_DETAIL: WingDetail = WingDetail {
    cell: "M4 95C14 82 26 68 42 56C44 61 43 68 38 74C27 83 16 90 4 97Z",
    cell_veins: &["M8 94Q24 78 42 63", "M14 91Q28 80 40 69"],
    veins: &[
        "M5 92Q28 60 66 24",
        "M22 72Q46 44 77 21",
        "M42 56Q62 39 84 26",
        "M43 61Q64 49 85 43",
        "M42 66Q63 59 81 58",
        "M39 72Q58 70 72 72",
        "M31 79Q47 82 59 86",
        "M19 88Q32 93 43 96",
        "M4 98Q18 100 32 99",
    ],
    band: "M68 23Q76 32 76 44Q74 58 66 71Q54 83 36 91",
    scallops: &[
        "M78 24Q84 31 80 39",
        "M80 39Q84 47 78 55",
        "M78 55Q80 63 71 70",
        "M71 70Q70 78 59 83",
        "M59 83Q53 90 42 93",
    ],
    pearls: &[(80.5, 32., 1.3), (80., 47., 1.3), (74.5, 62., 1.3), (64.5, 76., 1.2)],
    ocelli: &[
        Ocellus {
            cx: 62.,
            cy: 47.,
            r: 6.2,
            inner: Some(3.2),
            pupil: Some(1.3),
        },
        Ocellus {
            cx: 50.,
            cy: 68.,
            r: 3.4,
            inner: Some(1.3),
            pupil: None,
        },
    ],
    apical_spots: &[
        ApicalSpot {
            cx: 70.,
            cy: 31.,
            rx: 3.4,
            ry: 1.8,
            rot: -32.,
        },
        ApicalSpot {
            cx: 74.,
            cy: 37.,
            rx: 2.6,
            ry: 1.5,
            rot: -18.,
        },
    ],
};

const HIND_DETAIL: WingDetail = WingDetail {
    cell: "M4 109C15 110 26 114 35 123C33 129 29 134 22 135C14 130 8 122 4 114Z",
    cell_veins: &["M7 111Q20 118 32 127"],
    veins: &[
        "M14 110Q32 106 49 112",
        "M26 115Q47 116 64 127",
        "M34 122Q54 129 72 142",
        "M34 127Q54 141 72 156",
        "M30 132Q48 151 64 171",
        "M24 135Q38 154 49 175",
        "M14 130Q23 142 30 150",
        "M5 116Q11 126 16 135",
    ],
    band: "M46 113Q61 124 67 141Q69 157 59 170Q47 175 39 160",
    scallops: &[
        "M58 121Q67 127 68 136",
        "M68 136Q74 144 71 153",
        "M71 153Q72 162 64 169",
        "M64 169Q56 177 47 174",
    ],
    pearls: &[
        (64.5, 131., 1.3),
        (70.5, 146., 1.4),
        (67.5, 161., 1.3),
        (55.5, 174., 1.3),
    ],
    ocelli: &[
        Ocellus {
            cx: 54.,
            cy: 145.,
            r: 7.2,
            inner: Some(3.8),
            pupil: Some(1.5),
        },
        Ocellus {
            cx: 40.,
            cy: 131.,
            r: 3.4,
            inner: Some(1.2),
            pupil: None,
        },
    ],
    apical_spots: &[],
};

/// How a [`Butterfly`] is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ButterflyVariant {
    /// Line-art wings on one side, ASCII wings on the other.
    #[default]
    Split,
    /// Line art only.
    Lines,
    /// ASCII only.
    Ascii,
}

/// Which wings are ASCII in [`ButterflyVariant::Split`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum AsciiSide {
    /// The right wings.
    #[default]
    Right,
    /// The left wings.
    Left,
}

/// What a [`Butterfly`] does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ButterflyBehavior {
    /// Flaps, glides and perches in turn.
    #[default]
    Natural,
    /// Never stops flapping.
    Flap,
    /// Holds its wings open.
    Glide,
    /// Slowly opens and closes its wings.
    Perch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Flap,
    Glide,
    Perch,
}

#[derive(Clone, Copy, Debug)]
struct Params {
    lo: f32,
    hi: f32,
    freq: f32,
    float: f32,
}

impl Mode {
    fn params(self) -> Params {
        match self {
            Self::Flap => Params {
                lo: 3.,
                hi: 72.,
                freq: 2.7,
                float: 1.,
            },
            Self::Glide => Params {
                lo: 8.,
                hi: 14.,
                freq: 0.9,
                float: 0.75,
            },
            Self::Perch => Params {
                lo: 60.,
                hi: 84.,
                freq: 0.38,
                float: 0.,
            },
        }
    }
}

const EXCITED: Params = Params {
    lo: 2.,
    hi: 78.,
    freq: 3.7,
    float: 1.25,
};

/// The wing-beat waveform: 0 with the wings open flat, 1 folded up. The upstroke is slower than the downstroke.
fn beat(phase: f32) -> f32 {
    let u = phase - phase.floor();
    0.5 - 0.5 * (std::f32::consts::TAU * (u - 0.13 * (std::f32::consts::TAU * u).sin())).cos()
}

/// A wing's foreshortening seen from above, for its beat value.
fn wing_scale(w: f32, lo: f32, hi: f32) -> f32 {
    (lo + (hi - lo) * w).to_radians().cos().max(0.07)
}

/// Where everything is in one frame.
#[derive(Clone, Copy, Debug)]
struct Pose {
    fore: f32,
    hind: f32,
    bob: f32,
    antennae: f32,
    /// The drift, in 200ths of the butterfly's width.
    dx: f32,
    dy: f32,
    rotation: f32,
    /// The foreshortening the ASCII wings were last drawn at (they update every other frame).
    text: (f32, f32),
}

struct Flight {
    t: f32,
    last: Option<Instant>,
    frame: u64,
    mode: Mode,
    mode_left: f32,
    phase: f32,
    current: Params,
    drift: f32,
    startled_until: Option<Instant>,
    pose: Pose,
    /// Whether a frame has moved it yet: before, it holds EasyUI's first, resting markup.
    moved: bool,
}

/// The calm resting pose.
fn rest() -> (f32, f32) {
    (wing_scale(0., 14., 14.), wing_scale(0., 18., 18.))
}

impl Flight {
    fn new() -> Self {
        let (fore, hind) = rest();
        Self {
            t: 0.,
            last: None,
            frame: 0,
            mode: Mode::Flap,
            mode_left: 3.4,
            phase: 0.,
            current: Mode::Flap.params(),
            drift: 0.,
            startled_until: None,
            pose: Pose {
                fore,
                hind,
                bob: 0.,
                antennae: 0.,
                dx: 0.,
                dy: 0.,
                rotation: 0.,
                text: (fore, hind),
            },
            moved: false,
        }
    }

    fn tick(&mut self, now: Instant, behavior: ButterflyBehavior, speed: f32, float: bool) {
        let dt = self
            .last
            .map_or(0., |last| now.duration_since(last).as_secs_f32().min(0.05));
        self.last = Some(now);
        self.t += dt * speed;
        self.frame += 1;
        let excited = self.startled_until.is_some_and(|until| now < until);

        // Choose what the butterfly is doing.
        match behavior {
            ButterflyBehavior::Flap => self.mode = Mode::Flap,
            ButterflyBehavior::Glide => self.mode = Mode::Glide,
            ButterflyBehavior::Perch => self.mode = Mode::Perch,
            _ => {
                self.mode_left -= dt * speed;
                if self.mode_left <= 0. {
                    let r = canvas_2d::random();
                    if self.mode == Mode::Flap {
                        self.mode = if r < 0.4 { Mode::Glide } else { Mode::Perch };
                        self.mode_left = if self.mode == Mode::Glide {
                            1. + canvas_2d::random() * 0.8
                        } else {
                            2.4 + canvas_2d::random() * 1.4
                        };
                    } else {
                        self.mode = Mode::Flap;
                        self.mode_left = 3. + canvas_2d::random() * 2.4;
                    }
                }
            }
        }
        let target = if excited { EXCITED } else { self.mode.params() };
        let k = 1. - (-dt * 3.2).exp();
        let current = &mut self.current;
        current.lo += (target.lo - current.lo) * k;
        current.hi += (target.hi - current.hi) * k;
        current.freq += (target.freq - current.freq) * k;
        current.float += (target.float - current.float) * k;
        self.phase += dt * current.freq * speed;

        let w_fore = beat(self.phase);
        // The hindwings trail the forewings a little.
        let w_hind = beat(self.phase - 0.075);
        let fore = wing_scale(w_fore, current.lo, current.hi);
        let hind = wing_scale(w_hind, current.lo, current.hi);
        let flap = ((current.hi - current.lo) / 60.).min(1.);
        let fl = if float { current.float } else { 0. };
        self.drift += dt * speed;
        let (t, drift) = (self.t, self.drift);
        let text = if self.frame.is_multiple_of(2) {
            (fore, hind)
        } else {
            self.pose.text
        };
        self.pose = Pose {
            fore,
            hind,
            bob: (0.5 - w_fore) * 7. * flap,
            antennae: 5. * (t * 1.6).sin() + 2. * (t * 3.1).sin(),
            dx: (7. * (drift * 0.55).sin() + 3. * (drift * 1.3 + 1.).sin()) * fl,
            dy: (5. * (drift * 0.7 + 1.2).sin() + (0.5 - w_fore) * -3. * flap) * fl,
            rotation: 3.5 * (drift * 0.6).sin() * fl,
            text,
        };
        self.moved = true;
    }
}

/// A butterfly with fine line-art wings on one side and ASCII wings on the other, recomputed each frame from the
/// same wing shapes as they fold. It flaps in bursts, glides, perches, and flutters when startled.
///
/// ```no_run
/// use egpui::{Butterfly, ButterflyBehavior, ButterflyVariant};
/// # fn view() -> impl gpui::IntoElement {
/// Butterfly::new("butterfly").variant(ButterflyVariant::Lines).behavior(ButterflyBehavior::Flap).size(240.)
/// # }
/// ```
#[derive(IntoElement)]
pub struct Butterfly {
    id: ElementId,
    variant: ButterflyVariant,
    ascii_side: AsciiSide,
    behavior: ButterflyBehavior,
    size: f32,
    speed: f32,
    float: bool,
    paused: bool,
    colors: Option<[Hsla; 3]>,
    interactive: bool,
}

impl Butterfly {
    /// A 380px split butterfly, flying naturally. `id` keeps its flight from one frame to the next.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            variant: ButterflyVariant::default(),
            ascii_side: AsciiSide::default(),
            behavior: ButterflyBehavior::default(),
            size: 380.,
            speed: 1.,
            float: true,
            paused: false,
            colors: None,
            interactive: true,
        }
    }

    /// Lines and ASCII, lines only, or ASCII only.
    pub fn variant(mut self, variant: ButterflyVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Which wings are ASCII in [`ButterflyVariant::Split`].
    pub fn ascii_side(mut self, side: AsciiSide) -> Self {
        self.ascii_side = side;
        self
    }

    /// What it does.
    pub fn behavior(mut self, behavior: ButterflyBehavior) -> Self {
        self.behavior = behavior;
        self
    }

    /// Its largest width in pixels: it shrinks to fit its container.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// The wing-beat speed: 1 is normal.
    pub fn speed(mut self, speed: f32) -> Self {
        self.speed = speed;
        self
    }

    /// Whether it drifts around gently.
    pub fn float(mut self, float: bool) -> Self {
        self.float = float;
        self
    }

    /// Freezes it where it is.
    pub fn paused(mut self, paused: bool) -> Self {
        self.paused = paused;
        self
    }

    /// Up to three colors for the lines' and the letters' gradient (a missing third repeats the second). Unset, the
    /// colors suit the theme.
    pub fn colors(mut self, colors: impl IntoIterator<Item = impl Into<Hsla>>) -> Self {
        let colors: Vec<Hsla> = colors.into_iter().take(3).map(Into::into).collect();
        self.colors = match colors[..] {
            [first, second] => Some([first, second, second]),
            [first, second, third] => Some([first, second, third]),
            _ => None,
        };
        self
    }

    /// Whether hovering or pressing startles it into a flutter.
    pub fn interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }

    /// EasyUI's text for screen readers. GPUI has no screen reader support, so it is not shown.
    pub fn aria_label(self, _label: impl Into<gpui::SharedString>) -> Self {
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Half {
    Lines,
    Ascii,
}

struct Scene {
    pose: Pose,
    moved: bool,
    left: Half,
    right: Half,
    lines: [Hsla; 3],
    letters: [Hsla; 3],
    font: Font,
}

fn hex(color: u32) -> Hsla {
    gpui::rgb(color).into()
}

impl RenderOnce for Butterfly {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let dark = theme.is_dark();
        let font = gpui::font(theme.font_mono.clone());
        let (lines, letters) = match self.colors {
            Some(colors) => (colors, colors),
            None if dark => (
                [hex(0xf2f2f3), hex(0xcbd5e1), hex(0x60a5fa)],
                [hex(0x86efac), hex(0x4ade80), hex(0x22c55e)],
            ),
            None => (
                [hex(0x0a0a0a), hex(0x334155), hex(0x2563eb)],
                [hex(0x166534), hex(0x15803d), hex(0x15803d)],
            ),
        };
        let (left, right) = match self.variant {
            ButterflyVariant::Ascii => (Half::Ascii, Half::Ascii),
            ButterflyVariant::Lines => (Half::Lines, Half::Lines),
            _ if self.ascii_side == AsciiSide::Left => (Half::Ascii, Half::Lines),
            _ => (Half::Lines, Half::Ascii),
        };

        let flight = window.with_id(self.id.clone(), |window| {
            window.use_keyed_state("flight", cx, |_, _| Flight::new())
        });
        let (behavior, speed, float) = (self.behavior, self.speed, self.float);
        let now = Instant::now();
        let (pose, moved) = flight.update(cx, |flight, _| {
            if self.paused {
                flight.last = None;
            } else {
                flight.tick(now, behavior, speed, float);
            }
            (flight.pose, flight.moved)
        });
        if !self.paused {
            window.request_animation_frame();
        }

        let scene = Scene {
            pose,
            moved,
            left,
            right,
            lines,
            letters,
            font,
        };
        let drawing = canvas(|_, _, _| {}, move |bounds, _, window, _| paint(window, bounds, &scene))
            .absolute()
            .inset_0();

        let mut butterfly = div().id(self.id).relative().mx_auto().w_full().max_w(px(self.size));
        butterfly.style().aspect_ratio = Some(1.);
        if self.interactive {
            let startle = move |flight: &gpui::Entity<Flight>, cx: &mut App| {
                flight.update(cx, |flight, cx| {
                    flight.startled_until = Some(Instant::now() + Duration::from_millis(2800));
                    cx.notify();
                });
            };
            let hovered = flight.clone();
            butterfly = butterfly
                .on_hover(move |hovered_now, _, cx| {
                    if *hovered_now {
                        startle(&hovered, cx);
                    }
                })
                .on_mouse_down(MouseButton::Left, move |_, _, cx| startle(&flight, cx));
        }
        butterfly.child(drawing)
    }
}

fn paint(window: &mut Window, bounds: Bounds<Pixels>, scene: &Scene) {
    let (x0, y0) = vector::origin_of(bounds);
    let (width, _) = vector::size_of(bounds);
    if width <= 0. {
        return;
    }
    let pose = scene.pose;
    let center = width / 2.;
    let unit = width / 200.;
    // The mover's drift and tilt, then the whole drawing turned -35°, both about the box's center.
    let place = Affine::rotate_about(pose.rotation, center, center)
        .then(Affine::translate(pose.dx * unit, pose.dy * unit))
        .then(Affine::rotate_about(-35., center, center))
        .then(Affine::translate(x0, y0));
    let bobbed = Affine::translate(0., pose.bob)
        .then(Affine::scale(unit, unit))
        .then(place);

    let [l0, l1, l2] = scene.lines;
    let stroke = [(0., l0), (0.55, l1), (1., l2)];
    let fill = [(0., l0.opacity(0.05)), (1., l2.opacity(0.025))];
    let (fore_height, hind_height) = if scene.moved {
        (0.92 + 0.08 * pose.fore, 0.92 + 0.08 * pose.hind)
    } else {
        (1., 1.)
    };
    // A wing's own transform: foreshortened about the body axis, its height about the top.
    let wing = |scale: f32, height: f32, mirror: bool| {
        Affine::scale(if mirror { -scale } else { scale }, height).then(Affine::translate(100., 0.))
    };
    let mirror_x = Affine::translate(-100., 0.)
        .then(Affine::scale(-1., 1.))
        .then(Affine::translate(100., 0.));
    let wings = [
        (&HIND[..], &HIND_DETAIL, pose.hind, hind_height),
        (&FORE[..], &FORE_DETAIL, pose.fore, fore_height),
    ];
    if scene.left == Half::Lines {
        for &(outline, detail, scale, height) in &wings {
            // Once it moves, EasyUI mirrors these wings twice (see the module's notes).
            let transform = wing(scale, height, scene.moved).then(mirror_x).then(bobbed);
            paint_wing(window, outline, detail, &transform, &stroke, &fill);
        }
    }
    if scene.right == Half::Lines {
        for &(outline, detail, scale, height) in &wings {
            paint_wing(
                window,
                outline,
                detail,
                &wing(scale, height, false).then(bobbed),
                &stroke,
                &fill,
            );
        }
    }
    paint_body(window, &bobbed, pose.antennae, scene.moved, &stroke);

    let [a0, a1, a2] = scene.letters;
    let letters = [(0., a0), (0.55, a1), (1., a2)];
    let (fore, hind) = pose.text;
    if scene.right == Half::Ascii {
        let grid = ascii::wings(fore, hind, ascii::Side::Right);
        paint_ascii(window, &grid, center, width, &place, &letters, &scene.font);
    }
    if scene.left == Half::Ascii {
        let grid = ascii::wings(fore, hind, ascii::Side::Left);
        paint_ascii(window, &grid, 0., width, &place, &letters, &scene.font);
    }
}

/// The stroke gradient in a shape's own coordinates, from (0, 0) to (200, 200), as SVG's `userSpaceOnUse` puts it.
fn gradient<'a>(transform: &Affine, stops: &'a [(f32, Hsla)]) -> Linear<'a> {
    Linear {
        from: transform.apply((0., 0.)),
        to: transform.apply((200., 200.)),
        stops,
    }
}

fn line(
    window: &mut Window,
    points: &[P],
    closed: bool,
    width: f32,
    opacity: f32,
    transform: &Affine,
    stops: &[(f32, Hsla)],
) {
    vector::stroke_linear(
        window,
        &transform.apply_all(points),
        closed,
        width,
        gradient(transform, stops),
        opacity,
    );
}

fn path(window: &mut Window, data: &str, width: f32, opacity: f32, transform: &Affine, stops: &[(f32, Hsla)]) {
    for contour in crate::svg_path::contours(data) {
        line(
            window,
            &contour.points,
            contour.closed,
            width,
            opacity,
            transform,
            stops,
        );
    }
}

/// A shape filled with the stroke gradient.
fn solid(window: &mut Window, shape: &[P], opacity: f32, transform: &Affine, stops: &[(f32, Hsla)]) {
    vector::fill_linear(
        window,
        shape,
        Linear {
            from: (0., 0.),
            to: (200., 200.),
            stops,
        },
        transform,
        opacity,
    );
}

fn circle(cx: f32, cy: f32, r: f32) -> Vec<P> {
    canvas_2d::ellipse((cx, cy), r, r, 0., 32)
}

fn paint_wing(
    window: &mut Window,
    outline: &[P],
    detail: &WingDetail,
    transform: &Affine,
    stroke: &[(f32, Hsla)],
    fill: &[(f32, Hsla)],
) {
    // The outer wing silhouette.
    let silhouette = vector::catmull_rom_closed(outline);
    vector::fill_contours(
        window,
        &[transform.apply_all(&silhouette)],
        Paint::Linear {
            from: transform.apply((0., 0.)),
            to: transform.apply((200., 200.)),
            stops: fill,
        },
        1.,
    );
    line(window, &silhouette, true, 1.5, 1., transform, stroke);

    // The discal cell and its hairlines.
    path(window, detail.cell, 1.05, 0.78, transform, stroke);
    for vein in detail.cell_veins {
        path(window, vein, 0.75, 0.34, transform, stroke);
    }
    // The branching veins.
    for vein in detail.veins {
        path(window, vein, 0.9, 0.62, transform, stroke);
    }
    // The border band and the scalloped edge.
    path(window, detail.band, 0.85, 0.44, transform, stroke);
    for scallop in detail.scallops {
        path(window, scallop, 0.85, 0.5, transform, stroke);
    }
    for &(cx, cy, r) in detail.pearls {
        line(window, &circle(cx, cy, r), true, 0.85, 0.62, transform, stroke);
    }
    for spot in detail.apical_spots {
        let ellipse = canvas_2d::ellipse((spot.cx, spot.cy), spot.rx, spot.ry, 0., 32);
        let ellipse = Affine::rotate_about(spot.rot, spot.cx, spot.cy).apply_all(&ellipse);
        line(window, &ellipse, true, 0.95, 0.72, transform, stroke);
    }
    // The eyespots.
    for ocellus in detail.ocelli {
        line(
            window,
            &circle(ocellus.cx, ocellus.cy, ocellus.r),
            true,
            1.05,
            0.82,
            transform,
            stroke,
        );
        if let Some(inner) = ocellus.inner {
            line(
                window,
                &circle(ocellus.cx, ocellus.cy, inner),
                true,
                0.85,
                0.58,
                transform,
                stroke,
            );
        }
        if let Some(pupil) = ocellus.pupil {
            solid(window, &circle(ocellus.cx, ocellus.cy, pupil), 0.78, transform, stroke);
        }
    }
}

fn paint_body(window: &mut Window, transform: &Affine, antennae: f32, moved: bool, stroke: &[(f32, Hsla)]) {
    // The head, the compound eyes and the palps.
    line(window, &circle(100., 78., 3.8), true, 1.35, 1., transform, stroke);
    for cx in [96.2, 103.8] {
        let eye = canvas_2d::ellipse((cx, 77.8), 1.2, 1.9, 0., 16);
        solid(window, &eye, 0.3, transform, stroke);
        line(window, &eye, true, 1.35, 1., transform, stroke);
    }
    path(window, "M98.8 74.6L98.1 72.1", 0.95, 1., transform, stroke);
    path(window, "M101.2 74.6L101.9 72.1", 0.95, 1., transform, stroke);

    // The thorax and the pronotum lines.
    path(
        window,
        "M96.4 83.2C94.6 90.5 94.8 103 97.2 112C98.8 113.4 101.2 113.4 102.8 112C105.2 103 105.4 90.5 103.6 83.2C102 81.2 98 81.2 96.4 83.2Z",
        1.35,
        1.,
        transform,
        stroke,
    );
    path(window, "M97.8 87.5Q100 94 98.4 107", 0.8, 0.45, transform, stroke);
    path(window, "M102.2 87.5Q100 94 101.6 107", 0.8, 0.45, transform, stroke);

    // The tapered abdomen and its segments.
    path(
        window,
        "M97.3 112.2C96.3 128 96.9 149 100 169C103.1 149 103.7 128 102.7 112.2",
        1.35,
        1.,
        transform,
        stroke,
    );
    path(window, "M100 115V164", 0.7, 0.28, transform, stroke);
    for (i, y) in [120., 129., 138., 147., 155., 162.].into_iter().enumerate() {
        let w = 2.5 - i as f32 * 0.34;
        let segment = format!("M{} {y}Q100 {} {} {y}", 100. - w, y + 1.5, 100. + w);
        path(window, &segment, 0.85, 0.55, transform, stroke);
    }

    // The antennae with clubbed tips.
    let antennae_sides = [
        (
            -antennae,
            (196., 156.),
            "M98.6 74.5C95.8 63.5 89.5 55.5 81.8 50.8",
            (80.6, 49.9),
            28.,
        ),
        (
            antennae,
            (204., 156.),
            "M101.4 74.5C104.2 63.5 110.5 55.5 118.2 50.8",
            (119.4, 49.9),
            -28.,
        ),
    ];
    for (angle, pivot, stalk, club, tilt) in antennae_sides {
        let sway = if moved {
            Affine::rotate_about(angle, pivot.0, pivot.1)
        } else {
            Affine::IDENTITY
        };
        let transform = sway.then(*transform);
        path(window, stalk, 1.35, 1., &transform, stroke);
        let club = Affine::rotate_about(tilt, club.0, club.1).apply_all(&canvas_2d::ellipse(
            (club.0, club.1),
            2.3,
            1.15,
            0.,
            16,
        ));
        solid(window, &club, 1., &transform, stroke);
        line(window, &club, true, 1.35, 1., &transform, stroke);
    }
}

/// Paints one block of ASCII wings, its left edge `left` pixels into the butterfly's box `width` wide.
fn paint_ascii(
    window: &mut Window,
    grid: &[Vec<char>],
    left: f32,
    width: f32,
    place: &Affine,
    stops: &[(f32, Hsla)],
    font: &Font,
) {
    // `fontSize: half / (ASCII_COLS * 0.6)` with `line-height: 1`: the block fills its half exactly.
    let font_size = width / 2. / (ascii::COLS as f32 * 0.6);
    let size = px(font_size);
    let mut glyphs: Vec<(char, Option<(vector::Glyph, f32)>)> = Vec::new();
    for (r, row) in grid.iter().enumerate() {
        for (c, &ch) in row.iter().enumerate() {
            if ch == ' ' {
                continue;
            }
            let glyph = match glyphs.iter().find(|(known, _)| *known == ch) {
                Some(&(_, glyph)) => glyph,
                None => {
                    let line = vector::shape(window, &ch.to_string(), font, size);
                    let glyph = line
                        .glyphs
                        .first()
                        .map(|&(glyph, _)| (glyph, line.baseline(0., font_size)));
                    glyphs.push((ch, glyph));
                    glyph
                }
            };
            let Some((glyph, baseline)) = glyph else {
                continue;
            };
            let (x, y) = (left + (c as f32 + 0.5) * 0.6 * font_size, (r as f32 + 0.5) * font_size);
            // `linear-gradient(135deg, …)` over the whole box.
            let color = Hsla::from(crate::canvas_2d::gradient_at(
                stops,
                (x + y) / (2. * width),
                crate::canvas_2d::Mix::Straight,
            ));
            let (cx, cy) = place.apply((x, y));
            let origin = (cx - glyph.advance / 2., cy - font_size / 2. + baseline);
            vector::paint_glyph(window, glyph, origin, size, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_beat_folds_at_half_a_cycle_and_lingers_open() {
        assert!(beat(0.).abs() < 1e-6);
        assert!((beat(0.5) - 1.).abs() < 1e-6);
        // A plain cosine is at 0.5 a quarter in; the warped phase keeps the wings open longer.
        assert!(beat(0.25) < 0.2 && beat(1.25) < 0.2);
    }

    #[test]
    fn wings_never_fold_past_a_sliver() {
        assert!((wing_scale(0., 0., 90.) - 1.).abs() < 1e-6);
        assert_eq!(wing_scale(1., 0., 90.), 0.07);
    }
}
