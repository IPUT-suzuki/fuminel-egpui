//! EasyUI's Wave Transition (<https://easyui.site/components/wave-transition>).
//!
//! ## EasyUI との違い
//!
//! - `clip-path: ellipse()` は無い。次の画面は、楕円の代わりに四角で切り抜く。四角の角は、はじめは色の波の輪の外側の
//!   縁に置き、終わりに近づくほど楕円の外接の四角に近づける
//! - 2 つの画面の `scale`（元の画面が縮み、次の画面が 1.06 倍から戻る動き）は無い
//! - 色の波の `filter: blur(7px)` は無い。`saturate(1.35)` は色に掛けた。`conic-gradient` と `mask-image` は、
//!   角度と半径で分けた小さな四角形を 1 つずつ塗って代えた
//! - 縁の光り（`inset` の `box-shadow`）は、内側へ少しずつ薄くなる角丸の枠を重ねて代えた
//! - `source`（React の ref）は [`WaveSource`] で受ける。波が出る要素の中に [`WaveSource::marker`] を置く
//! - 2 つの画面は CSS grid で重なる。ここでは、元の画面が大きさを決め、次の画面はその上に同じ大きさで重ねる
//! - `inert` は、フォーカスとポインターだけを写す。Tab は inert の画面の中で止まらず、inert になった画面の中にあった
//!   フォーカスは、ページの代わりに Wave Transition の箱に移る（GPUI は描かれた要素にしかキーを送らないので、箱が
//!   受けて窓へ送る）。次の画面が出ている間は、元の画面にポインターが届かない。戻る途中の次の画面は、inert でも
//!   ポインターを受け、その下の元の画面には届かない
//! - `aria-hidden` は読み上げ用で、GPUI には読み上げが無いので使わない
//! - `prefers-reduced-motion` で短くなる動きは無い

use std::cell::Cell;
use std::rc::Rc;
use web_time::Instant;

use gpui::{
    AnyElement, App, Bounds, ElementId, FocusHandle, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels,
    Refineable, RenderOnce, Rgba, StyleRefinement, Styled, Window, canvas, div, px,
};

use crate::focus;
use crate::layout;
use crate::motion::{Easing, lerp};
use crate::vector::{self, P, Paint};

/// Which way a [`WaveTransition`]'s wave front is stretched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum WaveType {
    /// Wide and flat, rising from the bottom center.
    #[default]
    Vertical,
    /// Tall and narrow, crossing from the left edge.
    Horizontal,
    /// Round, from the center.
    Center,
}

impl WaveType {
    /// The wave front's width over its height.
    fn aspect(self) -> f32 {
        match self {
            Self::Vertical => 2.4,
            Self::Horizontal => 1. / 2.4,
            Self::Center => 1.,
        }
    }
}

/// The colors of a [`WaveTransition`]'s wave and edge glow.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub enum WavePalette {
    /// Pink, cyan and violet.
    #[default]
    Colorful,
    /// Pink, violet and sky, with a full rainbow in the wave.
    Rainbow,
    /// Cyan, sky and indigo.
    Ocean,
    /// Rose, orange and amber.
    Sunset,
    /// Three greens.
    Green,
    /// White and two grays.
    Mono,
    /// Three colors of your own.
    Custom([Hsla; 3]),
}

impl WavePalette {
    fn colors(self) -> [Hsla; 3] {
        let hex = |colors: [u32; 3]| colors.map(|color| gpui::rgb(color).into());
        match self {
            Self::Colorful => hex([0xff63b5, 0x79e7ff, 0xa78bfa]),
            Self::Rainbow => hex([0xff5f9e, 0x8b7cff, 0x4dd7ff]),
            Self::Ocean => hex([0x22d3ee, 0x38bdf8, 0x818cf8]),
            Self::Sunset => hex([0xfb7185, 0xfb923c, 0xfbbf24]),
            Self::Green => hex([0x34d399, 0x86efac, 0xa7f3d0]),
            Self::Mono => hex([0xffffff, 0xd4d4d8, 0x71717a]),
            Self::Custom(colors) => colors,
        }
    }

