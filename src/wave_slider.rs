//! EasyUI's Wave Slider (<https://easyui.site/components/wave-slider>).
//!
//! ## Differences from EasyUI
//!
//! - `scaleY` stretches a bar with its round ends. Here a bar in the wake is drawn at its scaled height, and its ends
//!   stay half discs.
//! - `label` is kept, and nothing reads it out; the other `aria-*` are not set.
//! - `prefers-reduced-motion`, which turns the wake off, is not followed: GPUI has no such setting. Turn it off with
//!   `wake(0.)`. `className` is not offered.

use std::rc::Rc;
use web_time::Instant;

use gpui::{
    App, Bounds, Corners, ElementId, Entity, FontWeight, Hsla, IntoElement, KeyDownEvent, MouseButton, ParentElement,
    Pixels, RenderOnce, ScrollEvent, ScrollSource, SharedString, Styled, TouchPhase, Window, canvas, div, fill, point,
    prelude::*, px, relative, size,
};

use crate::card_canvas::{Align, Text, hex, hexa, indexed_key, key, text_width};
use crate::focus::{is_focus_visible, keyed_focus, outline};
use crate::layout::Measured;
use crate::motion::{self, Tween};
use crate::pointer;
use crate::tailwind::{NEUTRAL_100, NEUTRAL_400, NEUTRAL_900, TailwindText};
use crate::text::TrackedText;
use crate::theme::ActiveTheme;

type ChangeHandler = Rc<dyn Fn(&f32, &mut Window, &mut App) + 'static>;
type Format = Rc<dyn Fn(f32) -> SharedString + 'static>;

/// EasyUI's other name for [`WaveSlider`].
pub type WakeSlider = WaveSlider;

/// A slider without a thumb: a row of thin bars, solid up to the value and faint after it, with the value beside
/// them. A fast drag raises every bar it passes into a wake that settles back.
///
/// ```no_run
/// use egpui::WaveSlider;
/// # fn view() -> impl gpui::IntoElement {
/// WaveSlider::new("volume").on_change(|value, _, _| println!("{value}"))
/// # }
/// ```
#[derive(IntoElement)]
pub struct WaveSlider {
    id: ElementId,
    value: Option<f32>,
    default_value: f32,
    min: f32,
    max: f32,
    step: f32,
    bars: usize,
    wake: f32,
    show_value: bool,
    format_value: Option<Format>,
    on_change: Option<ChangeHandler>,
    on_change_end: Option<ChangeHandler>,
    label: SharedString,
    disabled: bool,
}

