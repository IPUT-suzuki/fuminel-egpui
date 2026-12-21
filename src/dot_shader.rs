//! EasyUI's Dot Shader (<https://easyui.site/components/dot-shader>): a grid of dots that rolls in a slow wave,
//! moves away from the pointer and takes the accent color near it. Its children are centered over the dots.
//!
//! # EasyUI との違い
//!
//! - 元は WebGL の頂点シェーダーで点の位置と大きさを、フラグメントシェーダーで色を決める。ここでは同じ式を CPU で点ごとに計算し、
//!   点を角の丸い quad で描く。`spacing` が 14px でも 768×380px の中に約 1,700 個で、毎フレーム描いて間に合う
//! - 点の縁は、元は半径の 0.76 倍から 1 倍で薄くなる（`smoothstep(0.5, 0.38, …)`）。この幅は 1px に満たないので、
//!   その真ん中の半径（0.88 倍）の円にする
//! - WebGL の canvas は、点の色を `SRC_ALPHA, ONE_MINUS_SRC_ALPHA` で重ねたあと、乗算済みの色として表示されるので、
//!   後ろの色が少しだけ多く残る（後ろの色に掛かる値が `1 - a` ではなく `1 - a²` になる）。ここでは普通の重ね方にする
//! - 縁の暗がり（`overlay`）の Tailwind の `bg-radial` は、楕円を同心の色の輪に分けて描く
//! - 元は高さを `className` で決める。ここでは親の大きさいっぱいに広がる（中身があれば、中身の高さになる）
//! - 色は CSS の文字列の代わりに `Hsla` で受ける
//! - 画面の外に出たとき・タブが隠れたときに止める働きと、`prefers-reduced-motion` で止める働きは無い

use web_time::Instant;

use gpui::{
    AnyElement, App, Bounds, ContentMask, ElementId, Hsla, IntoElement, ParentElement, Pixels, Point, RenderOnce, Rgba,
    Styled, Window, canvas, div, point, prelude::*, px,
};

use crate::canvas_2d::{self, Ellipse, Gradient, Mix, radial_gradient};
use crate::theme::ActiveTheme;

/// A grid of dots that moves away from the pointer.
///
/// ```no_run
/// use egpui::DotShader;
/// use gpui::{ParentElement, Styled};
/// # fn view() -> impl gpui::IntoElement {
/// gpui::div().h_96().child(DotShader::new("dots").spacing(20.).child("Interactive Dot Shader"))
/// # }
/// ```
#[derive(IntoElement)]
pub struct DotShader {
    id: ElementId,
    config: Config,
    interactive: bool,
    overlay: bool,
    paused: bool,
    children: Vec<AnyElement>,
}

/// What the dots are drawn from: the wave starts over when it changes, as the original's effect runs again.
#[derive(Clone, Copy, PartialEq)]
struct Config {
    dot_color: Hsla,
    accent_color: Hsla,
    dot_size: f32,
    spacing: f32,
    cursor_radius: f32,
    distortion_strength: f32,
    max_scale: f32,
    wave_intensity: f32,
    speed: f32,
    interactive: bool,
    paused: bool,
}

impl DotShader {
    /// Faint white dots 22px apart that turn cyan (`#00F0FF`) near the pointer.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            config: Config {
                dot_color: canvas_2d::rgba(0xffffff, 0.15).into(),
                accent_color: canvas_2d::rgba(0x00f0ff, 1.).into(),
                dot_size: 1.5,
                spacing: 22.,
                cursor_radius: 180.,
                distortion_strength: 0.35,
                max_scale: 2.2,
                wave_intensity: 0.25,
                speed: 1.,
                interactive: true,
                paused: false,
            },
            interactive: true,
            overlay: true,
            paused: false,
            children: Vec::new(),
        }
    }

    /// The color of the dots away from the pointer.
    pub fn dot_color(mut self, color: impl Into<Hsla>) -> Self {
        self.config.dot_color = color.into();
        self
    }

    /// The color of the dots nearest the pointer.
    pub fn accent_color(mut self, color: impl Into<Hsla>) -> Self {
        self.config.accent_color = color.into();
        self
    }

    /// The radius (px) of a dot away from the pointer.
    pub fn dot_size(mut self, size: f32) -> Self {
        self.config.dot_size = size;
        self
    }

    /// The distance (px) between two dots, at least 10.
    pub fn spacing(mut self, spacing: f32) -> Self {
        self.config.spacing = spacing;
        self
    }

    /// How near (px) the pointer has to be to move a dot, at least 40.
    pub fn cursor_radius(mut self, radius: f32) -> Self {
        self.config.cursor_radius = radius;
        self
    }

    /// How far the pointer pushes the dots, 0 to 1 (1 is 24px).
    pub fn distortion_strength(mut self, strength: f32) -> Self {
        self.config.distortion_strength = strength;
        self
    }

    /// How many times larger a dot under the pointer grows.
    pub fn max_scale(mut self, scale: f32) -> Self {
        self.config.max_scale = scale;
        self
    }

    /// How high the wave rolls, 0 to 1 (1 is 4px).
    pub fn wave_intensity(mut self, intensity: f32) -> Self {
        self.config.wave_intensity = intensity;
        self
    }

    /// How fast the wave rolls (1 is EasyUI's pace).
    pub fn speed(mut self, speed: f32) -> Self {
        self.config.speed = speed;
        self
    }

    /// Whether the pointer moves the dots.
    pub fn interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self.config.interactive = interactive;
        self
    }

    /// Whether the edges darken toward the page's background.
    pub fn overlay(mut self, overlay: bool) -> Self {
        self.overlay = overlay;
        self
    }

    /// Stops the wave and the dots where they started.
    pub fn paused(mut self, paused: bool) -> Self {
        self.paused = paused;
        self.config.paused = paused;
        self
    }
}

