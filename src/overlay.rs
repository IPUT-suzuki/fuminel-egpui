//! What the overlays share: drawing over the whole window, moving focus into a modal surface and back, the tab stops
//! and the focus outlines of their buttons, and framer-motion's transitions for when a component names none.

use std::sync::Arc;
use web_time::{Duration, Instant};

use gpui::{
    Anchor, App, Deferred, Div, ElementId, FocusHandle, Hsla, IntoElement, KeyDownEvent, Keystroke, Modifiers,
    ParentElement, Pixels, Point, Styled, Window, anchored, deferred, div, point, prelude::*, px,
};

use crate::focus;
use crate::motion::{Easing, Spring, keyframes};
use crate::theme::Theme;

/// `id` with `name` after it: the key of one of the values a component keeps.
pub(crate) fn child_id(id: &ElementId, name: &'static str) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), name.into())
}

/// Draws `content` over everything else in the window, in a layer as large as the window (a portal to
/// `document.body` with `fixed inset-0`). The layer itself takes no mouse events; give `content` an `occlude()` to
/// make it modal.
///
/// An overlay cannot hold another overlay: GPUI draws deferred elements once, after the rest of the window.
pub(crate) fn overlay(window: &Window, content: impl IntoElement) -> Deferred {
    overlay_at(window, 1, content)
}

/// [`overlay`] drawn at `priority` among the other deferred elements: the higher, the later.
pub(crate) fn overlay_at(window: &Window, priority: usize, content: impl IntoElement) -> Deferred {
    let size = window.viewport_size();
    deferred(
        anchored()
            .position(point(px(0.), px(0.)))
            .child(div().relative().w(size.width).h(size.height).child(content)),
    )
    .with_priority(priority)
}

/// Draws `content` over everything else, its `anchor` corner at where this is laid out (a popover's `absolute`
/// position) moved by `offset`. It moves to stay in the window, which a browser's popover does not.
pub(crate) fn popover(anchor: Anchor, offset: Point<Pixels>, content: impl IntoElement) -> Deferred {
    deferred(anchored().anchor(anchor).offset(offset).child(content)).with_priority(1)
}

struct ModalFocus {
    handle: FocusHandle,
    open: bool,
    return_to: Option<FocusHandle>,
}

/// The focus of a modal surface: the frame it opens, focus moves to it; the frame it closes, focus goes back where it
/// was. Call it every frame, open or not, with the same `key`.
pub(crate) fn modal_focus(window: &mut Window, cx: &mut App, key: impl Into<ElementId>, open: bool) -> FocusHandle {
    let state = window.use_keyed_state(key, cx, |_, cx| ModalFocus {
        handle: cx.focus_handle(),
        open: false,
        return_to: None,
    });
    let (handle, was_open) = {
        let state = state.read(cx);
        (state.handle.clone(), state.open)
    };
    if open != was_open {
        let focused = window.focused(cx);
        let from_key = focused_from_key(window, cx);
        let return_to = state.update(cx, |state, _| {
            state.open = open;
            if open {
                state.return_to = focused.filter(|focused| *focused != state.handle);
                None
            } else {
                state.return_to.take()
            }
        });
        // Focusing while the frame is drawn would not reach this frame's key dispatch.
        let to = if open { Some(handle.clone()) } else { return_to };
        if let Some(to) = to {
            window.defer(cx, move |window, cx| move_focus(&to, from_key, window, cx));
        }
    }
    handle
}

/// Whether the element with the focus shows its `:focus-visible` outline. A browser shows it on the element a script
/// moves the focus to as well, as after a key opened a dialog.
pub(crate) fn focused_from_key(window: &Window, cx: &App) -> bool {
    window
        .focused(cx)
        .is_some_and(|focused| focus::is_focus_visible(&focused, window, cx))
}

/// Moves the focus to `handle`, showing its `:focus-visible` outline if `from_key`.
pub(crate) fn move_focus(handle: &FocusHandle, from_key: bool, window: &mut Window, cx: &mut App) {
    if from_key {
        focus::focus_from_key(handle, window, cx);
    } else {
        // `focus` remembers the element a key moved the focus to last, which may be `handle` from an earlier time:
        // make it remember a handle no element has, so that `handle` shows no outline.
        let none = cx.focus_handle();
        focus::focus_from_key(&none, window, cx);
        handle.focus(window, cx);
    }
}

