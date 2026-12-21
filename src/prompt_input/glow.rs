//! The soft glow behind the composer while a reply streams: its opacity breathes between 35% and 70% every 2.4s, and
//! fades out in 0.3s once the reply ends. It is a blurred conic gradient (`from 180deg`): the bottom blue, the left
//! teal, the top amber, the right pink.
//!
//! [`PromptGlow`] covers its parent (which must be `relative`) 4px beyond each side, so put it before the box it
//! glows behind.

use web_time::Instant;

use gpui::{
    App, Bounds, Corners, ElementId, Hsla, IntoElement, Pixels, RenderOnce, Styled, Window, canvas, div, point,
    prelude::*, px, size,
};

use crate::motion::{self, Easing, Tween};
use crate::pressable::child_id;
use crate::theme::gaussian_shadow;

/// How a [`PromptGlow`] is painted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PromptGlowStyle {
    /// One blurred shadow on each side, in the gradient's color there (EasyUI's glow, as GPUI blurs no gradient).
    Shadows,
    /// The glow cut in tiles, each painted as a blurred shadow of the gradient's color in its direction: the colors run
    /// into one another round the corners, as the gradient's do.
    Gradient,
}

/// The colors of a [`PromptGlow`].
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct PromptGlowColors {
    /// The color at the bottom, the left, the top and the right, with the alpha they have at full opacity.
    pub stops: [Hsla; 4],
}

/// The sizes and motions of a [`PromptGlow`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct PromptGlowMetrics {
    /// How the glow is painted.
    pub style: PromptGlowStyle,
    /// How far it stands out from its parent, each side.
    pub out: f32,
    /// How round its corners are.
    pub radius: f32,
    /// The blur (`blur-xl`: 24px).
    pub blur: f32,
    /// The opacity it rests at while it glows, and the one it breathes up to.
    pub rest: f32,
    /// The opacity it breathes up to.
    pub high: f32,
    /// The time a breath takes, in seconds.
    pub round: f32,
    /// How it fades out once the glow ends.
    pub fade: Tween,
    /// About how large a part of the glow is painted in one color (`Gradient`).
    pub tile: f32,
}

type Edit<T> = Box<dyn Fn(&mut T)>;

/// The glow. See the [module](self).
#[derive(IntoElement)]
pub struct PromptGlow {
    id: ElementId,
    active: bool,
    colors: Option<Edit<PromptGlowColors>>,
    metrics: Option<Edit<PromptGlowMetrics>>,
}

#[derive(Clone, Copy)]
enum State {
    Off,
    Breathing(Instant),
    Fading { from: f32, since: Instant },
}