impl WaveSlider {
    /// 36 bars from 0 to 100 in steps of 1, at 50, keeping its own value. `id` tells it apart from the other elements
    /// of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            value: None,
            default_value: 50.,
            min: 0.,
            max: 100.,
            step: 1.,
            bars: 36,
            wake: 60.,
            show_value: true,
            format_value: None,
            on_change: None,
            on_change_end: None,
            label: "Value".into(),
            disabled: false,
        }
    }

    /// The value, kept by the parent: change it in [`WaveSlider::on_change`] (`value`).
    pub fn value(mut self, value: f32) -> Self {
        self.value = Some(value);
        self
    }

    /// The value the slider starts at when it keeps its own (`defaultValue`).
    pub fn default_value(mut self, value: f32) -> Self {
        self.default_value = value;
        self
    }

    /// The smallest value.
    pub fn min(mut self, min: f32) -> Self {
        self.min = min;
        self
    }

    /// The largest value.
    pub fn max(mut self, max: f32) -> Self {
        self.max = max;
        self
    }

    /// The values the slider stops at, from `min`.
    pub fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    /// How many bars make the track, from 12 to 64.
    pub fn bars(mut self, bars: usize) -> Self {
        self.bars = bars;
        self
    }

    /// How high the wake rises, from 0 (none) to 100.
    pub fn wake(mut self, wake: f32) -> Self {
        self.wake = wake;
        self
    }

    /// Whether the value is shown beside the bars (`showValue`).
    pub fn show_value(mut self, show: bool) -> Self {
        self.show_value = show;
        self
    }

    /// The text of the value beside the bars, which is the value rounded to a whole number when not given
    /// (`formatValue`).
    pub fn format_value<T: Into<SharedString>>(mut self, format: impl Fn(f32) -> T + 'static) -> Self {
        self.format_value = Some(Rc::new(move |value| format(value).into()));
        self
    }

    /// Runs `handler` with the new value each time the user changes it (`onChange`).
    pub fn on_change(mut self, handler: impl Fn(&f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` with the value when a drag ends (`onChangeEnd`).
    pub fn on_change_end(mut self, handler: impl Fn(&f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change_end = Some(Rc::new(handler));
        self
    }

    /// What the slider sets, for those who cannot see it.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    /// Dims the slider and stops it from changing.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// The height of a bar at rest.
const HEIGHT: f32 = 20.;
/// The width of a bar.
const BAR: f32 = 3.;
/// The gap between two bars.
const GAP: f32 = 4.;
/// How much taller a bar is at the top of the wake: 2.6 times its height.
const RISE: f32 = 1.6;

/// What stays the same between two values of a slider: its ends and its step.
#[derive(Clone, Copy, Debug)]
struct Range {
    min: f32,
    max: f32,
    step: f32,
}

impl Range {
    fn span(&self) -> f32 {
        self.max - self.min
    }

    /// EasyUI's `safeStep`.
    fn step(&self) -> f32 {
        if self.step > 0. { self.step } else { 1. }
    }

    /// EasyUI's `snapValue`: the nearest step from `min`, to 6 decimals, within the ends.
    fn snap(&self, raw: f32) -> f32 {
        if self.span() <= 0. {
            return self.min;
        }
        let (min, max, step) = (f64::from(self.min), f64::from(self.max), f64::from(self.step()));
        let raw = f64::from(raw).clamp(min, max);
        let stepped = ((raw - min) / step).round() * step + min;
        ((stepped.clamp(min, max) * 1e6).round() / 1e6) as f32
    }

    /// Where `value` is between the ends, from 0 to 1.
    fn fraction(&self, value: f32) -> f32 {
        if self.span() > 0. {
            ((value - self.min) / self.span()).clamp(0., 1.)
        } else {
            0.
        }
    }
}

/// The last bar up to `fraction` of `count` bars.
fn bar_at(fraction: f32, count: usize) -> usize {
    (fraction * (count - 1) as f32).round() as usize
}

/// How high a bar passed at `speed` (px a second) rises, from 0 to 1 at the default `wake` of 60.
fn push(speed: f32, wake: f32) -> f32 {
    (1. - (-speed / 900.).exp()) * (wake.clamp(0., 100.) / 60.)
}

struct WaveState {
    /// The value of a slider that keeps its own.
    own: f32,
    /// The value last drawn or reported.
    value: f32,
    /// The fraction last drawn, to see it change.
    drawn: f32,
    /// How high each bar stands in the wake.
    energy: Vec<f32>,
    /// Where the last change left the slider, from 0 to 1, not snapped to a step while dragging.
    at: f32,
    down: bool,
    /// Whether a finger is dragging along the bars.
    touched: bool,
    last_x: Pixels,
    last_time: Instant,
    /// The drag's speed in px a second, smoothed.
    speed: f32,
    /// When the wake was last stepped, while it runs.
    running: Option<Instant>,
}

impl WaveState {
    /// Starts a drag at `x`.
    fn hold(&mut self, x: Pixels, now: Instant) {
        self.last_x = x;
        self.last_time = now;
        self.speed = 0.;
    }

    /// Moves the drag to `x`, and returns its speed.
    fn drag(&mut self, x: Pixels, now: Instant) -> f32 {
        let dt = now.saturating_duration_since(self.last_time).as_secs_f32().max(0.008);
        let speed = f32::from(x - self.last_x).abs() / dt;
        // Smoothed, so that one uneven frame is not taken for a fast drag.
        self.speed = self.speed * 0.5 + speed * 0.5;
        self.last_x = x;
        self.last_time = now;
        self.speed
    }

    /// One step of the wake: each bar falls back, and it runs on while one stands or the bars are held.
    fn step(&mut self, now: Instant) -> bool {
        let Some(before) = self.running else {
            return false;
        };
        let dt = now.saturating_duration_since(before).as_secs_f32().min(0.05);
        let fall = (-dt * 6.5).exp();
        let mut live = false;
        for energy in &mut self.energy {
            *energy *= fall;
            if *energy < 0.002 {
                *energy = 0.;
            } else {
                live = true;
            }
        }
        let runs = live || self.down || self.touched;
        self.running = runs.then_some(now);
        runs
    }
}

/// What the slider's listeners move it with.
#[derive(Clone)]
struct Slide {
    state: Entity<WaveState>,
    range: Range,
    wake: f32,
    controlled: bool,
    on_change: Option<ChangeHandler>,
}

impl Slide {
    /// EasyUI's `to`: moves the value to `fraction`, waking every bar it passes.
    fn to(&self, fraction: f32, speed: f32, window: &mut Window, cx: &mut App) {
        let fraction = if fraction.is_nan() { 0. } else { fraction.clamp(0., 1.) };
        let now = cx.background_executor().now();
        let next = self.range.snap(self.range.min + fraction * self.range.span());
        let changed = self.state.update(cx, |state, cx| {
            let count = state.energy.len();
            let (a, b) = (bar_at(state.at, count), bar_at(fraction, count));
            state.at = fraction;
            let push = push(speed, self.wake);
            for energy in &mut state.energy[a.min(b)..=a.max(b)] {
                *energy = energy.max(push);
            }
            if push > 0. && state.running.is_none() {
                state.running = Some(now);
            }
            let changed = next != state.value;
            if changed {
                state.value = next;
                if !self.controlled {
                    state.own = next;
                }
            }
            cx.notify();
            changed
        });
        if changed && let Some(on_change) = &self.on_change {
            on_change(&next, window, cx);
        }
    }
}

impl RenderOnce for WaveSlider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let count = self.bars.clamp(12, 64);
        let range = Range {
            min: self.min,
            max: self.max,
            step: self.step,
        };
        let disabled = self.disabled;
        let now = cx.background_executor().now();
        let theme = cx.theme().clone();

        let state = window.use_keyed_state(key(&id, "state"), cx, |_, _| {
            let own = range.snap(self.default_value);
            let value = self.value.map_or(own, |value| range.snap(value));
            WaveState {
                own,
                value,
                drawn: range.fraction(value),
                energy: vec![0.; count],
                at: range.fraction(value),
                down: false,
                touched: false,
                last_x: px(0.),
                last_time: now,
                speed: 0.,
                running: None,
            }
        });
        let (value, fraction, energy, running) = state.update(cx, |state, _| {
            let value = range.snap(self.value.unwrap_or(state.own));
            let fraction = range.fraction(value);
            state.value = value;
            if state.drawn != fraction {
                state.drawn = fraction;
                if !state.down && !state.touched {
                    state.at = fraction;
                }
            }
            if state.energy.len() != count {
                state.energy = vec![0.; count];
            }
            let running = state.step(now);
            (value, fraction, state.energy.clone(), running)
        });
        if running {
            window.request_animation_frame();
        }

        let (lit, faint, ink) = if theme.is_dark() {
            (hex(NEUTRAL_100), hexa(0xffffff, 0.25), hexa(NEUTRAL_100, 0.75))
        } else {
            (hex(NEUTRAL_900), hexa(NEUTRAL_900, 0.25), hexa(NEUTRAL_900, 0.75))
        };
        let last = bar_at(fraction, count);
        let bars: Vec<(f32, Hsla)> = energy
            .iter()
            .enumerate()
            .map(|(i, energy)| {
                let target = if fraction > 0. && i <= last { lit } else { faint };
                // `transition-colors duration-150`
                let color = motion::transition_color(window, cx, indexed_key(&id, "bar", i), target, Tween::TAILWIND);
                (HEIGHT * (1. + energy * RISE), color)
            })
            .collect();

        let focus = keyed_focus(window, cx, key(&id, "focus"), !disabled);
        let ring = is_focus_visible(&focus, window, cx);
        let track = Measured::new(window, cx, key(&id, "track"));
        let slide = Slide {
            state: state.clone(),
            range,
            wake: self.wake,
            controlled: self.value.is_some(),
            on_change: self.on_change,
        };

        let fraction_at = {
            let track = track.clone();
            move |x: Pixels, state: &Entity<WaveState>, cx: &App| {
                let bounds = track.bounds_or_default(cx);
                if bounds.size.width <= px(0.) {
                    return state.read(cx).at;
                }
                (x - bounds.left()) / bounds.size.width
            }
        };
        let following = (state.read(cx).down && !disabled).then(|| {
            let (moving, moved) = (slide.clone(), state.clone());
            let fraction_at = fraction_at.clone();
            let (released, on_change_end) = (state.clone(), self.on_change_end.clone());
            pointer::follow(
                move |event, window, cx| {
                    let x = event.position.x;
                    let now = cx.background_executor().now();
                    // GPUI also sends a move to where the pointer already is, which a browser does not.
                    if x == moved.read(cx).last_x {
                        return;
                    }
                    let speed = moved.update(cx, |state, _| state.drag(x, now));
                    moving.to(fraction_at(x, &moved, cx), speed, window, cx);
                },
                move |_, window, cx| {
                    let value = released.update(cx, |state, cx| {
                        state.down = false;
                        cx.notify();
                        state.value
                    });
                    if let Some(on_change_end) = &on_change_end {
                        on_change_end(&value, window, cx);
                    }
                },
            )
        });

        // A finger's drag comes as a scroll that keeps to one direction: along the bars it moves the value, and up or
        // down it is left to the page.
        let on_pan = {
            let (panned, fraction_at) = (slide.clone(), fraction_at.clone());
            let on_change_end = self.on_change_end.clone();
            move |event: &ScrollEvent, window: &mut Window, cx: &mut App| {
                let along = event.delta.pixel_delta(window.line_height(), window.viewport_size()).x;
                if event.source != ScrollSource::Touch {
                    return;
                }
                if along != px(0.) {
                    // Also what is left of a quick drag after the finger is lifted, which would move the page.
                    cx.stop_propagation();
                }
                let now = cx.background_executor().now();
                if event.touch_phase == TouchPhase::Started && along != px(0.) {
                    panned.state.update(cx, |state, _| {
                        state.touched = true;
                        state.hold(event.position.x, now);
                    });
                }
                if !panned.state.read(cx).touched {
                    return;
                }
                if along != px(0.) {
                    let (x, speed) = panned.state.update(cx, |state, _| {
                        let x = state.last_x + along;
                        (x, state.drag(x, now))
                    });
                    panned.to(fraction_at(x, &panned.state, cx), speed, window, cx);
                }
                if matches!(event.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                    let value = panned.state.update(cx, |state, cx| {
                        state.touched = false;
                        cx.notify();
                        state.value
                    });
                    if let Some(on_change_end) = &on_change_end {
                        on_change_end(&value, window, cx);
                    }
                }
            }
        };

        let (pressed, keys) = (slide.clone(), slide);
        let track = div()
            .id(id)
            .track_focus(&focus)
            .relative()
            .flex_none()
            .w(px(count as f32 * (BAR + GAP) - GAP))
            .h(px(HEIGHT * (1. + RISE)))
            .map(|track| {
                if disabled {
                    track.cursor_not_allowed()
                } else {
                    track.cursor_pointer()
                }
            })
            .when(!disabled, |track| {
                track
                    .on_scroll(on_pan)
                    .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                        // `event.preventDefault()`: a press does not move the focus.
                        window.prevent_default();
                        let now = cx.background_executor().now();
                        pressed.state.update(cx, |state, _| {
                            state.down = true;
                            state.hold(event.position.x, now);
                        });
                        let fraction = fraction_at(event.position.x, &pressed.state, cx);
                        pressed.to(fraction, 0., window, cx);
                    })
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let modifiers = event.keystroke.modifiers;
                        if modifiers.control || modifiers.alt || modifiers.platform || modifiers.function {
                            return;
                        }
                        let one = range.step();
                        let step = if modifiers.shift { one * 10. } else { one };
                        let next = match event.keystroke.key.as_str() {
                            "right" | "up" => value + step,
                            "left" | "down" => value - step,
                            "pageup" => value + one * 10.,
                            "pagedown" => value - one * 10.,
                            "home" => range.min,
                            "end" => range.max,
                            _ => return,
                        };
                        cx.stop_propagation();
                        // A key press is a small, quick step, with a little wake.
                        keys.to(range.fraction(next), 600., window, cx);
                    })
            })
            .child(track.probe())
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| paint_bars(window, bounds, &bars),
                )
                .absolute()
                .inset_0(),
            )
            // `rounded-md focus-visible:ring-2`
            .when(ring, |track| {
                let color = if theme.is_dark() {
                    hexa(0xffffff, 0.4)
                } else {
                    hexa(NEUTRAL_400, 0.7)
                };
                track.child(outline(theme.rounded_md(), 2., 0., color))
            })
            .children(following);

        let reading = self.show_value.then(|| {
            let text = match &self.format_value {
                Some(format) => format(value),
                None => format!("{}", value.round() as i64).into(),
            };
            // `min-w-[3ch]`: a `ch` is as wide as the font's "0".
            let zero = Text {
                text: "0".into(),
                family: theme.font_sans.clone(),
                weight: FontWeight::MEDIUM,
                size: 14.,
                color: ink,
                align: Align::Start,
            };
            div()
                .min_w(px(3. * text_width(window, &zero)))
                .text_size(px(14.))
                .line_height(relative(1.5))
                .font_weight(FontWeight::MEDIUM)
                .tw_tabular_nums()
                .text_color(ink)
                .child(TrackedText::new(text, -0.01))
        });

        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_4()
            .p_4()
            .when(disabled, |slider| slider.opacity(0.45))
            .child(track)
            .children(reading)
    }
}

/// The bars, each at its height and color, in the middle of the track's height.
fn paint_bars(window: &mut Window, bounds: Bounds<Pixels>, bars: &[(f32, Hsla)]) {
    let middle = bounds.center().y;
    for (i, &(height, color)) in bars.iter().enumerate() {
        let origin = point(bounds.left() + px(i as f32 * (BAR + GAP)), middle - px(height / 2.));
        let mut bar = fill(Bounds::new(origin, size(px(BAR), px(height))), color);
        bar.corner_radii = Corners::all(px(BAR / 2.));
        window.paint_quad(bar);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn values_snap_to_the_steps() {
        let range = Range {
            min: 0.,
            max: 1.,
            step: 0.1,
        };
        assert_eq!(range.snap(0.34), 0.3);
        assert_eq!(range.snap(7.), 1.);
        // Steps count from `min`, and the last one may fall past `max`.
        let range = Range {
            min: 5.,
            max: 20.,
            step: 10.,
        };
        assert_eq!(range.snap(9.), 5.);
        assert_eq!(range.snap(19.), 15.);
        assert_eq!(range.snap(20.), 20.);
        assert_eq!(range.fraction(12.5), 0.5);
        let empty = Range {
            min: 3.,
            max: 3.,
            step: 1.,
        };
        assert_eq!((empty.snap(9.), empty.fraction(3.)), (3., 0.));
    }

    #[test]
    fn half_the_range_lights_half_the_bars() {
        // easyui.site draws 19 of its 36 bars solid at 50.
        assert_eq!(bar_at(0.5, 36) + 1, 19);
        assert_eq!((bar_at(0., 36), bar_at(1., 36)), (0, 35));
    }

    #[test]
    fn the_wake_settles_and_stops() {
        assert_eq!(push(0., 60.), 0.);
        assert!((push(900., 60.) - 0.632_12).abs() < 1e-4);
        assert!((push(1e6, 100.) - 100. / 60.).abs() < 1e-4);
        let start = Instant::now();
        let mut state = WaveState {
            own: 0.,
            value: 0.,
            drawn: 0.,
            energy: vec![1., 0.],
            at: 0.,
            down: false,
            touched: false,
            last_x: px(0.),
            last_time: start,
            speed: 0.,
            running: Some(start),
        };
        let mut now = start;
        let mut frames = 0;
        loop {
            now += Duration::from_millis(10);
            frames += 1;
            if !state.step(now) {
                break;
            }
        }
        // e^(-6.5 t) falls below 0.002 at t = 0.956.
        assert_eq!(frames, 96);
        assert_eq!(state.energy, [0., 0.]);
        assert!(state.running.is_none());
    }
}