/// Moves the focus from `scope` to its first tab stop (Base UI's `initialFocus`), if `scope` still has it and holds
/// one: GPUI's tab order is the whole window's, so this steps through it from `scope`.
pub(crate) fn focus_first_inside(scope: &FocusHandle, from_key: bool, window: &mut Window, cx: &mut App) {
    if !scope.is_focused(window) {
        return;
    }
    let mut seen = None;
    for _ in 0..256 {
        window.focus_next(cx);
        let Some(focused) = window.focused(cx) else { break };
        if scope.contains_focused(window, cx) && focused != *scope {
            move_focus(&focused, from_key, window, cx);
            return;
        }
        // Round the whole order with no stop inside `scope`.
        if seen.as_ref() == Some(&focused) {
            break;
        }
        seen.get_or_insert(focused);
    }
    scope.focus(window, cx);
}

/// Moves focus to the next (or, `backwards`, the previous) tab stop inside `scope`, coming round to the first after the
/// last: focus does not leave a modal surface by Tab.
pub(crate) fn trap_tab(scope: &FocusHandle, backwards: bool, window: &mut Window, cx: &mut App) {
    let start = window.focused(cx);
    // `focus::tab` steps as the window's Tab does, and lets the stop it reaches show its `:focus-visible` outline.
    let tab = KeyDownEvent {
        keystroke: Keystroke {
            modifiers: Modifiers {
                shift: backwards,
                ..Modifiers::default()
            },
            key: "tab".into(),
            key_char: None,
        },
        is_held: false,
        prefer_character_input: false,
    };
    // GPUI's tab order is the whole window's: step through it until a stop inside `scope` comes.
    for _ in 0..256 {
        focus::tab(&tab, window, cx);
        if scope.contains_focused(window, cx) && !scope.is_focused(window) {
            return;
        }
        if window.focused(cx) == start {
            break;
        }
    }
    scope.focus(window, cx);
}

/// The keys of a modal surface: Escape runs `on_escape`, and Tab stays inside `scope`.
pub(crate) fn modal_keys(
    scope: FocusHandle,
    on_escape: impl Fn(&mut Window, &mut App) + 'static,
) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
    move |event, window, cx| match event.keystroke.key.as_str() {
        "escape" => {
            // Escape is a key: the focus goes back with its `:focus-visible` outline, as in a browser.
            if let Some(focused) = window.focused(cx) {
                focus::focus_from_key(&focused, window, cx);
            }
            on_escape(window, cx);
            cx.stop_propagation();
        }
        "tab" => {
            trap_tab(&scope, event.keystroke.modifiers.shift, window, cx);
            cx.stop_propagation();
        }
        _ => {}
    }
}

/// A line drawn around a focused element.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ring {
    width: f32,
    offset: f32,
    color: Hsla,
}

impl Ring {
    /// `index.css`'s outline of a `button`, an `a` or a `[tabindex]` at `:focus-visible`: 2px of `indicator_active`,
    /// 2px out. An element's `outline-none` leaves it; `focus-visible:outline-none` takes it away.
    pub(crate) fn page(theme: &Theme) -> Self {
        Self {
            width: 2.,
            offset: 2.,
            color: theme.indicator_active,
        }
    }

    /// `.focus-ring:focus-visible`: 1px of `accent_ring`, 1px out, in place of the page's outline.
    pub(crate) fn focus_ring(theme: &Theme) -> Self {
        Self {
            width: 1.,
            offset: 1.,
            color: theme.accent_ring,
        }
    }

    /// The ring `width` wide, `offset` out.
    pub(crate) fn sized(self, width: f32, offset: f32) -> Self {
        Self { width, offset, ..self }
    }

    /// The ring in `color`.
    pub(crate) fn color(self, color: Hsla) -> Self {
        Self { color, ..self }
    }

