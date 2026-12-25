//! EasyUI's Torque Dial (<https://easyui.site/components/torque-dial>).
//!
//! ## EasyUI との違い
//!
//! - フォーカスとキー操作（矢印・Home・End）のために、`Entity`（[`Render`]）です。
//!   `cx.new(|cx| TorqueDial::new(48., cx).unit("%"))` で作ります
//! - EasyUI の `value` は親だけが持ち、`onChange` で親が書き換えます。ここではダイアルが値を持ち、回すと自分の値を
//!   変えてから [`TorqueDial::on_change`] で知らせます。親は [`TorqueDial::set_value`] で書き換えられます
//! - 手を離したあとの惰性は、EasyUI と同じく描くたびに（`requestAnimationFrame` の 1 回ごとに）0.92 倍に弱めます。
//!   EasyUI と同じく、画面の書き換えの速さ（この Mac では 1 秒に約 120 回）で止まるまでの時間が変わります
//! - 目盛りの弧とつまみの印は `canvas` で描いています。印の小さな影（`shadow-xs`）はありません

use std::rc::Rc;

use gpui::{
    App, Bounds, Context, ElementId, FocusHandle, Focusable, FontWeight, Hsla, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, ParentElement, PathBuilder, Pixels, Point, Render, ScrollEvent, SharedString, Styled, Window,
    canvas, div, point, prelude::*, px, rgb,
};

use crate::canvas_2d;
use crate::focus;
use crate::layout;
use crate::motion::{self, Easing, Spring, Transition, Tween};
use crate::pointer;
use crate::pressable::{self, child_id};
use crate::tailwind::TailwindShadow;
use crate::tailwind::TailwindText;
use crate::text::TrackedText;
use crate::theme::{ActiveTheme, shadow};

/// Tailwind's `tracking-tight`, in em.
const TRACKING_TIGHT: f32 = -0.025;

type ChangeHandler = Rc<dyn Fn(&f32, &mut Window, &mut App) + 'static>;
type EndHandler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// A rotary knob over a 270° gauge, turned by dragging around it (with momentum), the wheel or the keys.
///
/// ```no_run
/// use egpui::TorqueDial;
/// # fn view(cx: &mut gpui::App) -> gpui::Entity<TorqueDial> {
/// use gpui::AppContext as _;
/// cx.new(|cx| TorqueDial::new(48., cx).unit("%").label("Master Output Gain"))
/// # }
/// ```
pub struct TorqueDial {
    focus_handle: FocusHandle,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    on_change: Option<ChangeHandler>,
    on_change_end: Option<EndHandler>,
    label: SharedString,
    show_value: bool,
    size: f32,
    disabled: bool,
    momentum: bool,
    unit: SharedString,

    bounds: Bounds<Pixels>,
    dragging: bool,
    last_angle: f32,
    last_position: Option<Point<Pixels>>,
    velocity: f32,
    /// The velocity, in degrees a frame, while the dial coasts after a release.
    coasting: Option<f32>,
}

impl TorqueDial {
    /// A 120px dial from 0 to 100 in steps of 1, at `value`.
    pub fn new(value: f32, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            value,
            min: 0.,
            max: 100.,
            step: 1.,
            on_change: None,
            on_change_end: None,
            label: "Dial control".into(),
            show_value: true,
            size: 120.,
            disabled: false,
            momentum: true,
            unit: SharedString::default(),
            bounds: Bounds::default(),
            dragging: false,
            last_angle: 0.,
            last_position: None,
            velocity: 0.,
            coasting: None,
        }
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

