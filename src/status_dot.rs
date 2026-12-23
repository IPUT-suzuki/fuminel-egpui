//! A small dot that tells a state by its color, and beats between two colors while something is going on. It is not
//! one of EasyUI's components; it was drawn for Fuminel's writing screen.
//!
//! [`crate::Badge`]'s own dot sends out a ring instead. To put this one in a badge, give it to
//! [`Badge::dot_element`](crate::Badge::dot_element).

use gpui::{AnimationExt, App, ElementId, Hsla, IntoElement, RenderOnce, Window, div, prelude::*, px};

use crate::motion::{Easing, Tween, keyframes, mix};

/// How long a beat takes, in seconds.
const BEAT: f32 = 1.6;
/// How many times a second a beating dot is painted. It only fades, and each time paints the view it is in again.
const FPS: f32 = 15.;

/// A small dot that tells a state by its color.
#[derive(IntoElement)]
pub struct StatusDot {
    id: ElementId,
    color: Hsla,
    beat: Option<Hsla>,
}

impl StatusDot {
    /// A still dot of this color.
    pub fn new(id: impl Into<ElementId>, color: impl Into<Hsla>) -> Self {
        Self {
            id: id.into(),
            color: color.into(),
            beat: None,
        }
    }

    /// Makes the dot go to this color and back, over and over. For a light that dims, give a fainter color.
    pub fn beat(mut self, to: impl Into<Hsla>) -> Self {
        self.beat = Some(to.into());
        self
    }
}

impl RenderOnce for StatusDot {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let color = self.color;
        let dot = div().flex_none().size(px(8.)).rounded_full().bg(color);
        match self.beat {
            None => dot.into_any_element(),
            Some(other) => dot
                .with_animation(
                    self.id,
                    Tween::new(BEAT, Easing::Linear).animation().repeat().with_max_fps(FPS),
                    move |dot, t| {
                        let t = keyframes(&[0., 1., 0.], t, Easing::CubicBezier(0.4, 0., 0.6, 1.));
                        dot.bg(mix(color, other, t))
                    },
                )
                .into_any_element(),
        }
    }
}