    /// Tailwind's `ring-{width}` in `color`: a line `width` wide just outside the border.
    pub(crate) fn tailwind(width: f32, color: impl Into<Hsla>) -> Self {
        Self {
            width,
            offset: 0.,
            color: color.into(),
        }
    }
}

/// `rings` around a box with corners of `radius` and a border `border` wide, while `visible`: put them last in the
/// box. GPUI places a box's absolute children inside its border, so the rings are moved out by it.
pub(crate) fn focus_rings(visible: bool, radius: Pixels, border: f32, rings: &[Ring]) -> Vec<Div> {
    if !visible {
        return Vec::new();
    }
    rings
        .iter()
        .map(|ring| focus::outline(radius - px(border), ring.width, ring.offset + border, ring.color))
        .collect()
}

/// Tailwind's `animate-pulse` at `t` (0 to 1) of its 2 seconds: the opacity, down to 0.5 halfway.
pub(crate) fn pulse(t: f32) -> f32 {
    keyframes(&[1., 0.5, 1.], t, Easing::CubicBezier(0.4, 0., 0.6, 1.))
}

/// Where along the window's top or bottom edge an overlay sits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EdgeAlign {
    /// `left-5`
    Start,
    /// `left-1/2 -translate-x-1/2`
    Center,
    /// `right-5`
    End,
}

/// Draws `content` over the window, 20px from its top or bottom edge (`fixed top-5` or `bottom-5`) and placed along
/// it by `align`. Only `content` takes mouse events (`pointer-events-none` around it).
pub(crate) fn edge_layer(window: &Window, top: bool, align: EdgeAlign, content: impl IntoElement) -> Deferred {
    edge_layer_at(window, 1, px(20.), top, align, content)
}

/// [`edge_layer`] `side` px from the window's left and right edges, drawn at `priority` among the deferred elements.
pub(crate) fn edge_layer_at(
    window: &Window,
    priority: usize,
    side: Pixels,
    top: bool,
    align: EdgeAlign,
    content: impl IntoElement,
) -> Deferred {
    let column = div()
        .absolute()
        .inset_0()
        .py_5()
        .px(side)
        .flex()
        .flex_col()
        .map(|column| {
            if top {
                column.justify_start()
            } else {
                column.justify_end()
            }
        })
        .map(|column| match align {
            EdgeAlign::Start => column.items_start(),
            EdgeAlign::Center => column.items_center(),
            EdgeAlign::End => column.items_end(),
        })
        .child(content);
    overlay_at(window, priority, column)
}

/// The time left before a toast closes by itself, which stops while the pointer is over it.
pub(crate) struct Countdown {
    paused: bool,
    started: Instant,
    /// What was left at `started`.
    left: Duration,
}

impl Countdown {
    /// `duration` left, counting down from now.
    pub(crate) fn new(duration: Duration) -> Self {
        Self {
            paused: false,
            started: Instant::now(),
            left: duration,
        }
    }

    /// What is left now.
    pub(crate) fn left(&self) -> Duration {
        if self.paused {
            self.left
        } else {
            self.left.saturating_sub(self.started.elapsed())
        }
    }

    /// Stops the countdown, or goes on from where it stopped.
    pub(crate) fn set_paused(&mut self, paused: bool) {
        if paused != self.paused {
            self.left = self.left();
            self.started = Instant::now();
            self.paused = paused;
        }
    }

    /// Whether it is stopped.
    pub(crate) fn paused(&self) -> bool {
        self.paused
    }
}

/// A value that a drag sets as it goes, and that springs to a target when let go (framer-motion's motion value under
/// `drag`).
pub(crate) struct SpringValue {
    from: f32,
    to: f32,
    velocity: f32,
    started: Instant,
    spring: Option<Spring>,
    glide: Option<Glide>,
}

/// framer-motion's `inertia` as a drag lets it go (`VisualElementDragControls.startAnimation`): the value glides on by
/// a part of the speed it was let go at, slowing down, and once out of its constraints is sprung back to the nearer
/// end. Let go still within them, it stays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Glide {
    from: f32,
    /// How far it glides, unless it is sprung back first.
    glide: f32,
    /// When it is sprung back (seconds), where from, where to, and how fast it goes then.
    bounce: Option<(f32, f32, f32, f32)>,
    /// Where it comes to rest, and when (seconds; without a bounce).
    end: f32,
    duration: f32,
}

