//! EasyUI's Scroll Velocity Text (<https://easyui.site/components/scrollvelocitytext>).
//!
//! ## EasyUI との違い
//!
//! - `letter-spacing` は `text::TrackedText` で代えた。元と同じく、字の間の分だけ箱が広がり、親の幅を越えると空白の後で
//!   折り返す。flex の行の中で 1 行の幅より縮めて折り返すには、GPUI の文と同じく `min_w_0` が要る
//! - `transform: scale3d` は、同じ文を文字の大きさに `scale` を掛けて、箱を `transform_origin` を中心に大きくした所に
//!   描いて代えた。並べるのは大きくする前の箱で、元の `transform` と同じく、周りの並びは動かない
//! - スクロールを読むのは、`scroll_container_ref` の代わりに [`ScrollVelocityText::scroll_handle`] で渡した要素。渡さない
//!   ときは、窓の `scroll` の代わりに、窓のどこかで回したホイールの量を読む
//! - `transform_origin` は CSS の文字列の代わりに、幅と高さに対する割合（0 から 1）で受ける
//! - `as`（HTML の要素の名前）と、`prefers-reduced-motion` で止まる動きは無い

use web_time::Instant;

use gpui::{
    App, DefiniteLength, ElementId, IntoElement, ParentElement, Refineable, RenderOnce, ScrollDelta, ScrollEvent,
    ScrollHandle, SharedString, StyleRefinement, Styled, Window, canvas, div, prelude::FluentBuilder, relative,
};

use crate::text::TrackedText;

/// Text that spreads its letters, grows and fades as its container scrolls down, and winds back as it scrolls up.
/// It holds where it is when the scrolling stops.
///
/// Its [`Styled`] methods restyle the text.
///
/// ```no_run
/// use egpui::ScrollVelocityText;
/// # fn view(scroll: &gpui::ScrollHandle) -> impl gpui::IntoElement {
/// ScrollVelocityText::new("headline", "BUILD SOMETHING GREAT")
///     .scroll_handle(scroll)
///     .max_letter_spacing(0.8)
/// # }
/// ```
#[derive(IntoElement)]
pub struct ScrollVelocityText {
    id: ElementId,
    text: SharedString,
    expand_distance: f32,
    intensity: f32,
    min_letter_spacing: f32,
    max_letter_spacing: f32,
    max_scale: f32,
    fade_start: f32,
    smoothing_ms: f32,
    transform_origin: (f32, f32),
    scroll_handle: Option<ScrollHandle>,
    style: StyleRefinement,
}

impl ScrollVelocityText {
    /// `text`, fully spread after 500px of scrolling down. `id` keeps its progress from one frame to the next.
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            expand_distance: 500.,
            intensity: 1.,
            min_letter_spacing: 0.,
            max_letter_spacing: 1.,
            max_scale: 1.6,
            fade_start: 0.4,
            smoothing_ms: 400.,
            transform_origin: (0.5, 0.5),
            scroll_handle: None,
            style: StyleRefinement::default(),
        }
    }

    /// How far, in pixels of scrolling down in one direction, it takes to spread fully and vanish.
    pub fn expand_distance(mut self, pixels: f32) -> Self {
        self.expand_distance = pixels;
        self
    }

    /// How much each scrolled pixel counts.
    pub fn intensity(mut self, intensity: f32) -> Self {
        self.intensity = intensity;
        self
    }

    /// The space after each letter at rest, in ems.
    pub fn min_letter_spacing(mut self, ems: f32) -> Self {
        self.min_letter_spacing = ems;
        self
    }

    /// The space after each letter fully spread, in ems.
    pub fn max_letter_spacing(mut self, ems: f32) -> Self {
        self.max_letter_spacing = ems;
        self
    }

    /// The scale fully spread (1 keeps the size).
    pub fn max_scale(mut self, scale: f32) -> Self {
        self.max_scale = scale;
        self
    }

    /// The progress (0 to 1) at which it starts fading; 1 or more never fades.
    pub fn fade_start(mut self, progress: f32) -> Self {
        self.fade_start = progress;
        self
    }

    /// How softly it glides to the scrolled progress: higher is heavier.
    pub fn smoothing_ms(mut self, milliseconds: f32) -> Self {
        self.smoothing_ms = milliseconds;
        self
    }

    /// The point it grows from, as shares of its width and height (0.5, 0.5 is the center).
    pub fn transform_origin(mut self, x: f32, y: f32) -> Self {
        self.transform_origin = (x, y);
        self
    }

    /// The scrolling element to follow: give it the same handle with `track_scroll`.
    pub fn scroll_handle(mut self, handle: &ScrollHandle) -> Self {
        self.scroll_handle = Some(handle.clone());
        self
    }
}

impl Styled for ScrollVelocityText {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

struct Progress {
    shown: f32,
    target: f32,
    last_y: Option<f32>,
    last_frame: Option<Instant>,
}

impl Progress {
    /// Adds a scroll of `dy` pixels (down is positive) to the target.
    fn scroll(&mut self, dy: f32, distance: f32, intensity: f32) {
        if dy != 0. {
            self.target = (self.target + dy / distance * intensity).clamp(0., 1.);
        }
    }