    /// The wave's conic gradient, evenly spaced from 12 degrees past the top, clockwise.
    fn wave_colors(self) -> Vec<Hsla> {
        if self == Self::Rainbow {
            [0xff4d8d, 0xffad62, 0xf3e86b, 0x7de4a2, 0x53d7ff, 0x8c7cff, 0xff4d8d]
                .map(|color| gpui::rgb(color).into())
                .to_vec()
        } else {
            let [a, b, c] = self.colors();
            vec![a, b, c, a]
        }
    }
}

/// The element a [`WaveTransition`] opens from: put [`WaveSource::marker`] inside it.
#[derive(Clone, Debug, Default)]
pub struct WaveSource(Rc<Cell<Option<Bounds<Pixels>>>>);

impl WaveSource {
    /// A source that has not been placed yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// An element covering its parent that records where the parent is. Put it in the element the wave opens from.
    pub fn marker(&self) -> impl IntoElement + use<> {
        let cell = self.0.clone();
        layout::on_bounds(move |bounds, _, _| cell.set(Some(bounds)))
    }
}

type FinishHandler = Rc<dyn Fn(&bool, &mut Window, &mut App) + 'static>;

/// A colored wave that carries one view into another: the next view opens from a point as an ellipse, and a soft
/// liquid band of color crosses its edge.
///
/// Its [`Styled`] methods restyle the box that holds the two views.
///
/// ```no_run
/// use egpui::{WavePalette, WaveTransition, WaveType};
/// use gpui::ParentElement;
/// # fn view(paid: bool) -> impl gpui::IntoElement {
/// WaveTransition::new("payment", paid)
///     .wave_type(WaveType::Center)
///     .palette(WavePalette::Rainbow)
///     .revealed_content("Paid")
///     .child("Confirm the payment")
/// # }
/// ```
#[derive(IntoElement)]
pub struct WaveTransition {
    id: ElementId,
    revealed: bool,
    revealed_content: Option<AnyElement>,
    children: Vec<AnyElement>,
    wave_type: WaveType,
    source: Option<WaveSource>,
    palette: WavePalette,
    duration: f32,
    overlay: Option<AnyElement>,
    on_finish: Option<FinishHandler>,
    style: StyleRefinement,
}

impl WaveTransition {
    /// Shows its children while `revealed` is false; when it turns true, a wave carries them to the revealed
    /// content, and back when it turns false again. `id` keeps the wave from one frame to the next.
    pub fn new(id: impl Into<ElementId>, revealed: bool) -> Self {
        Self {
            id: id.into(),
            revealed,
            revealed_content: None,
            children: Vec::new(),
            wave_type: WaveType::default(),
            source: None,
            palette: WavePalette::default(),
            duration: 1.1,
            overlay: None,
            on_finish: None,
            style: StyleRefinement::default(),
        }
    }

    /// The view the wave leaves behind.
    pub fn revealed_content(mut self, content: impl IntoElement) -> Self {
        self.revealed_content = Some(content.into_any_element());
        self
    }

    /// Which way the wave front is stretched, and where it starts without a source.
    pub fn wave_type(mut self, wave_type: WaveType) -> Self {
        self.wave_type = wave_type;
        self
    }

    /// The element the wave opens from.
    pub fn source(mut self, source: &WaveSource) -> Self {
        self.source = Some(source.clone());
        self
    }

    /// The wave's colors.
    pub fn palette(mut self, palette: WavePalette) -> Self {
        self.palette = palette;
        self
    }

    /// The outgoing wave's length in seconds; the way back is 25% faster.
    pub fn duration(mut self, seconds: f32) -> Self {
        self.duration = seconds;
        self
    }

    /// Content on top of both views, untouched by the wave (the button that starts it, for one).
    pub fn overlay(mut self, overlay: impl IntoElement) -> Self {
        self.overlay = Some(overlay.into_any_element());
        self
    }

    /// Runs `handler` with the new `revealed` when a wave has finished.
    pub fn on_finish(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_finish = Some(Rc::new(handler));
        self
    }
}