impl ParentElement for DotShader {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

const AWAY: Point<f32> = Point { x: -9999., y: -9999. };

struct Field {
    made_for: Option<Config>,
    start: Instant,
    last: Instant,
    /// Where the pointer is, from the top left corner, and where the dots see it: they follow it in a short delay.
    target: Point<f32>,
    current: Point<f32>,
    bounds: Bounds<Pixels>,
}

/// A dot of the grid, in px from the top left corner, with how near the pointer it is (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Dot {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub proximity: f32,
}

impl Config {
    /// The dots of a `width` × `height` grid at `elapsed` seconds (times `speed`), with the pointer at `mouse`.
    pub(crate) fn dots(&self, width: f32, height: f32, elapsed: f32, mouse: Point<f32>) -> Vec<Dot> {
        let spacing = self.spacing.max(10.);
        let dot_size = self.dot_size.max(0.5);
        let cursor_radius = self.cursor_radius.max(40.);
        let interactive = if self.interactive { 1. } else { 0. };
        let cols = (width / spacing).ceil() as usize + 2;
        let rows = (height / spacing).ceil() as usize + 2;
        let offset_x = (width % spacing) / 2. - spacing / 2.;
        let offset_y = (height % spacing) / 2. - spacing / 2.;
        let mut dots = Vec::with_capacity(cols * rows);
        for r in 0..rows {
            for c in 0..cols {
                let mut x = offset_x + c as f32 * spacing;
                let mut y = offset_y + r as f32 * spacing;
                y += (c as f32 * 0.15 + r as f32 * 0.15 + elapsed * 1.5).sin() * 4. * self.wave_intensity;
                let (dx, dy) = (x - mouse.x, y - mouse.y);
                let dist = dx.hypot(dy);
                let t = (dist / cursor_radius.max(1.)).clamp(0., 1.);
                let proximity = (1. - t * t * (3. - 2. * t)) * interactive;
                if dist > 0.001 {
                    x += dx / dist * proximity * 24. * self.distortion_strength;
                    y += dy / dist * proximity * 24. * self.distortion_strength;
                }
                let scale = 1. + proximity * (self.max_scale - 1.);
                dots.push(Dot {
                    x,
                    y,
                    radius: dot_size * scale,
                    proximity,
                });
            }
        }
        dots
    }
}

impl RenderOnce for DotShader {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = Instant::now();
        let field = window.use_keyed_state(self.id.clone(), cx, |_, _| Field {
            made_for: None,
            start: now,
            last: now,
            target: AWAY,
            current: AWAY,
            bounds: Bounds::default(),
        });
        let ground = cx.theme().bg;
        let (config, paused, interactive) = (self.config, self.paused, self.interactive);
        let dot: Rgba = config.dot_color.into();
        let accent: Rgba = config.accent_color.into();