/// `power`: a part of the speed it is let go at that it glides on by.
const GLIDE_POWER: f32 = 0.8;
/// `timeConstant` (750ms): how long the glide takes to slow by a factor of e.
const GLIDE_TIME: f32 = 0.75;
/// The spring back to the end (`bounceStiffness: 200`, `bounceDamping: 40`).
const GLIDE_BOUNCE: Spring = Spring::new(200., 40., 1.);
/// What counts as at rest: pixels, and pixels a second (`restDelta`, `restSpeed`).
const GLIDE_REST: (f32, f32) = (1., 10.);

impl Glide {
    /// The value let go at `from`, going `velocity` a second, between `min` and `max`.
    pub(crate) fn new(from: f32, velocity: f32, min: f32, max: f32) -> Self {
        let glide = GLIDE_POWER * velocity;
        let target = from + glide;
        let out = |value: f32| value < min || value > max;
        let nearer = |value: f32| {
            if (min - value).abs() < (max - value).abs() {
                min
            } else {
                max
            }
        };
        // The glide's speed `secs` in.
        let speed = |secs: f32| glide / GLIDE_TIME * (-secs / GLIDE_TIME).exp();
        if out(from) {
            let to = nearer(from);
            return Self {
                from,
                glide,
                bounce: Some((0., from, to, speed(0.))),
                end: to,
                duration: f32::INFINITY,
            };
        }
        if out(target) && (target - nearer(target)).abs() > GLIDE_REST.0 {
            // It glides out where it passes the end: the glide's way left there is how far it would go beyond it.
            let edge = nearer(target);
            let secs = GLIDE_TIME * (glide / (target - edge)).ln();
            return Self {
                from,
                glide,
                bounce: Some((secs, edge, edge, speed(secs))),
                end: edge,
                duration: f32::INFINITY,
            };
        }
        // A glide ends where its way left is under the measure of rest.
        let duration = if glide.abs() > GLIDE_REST.0 {
            GLIDE_TIME * (glide.abs() / GLIDE_REST.0).ln()
        } else {
            0.
        };
        Self {
            from,
            glide,
            bounce: None,
            end: target.clamp(min, max),
            duration,
        }
    }

    /// Where it is `secs` seconds after it was let go, and how fast it goes.
    pub(crate) fn sample(&self, secs: f32) -> (f32, f32) {
        match self.bounce {
            Some((at, edge, to, speed)) if secs >= at => GLIDE_BOUNCE.at(edge, to, speed, secs - at),
            _ if secs >= self.duration => (self.end, 0.),
            _ => {
                let slow = (-secs / GLIDE_TIME).exp();
                (self.from + self.glide * (1. - slow), self.glide / GLIDE_TIME * slow)
            }
        }
    }

    /// Whether it still moves `secs` seconds after it was let go, and where it comes to rest.
    pub(crate) fn moving(&self, secs: f32) -> bool {
        match self.bounce {
            Some((at, _, to, _)) if secs >= at => {
                let (value, velocity) = self.sample(secs);
                (value - to).abs() > 0.5 || velocity.abs() > 2.
            }
            Some(_) => true,
            None => secs < self.duration,
        }
    }

    /// Where it comes to rest.
    pub(crate) fn end(&self) -> f32 {
        self.end
    }
}

