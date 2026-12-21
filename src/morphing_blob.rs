//! EasyUI's Morphing Blob (<https://easyui.site/components/morphing-blob>).
//!
//! ## EasyUI との違い
//!
//! - `filter: blur(10px)` は、輪郭を外と内へ広げた形を 32 枚、縁がぼけて見える濃さで重ねて代えた
//! - 2 色の `linearGradient`（`0% 0%` から `100% 100%`）は、GPUI の 135° の `linear_gradient` で代えた
//! - `prefers-reduced-motion` で止まる動きは無い

use web_time::Instant;

use gpui::{
    App, ElementId, Hsla, IntoElement, MouseMoveEvent, ParentElement, Refineable, RenderOnce, StyleRefinement, Styled,
    Window, canvas, div, linear_color_stop, linear_gradient, px, rgb,
};

use crate::canvas_2d;
use crate::vector::{self, P};

/// A soft, glowing blob whose outline keeps morphing on springs and that leans toward the pointer.
///
/// ```no_run
/// use egpui::MorphingBlob;
/// # fn view() -> impl gpui::IntoElement {
/// MorphingBlob::new("blob").base_radius(180.).points(18).speed(10.)
/// # }
/// ```
#[derive(IntoElement)]
pub struct MorphingBlob {
    id: ElementId,
    width: f32,
    height: f32,
    points: usize,
    base_radius: f32,
    variance: f32,
    speed: f32,
    stiffness: f32,
    damping: f32,
    cursor_follow: bool,
    cursor_strength: f32,
    cursor_smoothness: f32,
    colors: [Hsla; 2],
    style: StyleRefinement,
}

impl MorphingBlob {
    /// A violet-to-cyan blob of radius 120 in a 400px square. `id` keeps its shape from one frame to the next.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            width: 400.,
            height: 400.,
            points: 8,
            base_radius: 120.,
            variance: 28.,
            speed: 0.7,
            stiffness: 45.,
            damping: 9.,
            cursor_follow: true,
            cursor_strength: 0.35,
            cursor_smoothness: 0.08,
            colors: [rgb(0x7c3aed).into(), rgb(0x06b6d4).into()],
            style: StyleRefinement::default(),
        }
    }

    /// The width of the area it is drawn in, in pixels.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// The height of the area it is drawn in, in pixels.
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// How many anchor points shape the outline.
    pub fn points(mut self, points: usize) -> Self {
        self.points = points;
        self
    }

    /// The radius at rest, in pixels.
    pub fn base_radius(mut self, radius: f32) -> Self {
        self.base_radius = radius;
        self
    }

    /// How far, in pixels, each anchor may move from the radius at rest.
    pub fn variance(mut self, variance: f32) -> Self {
        self.variance = variance;
        self
    }

    /// How often the anchors get new targets: every 1.8s divided by this.
    pub fn speed(mut self, speed: f32) -> Self {
        self.speed = speed;
        self
    }

    /// How strongly the anchors pull toward their targets.
    pub fn stiffness(mut self, stiffness: f32) -> Self {
        self.stiffness = stiffness;
        self
    }

    /// How much the anchors' motion is slowed.
    pub fn damping(mut self, damping: f32) -> Self {
        self.damping = damping;
        self
    }

    /// Leans toward the pointer.
    pub fn cursor_follow(mut self, follow: bool) -> Self {
        self.cursor_follow = follow;
        self
    }

    /// How far it leans toward the pointer: the share of the pointer's distance from the center.
    pub fn cursor_strength(mut self, strength: f32) -> Self {
        self.cursor_strength = strength;
        self
    }

    /// The share of the way to the pointer it moves each frame: lower trails more.
    pub fn cursor_smoothness(mut self, smoothness: f32) -> Self {
        self.cursor_smoothness = smoothness;
        self
    }

    /// The gradient's two colors, from the top left to the bottom right.
    pub fn colors(mut self, from: impl Into<Hsla>, to: impl Into<Hsla>) -> Self {
        self.colors = [from.into(), to.into()];
        self
    }
}