        let dots = canvas(|_, _, _| {}, {
            let field = field.clone();
            move |bounds, _, window, cx| {
                let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                if width <= 0. || height <= 0. {
                    return;
                }
                let now = Instant::now();
                let (elapsed, mouse) = field.update(cx, |field, _| {
                    field.bounds = bounds;
                    if field.made_for != Some(config) {
                        field.made_for = Some(config);
                        field.start = now;
                        field.last = now;
                    }
                    if !paused {
                        let dt = now.duration_since(field.last).as_secs_f32().min(0.064);
                        field.last = now;
                        let follow = 1. - (-14. * dt).exp();
                        field.current.x += (field.target.x - field.current.x) * follow;
                        field.current.y += (field.target.y - field.current.y) * follow;
                    }
                    let elapsed = if paused {
                        0.
                    } else {
                        now.duration_since(field.start).as_secs_f32() * config.speed
                    };
                    (elapsed, field.current)
                });
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    for dot_at in config.dots(width, height, elapsed, mouse) {
                        let mix = |from: f32, to: f32| from + (to - from) * dot_at.proximity;
                        let color = Rgba {
                            r: mix(dot.r, accent.r),
                            g: mix(dot.g, accent.g),
                            b: mix(dot.b, accent.b),
                            a: mix(dot.a, accent.a),
                        };
                        let center = point(bounds.origin.x + px(dot_at.x), bounds.origin.y + px(dot_at.y));
                        canvas_2d::circle(window, center, dot_at.radius * 0.88, Hsla::from(color));
                    }
                });
                if !paused {
                    window.request_animation_frame();
                }
            }
        })
        .absolute()
        .inset_0()
        .size_full();

        let vignette = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let clear: Rgba = ground.opacity(0.).into();
                let edge: Rgba = ground.opacity(0.5).into();
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    radial_gradient(
                        window,
                        Ellipse {
                            center: bounds.center(),
                            radius_x: width / 2. * std::f32::consts::SQRT_2,
                            radius_y: height / 2. * std::f32::consts::SQRT_2,
                            angle: 0.,
                        },
                        0.5,
                        1.,
                        Gradient {
                            stops: &[(0., clear), (1., edge)],
                            bands: 48,
                            mix: Mix::Premultiplied,
                            alpha: 1.,
                        },
                    )
                });
            },
        )
        .absolute()
        .inset_0()
        .size_full();

        div()
            .id(self.id)
            .relative()
            .size_full()
            .overflow_hidden()
            .on_mouse_move({
                let field = field.clone();
                move |event, _, cx| {
                    if interactive {
                        field.update(cx, |field, _| {
                            let at = event.position - field.bounds.origin;
                            field.target = point(f32::from(at.x), f32::from(at.y));
                        });
                    }
                }
            })
            .on_hover(move |hovered, _, cx| {
                if !hovered && interactive {
                    field.update(cx, |field, _| field.target = AWAY);
                }
            })
            .child(dots)
            .when(self.overlay, |root| root.child(vignette))
            .when(!self.children.is_empty(), |root| {
                root.child(
                    div()
                        .relative()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .children(self.children),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_is_centered_and_overflows_by_a_dot() {
        let config = DotShader::new("dots").wave_intensity(0.).config;
        let dots = config.dots(100., 50., 0., AWAY);
        // ceil(100 / 22) + 2 = 7 columns, ceil(50 / 22) + 2 = 5 rows.
        assert_eq!(dots.len(), 35);
        // (100 % 22) / 2 - 11 = -5: the grid leaves the same room on both sides.
        assert!((dots[0].x + 5.).abs() < 1e-4);
        assert!((dots[6].x - (-5. + 6. * 22.)).abs() < 1e-4);
        assert!((dots[0].y + 8.).abs() < 1e-4);
    }

    #[test]
    fn pointer_pushes_and_grows_the_dot_under_it() {
        let config = DotShader::new("dots").wave_intensity(0.).spacing(20.).config;
        // The grid for 40 × 40 starts at -10, so (10, 10) is a dot.
        let at = |dots: &[Dot], x: f32, y: f32| {
            *dots
                .iter()
                .min_by(|a, b| (a.x - x).hypot(a.y - y).total_cmp(&(b.x - x).hypot(b.y - y)))
                .unwrap()
        };
        let still = config.dots(40., 40., 0., AWAY);
        assert_eq!(at(&still, 10., 10.).radius, 1.5);
        let pushed = config.dots(40., 40., 0., point(10., 0.));
        let dot = at(&pushed, 10., 18.);
        // 10px from the pointer of radius 180: smoothstep(10 / 180) is small, so it is pushed almost 24 × 0.35.
        let t: f32 = 10. / 180.;
        let proximity = 1. - t * t * (3. - 2. * t);
        assert!((dot.proximity - proximity).abs() < 1e-4);
        assert!((dot.y - (10. + proximity * 24. * 0.35)).abs() < 1e-3);
        assert!((dot.radius - 1.5 * (1. + proximity * 1.2)).abs() < 1e-4);
    }
}
