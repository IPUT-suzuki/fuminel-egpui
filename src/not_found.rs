//! EasyUI's Not Found (<https://easyui.site/components/not-found>): a 404 page, with a frosted-glass folder over a
//! large "404".
//!
//! ## EasyUI との違い
//!
//! - The illustration is drawn on a canvas. Its gradients with more than two stops are drawn as thin slices of the
//!   shape, each in the color the gradient has there.
//! - The glass has no `backdrop-filter`: it takes the opaque gradient EasyUI gives browsers without one. Its
//!   lighter blur on hover goes too.
//! - The drop shadows of the "404" and the X are their shapes, grown a little four times over and drawn faint.
//!   The ambient lights' blurred radial gradients and the glow under the glass are blurred box shadows.
//! - The strokes' round joins are bevels with a disc over each corner.
//! - The heading's gradient is drawn as horizontal strips of the text, each in the gradient's color there.
//! - The letter-spacing of the label above the heading and the heading's `tracking-[-0.03em]` are drawn by
//!   `text::TrackedText` and its shaped line, which paint each glyph after the spacing of the characters before it;
//!   the heading breaks its lines at the words itself.
//! - Without a browser, the path is not read from the location, the "Go back" button shows only when `on_back`,
//!   `on_secondary_action` or `secondary_action_label` is given, and links run `on_navigate` (opening `http(s)` links
//!   when it is not given) in place of `LinkComponent`. `include_document_metadata` sets the window's title.
//! - `headingLevel`, `LinkComponent` and `className` are not taken, nor `prefers-reduced-motion`.
//! - The X's layer covers the whole illustration in EasyUI, so the glass's `whileHover` lift never happens there; it
//!   is left out here.

use std::rc::Rc;
use web_time::Instant;

use gpui::{
    AnyElement, App, Background, Bounds, ClickEvent, ContentMask, DispatchPhase, ElementId, FontWeight, Hitbox,
    HitboxBehavior, Hsla, IntoElement, MouseExitEvent, MouseMoveEvent, ParentElement, PathBuilder, PathStyle, Pixels,
    Point, RenderOnce, Rgba, SharedString, StrokeOptions, Styled, TextRun, Window, canvas, div, font,
    linear_color_stop, linear_gradient, point, prelude::*, px, relative, rgb, rgba, size,
};

use crate::canvas_2d::{self, Mix, Stop, gradient_at, rgba_stop};
use crate::focus::{is_focus_visible, keyed_focus, outline_with_border};
use crate::icon::{Icon, IconName};
use crate::layout::Measured;
use crate::motion::{self, Easing, Spring, Transition, Tween};
use crate::showcase::{child_id, scale_box};
use crate::tailwind::TailwindShadow;
use crate::tailwind::{
    BREAKPOINT_SM, NEUTRAL_100, NEUTRAL_300, NEUTRAL_400, NEUTRAL_500, NEUTRAL_600, NEUTRAL_700, NEUTRAL_950, WHITE,
};
use crate::text::{TrackedLine, TrackedText};
use crate::theme::{ActiveTheme, gaussian_shadow};
use crate::truncate::TruncatedText;
use {crate::pointer::Pointer, crate::svg_path};

/// The illustration's stage, which is scaled to the illustration's width.
const W: f32 = 460.;
const H: f32 = 360.;
/// Where the artwork's center is on the stage, and how far the artwork is turned.
const CX: f32 = 230.;
const CY: f32 = 185.;
const TILT: f32 = 8.;

const ORANGE: u32 = 0xfe5510;
const MARK_WHITE: u32 = 0xfafbff;

/// The glass folder's box, in the artwork's coordinates.
const GLASS_X: f32 = -151.;
const GLASS_Y: f32 = -31.;
const GLASS_W: f32 = 288.;
const GLASS_H: f32 = 142.;

const EASE_OUT: Easing = Easing::CubicBezier(0.23, 1., 0.32, 1.);

type Vec2 = (f32, f32);

fn rotate((x, y): Vec2, degrees: f32) -> Vec2 {
    let (sin, cos) = degrees.to_radians().sin_cos();
    (x * cos - y * sin, x * sin + y * cos)
}

fn add((ax, ay): Vec2, (bx, by): Vec2) -> Vec2 {
    (ax + bx, ay + by)
}

/// The outline of the "4", and its triangular counter.
const FOUR: [Vec2; 11] = [
    (76., 0.),
    (110., 0.),
    (110., 102.),
    (124., 102.),
    (124., 134.),
    (110., 134.),
    (110., 154.),
    (76., 154.),
    (76., 134.),
    (0., 134.),
    (0., 102.),
];
const FOUR_COUNTER: [Vec2; 3] = [(76., 46.), (76., 102.), (36., 102.)];

/// EasyUI's folder outline, the tab on its top left, in the glass's coordinates.
fn folder_outline() -> Vec<Vec2> {
    let mut points = vec![(12., 0.), (64., 0.)];
    points.extend(svg_path::quadratic((64., 0.), (72., 0.), (78., 6.), 8));
    points.push((90., 20.));
    points.extend(svg_path::quadratic((90., 20.), (94., 26.), (102., 26.), 8));
    points.push((276., 26.));
    points.extend(svg_path::quadratic((276., 26.), (288., 26.), (288., 38.), 8));
    points.push((288., 130.));
    points.extend(svg_path::quadratic((288., 130.), (288., 142.), (276., 142.), 8));
    points.push((12., 142.));
    points.extend(svg_path::quadratic((12., 142.), (0., 142.), (0., 130.), 8));
    points.push((0., 12.));
    points.extend(svg_path::quadratic((0., 12.), (0., 0.), (12., 0.), 8));
    points.pop();
    points
}

/// A bar `length` long and `thickness` thick with round ends, centered on the origin along x.
fn capsule(length: f32, thickness: f32) -> Vec<Vec2> {
    let radius = thickness / 2.;
    let half = length / 2. - radius;
    let end = |center: f32, start: f32| {
        (0..=12).map(move |step| {
            let angle = (start + step as f32 * 15.).to_radians();
            (center + radius * angle.cos(), radius * angle.sin())
        })
    };
    end(half, -90.).chain(end(-half, 90.)).collect()
}

