//! EasyUI's Morphing Shape Loader (<https://easyui.site/components/morphing-shape-loader>): a loading mark whose
//! outline changes from one shape into the next, holds, and moves on.
//!
//! Every shape is the same 8 points around the middle at different distances, so a change moves each point straight
//! to its place in the next shape (over [`MorphingShapeLoader::duration`], eased by `[0.45, 0.05, 0.2, 1]`).
//! `Circle`, `Hexagon` and `Pentagon` are the same octagon, as in EasyUI.
//!
//! # EasyUI との違い
//!
//! - The outline is drawn with `canvas`: each edge with flat ends, and a dot at each point for the round joins and ends
//!   (GPUI's strokes have no round joins).
//! - It keeps moving when the system asks for reduced motion: GPUI does not read `prefers-reduced-motion`. (EasyUI then
//!   shows the first shape still, at 85% opacity.)
//! - The fill of `filled` goes from 95% to 55% opacity at 135° across the shape's box, as GPUI's 2-color gradient does
//!   (EasyUI's runs along the box's diagonal).
//! - `label` is kept for screen readers in EasyUI (`sr-only`, `role="status"`); EGPUI fills no accessibility tree, so it
//!   is not drawn.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};
use web_time::{Duration, Instant};

use gpui::{
    App, Bounds, ContentMask, ElementId, Hsla, IntoElement, PathBuilder, Pixels, Point, Refineable, RenderOnce,
    SharedString, StyleRefinement, Styled, Window, canvas, div, linear_color_stop, linear_gradient, point, prelude::*,
    px, rgb,
};

use crate::motion::{Easing, lerp};
use crate::overlay::{arc_points, child_id};
use crate::theme::ActiveTheme;

/// A shape a [`MorphingShapeLoader`] takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ShapeKind {
    /// An octagon.
    Circle,
    /// A square standing on a corner (its corners pass the loader's edges, which cut them off).
    Square,
    /// Three rounded lobes.
    Triangle,
    /// An octagon.
    Hexagon,
    /// Points far and near, by turns.
    Star,
    /// An octagon.
    Pentagon,
}

const POINTS: usize = 8;
const VIEWBOX: f32 = 100.;
const RADIUS: f32 = 36.;
const EASE: Easing = Easing::CubicBezier(0.45, 0.05, 0.2, 1.);

/// EasyUI's `buildPath`: the shape's points in a 100-unit box, from the top, clockwise.
fn shape_points(kind: ShapeKind) -> [Point<f32>; POINTS] {
    std::array::from_fn(|i| {
        let angle = TAU * i as f32 / POINTS as f32 - FRAC_PI_2;
        let r = match kind {
            ShapeKind::Circle | ShapeKind::Hexagon | ShapeKind::Pentagon => RADIUS,
            ShapeKind::Square => {
                let local = ((angle + FRAC_PI_2) % FRAC_PI_2) - FRAC_PI_4;
                RADIUS / local.cos()
            }
            ShapeKind::Triangle => {
                let phase = (angle + FRAC_PI_2) / TAU;
                let peak = (((phase * 3.) % 1.) - 0.5).abs();
                let factor = 1. - (peak * 1.6).min(1.);
                RADIUS * (0.45 + factor * 0.55)
            }
            ShapeKind::Star => {
                let cycle = (angle + FRAC_PI_2) / TAU * 5.;
                if cycle - cycle.floor() < 0.5 {
                    RADIUS
                } else {
                    RADIUS * 0.45
                }
            }
        };
        point(VIEWBOX / 2. + angle.cos() * r, VIEWBOX / 2. + angle.sin() * r)
    })
}

/// A loading mark that changes shape. See the [module](self).
#[derive(IntoElement)]
pub struct MorphingShapeLoader {
    id: ElementId,
    shapes: Vec<ShapeKind>,
    duration: f32,
    hold_duration: f32,
    looping: bool,
    size: Pixels,
    color: Option<Hsla>,
    stroke_width: f32,
    filled: bool,
    label: SharedString,
    style: StyleRefinement,
}

impl MorphingShapeLoader {
    /// A 96px outline going circle, square, triangle, circle. `id` tells it apart from the other elements of its
    /// parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            shapes: vec![
                ShapeKind::Circle,
                ShapeKind::Square,
                ShapeKind::Triangle,
                ShapeKind::Circle,
            ],
            duration: 1.6,
            hold_duration: 0.4,
            looping: true,
            size: px(96.),
            color: None,
            stroke_width: 0.08,
            filled: false,
            label: "Loading".into(),
            style: StyleRefinement::default(),
        }
    }

    /// The shapes it goes through, in order.
    pub fn shapes(mut self, shapes: impl IntoIterator<Item = ShapeKind>) -> Self {
        self.shapes = shapes.into_iter().collect();
        self
    }

    /// How long one change of shape takes, in seconds (1.6).
    pub fn duration(mut self, seconds: f32) -> Self {
        self.duration = seconds;
        self
    }

    /// How long it holds each shape after changing into it, in seconds (0.4).
    pub fn hold_duration(mut self, seconds: f32) -> Self {
        self.hold_duration = seconds;
        self
    }

    /// Whether it starts again after the last shape (`true`); otherwise it stays at the last one.
    pub fn r#loop(mut self, looping: bool) -> Self {
        self.looping = looping;
        self
    }

    /// Its width and height (96px).
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    /// Its color (`#FAFAFA` in the dark theme, `#0A0A0A` in the light one).
    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }

    /// The outline's width, as a fraction of the size (0.08).
    pub fn stroke_width(mut self, fraction: f32) -> Self {
        self.stroke_width = fraction;
        self
    }

    /// Fills the shape instead of drawing its outline.
    pub fn filled(mut self, filled: bool) -> Self {
        self.filled = filled;
        self
    }

    /// What it says to screen readers ("Loading"; not drawn).
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }
}