impl PromptGlow {
    /// A glow `id` tells apart from the others.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            active: false,
            colors: None,
            metrics: None,
        }
    }

    /// Whether it glows: while a reply streams. It shows at once if it is first drawn glowing.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Changes the colors of the glow.
    pub fn colors(mut self, edit: impl Fn(&mut PromptGlowColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes the sizes and motions of the glow.
    pub fn metrics(mut self, edit: impl Fn(&mut PromptGlowMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }
}

fn rgba(color: u32, alpha: u32) -> Hsla {
    Hsla::from(gpui::rgb(color)).opacity(alpha as f32 / 255.)
}

/// `from` mixed with `to`, `along` of the way, as a CSS gradient mixes them.
fn gradient(from: Hsla, to: Hsla, along: f32) -> Hsla {
    motion::mix_css(from, to, along)
}

/// The color of the gradient (`conic-gradient(from 180deg, …)` through `stops` and back to the first) in the direction
/// `(x, y)` from its middle, `y` down.
fn color_at(stops: [Hsla; 4], x: f32, y: f32) -> Hsla {
    let turn = (f32::atan2(x, -y) / std::f32::consts::TAU - 0.5).rem_euclid(1.);
    let at = turn * 4.;
    // `rem_euclid` rounds a turn just short of 0 up to 1.
    let index = (at as usize).min(3);
    gradient(stops[index], stops[(index + 1) % 4], at - index as f32)
}

/// The glow's opacity `t` of the way through a breath.
fn breathing(rest: f32, high: f32, t: f32) -> f32 {
    motion::keyframes(&[rest, high, rest], t, Easing::EASE_IN_OUT)
}

fn paint_gradient(
    bounds: Bounds<Pixels>,
    opacity: f32,
    stops: [Hsla; 4],
    metrics: PromptGlowMetrics,
    window: &mut Window,
) {
    if opacity <= 0. {
        return;
    }
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let columns = ((width / metrics.tile).ceil() as usize).max(1);
    let rows = ((height / metrics.tile).ceil() as usize).max(1);
    let tile = size(px(width / columns as f32), px(height / rows as f32));
    let round = px(metrics
        .radius
        .min(width / columns as f32 / 2.)
        .min(height / rows as f32 / 2.));
    let middle = bounds.center();
    for row in 0..rows {
        for column in 0..columns {
            let at = Bounds::new(
                bounds.origin + point(tile.width * column as f32, tile.height * row as f32),
                tile,
            );
            let from_middle = at.center() - middle;
            let color = color_at(stops, f32::from(from_middle.x), f32::from(from_middle.y)).opacity(opacity);
            let corner = |is: bool| if is { round } else { px(0.) };
            let (top, bottom, left, right) = (row == 0, row + 1 == rows, column == 0, column + 1 == columns);
            let corners = Corners {
                top_left: corner(top && left),
                top_right: corner(top && right),
                bottom_right: corner(bottom && right),
                bottom_left: corner(bottom && left),
            };
            window.paint_drop_shadows(at, corners, &[gaussian_shadow(0., 0., metrics.blur, 0., color)]);
        }
    }
}

impl RenderOnce for PromptGlow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut colors = PromptGlowColors {
            stops: [
                rgba(0x6d7cff, 0x55),
                rgba(0x34d1bf, 0x55),
                rgba(0xffb44c, 0x44),
                rgba(0xff6b8b, 0x44),
            ],
        };
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        let mut metrics = PromptGlowMetrics {
            style: PromptGlowStyle::Shadows,
            out: 4.,
            radius: 28.,
            blur: 24.,
            rest: 0.35,
            high: 0.7,
            round: 2.4,
            fade: Tween::new(0.3, Easing::EASE_IN_OUT),
            tile: 48.,
        };
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        let now = cx.background_executor().now();
        let state = window.use_keyed_state(child_id(&self.id, "state"), cx, |_, _| None::<State>);
        let current = state.update(cx, |state, _| {
            // The first time it is drawn, it rests where it is set and does not breathe.
            let next = match (*state, self.active) {
                (None, true) => State::Breathing(now),
                (None, false) => State::Off,
                (Some(State::Breathing(since)), true) => State::Breathing(since),
                (Some(_), true) => State::Breathing(now),
                (Some(State::Breathing(since)), false) => State::Fading {
                    from: breathing(
                        metrics.rest,
                        metrics.high,
                        (now.duration_since(since).as_secs_f32() / metrics.round).fract(),
                    ),
                    since: now,
                },
                (Some(other), false) => other,
            };
            *state = Some(next);
            next
        });
        let opacity = match current {
            State::Off => 0.,
            State::Breathing(since) => {
                window.request_animation_frame();
                breathing(
                    metrics.rest,
                    metrics.high,
                    (now.duration_since(since).as_secs_f32() / metrics.round).fract(),
                )
            }
            State::Fading { from, since } => {
                let t = now.duration_since(since).as_secs_f32() / metrics.fade.duration;
                if t >= 1. {
                    state.update(cx, |state, _| *state = Some(State::Off));
                    0.
                } else {
                    window.request_animation_frame();
                    motion::lerp(from, 0., metrics.fade.easing.apply(t))
                }
            }
        };
        let out = px(-metrics.out);
        let glow = div().absolute().top(out).left(out).right(out).bottom(out);
        match metrics.style {
            PromptGlowStyle::Shadows => {
                let [bottom, left, top, right] = colors.stops;
                glow.rounded(px(metrics.radius)).opacity(opacity).shadow(vec![
                    gaussian_shadow(0., 10., metrics.blur, -2., bottom),
                    gaussian_shadow(-10., 0., metrics.blur, -2., left),
                    gaussian_shadow(0., -10., metrics.blur, -2., top),
                    gaussian_shadow(10., 0., metrics.blur, -2., right),
                ])
            }
            PromptGlowStyle::Gradient => glow.child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, _| paint_gradient(bounds, opacity, colors.stops, metrics, window),
                )
                .size_full(),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stops() -> [Hsla; 4] {
        [gpui::red(), gpui::green(), gpui::blue(), gpui::black()]
    }

    // `conic-gradient(from 180deg, …)` starts at the bottom and turns through the left, the top and the right.
    #[test]
    fn the_gradient_starts_at_the_bottom_and_turns_through_the_left() {
        let at = |x: f32, y: f32| color_at(stops(), x, y);
        assert_eq!(at(0., 1.), gpui::red());
        assert_eq!(at(-1., 0.), gpui::green());
        assert_eq!(at(0., -1.), gpui::blue());
        assert_eq!(at(1., 0.), gpui::black());
    }

    #[test]
    fn a_breath_rises_to_its_high_and_comes_back() {
        assert_eq!(breathing(0.35, 0.7, 0.), 0.35);
        assert!((breathing(0.35, 0.7, 0.5) - 0.7).abs() < 1e-5);
        assert!((breathing(0.35, 0.7, 1.) - 0.35).abs() < 1e-5);
    }
}