/// The part of `polygon` between `lo` and `hi` along y (or x when `along_x`), by Sutherland–Hodgman clipping.
pub fn clip_band(polygon: &[Vec2], along_x: bool, lo: f32, hi: f32) -> Vec<Vec2> {
    let coordinate = |point: Vec2| if along_x { point.0 } else { point.1 };
    let clip = |points: Vec<Vec2>, keep: &dyn Fn(f32) -> bool, edge: f32| {
        let mut out = Vec::with_capacity(points.len() + 2);
        for index in 0..points.len() {
            let current = points[index];
            let previous = points[(index + points.len() - 1) % points.len()];
            let (inside, was_inside) = (keep(coordinate(current)), keep(coordinate(previous)));
            if inside != was_inside {
                let t = (edge - coordinate(previous)) / (coordinate(current) - coordinate(previous));
                out.push((
                    previous.0 + (current.0 - previous.0) * t,
                    previous.1 + (current.1 - previous.1) * t,
                ));
            }
            if inside {
                out.push(current);
            }
        }
        out
    };
    let above = clip(polygon.to_vec(), &|value| value >= lo, lo);
    if above.is_empty() {
        return above;
    }
    clip(above, &|value| value <= hi, hi)
}

/// EasyUI's glass gradient for browsers without `backdrop-filter`.
const GLASS_STOPS: [Stop; 3] = [
    rgba_stop(0., 236, 238, 252, 0.92),
    rgba_stop(0.52, 150, 150, 225, 0.85),
    rgba_stop(1., 62, 72, 214, 0.9),
];
const RIM_STOPS: [Stop; 3] = [
    rgba_stop(0., 255, 255, 255, 0.85),
    rgba_stop(0.45, 255, 255, 255, 0.18),
    rgba_stop(1., 255, 255, 255, 0.1),
];
const PANEL_STOPS: [Stop; 3] = [
    rgba_stop(0., 0xfe, 0x55, 0x10, 1.),
    rgba_stop(0.72, 0xfe, 0x55, 0x10, 1.),
    rgba_stop(1., 0xcf, 0x4a, 0x12, 1.),
];

/// How far up the illustration floats at `seconds`: `y: [0, -5, 0]` over 6s, eased in and out on each half.
pub fn float_offset(seconds: f32) -> f32 {
    let t = (seconds / 6.).fract();
    let ease = |t: f32| Easing::EASE_IN_OUT.apply(t);
    if t < 0.5 {
        -5. * ease(t * 2.)
    } else {
        -5. * (1. - ease(t * 2. - 1.))
    }
}

/// Where everything of the illustration is in a frame.
#[derive(Clone, Copy)]
struct Pose {
    panel: f32,
    ink: f32,
    glass_y: f32,
    glass_opacity: f32,
    mark_scale: f32,
    mark_rotation: f32,
    pointer: Vec2,
    float: f32,
}

impl Pose {
    fn layer(&self, (x, y): Vec2) -> Vec2 {
        (self.pointer.0 * x, self.pointer.1 * y + self.float)
    }

    /// The artwork's `point` (its origin at the artwork's center, before the tilt) on the stage, in the layer that
    /// moves by `parallax` with the pointer.
    fn artwork(&self, point: Vec2, parallax: Vec2) -> Vec2 {
        add(add(rotate(point, TILT), (CX, CY)), self.layer(parallax))
    }

    fn panel(&self, point: Vec2) -> Vec2 {
        add(self.artwork(point, (-5., -3.)), (0., 14. * (1. - self.panel)))
    }

    fn ink(&self, point: Vec2) -> Vec2 {
        let scale = 0.96 + 0.04 * self.ink;
        let (x, y) = add(rotate(point, TILT), (CX, CY));
        let center = (W / 2., H / 2.);
        let scaled = (center.0 + (x - center.0) * scale, center.1 + (y - center.1) * scale);
        add(add(scaled, (0., 22. * (1. - self.ink))), self.layer((4., 2.5)))
    }

    fn glass(&self, (x, y): Vec2) -> Vec2 {
        self.artwork((GLASS_X + x, GLASS_Y + y + self.glass_y), (11., 7.))
    }

    /// The X's `point`, from the center of its 56px box.
    fn mark(&self, point: Vec2) -> Vec2 {
        let turned = rotate(point, self.mark_rotation);
        let scaled = (turned.0 * self.mark_scale, turned.1 * self.mark_scale);
        self.artwork(add(scaled, (-5., 107.)), (16., 10.))
    }

    /// Whether the stage's `point` is over the X's box.
    fn over_mark(&self, point: Vec2) -> bool {
        if self.mark_scale <= 0.01 {
            return false;
        }
        let center = self.mark((0., 0.));
        let local = rotate((point.0 - center.0, point.1 - center.1), -(TILT + self.mark_rotation));
        local.0.abs() <= 28. * self.mark_scale && local.1.abs() <= 28. * self.mark_scale
    }
}

struct Stage {
    origin: Point<Pixels>,
    scale: f32,
}

impl Stage {
    fn at(&self, (x, y): Vec2) -> Point<Pixels> {
        point(self.origin.x + px(x * self.scale), self.origin.y + px(y * self.scale))
    }

    fn points(&self, points: impl IntoIterator<Item = Vec2>, place: impl Fn(Vec2) -> Vec2) -> Vec<Point<Pixels>> {
        points.into_iter().map(|point| self.at(place(point))).collect()
    }
}