impl Styled for MorphingShapeLoader {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

struct MorphState {
    index: usize,
    changed: Instant,
    from: Option<[Point<f32>; POINTS]>,
}

fn paint_shape(
    bounds: Bounds<Pixels>,
    points: [Point<f32>; POINTS],
    color: Hsla,
    stroke_width: f32,
    filled: bool,
    window: &mut Window,
) {
    let unit = bounds.size.width / VIEWBOX;
    let at = |p: Point<f32>| bounds.origin + point(unit * p.x, unit * p.y);
    let points = points.map(at);
    // An `svg` element cuts off what passes its edges.
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        if filled {
            let mut shape = PathBuilder::fill();
            shape.add_polygon(&points, true);
            if let Ok(path) = shape.build() {
                let fill = linear_gradient(
                    135.,
                    linear_color_stop(color.opacity(0.95), 0.),
                    linear_color_stop(color.opacity(0.55), 1.),
                );
                window.paint_path(path, fill);
            }
            return;
        }
        let width = unit * stroke_width * VIEWBOX;
        for i in 0..POINTS {
            let mut edge = PathBuilder::stroke(width);
            edge.add_polygon(&[points[i], points[(i + 1) % POINTS]], false);
            if let Ok(path) = edge.build() {
                window.paint_path(path, color);
            }
            let mut join = PathBuilder::fill();
            join.add_polygon(&arc_points(points[i], width / 2., 0., TAU), true);
            if let Ok(path) = join.build() {
                window.paint_path(path, color);
            }
        }
    });
}

impl RenderOnce for MorphingShapeLoader {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let color = self.color.unwrap_or_else(|| {
            if theme.is_dark() {
                rgb(0xfafafa).into()
            } else {
                rgb(0x0a0a0a).into()
            }
        });
        let text = theme.text_primary;
        let state = window.use_keyed_state(child_id(&self.id, "shape"), cx, |_, _| MorphState {
            index: 0,
            changed: Instant::now(),
            from: None,
        });

        let count = self.shapes.len();
        let step = Duration::from_secs_f32((self.duration + self.hold_duration).max(0.));
        let shape = |index: usize| shape_points(self.shapes.get(index).copied().unwrap_or(ShapeKind::Circle));
        let points = state.update(cx, |state, _| {
            let last = count.saturating_sub(1);
            let moving = count > 1 && (self.looping || state.index < last);
            if moving && state.changed.elapsed() >= step {
                state.from = Some(shape(state.index));
                state.index = (state.index + 1) % count;
                state.changed = Instant::now();
            }
            let target = shape(state.index.min(last));
            let progress = if self.duration > 0. {
                (state.changed.elapsed().as_secs_f32() / self.duration).min(1.)
            } else {
                1.
            };
            let eased = EASE.apply(progress);
            match state.from {
                Some(from) if progress < 1. => std::array::from_fn(|i| {
                    point(lerp(from[i].x, target[i].x, eased), lerp(from[i].y, target[i].y, eased))
                }),
                _ => target,
            }
        });
        let still = {
            let state = state.read(cx);
            count <= 1
                || (!self.looping && state.index + 1 >= count && state.changed.elapsed().as_secs_f32() >= self.duration)
        };
        if !still {
            window.request_animation_frame();
        }

        let stroke_width = self.stroke_width;
        let filled = self.filled;
        let mut root = div()
            .id(self.id)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .size(self.size)
            .text_color(text);
        root.style().refine(&self.style);
        root.child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| paint_shape(bounds, points, color, stroke_width, filled, window),
            )
            .size(self.size)
            .flex_none(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_put_their_points_where_easyui_does() {
        let square = shape_points(ShapeKind::Square);
        // The corners on the axes are √2 times as far as the ones between them.
        assert!((square[0].y - (50. - 36. * 2f32.sqrt())).abs() < 1e-3);
        assert!((square[1].x - (50. + 36. * FRAC_PI_4.cos())).abs() < 1e-3);

        let star = shape_points(ShapeKind::Star);
        let distance = |p: Point<f32>| ((p.x - 50.).powi(2) + (p.y - 50.).powi(2)).sqrt();
        let far: Vec<bool> = star.iter().map(|p| distance(*p) > 30.).collect();
        assert_eq!(far, [true, false, true, false, false, true, false, true]);

        let triangle = shape_points(ShapeKind::Triangle);
        assert!((distance(triangle[0]) - 36. * 0.56).abs() < 1e-3);
    }
}