impl ParentElement for WaveTransition {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for WaveTransition {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Where the wave opens from and how large its ellipse grows, in pixels from the box's top left.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Geometry {
    ox: f32,
    oy: f32,
    rx: f32,
    ry: f32,
}

/// The ellipse that covers the farthest corner of a `width` by `height` box from `origin` (or the type's own
/// starting point).
fn measure(width: f32, height: f32, origin: Option<P>, wave_type: WaveType) -> Geometry {
    let (ox, oy) = origin.unwrap_or((
        if wave_type == WaveType::Horizontal {
            0.
        } else {
            width / 2.
        },
        if wave_type == WaveType::Vertical {
            height
        } else {
            height / 2.
        },
    ));
    let dx = ox.max(width - ox);
    let dy = oy.max(height - oy);
    let a = wave_type.aspect();
    let ry = ((dx / a).powi(2) + dy.powi(2)).sqrt() * 1.1 + 1.;
    Geometry { ox, oy, rx: ry * a, ry }
}

/// The rectangle the revealed view shows in at `progress`, as left, top, right and bottom from the box's top left.
/// Its corners start on the outer edge of the wave's band and reach the ellipse's bounds at the end, where they
/// cover the box.
fn reveal_rect(geometry: Geometry, progress: f32) -> (f32, f32, f32, f32) {
    let k = progress * 0.95;
    // 0.772: corners at 1.037 times the clip's radius, the outer edge of the band (0.96 of 1.08).
    let c = lerp(0.772, 1., progress * progress);
    let (hx, hy) = (geometry.rx * k * c, geometry.ry * k * c);
    (geometry.ox - hx, geometry.oy - hy, geometry.ox + hx, geometry.oy + hy)
}

/// The wave band's opacity at `t` (a share of the wave's radius): `radial-gradient(closest-side, transparent 58%,
/// #000 68%, #000 82%, transparent 96%)`.
fn band(t: f32) -> f32 {
    if t <= 0.58 || t >= 0.96 {
        0.
    } else if t < 0.68 {
        (t - 0.58) / 0.1
    } else if t <= 0.82 {
        1.
    } else {
        (0.96 - t) / 0.14
    }
}

/// CSS's `saturate(amount)`.
fn saturate(color: Hsla, amount: f32) -> Hsla {
    let Rgba { r, g, b, a } = color.into();
    let s = amount;
    let channel = |x: f32| x.clamp(0., 1.);
    Rgba {
        r: channel((0.213 + 0.787 * s) * r + (0.715 - 0.715 * s) * g + (0.072 - 0.072 * s) * b),
        g: channel((0.213 - 0.213 * s) * r + (0.715 + 0.285 * s) * g + (0.072 - 0.072 * s) * b),
        b: channel((0.213 - 0.213 * s) * r + (0.715 - 0.715 * s) * g + (0.072 + 0.928 * s) * b),
        a,
    }
    .into()
}

/// How faded the edge glow is.
#[derive(Clone, Copy, Debug)]
enum Fade {
    Hold(f32),
    /// Easing out from 1 to 0 since then.
    Out(Instant),
}

impl Fade {
    fn value(self, now: Instant) -> (f32, bool) {
        match self {
            Self::Hold(value) => (value, false),
            Self::Out(since) => {
                let t = now.duration_since(since).as_secs_f32() / 0.9;
                (1. - Easing::EASE_OUT.apply(t.min(1.)), t < 1.)
            }
        }
    }
}

struct Wave {
    revealed: bool,
    from: f32,
    target: f32,
    started: Instant,
    duration: f32,
    running: bool,
    fade: Fade,
    geometry: Geometry,
    root: Option<Bounds<Pixels>>,
}

impl Wave {
    fn progress(&self, now: Instant) -> f32 {
        if !self.running {
            return self.target;
        }
        let t = (now.duration_since(self.started).as_secs_f32() / self.duration.max(1e-3)).min(1.);
        lerp(self.from, self.target, Easing::CubicBezier(0.65, 0., 0.2, 1.).apply(t))
    }
}

/// The focus handles of the box and its two views, which no Tab stops at: they tell where the focus is.
#[derive(Clone)]
struct Panels {
    root: FocusHandle,
    base: FocusHandle,
    cover: FocusHandle,
}

/// Takes the focus out of an `inert` view as a browser does: Tab passes over the view (`passing`), and a focus that was
/// in it when it turned inert goes to the page, which is the box here (GPUI sends keys only to an element that is
/// drawn, and the box sends them on to the window).
fn leave_inert(inert: &FocusHandle, root: &FocusHandle, passing: bool, window: &mut Window, cx: &mut App) {
    if !inert.contains_focused(window, cx) {
        return;
    }
    if passing {
        let back = window.modifiers().shift;
        let start = window.focused(cx);
        for _ in 0..512 {
            if back {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
            let Some(focused) = window.focused(cx) else { break };
            if Some(&focused) == start.as_ref() {
                break;
            }
            if !inert.contains_focused(window, cx) {
                focus::focus_from_key(&focused, window, cx);
                return;
            }
        }
    }
    window.focus(root, cx);
}

impl RenderOnce for WaveTransition {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let revealed = self.revealed;
        let state = window.with_id(self.id.clone(), |window| {
            window.use_keyed_state("wave", cx, |_, _| Wave {
                revealed,
                from: 0.,
                target: if revealed { 1. } else { 0. },
                started: Instant::now(),
                duration: 0.,
                running: false,
                fade: Fade::Hold(if revealed { 0. } else { 1. }),
                geometry: Geometry {
                    ox: 0.,
                    oy: 0.,
                    rx: 1.,
                    ry: 1.,
                },
                root: None,
            })
        });
        let now = Instant::now();
        let source = self.source.as_ref().and_then(|source| source.0.get());
        let (wave_type, duration) = (self.wave_type, self.duration);
        let (progress, fade, geometry, root, finished, flipped) = state.update(cx, |wave, _| {
            let flipped = wave.revealed != revealed;
            if flipped {
                wave.revealed = revealed;
                let target = if revealed { 1. } else { 0. };
                let current = wave.progress(now);
                if current != target {
                    if let Some(root) = wave.root {
                        let (x0, y0) = vector::origin_of(root);
                        let (w, h) = vector::size_of(root);
                        let origin = source.map(|bounds| {
                            let (sx, sy) = vector::origin_of(bounds);
                            let (sw, sh) = vector::size_of(bounds);
                            (sx + sw / 2. - x0, sy + sh / 2. - y0)
                        });
                        wave.geometry = measure(w, h, origin, wave_type);
                    }
                    wave.fade = Fade::Hold(1.);
                    wave.from = current;
                    wave.target = target;
                    wave.started = now;
                    wave.duration = if revealed { duration } else { duration * 0.75 };
                    wave.running = true;
                }
            }
            let mut finished = false;
            if wave.running && now.duration_since(wave.started).as_secs_f32() >= wave.duration {
                wave.running = false;
                wave.fade = Fade::Out(now);
                finished = true;
            }
            let (fade, fading) = wave.fade.value(now);
            (
                (wave.progress(now), wave.running || fading),
                fade,
                wave.geometry,
                wave.root,
                finished,
                flipped,
            )
        });
        let (progress, animating) = progress;
        if animating {
            window.request_animation_frame();
        }
        if finished && let Some(on_finish) = self.on_finish.clone() {
            window.defer(cx, move |window, cx| on_finish(&revealed, window, cx));
        }

        // `inert` on the view that is not `revealed`: the focus has no place in it.
        let panels = window
            .with_id(self.id.clone(), |window| {
                window.use_keyed_state("focus", cx, |_, cx| Panels {
                    root: cx.focus_handle(),
                    base: cx.focus_handle(),
                    cover: cx.focus_handle(),
                })
            })
            .read(cx)
            .clone();
        let inert = if revealed { &panels.base } else { &panels.cover };
        if inert.contains_focused(window, cx) {
            // Tab moved the focus in while it was inert, or it was there when the view turned inert.
            let passing = !flipped
                && window
                    .focused(cx)
                    .is_some_and(|focused| focus::is_focus_visible(&focused, window, cx));
            let (inert, root) = (inert.clone(), panels.root.clone());
            window.defer(cx, move |window, cx| leave_inert(&inert, &root, passing, window, cx));
        }

        let liquid = if progress <= 0. || progress >= 1. {
            0.
        } else {
            1f32.min(progress / 0.06).min((1. - progress) / 0.12)
        };
        let edge = (progress * 2.).min(1.) * fade;
        let rem = window.rem_size();
        let radius = self
            .style
            .corner_radii
            .top_left
            .map_or(0., |radius| f32::from(radius.to_pixels(rem)));
        let colors = self.palette.colors();
        let wave_colors: Vec<Hsla> = self
            .palette
            .wave_colors()
            .into_iter()
            .map(|color| saturate(color, 1.35))
            .collect();

        let revealed_view = (progress > 0.).then(|| {
            let content = div()
                .id("revealed")
                .size_full()
                .track_focus(&panels.cover)
                .children(self.revealed_content);
            match root.map(vector::size_of) {
                Some((w, h)) if progress < 1. => {
                    let (x0, y0, x1, y1) = reveal_rect(geometry, progress);
                    let (x0, y0, x1, y1) = (x0.max(0.), y0.max(0.), x1.min(w), y1.min(h));
                    div()
                        .absolute()
                        .left(px(x0))
                        .top(px(y0))
                        .w(px((x1 - x0).max(0.)))
                        .h(px((y1 - y0).max(0.)))
                        .overflow_hidden()
                        .occlude()
                        .child(
                            div()
                                .absolute()
                                .left(px(-x0))
                                .top(px(-y0))
                                .w(px(w))
                                .h(px(h))
                                .child(content),
                        )
                }
                _ => div().absolute().inset_0().occlude().child(content),
            }
        });

        let effects = canvas(
            move |bounds, _, cx| {
                state.update(cx, |wave, _| wave.root = Some(bounds));
            },
            move |bounds, _, window, _| {
                let origin = vector::origin_of(bounds);
                paint_liquid(window, origin, geometry, progress, &wave_colors, liquid);
                paint_edge(window, bounds, radius, colors, edge);
            },
        )
        .absolute()
        .inset_0();

        let mut root = div()
            .id(self.id)
            .relative()
            .flex()
            .flex_col()
            .overflow_hidden()
            .track_focus(&panels.root);
        root.style().refine(&self.style);
        root.child(
            div()
                .id("base")
                .flex_grow_1()
                .w_full()
                .track_focus(&panels.base)
                .children(self.children),
        )
        .children(revealed_view)
        .child(effects)
        .children(self.overlay.map(|overlay| div().absolute().inset_0().child(overlay)))
    }
}

/// Paints the liquid band of the wave: a conic gradient, masked to a ring, growing from the origin.
fn paint_liquid(window: &mut Window, origin: P, geometry: Geometry, progress: f32, colors: &[Hsla], opacity: f32) {
    if opacity <= 0. || colors.len() < 2 {
        return;
    }
    let scale = progress * 1.08;
    let (rx, ry) = (geometry.rx * scale, geometry.ry * scale);
    if rx <= 0. || ry <= 0. {
        return;
    }
    let center = (origin.0 + geometry.ox, origin.1 + geometry.oy);
    let stops: Vec<(f32, Hsla)> = colors
        .iter()
        .enumerate()
        .map(|(i, &color)| (i as f32 / (colors.len() - 1) as f32, color))
        .collect();
    // CSS's conic angles start at the top and turn clockwise; this one starts 12 degrees past the top.
    let color_at = |degrees: f32| {
        Hsla::from(crate::canvas_2d::gradient_at(
            &stops,
            (degrees - 12.).rem_euclid(360.) / 360.,
            crate::canvas_2d::Mix::Straight,
        ))
    };
    let at = |degrees: f32, t: f32| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let distance = t / ((sin / rx).powi(2) + (cos / ry).powi(2)).sqrt();
        (center.0 + sin * distance, center.1 - cos * distance)
    };
    const SEGMENTS: usize = 48;
    const RINGS: [f32; 8] = [0.58, 0.613, 0.647, 0.68, 0.82, 0.867, 0.913, 0.96];
    for ring in RINGS.windows(2) {
        let (t0, t1) = (ring[0], ring[1]);
        let alpha = band((t0 + t1) / 2.) * opacity;
        if alpha <= 0. {
            continue;
        }
        for segment in 0..SEGMENTS {
            let a0 = segment as f32 / SEGMENTS as f32 * 360.;
            let a1 = (segment + 1) as f32 / SEGMENTS as f32 * 360.;
            let quad = vec![at(a0, t0), at(a1, t0), at(a1, t1), at(a0, t1)];
            let mid = (t0 + t1) / 2.;
            let gradient = [(0., color_at(a0)), (1., color_at(a1))];
            vector::fill_contours(
                window,
                &[quad],
                Paint::Linear {
                    from: at(a0, mid),
                    to: at(a1, mid),
                    stops: &gradient,
                },
                alpha,
            );
        }
    }
}

