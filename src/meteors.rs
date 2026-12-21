//! EasyUI's Meteors (<https://easyui.site/components/meteors>).
//!
//! ## EasyUI との違い
//!
//! - CSS の `@keyframes`（`rotate(angle) translateX(-600px)`）は、毎フレーム `canvas` に、回した位置で流れ星の頭と
//!   尾を描いて代えた
//! - `prefers-reduced-motion` で流れ星を消す動きは無い（GPUI はこの設定を読めない）

use web_time::Instant;

use gpui::{
    AnyElement, App, ElementId, Hsla, IntoElement, ParentElement, RenderOnce, Styled, Window, canvas, div, rgb,
};

use crate::canvas_2d;
use crate::vector::{self, Affine, P, Paint};

/// A shower of meteors streaking across its parent: put it first in a parent that is `relative()` and clips its
/// content, and it fills the parent behind the parent's other children.
///
/// ```no_run
/// use egpui::Meteors;
/// use gpui::{ParentElement, Styled};
/// # fn view() -> impl gpui::IntoElement {
/// gpui::div()
///     .relative()
///     .overflow_hidden()
///     .size_64()
///     .child(Meteors::new("meteors").number(25))
/// # }
/// ```
#[derive(IntoElement)]
pub struct Meteors {
    id: ElementId,
    number: usize,
    color: Hsla,
    trail_color: Hsla,
    tail_length: f32,
    angle: f32,
    min_delay: f32,
    max_delay: f32,
    min_duration: f32,
    max_duration: f32,
    children: Vec<AnyElement>,
}

impl Meteors {
    /// Twenty slate meteors flying at 215°. `id` keeps each meteor's start from one frame to the next.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            number: 20,
            color: rgb(0x94a3b8).into(),
            trail_color: rgb(0x64748b).into(),
            tail_length: 60.,
            angle: 215.,
            min_delay: 0.2,
            max_delay: 1.2,
            min_duration: 2.,
            max_duration: 8.,
            children: Vec::new(),
        }
    }

    /// How many meteors fly at once.
    pub fn number(mut self, number: usize) -> Self {
        self.number = number;
        self
    }

    /// The color of each meteor's head and of its glow.
    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = color.into();
        self
    }

    /// The color the tail fades from.
    pub fn trail_color(mut self, color: impl Into<Hsla>) -> Self {
        self.trail_color = color.into();
        self
    }

    /// The length of each tail, in pixels.
    pub fn tail_length(mut self, length: f32) -> Self {
        self.tail_length = length;
        self
    }

    /// The angle of the flight, in degrees.
    pub fn angle(mut self, degrees: f32) -> Self {
        self.angle = degrees;
        self
    }

    /// The shortest wait, in seconds, before a meteor first flies.
    pub fn min_delay(mut self, seconds: f32) -> Self {
        self.min_delay = seconds;
        self
    }

    /// The longest wait, in seconds, before a meteor first flies.
    pub fn max_delay(mut self, seconds: f32) -> Self {
        self.max_delay = seconds;
        self
    }

    /// The shortest flight, in seconds.
    pub fn min_duration(mut self, seconds: f32) -> Self {
        self.min_duration = seconds;
        self
    }

    /// The longest flight, in seconds.
    pub fn max_duration(mut self, seconds: f32) -> Self {
        self.max_duration = seconds;
        self
    }
}

impl ParentElement for Meteors {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Meteor {
    left: f32,
    delay: f32,
    duration: f32,
}

struct Shower {
    started: Instant,
    key: (usize, [u32; 4]),
    meteors: Vec<Meteor>,
}

impl Meteors {
    fn key(&self) -> (usize, [u32; 4]) {
        (
            self.number,
            [self.min_delay, self.max_delay, self.min_duration, self.max_duration].map(f32::to_bits),
        )
    }