impl Styled for MorphingBlob {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

#[derive(Clone, Copy)]
struct Anchor {
    radius: f32,
    velocity: f32,
    target: f32,
}

struct Blob {
    key: (usize, u32, u32),
    anchors: Vec<Anchor>,
    /// The pointer and the point that trails it, in the drawing's coordinates.
    cursor: P,
    current: P,
    /// Where the drawing was last painted in the window, to place the pointer in it.
    origin: P,
    last_frame: Instant,
    retargeted: Instant,
}

impl Blob {
    fn retarget(&mut self, base_radius: f32, variance: f32) {
        for anchor in &mut self.anchors {
            anchor.target = base_radius + (canvas_2d::random() * 2. - 1.) * variance;
        }
        self.retargeted = Instant::now();
    }
}

/// How many grown and shrunk outlines paint the blur: 1.25px apart over the 40px it fades across, so no steps show.
const BLUR_LAYERS: usize = 32;

/// The share of a blur of standard deviation 1 that lies below `x` (the normal distribution's CDF).
fn normal_cdf(x: f32) -> f32 {
    // Abramowitz and Stegun 7.1.26.
    let t = 1. / (1. + 0.327_591_1 * x.abs() / std::f32::consts::SQRT_2);
    let poly = t * (0.254_829_6 + t * (-0.284_496_7 + t * (1.421_413_8 + t * (-1.453_152 + t * 1.061_405_4))));
    let erf = 1. - poly * (-(x * x) / 2.).exp();
    if x >= 0. { (1. + erf) / 2. } else { (1. - erf) / 2. }
}

/// The offsets (outermost first) and the opacities of the layers that, painted over one another, fade an edge as a
/// blur of standard deviation `sigma` does.
fn blur_layers(sigma: f32, count: usize) -> Vec<(f32, f32)> {
    let mut layers = Vec::with_capacity(count);
    let mut covered = 0f32;
    for i in 0..count {
        // From two deviations outside the edge to two inside.
        let offset = sigma * (2. - 4. * (i as f32 + 0.5) / count as f32);
        // The innermost layer is opaque, so the middle of the shape is not see-through.
        let wanted = if i + 1 == count {
            1.
        } else {
            normal_cdf(-offset / sigma).max(covered)
        };
        let alpha = if covered >= 1. {
            0.
        } else {
            1. - (1. - wanted) / (1. - covered)
        };
        covered = wanted;
        layers.push((offset, alpha.clamp(0., 1.)));
    }
    layers
}

impl RenderOnce for MorphingBlob {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (width, height) = (self.width, self.height);
        let center = (width / 2., height / 2.);
        let key = (self.points, self.base_radius.to_bits(), self.variance.to_bits());
        let (base_radius, variance) = (self.base_radius, self.variance);
        let state = window.with_id(self.id.clone(), |window| {
            window.use_keyed_state("blob", cx, |_, _| {
                let mut blob = Blob {
                    key,
                    anchors: vec![
                        Anchor {
                            radius: base_radius,
                            velocity: 0.,
                            target: base_radius,
                        };
                        self.points
                    ],
                    cursor: center,
                    current: center,
                    origin: (0., 0.),
                    last_frame: Instant::now(),
                    retargeted: Instant::now(),
                };
                blob.retarget(base_radius, variance);
                blob
            })
        });
        window.request_animation_frame();