fn fill(window: &mut Window, polygons: &[Vec<Point<Pixels>>], color: impl Into<Background>) {
    let mut path = PathBuilder::fill();
    for polygon in polygons {
        if polygon.len() >= 3 {
            path.add_polygon(polygon, true);
        }
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// Strokes `polygons` with beveled joins; a disc over each corner makes them round, as SVG's `round` joins.
fn stroke(
    window: &mut Window,
    polygons: &[Vec<Point<Pixels>>],
    closed: bool,
    width: Pixels,
    color: impl Into<Background>,
) {
    let options = StrokeOptions {
        line_width: f32::from(width),
        miter_limit: 1.,
        ..Default::default()
    };
    let mut path = PathBuilder::stroke(width).with_style(PathStyle::Stroke(options));
    for polygon in polygons {
        path.add_polygon(polygon, closed);
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn faded(color: Rgba, opacity: f32) -> Hsla {
    Hsla::from(Rgba {
        a: color.a * opacity.clamp(0., 1.),
        ..color
    })
}

fn paint_illustration(window: &mut Window, stage: &Stage, pose: &Pose) {
    let scale = stage.scale;

    // 1 · The orange panel, its gradient sliced along its width.
    let panel = canvas_2d::rounded_rect(-140., -63., 285., 168., [9.; 4]);
    let opacity = pose.panel;
    let solid_end = -140. + 285. * 0.72;
    fill(
        window,
        &[stage.points(clip_band(&panel, true, -141., solid_end), |p| pose.panel(p))],
        faded(rgb(ORANGE), opacity),
    );
    let mut x = solid_end;
    while x < 145. {
        let next = (x + 2.).min(145.);
        let color = gradient_at(&PANEL_STOPS, ((x + next) / 2. + 140.) / 285., Mix::Premultiplied);
        fill(
            window,
            &[stage.points(clip_band(&panel, true, x, next.max(x)), |p| pose.panel(p))],
            faded(color, opacity),
        );
        x = next;
    }

    // 2 · The white "404", over its shadow.
    let glyphs: Vec<(Vec<Vec2>, Vec<Vec2>, bool)> = vec![
        (
            FOUR.iter().map(|&p| add(p, (-177., -117.))).collect(),
            FOUR_COUNTER.iter().map(|&p| add(p, (-177., -117.))).collect(),
            true,
        ),
        (
            canvas_2d::ellipse((-6., -40.), 63., 77., 0., 72),
            canvas_2d::ellipse((-6., -40.), 37., 49., 0., 72),
            false,
        ),
        (
            FOUR.iter().map(|&p| add(p, (45., -117.))).collect(),
            FOUR_COUNTER.iter().map(|&p| add(p, (45., -117.))).collect(),
            true,
        ),
    ];
    let ink_opacity = pose.ink.clamp(0., 1.);
    for grow in [0., 3., 6., 9.] {
        let shadow = faded(rgba(0x6e140059), 0.29 * ink_opacity);
        for (outline, counter, _) in &glyphs {
            let place = |p: Vec2| add(pose.ink(p), (0., 6.));
            let polygons = [
                stage.points(outline.clone(), place),
                stage.points(counter.clone(), place),
            ];
            fill(window, &polygons, shadow);
            stroke(window, &polygons, true, px((6. + 2. * grow) * scale), shadow);
        }
    }
    let ink_top: Hsla = faded(rgb(0xffffff), ink_opacity);
    let ink_bottom: Hsla = faded(rgb(0xeef0ff), ink_opacity);
    let ink = linear_gradient(
        180. + TILT,
        linear_color_stop(ink_top, 0.),
        linear_color_stop(ink_bottom, 1.),
    );
    for (outline, counter, cornered) in &glyphs {
        let polygons = [
            stage.points(outline.clone(), |p| pose.ink(p)),
            stage.points(counter.clone(), |p| pose.ink(p)),
        ];
        fill(window, &polygons, ink);
        stroke(window, &polygons, true, px(6. * scale), ink);
        if *cornered {
            let top = outline.iter().map(|p| p.1).fold(f32::MAX, f32::min);
            for corner in outline.iter().chain(counter.iter()) {
                let color = motion::mix_css(ink_top, ink_bottom, (corner.1 - top) / 154.);
                canvas_2d::circle(window, stage.at(pose.ink(*corner)), f32::from(px(3. * scale)), color);
            }
        }
    }

    // 3 · The glass folder: the glow under it, its gradient sliced along its height, and its rim.
    // `left: 14, right: 14, bottom: -10, height: 40` in the glass's box.
    let glow_center = stage.at(pose.glass((GLASS_W / 2., GLASS_H + 10. - 20.)));
    let glow_size = size(px((GLASS_W - 28.) * scale), px(40. * scale));
    window.paint_drop_shadows(
        Bounds::new(
            glow_center - point(glow_size.width / 2., glow_size.height / 2.),
            glow_size,
        ),
        px(24. * scale).into(),
        // `filter: blur(22px)`.
        &[gaussian_shadow(0., 0., 22. * scale, 0., rgba(0x3544bb8c).into())],
    );
    let folder = folder_outline();
    let mut y = 0.;
    while y < GLASS_H {
        let next = (y + 2.).min(GLASS_H);
        let color = gradient_at(&GLASS_STOPS, (y + next) / 2. / GLASS_H, Mix::Premultiplied);
        fill(
            window,
            &[stage.points(clip_band(&folder, false, y, next), |p| pose.glass(p))],
            faded(color, pose.glass_opacity),
        );
        y = next;
    }
    paint_rim(window, stage, pose, &folder);

    // 4 · The X, over its shadow, which turns with it.
    let bar = capsule(46., 11.);
    for grow in [0., 1.5, 3., 4.5] {
        let grown = capsule(46. + 2. * grow, 11. + 2. * grow);
        let shadow = faded(rgba(0x14185a66), 0.3);
        let polygons: Vec<_> = [45., -45.]
            .iter()
            .map(|turn| stage.points(grown.clone(), |p| pose.mark(add(rotate(p, *turn), (0., 4.)))))
            .collect();
        for polygon in polygons {
            fill(window, &[polygon], shadow);
        }
    }
    for turn in [45., -45.] {
        fill(
            window,
            &[stage.points(bar.clone(), |p| pose.mark(rotate(p, turn)))],
            rgb(MARK_WHITE),
        );
    }
}

/// The glass's 1.2px rim, in pieces each stroked in the rim gradient's color at its height.
fn paint_rim(window: &mut Window, stage: &Stage, pose: &Pose, folder: &[Vec2]) {
    const BANDS: f32 = 14.;
    let band_of = |y: f32| ((y / GLASS_H) * BANDS).floor().clamp(0., BANDS - 1.);
    let mut pieces: Vec<(f32, Vec<Vec2>)> = Vec::new();
    for index in 0..folder.len() {
        let (from, to) = (folder[index], folder[(index + 1) % folder.len()]);
        let steps = ((to.0 - from.0).hypot(to.1 - from.1) / 3.).ceil().max(1.) as usize;
        for step in 0..steps {
            let a = step as f32 / steps as f32;
            let b = (step + 1) as f32 / steps as f32;
            let start = (from.0 + (to.0 - from.0) * a, from.1 + (to.1 - from.1) * a);
            let end = (from.0 + (to.0 - from.0) * b, from.1 + (to.1 - from.1) * b);
            let band = band_of((start.1 + end.1) / 2.);
            match pieces.last_mut() {
                Some((last, points)) if *last == band => points.push(end),
                _ => pieces.push((band, vec![start, end])),
            }
        }
    }
    for (band, points) in pieces {
        let color = gradient_at(&RIM_STOPS, (band + 0.5) / BANDS, Mix::Premultiplied);
        stroke(
            window,
            &[stage.points(points, |p| pose.glass(p))],
            false,
            px(1.2 * stage.scale),
            Hsla::from(color),
        );
    }
}

struct IllustrationState {
    width: Pixels,
    pointer: Vec2,
    over_mark: bool,
    started: Instant,
}

/// EasyUI's `Illustration`: a frosted-glass folder over a large white "404" on an orange panel, with an X. Its
/// layers move apart as the pointer moves over the window, and the X turns when hovered.
#[derive(IntoElement)]
pub struct NotFoundIllustration {
    id: ElementId,
    parallax: bool,
}

impl NotFoundIllustration {
    /// The illustration, its layers following the pointer.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            parallax: true,
        }
    }

    /// Moves the layers by different amounts as the pointer moves over the window.
    pub fn parallax(mut self, parallax: bool) -> Self {
        self.parallax = parallax;
        self
    }
}

impl RenderOnce for NotFoundIllustration {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let state = window.use_keyed_state(id.clone(), cx, |_, _| IllustrationState {
            width: px(0.),
            pointer: (0., 0.),
            over_mark: false,
            started: Instant::now(),
        });
        let (width, target, over_mark, started) = {
            let state = state.read(cx);
            (state.width, state.pointer, state.over_mark, state.started)
        };
        let follow = Spring::new(90., 18., 0.6);
        let pointer = (
            motion::animate(window, cx, child_id(&id, "x"), target.0, follow),
            motion::animate(window, cx, child_id(&id, "y"), target.1, follow),
        );
        let rise = Spring::from_duration(0.9, 0.18);
        let pop = Transition::from(Spring::from_duration(0.7, 0.35)).delay(0.5);
        let pose = Pose {
            panel: motion::animate_from(window, cx, child_id(&id, "panel"), 0., 1., rise),
            ink: motion::animate_from(
                window,
                cx,
                child_id(&id, "ink"),
                0.,
                1.,
                Transition::from(rise).delay(0.08),
            ),
            glass_y: motion::animate_from(
                window,
                cx,
                child_id(&id, "glass"),
                30.,
                0.,
                Transition::from(rise).delay(0.2),
            ),
            glass_opacity: motion::animate_from(
                window,
                cx,
                child_id(&id, "glass-opacity"),
                0.,
                1.,
                Transition::from(Tween::new(0.5, EASE_OUT)).delay(0.25),
            ),
            mark_scale: motion::animate_from(window, cx, child_id(&id, "mark-scale"), 0., 1., pop),
            // framer-motion uses the `transition` with its delay for `whileHover` too.
            mark_rotation: motion::animate_from(
                window,
                cx,
                child_id(&id, "mark-rotation"),
                -70.,
                if over_mark { 90. } else { 0. },
                pop,
            ),
            pointer,
            float: float_offset(started.elapsed().as_secs_f32()),
        };
        let parallax = self.parallax;
        let measure = state.clone();
        let painted = canvas(
            move |bounds, window, cx| {
                measure.update(cx, |state, _| {
                    if state.width != bounds.size.width {
                        state.width = bounds.size.width;
                        window.refresh();
                    }
                });
                window.insert_hitbox(bounds, HitboxBehavior::Normal)
            },
            move |bounds, hitbox: Hitbox, window, cx| {
                let stage = Stage {
                    origin: bounds.origin,
                    scale: bounds.size.width / px(W),
                };
                if stage.scale > 0. {
                    paint_illustration(window, &stage, &pose);
                }
                let mouse = window.mouse_position();
                let over = hitbox.is_hovered(window)
                    && pose.over_mark((
                        (mouse.x - bounds.origin.x) / px(stage.scale.max(0.001)),
                        (mouse.y - bounds.origin.y) / px(stage.scale.max(0.001)),
                    ));
                state.update(cx, |state, cx| {
                    if state.over_mark != over {
                        state.over_mark = over;
                        cx.notify();
                    }
                });
                if parallax {
                    let moved = state.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble {
                            return;
                        }
                        let viewport = window.viewport_size();
                        let target = (
                            (event.position.x / viewport.width - 0.5) * 2.,
                            (event.position.y / viewport.height - 0.5) * 2.,
                        );
                        moved.update(cx, |state, cx| {
                            if state.pointer != target {
                                state.pointer = target;
                                cx.notify();
                            }
                        });
                    });
                    let left = state.clone();
                    window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                        if phase == DispatchPhase::Bubble {
                            left.update(cx, |state, cx| {
                                state.pointer = (0., 0.);
                                cx.notify();
                            });
                        }
                    });
                }
                // The illustration floats up and down for as long as it is shown.
                window.request_animation_frame();
            },
        )
        // taffy lays a `size_full` child of a `max_w` box out at the box's width before `max_w`; an absolute one
        // takes the box's own.
        .absolute()
        .inset_0();
        div()
            .relative()
            .mx_auto()
            .w_full()
            .max_w(px(W))
            .h(width * (H / W))
            .when(width == px(0.), |stage| stage.opacity(0.))
            .child(painted)
    }
}