    fn scatter(&self) -> Vec<Meteor> {
        (0..self.number)
            .map(|_| Meteor {
                left: (canvas_2d::random() * 800.).floor() - 200.,
                delay: ((canvas_2d::random() * (self.max_delay - self.min_delay) + self.min_delay) * 100.).round()
                    / 100.,
                duration: (canvas_2d::random() * (self.max_duration - self.min_duration) + self.min_duration).floor(),
            })
            .collect()
    }
}

/// Where a meteor is `elapsed` seconds after the shower began: the transform of its 2px head box (left at `left`,
/// top at 0), and its opacity.
fn place(meteor: Meteor, angle: f32, elapsed: f32) -> (Affine, f32) {
    let at_rest = Affine::translate(meteor.left, 0.);
    let t = elapsed - meteor.delay;
    if t < 0. || meteor.duration <= 0. {
        // Before its delay a CSS animation leaves the element untransformed.
        return (at_rest, 1.);
    }
    let progress = (t / meteor.duration).fract();
    let opacity = if progress <= 0.7 {
        1.
    } else {
        1. - (progress - 0.7) / 0.3
    };
    // `rotate(angle) translateX(-600px * progress)` about the head's center.
    let transform = Affine::translate(-1., -1.)
        .then(Affine::translate(-600. * progress, 0.))
        .then(Affine::rotate(angle))
        .then(Affine::translate(1., 1.))
        .then(at_rest);
    (transform, opacity)
}

impl RenderOnce for Meteors {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = self.key();
        let state = window.with_id(self.id.clone(), |window| {
            window.use_keyed_state("shower", cx, |_, _| Shower {
                started: Instant::now(),
                key,
                meteors: self.scatter(),
            })
        });
        let (meteors, elapsed) = state.update(cx, |shower, _| {
            if shower.key != key {
                shower.key = key;
                shower.meteors = self.scatter();
            }
            (shower.meteors.clone(), shower.started.elapsed().as_secs_f32())
        });
        window.request_animation_frame();

        let (color, trail, tail, angle) = (self.color, self.trail_color, self.tail_length, self.angle);
        let ring: Hsla = gpui::white().opacity(0.12);
        let streaks = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let origin = vector::origin_of(bounds);
                let stops = [(0., trail), (1., trail.opacity(0.))];
                for &meteor in &meteors {
                    let (transform, opacity) = place(meteor, angle, elapsed);
                    let transform = transform.then(Affine::translate(origin.0, origin.1));
                    let head: P = transform.apply((1., 1.));
                    // `box-shadow: 0 0 8px 1px color` and the 1px ring, under the 2px head.
                    vector::glow(window, head, 2., 8., color.opacity(opacity));
                    canvas_2d::circle(window, canvas_2d::to_point(head), 2., ring.opacity(opacity));
                    canvas_2d::circle(window, canvas_2d::to_point(head), 1., color.opacity(opacity));
                    let (from, to) = (transform.apply((0., 1.)), transform.apply((tail, 1.)));
                    vector::stroke(
                        window,
                        &[from, to],
                        false,
                        1.,
                        Paint::Linear {
                            from,
                            to,
                            stops: &stops,
                        },
                        opacity,
                    );
                }
            },
        )
        .absolute()
        .inset_0();

        let content = (!self.children.is_empty()).then(|| {
            div()
                .relative()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .children(self.children)
        });

        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .child(streaks)
            .children(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The streak moves along the rotated x axis, so a sign wrong in the rotation sends it the other way.
    #[test]
    fn a_meteor_at_215_degrees_flies_down_and_right() {
        let meteor = Meteor {
            left: 0.,
            delay: 0.,
            duration: 2.,
        };
        let (start, _) = place(meteor, 215., 0.);
        let (later, opacity) = place(meteor, 215., 0.5);
        let (a, b) = (start.apply((1., 1.)), later.apply((1., 1.)));
        assert!(b.0 > a.0 && b.1 > a.1, "{a:?} -> {b:?}");
        assert_eq!(opacity, 1.);
        let (_, fading) = place(meteor, 215., 1.7);
        assert!(fading < 1. && fading > 0.);
    }
}