impl SpringValue {
    /// At rest at `value`.
    pub(crate) fn new(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            velocity: 0.,
            started: Instant::now(),
            spring: None,
            glide: None,
        }
    }

    /// Puts it at `value`, at rest.
    pub(crate) fn set(&mut self, value: f32) {
        *self = Self::new(value);
    }

    /// Springs from where it is now, at its speed now, to `to`.
    pub(crate) fn spring_to(&mut self, to: f32, spring: Spring) {
        let (value, velocity) = self.sample();
        *self = Self {
            from: value,
            to,
            velocity,
            started: Instant::now(),
            spring: Some(spring),
            glide: None,
        };
    }

    /// Throws it from where it is at `velocity` a second, between `min` and `max`, as framer-motion's drag throws the
    /// value let go.
    pub(crate) fn throw(&mut self, velocity: f32, min: f32, max: f32) {
        let (value, _) = self.sample();
        *self = Self {
            from: value,
            to: value,
            velocity: 0.,
            started: Instant::now(),
            spring: None,
            glide: Some(Glide::new(value, velocity, min, max)),
        };
    }

    /// Its value and its velocity now.
    pub(crate) fn sample(&self) -> (f32, f32) {
        if let Some(glide) = &self.glide {
            return glide.sample(self.started.elapsed().as_secs_f32());
        }
        match self.spring {
            Some(spring) => spring.at(self.from, self.to, self.velocity, self.started.elapsed().as_secs_f32()),
            None => (self.to, 0.),
        }
    }

    /// Its value now, and whether it is still moving (by framer-motion's thresholds for a move in pixels).
    pub(crate) fn value(&self) -> (f32, bool) {
        if let Some(glide) = &self.glide {
            let secs = self.started.elapsed().as_secs_f32();
            return if glide.moving(secs) {
                (glide.sample(secs).0, true)
            } else {
                (glide.end(), false)
            };
        }
        let (value, velocity) = self.sample();
        let moving = self.spring.is_some() && ((value - self.to).abs() > 0.5 || velocity.abs() > 2.);
        (if moving { value } else { self.to }, moving)
    }
}

/// Where a repeating animation of `period` seconds is, at `t` (0 to 1) of a GPUI animation of the same period, when it
/// started `delay` seconds late: framer-motion's `delay` with `repeat: Infinity`, after the first delay has passed.
pub(crate) fn delayed(t: f32, period: f32, delay: f32) -> f32 {
    (t - delay / period).rem_euclid(1.)
}

/// Points along the circle around `center`, from `start` radians through `sweep` radians (clockwise on the screen), one
/// every 3 degrees or so.
pub(crate) fn arc_points(center: Point<Pixels>, radius: Pixels, start: f32, sweep: f32) -> Vec<Point<Pixels>> {
    let steps = ((sweep.abs() / std::f32::consts::TAU) * 120.).ceil().max(2.) as usize;
    (0..=steps)
        .map(|step| {
            let angle = start + sweep * step as f32 / steps as f32;
            point(center.x + radius * angle.cos(), center.y + radius * angle.sin())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_delayed_cycle_lags_behind_by_its_delay() {
        assert!((delayed(0.5, 2., 0.5) - 0.25).abs() < 1e-6);
        assert!((delayed(0.1, 2., 0.5) - 0.85).abs() < 1e-6);
    }

    // framer-motion's `inertia`: let go still within its constraints, it stays; let go fast, it glides on by 80% of its
    // speed over 0.75s and stops short of the end; let go past the constraints, it springs back to the nearer end.
    #[test]
    fn a_value_let_go_glides_on_and_springs_back_from_beyond_its_constraints() {
        let still = Glide::new(40., 0., 0., 100.);
        assert!(!still.moving(0.));
        assert_eq!(still.end(), 40.);
        // 100px a second: it glides 80px on, to 120, beyond 100: it is sprung back, and rests at 100.
        let fast = Glide::new(40., 100., 0., 100.);
        assert_eq!(fast.sample(0.), (40., 100. * GLIDE_POWER / GLIDE_TIME));
        assert_eq!(fast.end(), 100.);
        assert!(fast.moving(0.1));
        assert!(!fast.moving(10.));
        // 20px a second: it glides 16px on, and rests there.
        let slow = Glide::new(40., 20., 0., 100.);
        assert!((slow.end() - 56.).abs() < 1e-4);
        assert!(slow.moving(0.1) && !slow.moving(10.));
        let (at, _) = slow.sample(0.75);
        assert!((at - (40. + 16. * (1. - (-1f32).exp()))).abs() < 1e-3);
        // Let go beyond the left end, it springs back to 0 at once.
        let beyond = Glide::new(-30., 0., 0., 100.);
        assert!(beyond.moving(0.));
        assert_eq!(beyond.end(), 0.);
        assert!((beyond.sample(0.).0 + 30.).abs() < 1e-3);
    }
}