/// A link of [`NotFound`]'s "Maybe you were looking for".
#[derive(Clone, Debug)]
pub struct NotFoundSuggestion {
    /// The link's text.
    pub label: SharedString,
    /// Where it goes.
    pub href: SharedString,
    /// A line under the label.
    pub description: Option<SharedString>,
}

impl NotFoundSuggestion {
    /// A link to `href`.
    pub fn new(label: impl Into<SharedString>, href: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            href: href.into(),
            description: None,
        }
    }

    /// A line under the label.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }
}

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
type OnNavigate = Rc<dyn Fn(&SharedString, &mut Window, &mut App) + 'static>;

/// A 404 page: [`NotFoundIllustration`], the error, a heading and description, the missing path, a link home and a
/// "Go back" button (or its children in their place), up to three suggested links, and a footer. Its parts rise into
/// place one after another.
///
/// ```no_run
/// use egpui::NotFound;
/// # fn view() -> impl gpui::IntoElement {
/// NotFound::new("not-found").path("/docs/old-page")
/// # }
/// ```
#[derive(IntoElement)]
pub struct NotFound {
    id: ElementId,
    error_code: SharedString,
    badge_label: Option<SharedString>,
    title: SharedString,
    description: Option<AnyElement>,
    action_label: Option<SharedString>,
    on_action: Option<OnClick>,
    home_href: SharedString,
    home_label: Option<SharedString>,
    show_back: bool,
    back_label: Option<SharedString>,
    secondary_action_label: Option<SharedString>,
    on_back: Option<OnClick>,
    on_secondary_action: Option<OnClick>,
    children: Vec<AnyElement>,
    path: Option<SharedString>,
    suggestions: Vec<NotFoundSuggestion>,
    on_navigate: Option<OnNavigate>,
    document_title: Option<SharedString>,
    include_document_metadata: bool,
    parallax: bool,
    footer: Option<AnyElement>,
}