    /// The values the dial stops at, from `min`.
    pub fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    /// Runs `handler` with the new value each time the dial turns to another one.
    pub fn on_change(mut self, handler: impl Fn(&f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` when a drag, and the momentum after it, ends.
    pub fn on_change_end(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_change_end = Some(Rc::new(handler));
        self
    }

    /// The name under the value.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    /// Shows the value and the label under the dial.
    pub fn show_value(mut self, show: bool) -> Self {
        self.show_value = show;
        self
    }

    /// The diameter in px.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// Dims the dial and stops it from turning.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Lets the dial keep turning, slowing down, after a quick drag.
    pub fn momentum(mut self, momentum: bool) -> Self {
        self.momentum = momentum;
        self
    }

    /// The text after the value, such as `%`.
    pub fn unit(mut self, unit: impl Into<SharedString>) -> Self {
        self.unit = unit.into();
        self
    }

    /// The value.
    pub fn value(&self) -> f32 {
        self.value
    }

    /// Changes the value, without running [`TorqueDial::on_change`].
    pub fn set_value(&mut self, value: f32, cx: &mut Context<Self>) {
        self.value = value;
        cx.notify();
    }

    fn clamp(&self, value: f32) -> f32 {
        clamp_value(value, self.min, self.max, self.step)
    }

    /// Moves to `value` and reports it, if it is another value (as EasyUI does for drags and the wheel).
    fn change_to(&mut self, value: f32, window: &mut Window, cx: &mut Context<Self>) {
        if value != self.value {
            self.report(value, window, cx);
        }
    }

    /// Moves to `value` and reports it (as EasyUI does for the keys and double clicks).
    fn report(&mut self, value: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.value = value;
        if let Some(on_change) = self.on_change.clone() {
            on_change(&value, window, cx);
        }
        cx.notify();
    }

    fn end(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(on_change_end) = self.on_change_end.clone() {
            on_change_end(window, cx);
        }
    }

    /// The angle of `position` around the dial's center, 0° at 12 o'clock, from -180° to 180°.
    fn angle_at(&self, position: Point<Pixels>) -> f32 {
        let center = self.bounds.center();
        let (x, y) = (f32::from(position.x - center.x), f32::from(position.y - center.y));
        let degrees = y.atan2(x).to_degrees() + 90.;
        if degrees > 180. { degrees - 360. } else { degrees }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        self.coasting = None;
        self.dragging = true;
        self.last_angle = self.angle_at(event.position);
        self.last_position = Some(event.position);
        self.velocity = 0.;
        cx.notify();
    }

    fn drag_to(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        // GPUI also delivers a move to where the pointer already is (after each move, on macOS); the browser sends no
        // `pointermove` then, and the velocity of the last real move carries into the release.
        if self.last_position == Some(position) {
            return;
        }
        self.last_position = Some(position);
        let angle = self.angle_at(position);
        let delta = wrap_delta(angle - self.last_angle);
        self.last_angle = angle;
        self.velocity = delta;
        let value = self.clamp(self.value + delta / SWEEP * (self.max - self.min));
        self.change_to(value, window, cx);
    }

    fn release(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dragging = false;
        cx.notify();
        if !(self.momentum && self.velocity.abs() > 0.4) {
            self.end(window, cx);
            return;
        }
        // EasyUI's `applyDecay` runs on each `requestAnimationFrame`: [`TorqueDial::coast`] runs on each draw.
        self.coasting = Some(self.velocity);
    }

    /// One frame of the coast after a release: the velocity eases by 0.92 and turns the dial, until it is below 0.05.
    fn coast(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(velocity) = self.coasting else {
            return;
        };
        let velocity = velocity * 0.92;
        if velocity.abs() > 0.05 {
            self.coasting = Some(velocity);
            let value = self.clamp(self.value + velocity / SWEEP * (self.max - self.min));
            self.change_to(value, window, cx);
            window.request_animation_frame();
        } else {
            self.coasting = None;
            self.end(window, cx);
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        if focus::modified_move(&event.keystroke) {
            return;
        }
        let value = match event.keystroke.key.as_str() {
            "right" | "up" => self.clamp(self.value + self.step),
            "left" | "down" => self.clamp(self.value - self.step),
            "home" => self.min,
            "end" => self.max,
            _ => return,
        };
        cx.stop_propagation();
        self.report(value, window, cx);
    }

    fn scroll(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        let delta = event.delta.pixel_delta(px(16.), window.viewport_size());
        if delta.x == px(0.) && delta.y == px(0.) {
            return;
        }
        cx.stop_propagation();
        // GPUI's y grows when the wheel turns away from the user, where the browser's `deltaY` is negative.
        let step = if delta.y > px(0.) { self.step } else { -self.step };
        let value = self.clamp(self.value + step);
        self.change_to(value, window, cx);
    }
}

impl Focusable for TorqueDial {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

const SWEEP: f32 = 270.;
const START: f32 = -135.;
const BLUE: u32 = 0x3b82f6;

/// EasyUI's `clampValue`: to the nearest step from `min`, at most 2 decimals, within `min..=max`.
fn clamp_value(value: f32, min: f32, max: f32, step: f32) -> f32 {
    let stepped = ((value - min) / step).round() * step + min;
    let stepped = (stepped * 100.).round() / 100.;
    stepped.clamp(min, max)
}

/// An angle's change, taken the short way round (EasyUI's guard against jumps at ±180°).
fn wrap_delta(delta: f32) -> f32 {
    if delta > 180. {
        delta - 360.
    } else if delta < -180. {
        delta + 360.
    } else {
        delta
    }
}

/// The value as JavaScript prints a number: no trailing zeros.
fn format_value(value: f32) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".into() } else { text.into() }
}

/// A point `distance` from `center` at `degrees` clockwise from 12 o'clock.
fn polar(center: Point<f32>, distance: f32, degrees: f32) -> Point<f32> {
    let radians = degrees.to_radians();
    point(center.x + distance * radians.sin(), center.y - distance * radians.cos())
}

fn pixels(p: Point<f32>) -> Point<Pixels> {
    point(px(p.x), px(p.y))
}

/// A stroke `width` wide with round ends along the circle of `radius` around `center`, from `from` to `to` degrees
/// clockwise from 12 o'clock.
fn paint_arc(window: &mut Window, center: Point<f32>, radius: f32, width: f32, from: f32, to: f32, color: Hsla) {
    if to - from <= 0. {
        return;
    }
    let pieces = ((to - from) / 3.).ceil().max(1.) as usize;
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(pixels(polar(center, radius, from)));
    for piece in 1..=pieces {
        let degrees = from + (to - from) * piece as f32 / pieces as f32;
        path.line_to(pixels(polar(center, radius, degrees)));
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
    canvas_2d::circle(window, pixels(polar(center, radius, from)), width / 2., color);
    canvas_2d::circle(window, pixels(polar(center, radius, to)), width / 2., color);
}

impl Render for TorqueDial {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.coast(window, cx);
        let id: ElementId = ("torque-dial", cx.entity_id()).into();
        let theme = cx.theme().clone();
        let size = self.size;
        let range = self.max - self.min;
        let target = ((self.value - self.min) / if range == 0. { 1. } else { range }).clamp(0., 1.);
        let transition: Transition = if self.dragging {
            Tween::new(0., Easing::Linear).into()
        } else {
            Spring::SNAPPY.into()
        };
        let progress = motion::animate(window, cx, child_id(&id, "progress"), target, transition);
        let angle = motion::animate(window, cx, child_id(&id, "angle"), START + target * SWEEP, transition);

        let knob = size * 0.65;
        let blue: Hsla = rgb(BLUE).into();
        let dragging = self.dragging;

        let gauge = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let scale = f32::from(bounds.size.width) / 100.;
                let origin = point(f32::from(bounds.origin.x), f32::from(bounds.origin.y));
                let center = point(origin.x + 50. * scale, origin.y + 50. * scale);
                let (radius, width) = (40. * scale, 5. * scale);
                // SVG's `rotate(135)` puts the circle's start at the bottom left: -135° from 12 o'clock.
                paint_arc(
                    window,
                    center,
                    radius,
                    width,
                    START,
                    START + SWEEP,
                    rgb(0x1f1f1f).into(),
                );
                if progress > 0. {
                    paint_arc(window, center, radius, width, START, START + SWEEP * progress, blue);
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size(px(size));

        // The pip sits 8px inside the knob's border, 12px long and 6px wide, turned with the knob.
        let pip = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let center = bounds.center();
                let center = point(f32::from(center.x), f32::from(center.y));
                let outer = knob / 2. - 1. - 8. - 3.;
                let inner = outer - 6.;
                let mut path = PathBuilder::stroke(px(6.));
                path.move_to(pixels(polar(center, outer, angle)));
                path.line_to(pixels(polar(center, inner, angle)));
                if let Ok(path) = path.build() {
                    window.paint_path(path, blue);
                }
                canvas_2d::circle(window, pixels(polar(center, outer, angle)), 3., blue);
                canvas_2d::circle(window, pixels(polar(center, inner, angle)), 3., blue);
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();

        let this = cx.entity().downgrade();
        let measure = layout::on_bounds(move |bounds, _, cx| {
            this.update(cx, |this, _| this.bounds = bounds).ok();
        });

        let following = self.dragging.then(|| {
            let (moved, released) = (cx.entity().downgrade(), cx.entity().downgrade());
            pointer::follow(
                move |event, window, cx| {
                    moved
                        .update(cx, |this, cx| this.drag_to(event.position, window, cx))
                        .ok();
                },
                move |_, window, cx| {
                    released.update(cx, |this, cx| this.release(window, cx)).ok();
                },
            )
        });

        // `focus:ring-2 focus:ring-white`, blue (`focus-visible:ring-[var(--indicator-active)]`) after a key moved the
        // focus here; `focus-visible:outline-none` takes the page's outline away, and `transition-shadow` moves the
        // ring.
        // A disabled dial still shows it: `tabIndex={-1}` takes the focus from a click.
        let focused = self.focus_handle.is_focused(window);
        // A ring fading out after a blur keeps the color it had.
        let ring_color = window.use_keyed_state(child_id(&id, "ring-color"), cx, |_, _| gpui::white());
        if focused {
            let color = if focus::is_focus_visible(&self.focus_handle, window, cx) {
                theme.indicator_active
            } else {
                gpui::white()
            };
            ring_color.update(cx, |ring_color, _| *ring_color = color);
        }
        let ring_color = *ring_color.read(cx);
        let ring = pressable::css_ring(
            window,
            cx,
            child_id(&id, "ring"),
            focused,
            px(size / 2.),
            2.,
            ring_color,
            Some(Tween::TAILWIND),
        );
        let dial = div()
            .id(id)
            .relative()
            .flex_none()
            .size(px(size))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            // `tabIndex={disabled ? -1 : 0}`: a disabled dial still takes the focus from a click.
            .track_focus(&self.focus_handle.clone().tab_stop(!self.disabled))
            .on_key_down(cx.listener(Self::key_down))
            .on_scroll(cx.listener(Self::scroll))
            .map(|dial| {
                if self.disabled {
                    dial.opacity(0.4)
                } else {
                    dial.cursor_grab()
                        .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
                        .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                            // A `div`: Enter and Space do not click it.
                            if !event.is_keyboard() && event.click_count() == 2 {
                                let value = this.clamp((this.max + this.min) / 2.);
                                this.report(value, window, cx);
                            }
                        }))
                }
            })
            .child(measure)
            .child(gauge)
            .child(
                div()
                    .relative()
                    .size(px(knob))
                    .rounded_full()
                    .bg(theme.surface_raised)
                    .border_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|knob| {
                        if dragging {
                            knob.border_color(blue.opacity(0.6)).shadow(vec![shadow(
                                0.,
                                0.,
                                15.,
                                0.,
                                blue.opacity(0.2),
                            )])
                        } else {
                            knob.border_color(theme.border).tw_shadow_xs()
                        }
                    })
                    .child(pip)
                    .child(
                        div()
                            .size_4()
                            .rounded_full()
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border),
                    ),
            )
            .children(following)
            .children(ring);

        let readout = self.show_value.then(|| {
            div()
                .mt_3()
                .flex()
                .flex_col()
                .items_center()
                .font_family(theme.font_mono.clone())
                .child(
                    div()
                        .tw_text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .child(TrackedText::new(
                            format!("{}{}", format_value(self.value), self.unit),
                            TRACKING_TIGHT,
                        )),
                )
                // The label is an inline `<span>` in a block of the page's 16px text, so its line is 24px tall and
                // its baseline sits on that line's baseline (6.6px lower than a 10px line of its own).
                .child(
                    div()
                        .h(px(24.))
                        .pt(px(6.6))
                        .text_size(px(10.))
                        .line_height(px(15.))
                        .text_color(theme.text_subtle)
                        .child(self.label.clone()),
                )
        });

        div().flex().flex_col().items_center().child(dial).children(readout)
    }
}

#[cfg(test)]
mod tests {
    use super::{clamp_value, format_value, polar, wrap_delta};
    use gpui::point;

    #[test]
    fn values_snap_to_steps_within_the_range() {
        assert_eq!(clamp_value(48.4, 0., 100., 1.), 48.);
        assert_eq!(clamp_value(48.6, 0., 100., 1.), 49.);
        assert_eq!(clamp_value(-3., 0., 100., 1.), 0.);
        assert_eq!(clamp_value(0.26, 0., 1., 0.25), 0.25);
    }

    #[test]
    fn crossing_six_o_clock_is_a_small_turn() {
        assert_eq!(wrap_delta(170. - -170.), -20.);
        assert_eq!(wrap_delta(-170. - 170.), 20.);
    }

    #[test]
    fn values_print_without_trailing_zeros() {
        assert_eq!(format_value(48.), "48");
        assert_eq!(format_value(0.25), "0.25");
        assert_eq!(format_value(2.5), "2.5");
    }

    #[test]
    fn angles_run_clockwise_from_twelve_o_clock() {
        let right = polar(point(0., 0.), 10., 90.);
        assert!((right.x - 10.).abs() < 1e-4 && right.y.abs() < 1e-4);
        let bottom_left = polar(point(0., 0.), 10., -135.);
        assert!(bottom_left.x < 0. && bottom_left.y > 0.);
    }
}