        let interval = 1.8 / self.speed.max(0.01);
        let (stiffness, damping) = (self.stiffness, self.damping);
        let (follow, strength, smoothness) = (self.cursor_follow, self.cursor_strength, self.cursor_smoothness);
        let points = self.points;
        let coords: Vec<P> = state.update(cx, |blob, _| {
            if blob.key != key {
                blob.key = key;
                blob.anchors = vec![
                    Anchor {
                        radius: base_radius,
                        velocity: 0.,
                        target: base_radius,
                    };
                    points
                ];
                blob.retarget(base_radius, variance);
            }
            if blob.retargeted.elapsed().as_secs_f32() >= interval {
                blob.retarget(base_radius, variance);
            }
            let now = Instant::now();
            let dt = now.duration_since(blob.last_frame).as_secs_f32().min(0.05);
            blob.last_frame = now;
            if follow {
                blob.current.0 += (blob.cursor.0 - blob.current.0) * smoothness;
                blob.current.1 += (blob.cursor.1 - blob.current.1) * smoothness;
            }
            let lean = (
                (blob.current.0 - center.0) * strength,
                (blob.current.1 - center.1) * strength,
            );
            let count = blob.anchors.len();
            blob.anchors
                .iter_mut()
                .enumerate()
                .map(|(i, anchor)| {
                    let spring = (anchor.target - anchor.radius) * stiffness;
                    let drag = anchor.velocity * damping;
                    anchor.velocity += (spring - drag) * dt;
                    anchor.radius += anchor.velocity * dt;
                    let angle = i as f32 / count as f32 * std::f32::consts::TAU;
                    (
                        center.0 + angle.cos() * anchor.radius + lean.0,
                        center.1 + angle.sin() * anchor.radius + lean.1,
                    )
                })
                .collect()
        });

        let colors = self.colors;
        let drawing = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                let origin = vector::origin_of(bounds);
                if follow {
                    state.update(cx, |blob, _| blob.origin = origin);
                    let state = state.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                        state.update(cx, |blob, _| {
                            blob.cursor = (
                                f32::from(event.position.x) - blob.origin.0,
                                f32::from(event.position.y) - blob.origin.1,
                            );
                        });
                    });
                }
                if coords.len() < 3 {
                    return;
                }
                let gradient =
                    linear_gradient(135., linear_color_stop(colors[0], 0.), linear_color_stop(colors[1], 1.));
                let (sum_x, sum_y) = coords.iter().fold((0., 0.), |(x, y), p| (x + p.0, y + p.1));
                let middle = (sum_x / coords.len() as f32, sum_y / coords.len() as f32);
                for (offset, alpha) in blur_layers(10., BLUR_LAYERS) {
                    if alpha <= 0. {
                        continue;
                    }
                    // Each anchor moved `offset` along its ray from the blob's center.
                    let grown: Vec<P> = coords
                        .iter()
                        .map(|&(x, y)| {
                            let (dx, dy) = (x - middle.0, y - middle.1);
                            let length = (dx * dx + dy * dy).sqrt().max(1e-3);
                            let k = ((length + offset) / length).max(0.);
                            (origin.0 + middle.0 + dx * k, origin.1 + middle.1 + dy * k)
                        })
                        .collect();
                    let outline = vector::catmull_rom_closed(&grown);
                    let mut builder = gpui::PathBuilder::fill();
                    let points: Vec<gpui::Point<gpui::Pixels>> =
                        outline.iter().map(|&(x, y)| gpui::point(px(x), px(y))).collect();
                    builder.add_polygon(&points, true);
                    if let Ok(path) = builder.build() {
                        window.paint_path(path, gradient.opacity(alpha));
                    }
                }
            },
        )
        .size_full();

        let mut area = div().relative().flex_none().w(px(width)).h(px(height));
        area.style().refine(&self.style);
        area.child(drawing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The layers' opacities are solved one from the last; a wrong step leaves the middle of the blob see-through.
    #[test]
    fn blur_layers_cover_the_inside_fully_and_the_edge_by_half() {
        let layers = blur_layers(10., BLUR_LAYERS);
        let mut covered = 0f32;
        let mut at_edge = None;
        for &(offset, alpha) in &layers {
            covered = 1. - (1. - covered) * (1. - alpha);
            if offset < 0. && at_edge.is_none() {
                at_edge = Some(covered);
            }
        }
        assert!(covered > 0.97, "{covered}");
        let at_edge = at_edge.unwrap();
        assert!((0.4..0.75).contains(&at_edge), "{at_edge}");
    }
}