/// Paints the glow along the inside of the box: a 1px line in the first color, then the second and third colors
/// fading inward over 30px and 48px, as `inset` box shadows.
fn paint_edge(window: &mut Window, bounds: Bounds<Pixels>, radius: f32, colors: [Hsla; 3], opacity: f32) {
    if opacity <= 0. {
        return;
    }
    let frame = |window: &mut Window, inset: f32, width: f32, color: Hsla| {
        let (x, y) = vector::origin_of(bounds);
        let (w, h) = vector::size_of(bounds);
        if w <= inset * 2. || h <= inset * 2. || color.a <= 0. {
            return;
        }
        let quad = gpui::fill(
            gpui::bounds(
                gpui::point(px(x + inset), px(y + inset)),
                gpui::size(px(w - inset * 2.), px(h - inset * 2.)),
            ),
            gpui::transparent_black(),
        )
        .corner_radii(px((radius - inset).max(0.)))
        .border_widths(px(width))
        .border_color(color);
        window.paint_quad(quad);
    };
    frame(window, 0., 1., colors[0].opacity(0.68 * opacity));
    for (color, alpha, blur) in [(colors[1], 0.24, 30.), (colors[2], 0.26, 48.)] {
        let sigma = blur / 2.;
        let mut inset = 0f32;
        while inset < blur * 1.5 {
            // A blurred edge's coverage: the share of a Gaussian of `sigma` past the edge.
            let coverage = 1. / (1. + (1.702 * (inset + 1.) / sigma).exp());
            frame(window, inset, 2., color.opacity(alpha * coverage * opacity));
            inset += 2.;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wave_covers_the_farthest_corner() {
        let g = measure(300., 400., Some((150., 380.)), WaveType::Center);
        let (dx, dy) = (150f32, 380f32);
        assert!(((dx / g.rx).powi(2) + (dy / g.ry).powi(2)) < 1.);
        let g = measure(300., 400., None, WaveType::Vertical);
        assert_eq!((g.ox, g.oy), (150., 400.));
        assert!((g.rx / g.ry - 2.4).abs() < 1e-5);
    }

    #[test]
    fn the_reveal_rect_covers_the_box_at_the_end() {
        let g = measure(344., 402., Some((172., 362.)), WaveType::Center);
        let (x0, y0, x1, y1) = reveal_rect(g, 0.999);
        assert!(x0 <= 0. && y0 <= 0. && x1 >= 344. && y1 >= 402.);
        let (x0, ..) = reveal_rect(g, 0.);
        assert_eq!(x0, 172.);
    }

    #[test]
    fn the_band_is_solid_between_68_and_82_percent() {
        assert_eq!(band(0.5), 0.);
        assert!((band(0.63) - 0.5).abs() < 1e-5);
        assert_eq!(band(0.75), 1.);
        assert!((band(0.89) - 0.5).abs() < 1e-5);
        assert_eq!(band(0.97), 0.);
    }
}