impl NotFound {
    /// EasyUI's 404 page with its default text.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            error_code: "404".into(),
            badge_label: None,
            title: "This page took a wrong turn.".into(),
            description: None,
            action_label: None,
            on_action: None,
            home_href: "/".into(),
            home_label: None,
            show_back: true,
            back_label: None,
            secondary_action_label: None,
            on_back: None,
            on_secondary_action: None,
            children: Vec::new(),
            path: None,
            suggestions: Vec::new(),
            on_navigate: None,
            document_title: None,
            include_document_metadata: true,
            parallax: true,
            footer: None,
        }
    }

    /// The error's code, shown as `Error <code>` above the heading.
    pub fn error_code(mut self, error_code: impl Into<SharedString>) -> Self {
        self.error_code = error_code.into();
        self
    }

    /// The text above the heading, in place of `Error <code>`.
    pub fn badge_label(mut self, badge_label: impl Into<SharedString>) -> Self {
        self.badge_label = Some(badge_label.into());
        self
    }

    /// The heading.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = title.into();
        self
    }

    /// The text under the heading.
    pub fn description(mut self, description: impl IntoElement) -> Self {
        self.description = Some(description.into_any_element());
        self
    }

    /// The home button's text (before `home_label`).
    pub fn action_label(mut self, action_label: impl Into<SharedString>) -> Self {
        self.action_label = Some(action_label.into());
        self
    }

    /// Runs `handler` when the home button is clicked, in place of following `home_href`.
    pub fn on_action(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_action = Some(Rc::new(handler));
        self
    }

    /// Where the home button goes.
    pub fn home_href(mut self, home_href: impl Into<SharedString>) -> Self {
        self.home_href = home_href.into();
        self
    }

    /// The home button's text, or `Go back home`.
    pub fn home_label(mut self, home_label: impl Into<SharedString>) -> Self {
        self.home_label = Some(home_label.into());
        self
    }

    /// Lets the "Go back" button show.
    pub fn show_back(mut self, show_back: bool) -> Self {
        self.show_back = show_back;
        self
    }

    /// The "Go back" button's text (after `secondary_action_label`).
    pub fn back_label(mut self, back_label: impl Into<SharedString>) -> Self {
        self.back_label = Some(back_label.into());
        self
    }

    /// The "Go back" button's text, which also shows the button.
    pub fn secondary_action_label(mut self, label: impl Into<SharedString>) -> Self {
        self.secondary_action_label = Some(label.into());
        self
    }

    /// Runs `handler` when "Go back" is clicked, unless `on_secondary_action` is given.
    pub fn on_back(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_back = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` when "Go back" is clicked.
    pub fn on_secondary_action(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_secondary_action = Some(Rc::new(handler));
        self
    }

    /// The missing path, shown in a chip under the description.
    pub fn path(mut self, path: impl Into<SharedString>) -> Self {
        self.path = Some(path.into());
        self
    }

    /// Up to three links to suggest.
    pub fn suggestions(mut self, suggestions: impl IntoIterator<Item = NotFoundSuggestion>) -> Self {
        self.suggestions = suggestions.into_iter().collect();
        self
    }

    /// Runs `handler` with the `href` of the home button or a suggestion when it is clicked.
    pub fn on_navigate(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_navigate = Some(Rc::new(handler));
        self
    }

    /// The window's title, or `<code> · <title>`.
    pub fn document_title(mut self, document_title: impl Into<SharedString>) -> Self {
        self.document_title = Some(document_title.into());
        self
    }

    /// Sets the window's title, as a standalone 404 page sets the document's.
    pub fn include_document_metadata(mut self, include: bool) -> Self {
        self.include_document_metadata = include;
        self
    }

    /// Moves the illustration's layers with the pointer.
    pub fn parallax(mut self, parallax: bool) -> Self {
        self.parallax = parallax;
        self
    }

    /// A line at the bottom.
    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_any_element());
        self
    }
}

impl ParentElement for NotFound {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

struct PageState {
    window_title: Option<SharedString>,
    /// The heading's: `tabIndex={-1}`, out of the tab order, focused when the page is first drawn.
    heading: gpui::FocusHandle,
}

/// The page's `focus` classes on a box with corners of `radius`: `ring-offset-2 ring-offset-[#15161b]`, then the
/// page's `:focus-visible` outline over the `ring-2 ring-white/60`, which it covers (`outline-none` does not take the
/// outline away, as the page's rule comes later).
fn focus_marks(radius: Pixels, border: f32, color: Hsla) -> [gpui::Div; 2] {
    [
        outline_with_border(radius, border, 2., 0., rgb(0x15161b).into()),
        outline_with_border(radius, border, 2., 2., color),
    ]
}

/// Something rising 12px into place as `progress` goes from 0 to 1.
fn risen(progress: f32) -> gpui::Div {
    div()
        .relative()
        .top(px(12. * (1. - progress)))
        .opacity(progress.clamp(0., 1.))
}

fn rise(window: &mut Window, cx: &mut App, id: &ElementId, name: &'static str, delay: f32) -> f32 {
    motion::animate_from(
        window,
        cx,
        child_id(id, name),
        0.,
        1.,
        Transition::from(Tween::new(0.6, EASE_OUT)).delay(delay),
    )
}

fn navigate(on_navigate: &Option<OnNavigate>, href: &SharedString, window: &mut Window, cx: &mut App) {
    match on_navigate {
        Some(on_navigate) => on_navigate(href, window, cx),
        None if href.starts_with("http://") || href.starts_with("https://") => cx.open_url(href),
        None => {}
    }
}

/// `text` in a vertical gradient from `from` to `to`, drawn as strips each in the gradient's color there, with
/// `tracking` (a fraction of `font_size`) after each character as CSS's letter-spacing, in centered lines no wider
/// than its box. The box's width is kept under `key`, to break the lines at it.
#[allow(clippy::too_many_arguments)]
fn gradient_text(
    window: &mut Window,
    cx: &mut App,
    key: ElementId,
    text: SharedString,
    font_size: Pixels,
    weight: FontWeight,
    family: SharedString,
    from: Hsla,
    to: Hsla,
    tracking: f32,
) -> gpui::Div {
    let line_height = font_size * 1.1;
    let width = window.use_keyed_state(key, cx, |_, _| px(0.));
    let available = *width.read(cx);
    let font = gpui::Font { weight, ..font(family) };
    let run = TextRun {
        len: text.len(),
        font,
        color: gpui::white(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = TrackedLine::shape(window, text.clone(), font_size, run, font_size * tracking);
    let chars: Vec<char> = text.chars().collect();
    // Where each character starts, with the spacing of those before it, and where the text ends.
    let starts = shaped.starts.clone();
    let (ascent, descent) = (shaped.ascent, shaped.descent);
    // Lines of whole words, as `[first, end)` character ranges, the spaces between lines left out.
    let mut lines: Vec<(usize, usize)> = Vec::new();
    let mut line_start = 0;
    let mut line_end = 0;
    let mut index = 0;
    while index < chars.len() {
        let word_end = (index..chars.len()).find(|&i| chars[i] == ' ').unwrap_or(chars.len());
        if line_end > line_start && available > px(0.) && starts[word_end] - starts[line_start] > available {
            lines.push((line_start, line_end));
            line_start = index;
        }
        line_end = word_end;
        index = word_end + 1;
    }
    lines.push((line_start, line_end.max(line_start)));
    let line_count = lines.len();
    div().relative().w_full().h(line_height * line_count as f32).child(
        canvas(
            move |bounds, window, cx| {
                width.update(cx, |width, _| {
                    if *width != bounds.size.width {
                        *width = bounds.size.width;
                        window.refresh();
                    }
                })
            },
            move |bounds, _, window, _| {
                const STRIPS: usize = 16;
                let padding_top = (line_height - ascent - descent) / 2.;
                let edge = |index: usize| bounds.origin.y + bounds.size.height * (index as f32 / STRIPS as f32);
                for strip_index in 0..STRIPS {
                    let color = motion::mix_css(from, to, (strip_index as f32 + 0.5) / STRIPS as f32);
                    let strip = Bounds::new(
                        point(bounds.origin.x, edge(strip_index)),
                        size(bounds.size.width, edge(strip_index + 1) - edge(strip_index)),
                    );
                    window.with_content_mask(Some(ContentMask { bounds: strip }), |window| {
                        for (row, (first, end)) in lines.iter().enumerate() {
                            // The trailing spacing counts in the line's width, as Chrome's.
                            let line_width = starts[*end] - starts[*first];
                            let left = bounds.origin.x + (bounds.size.width - line_width) / 2.;
                            let baseline = bounds.origin.y + line_height * row as f32 + padding_top + ascent;
                            shaped.paint_glyphs(point(left - starts[*first], baseline), color, window, |glyph| {
                                (*first..*end).contains(&glyph.char_index)
                            });
                        }
                    });
                }
            },
        )
        .absolute()
        .inset_0(),
    )
}

/// EasyUI's house icon: `M3 11.5 12 4l9 7.5M5.5 10v9.5h13V10` on a 24px grid, drawn 16px with round ends.
fn house(color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let unit = bounds.size.width / 24.;
            let at = |(x, y): Vec2| point(bounds.origin.x + unit * x, bounds.origin.y + unit * y);
            let lines: [&[Vec2]; 2] = [
                &[(3., 11.5), (12., 4.), (21., 11.5)],
                &[(5.5, 10.), (5.5, 19.5), (18.5, 19.5), (18.5, 10.)],
            ];
            let polylines: Vec<Vec<Point<Pixels>>> =
                lines.iter().map(|line| line.iter().map(|&p| at(p)).collect()).collect();
            stroke(window, &polylines, false, unit * 2., color);
            for corner in polylines.iter().flatten() {
                canvas_2d::circle(window, *corner, f32::from(unit), color);
            }
        },
    )
    .flex_none()
    .size_4()
}

/// A circle of Tailwind's ambient light: `radial-gradient(closest-side, color, transparent)` over `width` × `height`,
/// blurred by `blur`. A box shadow of a half-size ellipse, its blur grown to make the falloff, stands in for it.
fn ambient(top: f32, width: f32, height: f32, color: u32, blur: f32) -> impl IntoElement {
    let falloff = (width / 6.).hypot(blur);
    div()
        .absolute()
        .top(relative(top))
        .left(relative(0.5))
        .ml(px(-width / 2.))
        .w(px(width))
        .h(px(height))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .w(px(width / 2.))
                .h(px(height / 2.))
                .rounded_full()
                // The blurred ellipse is about 70% as strong at its middle as its color.
                .shadow(vec![gaussian_shadow(0., 0., falloff, 0., rgba(color).into())]),
        )
}

impl RenderOnce for NotFound {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let viewport = window.viewport_size();
        let sm = viewport.width >= BREAKPOINT_SM;
        let state = window.use_keyed_state(id.clone(), cx, |window, cx| {
            // `headingRef.current?.focus()` on mount, so that Tab goes on from the heading.
            let heading = cx.focus_handle();
            let focus = heading.clone();
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
            PageState {
                window_title: None,
                heading,
            }
        });
        let heading_focus = state.read(cx).heading.clone();
        if self.include_document_metadata {
            let title: SharedString = self
                .document_title
                .clone()
                .unwrap_or_else(|| format!("{} · {}", self.error_code, self.title).into());
            if state.read(cx).window_title.as_ref() != Some(&title) {
                window.set_window_title(&title);
                state.update(cx, |state, _| state.window_title = Some(title));
            }
        }

        let neutral = |value: u32| Hsla::from(rgb(value));
        let white = |alpha: f32| Hsla::from(rgb(WHITE)).opacity(alpha);
        let first = |values: [&Option<SharedString>; 2], fallback: &'static str| -> SharedString {
            values
                .into_iter()
                .flatten()
                .find(|value| !value.is_empty())
                .cloned()
                .unwrap_or(fallback.into())
        };
        let home_label = first([&self.action_label, &self.home_label], "Go back home");
        let back_label = first([&self.secondary_action_label, &self.back_label], "Go back");
        let back_visible = self.show_back
            && (self.on_back.is_some() || self.on_secondary_action.is_some() || self.secondary_action_label.is_some());

        let badge_text = self
            .badge_label
            .clone()
            .unwrap_or_else(|| format!("Error {}", self.error_code).into())
            .to_uppercase();
        let badge = risen(rise(window, cx, &id, "badge", 0.15))
            .mt_2()
            .flex()
            .justify_center()
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(neutral(NEUTRAL_500))
            .child(TrackedText::new(badge_text, 0.22));

        let heading = risen(rise(window, cx, &id, "title", 0.22))
            .id(child_id(&id, "heading"))
            .track_focus(&heading_focus)
            .mt_3()
            .w_full()
            .child(gradient_text(
                window,
                cx,
                child_id(&id, "heading-width"),
                self.title.clone(),
                px(if sm { 44. } else { 32. }),
                FontWeight::SEMIBOLD,
                theme.font_sans.clone(),
                rgb(WHITE).into(),
                neutral(NEUTRAL_400),
                // `tracking-[-0.03em]`
                -0.03,
            ));

        let description = risen(rise(window, cx, &id, "description", 0.3))
            .mt_4()
            .max_w(px(448.))
            .text_size(px(if sm { 16. } else { 15. }))
            .line_height(relative(1.625))
            .text_color(neutral(NEUTRAL_400))
            .child(
                self.description
                    .unwrap_or_else(|| "The requested page doesn't exist or may have moved.".into_any_element()),
            );

        let path = self.path.clone().filter(|path| !path.is_empty()).map(|path| {
            let shown: String = if path.chars().count() > 80 {
                path.chars().take(79).chain(['…']).collect()
            } else {
                path.to_string()
            };
            risen(rise(window, cx, &id, "path", 0.36))
                .mt_5()
                .max_w_full()
                .flex()
                .items_center()
                .gap_2()
                .rounded_full()
                .bg(white(0.04))
                .border_1()
                .border_color(white(0.1))
                .px(px(13.))
                .py(px(5.))
                .child(div().flex_none().size_1p5().rounded_full().bg(rgb(ORANGE)))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(theme.font_mono.clone())
                        .text_size(px(12.))
                        .text_color(neutral(NEUTRAL_400))
                        .child(TruncatedText::new(shown)),
                )
        });

        let actions_progress = rise(window, cx, &id, "actions", 0.42);
        let actions = if !self.children.is_empty() {
            risen(actions_progress)
                .mt_8()
                .flex()
                .items_center()
                .justify_center()
                .gap_3()
                .map(|row| if sm { row.flex_row() } else { row.w_full().flex_col() })
                .children(self.children)
        } else {
            let home = Pointer::new(window, cx, child_id(&id, "home"));
            let home_size = Measured::new(window, cx, child_id(&id, "home-size"));
            let home_focus = keyed_focus(window, cx, child_id(&id, "home-focus"), true);
            let home_focus_shown = is_focus_visible(&home_focus, window, cx);
            let home_hover = motion::animate(
                window,
                cx,
                child_id(&id, "home-hover"),
                if home.hovered { 1. } else { 0. },
                Tween::TAILWIND,
            );
            let home_scale = home.scale(window, cx, child_id(&id, "home-scale"), 1., 0.97, Tween::TAILWIND);
            let on_action = self.on_action.clone();
            let on_navigate = self.on_navigate.clone();
            let home_href = self.home_href.clone();
            let home_button = scale_box(
                div()
                    .id(child_id(&id, "home-button"))
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .rounded_full()
                    .bg(motion::mix_css(rgb(WHITE), rgb(NEUTRAL_100), home_hover))
                    .text_size(px(14.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(neutral(NEUTRAL_950))
                    .tw_shadow_sm()
                    .cursor_pointer()
                    .track_focus(&home_focus)
                    .on_click(move |event, window, cx| match &on_action {
                        Some(on_action) => on_action(event, window, cx),
                        // Without `onAction` it is an `<a href>`: it follows Enter, and not Space.
                        None if crate::focus::clicked_by(event, gpui::KeyboardButton::Enter) => {
                            navigate(&on_navigate, &home_href, window, cx)
                        }
                        None => {}
                    })
                    .child(house(neutral(NEUTRAL_950)))
                    .child(home_label)
                    .when(home_focus_shown, |button| {
                        button.children(focus_marks(px(22. * home_scale), 0., theme.indicator_active))
                    }),
                home_scale,
                home_size.bounds_or_default(cx).size,
                size(px(24.), px(0.)),
            )
            .h(px(44. * home_scale));
            let back = back_visible.then(|| {
                let dark = theme.is_dark();
                let back = Pointer::new(window, cx, child_id(&id, "back"));
                let back_size = Measured::new(window, cx, child_id(&id, "back-size"));
                let back_focus = keyed_focus(window, cx, child_id(&id, "back-focus"), true);
                let back_focus_shown = is_focus_visible(&back_focus, window, cx);
                let hover = motion::animate(
                    window,
                    cx,
                    child_id(&id, "back-hover"),
                    if back.hovered { 1. } else { 0. },
                    Tween::TAILWIND,
                );
                let scale = back.scale(window, cx, child_id(&id, "back-scale"), 1., 0.97, Tween::TAILWIND);
                let ink = |alpha: f32| {
                    if dark {
                        white(alpha)
                    } else {
                        Hsla::from(rgb(0x000000)).opacity(alpha)
                    }
                };
                let (text, text_hover) = if dark {
                    (neutral(NEUTRAL_300), rgb(WHITE).into())
                } else {
                    (neutral(NEUTRAL_700), neutral(NEUTRAL_950))
                };
                let (on_secondary_action, on_back) = (self.on_secondary_action.clone(), self.on_back.clone());
                let button = scale_box(
                    div()
                        .id(child_id(&id, "back-button"))
                        .relative()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(motion::mix_css(ink(0.04), ink(if dark { 0.08 } else { 0.06 }), hover))
                        .border_1()
                        .border_color(ink(if dark { 0.12 } else { 0.1 }))
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(motion::mix_css(text, text_hover, hover))
                        .cursor_pointer()
                        .track_focus(&back_focus)
                        .on_click(move |event, window, cx| {
                            if let Some(handler) = on_secondary_action.as_ref().or(on_back.as_ref()) {
                                handler(event, window, cx);
                            }
                        })
                        .child(back_label.clone())
                        .when(back_focus_shown, |button| {
                            button.children(focus_marks(px(22. * scale), 1., theme.indicator_active))
                        }),
                    scale,
                    back_size.bounds_or_default(cx).size,
                    size(px(23.), px(0.)),
                )
                .h(px(44. * scale));
                back.track(button).child(back_size.probe())
            });
            risen(actions_progress)
                .mt_8()
                .flex()
                .gap_3()
                .map(|row| {
                    if sm {
                        row.flex_row().items_center()
                    } else {
                        row.w_full().flex_col()
                    }
                })
                .child(home.track(home_button).child(home_size.probe()))
                .children(back)
        };

        let suggestions = (!self.suggestions.is_empty()).then(|| {
            let cards: Vec<AnyElement> = self
                .suggestions
                .iter()
                .take(3)
                .enumerate()
                .map(|(index, suggestion)| {
                    let key = child_id(&id, format!("suggestion-{index}"));
                    let card = Pointer::new(window, cx, child_id(&key, "pointer"));
                    let card_size = Measured::new(window, cx, child_id(&key, "size"));
                    let focus = keyed_focus(window, cx, child_id(&key, "focus"), true);
                    let focus_shown = is_focus_visible(&focus, window, cx);
                    let hover = motion::animate(
                        window,
                        cx,
                        child_id(&key, "hover"),
                        if card.hovered { 1. } else { 0. },
                        Tween::tailwind(0.2),
                    );
                    let scale = card.scale(window, cx, child_id(&key, "scale"), 1., 0.985, Tween::tailwind(0.2));
                    let on_navigate = self.on_navigate.clone();
                    let href = suggestion.href.clone();
                    let element = scale_box(
                        div()
                            .id(key)
                            .relative()
                            .h_full()
                            .flex()
                            .flex_col()
                            .rounded(theme.rounded_2xl())
                            .bg(motion::mix_css(white(0.03), white(0.06), hover))
                            .border_1()
                            .border_color(motion::mix_css(white(0.07), white(0.14), hover))
                            .text_left()
                            .cursor_pointer()
                            .track_focus(&focus)
                            // An `<a href>`: it follows Enter, and not Space.
                            .on_click(move |event, window, cx| {
                                if crate::focus::clicked_by(event, gpui::KeyboardButton::Enter) {
                                    navigate(&on_navigate, &href, window, cx)
                                }
                            })
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(neutral(NEUTRAL_100))
                                    .child(suggestion.label.clone())
                                    .child(
                                        div().relative().left(px(2. * hover)).top(px(-2. * hover)).child(
                                            Icon::new(IconName::ArrowUpRight)
                                                .size(px(14.))
                                                .color(neutral(NEUTRAL_500)),
                                        ),
                                    ),
                            )
                            .children(suggestion.description.clone().map(|description| {
                                div()
                                    .mt_1()
                                    .text_size(px(12.5))
                                    .line_height(relative(1.375))
                                    .text_color(neutral(NEUTRAL_500))
                                    .child(description)
                            }))
                            .when(focus_shown, |card| {
                                card.children(focus_marks(theme.rounded_2xl() * scale, 1., theme.indicator_active))
                            }),
                        scale,
                        card_size.bounds_or_default(cx).size,
                        size(px(15.), px(15.)),
                    );
                    card.track(element).child(card_size.probe()).into_any_element()
                })
                .collect();
            risen(rise(window, cx, &id, "suggestions", 0.5))
                .mt_12()
                .w_full()
                .child(
                    div()
                        .mb_3()
                        .flex()
                        .justify_center()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(neutral(NEUTRAL_600))
                        .child(TrackedText::new("MAYBE YOU WERE LOOKING FOR", 0.18)),
                )
                .child(
                    div()
                        .grid()
                        .grid_cols(if sm { 3 } else { 1 })
                        .gap(px(10.))
                        .children(cards),
                )
        });

        let footer = self.footer.map(|footer| {
            risen(rise(window, cx, &id, "footer", 0.58))
                .mt_12()
                .text_size(px(12.5))
                .text_color(neutral(NEUTRAL_600))
                .child(footer)
        });

        div()
            .id(id.clone())
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .w_full()
            .min_h(viewport.height)
            .overflow_hidden()
            .px(px(if sm { 32. } else { 20. }))
            .py(px(56.))
            .text_center()
            .text_color(neutral(NEUTRAL_100))
            .font_family(theme.font_sans.clone())
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(ambient(0.18, 560., 420., 0xfe551038, 30.))
                    .child(ambient(0.42, 520., 360., 0x3b46cf38, 36.)),
            )
            // taffy lays the children of a `max_w` flex box out at its width before `max_w`, which wraps and
            // centers the text against the wider one: the `max_w` box is a block, and the flex box in it is as wide.
            .child(
                div().w_full().max_w(px(576.)).child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .child(NotFoundIllustration::new(child_id(&id, "illustration")).parallax(self.parallax))
                        .child(badge)
                        .child(heading)
                        .child(description)
                        .children(path)
                        .child(actions)
                        .children(suggestions)
                        .children(footer),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{clip_band, float_offset};

    fn area(polygon: &[(f32, f32)]) -> f32 {
        (0..polygon.len())
            .map(|i| {
                let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
                a.0 * b.1 - b.0 * a.1
            })
            .sum::<f32>()
            .abs()
            / 2.
    }

    #[test]
    fn bands_of_a_shape_add_up_to_it() {
        let notched = [
            (0., 0.),
            (10., 0.),
            (10., 10.),
            (6., 10.),
            (5., 4.),
            (4., 10.),
            (0., 10.),
        ];
        let whole = area(&notched);
        let total: f32 = (0..5)
            .map(|band| area(&clip_band(&notched, false, band as f32 * 2., band as f32 * 2. + 2.)))
            .sum();
        assert!((total - whole).abs() < 1e-3);
        assert!(clip_band(&notched, true, 20., 30.).is_empty());
    }

    #[test]
    fn floats_up_and_back_in_six_seconds() {
        assert_eq!(float_offset(0.), 0.);
        assert!((float_offset(3.) + 5.).abs() < 1e-4);
        assert!(float_offset(6.).abs() < 1e-3);
    }
}