    /// Moves the shown progress toward the target; whether it still moves.
    fn step(&mut self, smoothing_ms: f32) -> bool {
        let now = Instant::now();
        let dt = self
            .last_frame
            .map_or(0., |last| now.duration_since(last).as_secs_f32().min(0.064));
        let diff = self.target - self.shown;
        if diff.abs() > 0.0003 {
            let lambda = 1000. / smoothing_ms * 3.5;
            self.shown += diff * (1. - (-lambda * dt).exp());
            self.last_frame = Some(now);
            true
        } else {
            self.shown = self.target;
            self.last_frame = None;
            false
        }
    }
}

/// The letter spacing (ems), the scale and the opacity at `progress`.
fn look(progress: f32, min_spacing: f32, max_spacing: f32, max_scale: f32, fade_start: f32) -> (f32, f32, f32) {
    let spacing = min_spacing + progress * (max_spacing - min_spacing);
    let scale = 1. + progress * (max_scale - 1.);
    let opacity = if fade_start >= 1. || progress <= fade_start {
        1.
    } else {
        (1. - (progress - fade_start) / (1. - fade_start)).max(0.)
    };
    (spacing, scale, opacity)
}

impl RenderOnce for ScrollVelocityText {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.with_id(self.id.clone(), |window| {
            window.use_keyed_state("progress", cx, |_, _| Progress {
                shown: 0.,
                target: 0.,
                last_y: None,
                last_frame: None,
            })
        });
        let distance = self.expand_distance.max(1.);
        let intensity = self.intensity.max(0.);
        let smoothing = self.smoothing_ms.max(20.);
        let handle = self.scroll_handle.clone();
        let progress = state.update(cx, |progress, _| {
            if let Some(handle) = &handle {
                let y = -f32::from(handle.offset().y);
                if let Some(last) = progress.last_y {
                    progress.scroll(y - last, distance, intensity);
                }
                progress.last_y = Some(y);
            }
            let moving = progress.step(smoothing);
            (progress.shown, moving)
        });
        let (shown, moving) = progress;
        // A scroll handle tells nothing when it scrolls: look again each frame.
        if moving || handle.is_some() {
            window.request_animation_frame();
        }

        let (spacing, scale, opacity) = look(
            shown,
            self.min_letter_spacing,
            self.max_letter_spacing,
            self.max_scale,
            self.fade_start,
        );
        let (origin_x, origin_y) = self.transform_origin;
        let mut text_style = window.text_style();
        text_style.refine(&self.style.text);
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        // A line height in pixels grows with the scale; a fraction of the font size follows the grown font.
        let line_height = match text_style.line_height {
            DefiniteLength::Absolute(length) => Some(length.to_pixels(window.rem_size()) * scale),
            DefiniteLength::Fraction(_) => None,
        };
        let wheel = handle.is_none().then(|| state.clone());
        let listener = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let Some(state) = &wheel else {
                    return;
                };
                let state = state.clone();
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if !phase.bubble() {
                        return;
                    }
                    let dy = match event.delta {
                        ScrollDelta::Pixels(delta) => -f32::from(delta.y),
                        ScrollDelta::Lines(delta) => -delta.y * f32::from(window.line_height()),
                    };
                    state.update(cx, |progress, cx| {
                        progress.scroll(dy, distance, intensity);
                        cx.notify();
                    });
                });
            },
        )
        .absolute()
        .inset_0();

        // The grown text breaks where the text at rest does, as its box and its letters grow alike.
        let grown = div()
            .absolute()
            .left(relative((1. - scale) * origin_x))
            .top(relative((1. - scale) * origin_y))
            .w(relative(scale))
            .h(relative(scale))
            .text_size(font_size * scale)
            .when_some(line_height, |grown, line_height| grown.line_height(line_height))
            .text_color(text_style.color.opacity(opacity))
            .child(TrackedText::new(self.text.clone(), spacing).wrap());

        // `inline-block`: as wide as its text, and no wider than its box.
        let mut element = div().relative().max_w_full();
        element.style().refine(&self.style);
        element
            .child(
                div()
                    .text_color(gpui::transparent_black())
                    .child(TrackedText::new(self.text, spacing).wrap()),
            )
            .child(grown)
            .child(listener)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_look_holds_opacity_until_the_fade_starts() {
        let (spacing, scale, opacity) = look(0.4, 0., 1., 1.6, 0.4);
        assert!((spacing - 0.4).abs() < 1e-5 && (scale - 1.24).abs() < 1e-5 && opacity == 1.);
        let (_, _, opacity) = look(0.7, 0., 1., 1.6, 0.4);
        assert!((opacity - 0.5).abs() < 1e-5);
        assert_eq!(look(1., 0., 1., 1.6, 1.).2, 1.);
    }

    #[test]
    fn scrolling_down_raises_the_target_and_up_lowers_it_within_bounds() {
        let mut progress = Progress {
            shown: 0.,
            target: 0.,
            last_y: None,
            last_frame: None,
        };
        progress.scroll(250., 500., 1.);
        assert!((progress.target - 0.5).abs() < 1e-5);
        progress.scroll(-1000., 500., 1.);
        assert_eq!(progress.target, 0.);
        progress.scroll(1000., 500., 1.2);
        assert_eq!(progress.target, 1.);
    }
}
