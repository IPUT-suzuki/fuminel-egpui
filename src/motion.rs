//! framer-motion's transitions for GPUI: springs and tweens, EasyUI's motion tokens (`src/lib/motion-tokens.ts`), and
//! values that move to a new target when a component's state changes.
//!
//! - [`animate`] is framer-motion's `animate` prop: give it the value a state wants, and it returns the value to draw
//!   this frame, moving there with a transition and drawing frames until it arrives.
//! - [`presence`] is `AnimatePresence`: it keeps an element drawn while it leaves.
//! - Looping and mount-only animations need no state: use GPUI's `with_animation` with [`Spring::animation`] or
//!   [`Tween::animation`] (and `.repeat()` for `repeat: Infinity`).
//! - [`Course`] keeps one value that the app moves with its own clock, as a CSS transition or framer-motion moves it
//!   ([`Timing`]); [`TransitionExt::with_transition`] draws an element at values that move so.

use web_time::{Duration, Instant};

mod color;
mod course;

pub use color::{ColorSpace, mix_oklab};
pub(crate) use course::run_from_rest;
pub use course::{Course, DurationSpring, Timing, TransitionExt, Transitioned};

use gpui::{Animation, AnimationElement, AnimationExt, App, ElementId, Hsla, IntoElement, Rgba, Window};

/// A damped spring, as framer-motion's `type: "spring"` with `stiffness`, `damping` and `mass`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    /// `stiffness`
    pub stiffness: f32,
    /// `damping`
    pub damping: f32,
    /// `mass`
    pub mass: f32,
}

impl Spring {
    /// framer-motion's spring when a transition names none of the three.
    pub const DEFAULT: Self = Self::new(100., 10., 1.);
    /// `springGentle`: tabs, the smooth accordion, dialog fades.
    pub const GENTLE: Self = Self::new(170., 26., 0.9);
    /// `springSmooth`: cards.
    pub const SMOOTH: Self = Self::new(200., 28., 0.85);
    /// `springSnappy`: buttons, hover indicators, dock icons.
    pub const SNAPPY: Self = Self::new(380., 30., 0.5);
    /// `springMorph`: shared layouts (dialogs, the expanding search, tab backgrounds).
    pub const MORPH: Self = Self::new(220., 32., 1.0);
    /// `springResponsive`: magnetic pulls, stacked toasts.
    pub const RESPONSIVE: Self = Self::new(320., 24., 0.7);
    /// `springSoft`: following the pointer.
    pub const SOFT: Self = Self::new(150., 22., 0.9);
    /// framer-motion's spring for `x`, `y` and `rotate` when the element gives no transition.
    pub const FRAMER_TRANSFORM: Self = Self::new(500., 25., 1.);
    /// framer-motion's spring for `scale` when the element gives no transition, unless the target is 0 (then the
    /// damping is `2 * sqrt(550)`, a spring that does not overshoot).
    pub const FRAMER_SCALE: Self = Self::new(550., 30., 1.);

    /// A spring of these parameters.
    pub const fn new(stiffness: f32, damping: f32, mass: f32) -> Self {
        Self {
            stiffness,
            damping,
            mass,
        }
    }

    /// framer-motion's `{ type: "spring", duration, bounce }` (`duration` in seconds): the damping ratio is
    /// `1 - bounce`, and the stiffness is the one whose motion has settled within `duration`, found as
    /// framer-motion's `findSpring` finds it (Newton's method from `5 / duration`, 12 steps).
    pub fn from_duration(duration: f32, bounce: f32) -> Self {
        const SAFE_MIN: f32 = 0.001;
        let ratio = (1. - bounce).clamp(0.05, 1.);
        let duration = duration.clamp(0.01, 10.);
        let envelope = |w: f32| -> f32 {
            if ratio < 1. {
                let decay = w * ratio;
                SAFE_MIN - decay / (w * (1. - ratio * ratio).sqrt()) * (-decay * duration).exp()
            } else {
                -SAFE_MIN + (-w * duration).exp() * (w * duration + 1.)
            }
        };
        let derivative = |w: f32| -> f32 {
            if ratio < 1. {
                let decay = w * ratio;
                let e = ratio * ratio * w * w * duration;
                let g = w * w * (1. - ratio * ratio).sqrt();
                let factor = if -envelope(w) + SAFE_MIN > 0. { -1. } else { 1. };
                factor * (-e * (-decay * duration).exp()) / g
            } else {
                (-w * duration).exp() * (-w * duration * duration)
            }
        };
        let mut w = 5. / duration;
        for _ in 1..12 {
            w -= envelope(w) / derivative(w);
        }
        if !w.is_finite() {
            return Self::DEFAULT;
        }
        let stiffness = w * w;
        Self::new(stiffness, ratio * 2. * stiffness.sqrt(), 1.)
    }

    /// The position and the velocity `t` seconds after leaving `from` for `to` at `velocity` (units a second).
    pub fn at(&self, from: f32, to: f32, velocity: f32, t: f32) -> (f32, f32) {
        let omega = (self.stiffness / self.mass).sqrt();
        let zeta = self.damping / (2. * (self.stiffness * self.mass).sqrt());
        let d0 = from - to;
        if zeta < 1. - 1e-4 {
            let omega_d = omega * (1. - zeta * zeta).sqrt();
            let a = d0;
            let b = (velocity + zeta * omega * d0) / omega_d;
            let envelope = (-zeta * omega * t).exp();
            let (sin, cos) = (omega_d * t).sin_cos();
            let offset = envelope * (a * cos + b * sin);
            let v = envelope * (-zeta * omega * (a * cos + b * sin) + omega_d * (b * cos - a * sin));
            (to + offset, v)
        } else if zeta <= 1. + 1e-4 {
            let envelope = (-omega * t).exp();
            let b = velocity + omega * d0;
            (to + envelope * (d0 + b * t), envelope * (b - omega * (d0 + b * t)))
        } else {
            let s = (zeta * zeta - 1.).sqrt();
            let r1 = -omega * (zeta - s);
            let r2 = -omega * (zeta + s);
            let a = (velocity - r2 * d0) / (r1 - r2);
            let b = d0 - a;
            let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
            (to + a * e1 + b * e2, a * r1 * e1 + b * r2 * e2)
        }
    }

    /// Whether a motion from `from` to `to` has come to rest at `value` and `velocity`, by framer-motion's
    /// thresholds (finer for a move of less than 5 units, such as an opacity or a scale).
    fn at_rest(from: f32, to: f32, value: f32, velocity: f32) -> bool {
        let (rest_delta, rest_speed) = if (to - from).abs() < 5. {
            (0.005, 0.01)
        } else {
            (0.5, 2.)
        };
        (value - to).abs() <= rest_delta && velocity.abs() <= rest_speed
    }

    /// How long a motion from `from` to `to` set off at `velocity` runs: framer-motion looks for rest at every 50ms
    /// after the start (`calcGeneratorDuration`) and ends the motion, at its target, at the first one found, so a
    /// motion that came to rest between two of them goes on to the later.
    pub(crate) fn settle_time(&self, from: f32, to: f32, velocity: f32) -> f32 {
        const LONGEST_STEPS: u32 = 400;
        let mut steps = 0;
        while steps < LONGEST_STEPS {
            let (x, v) = self.at(from, to, velocity, steps as f32 * 0.05);
            if Self::at_rest(from, to, x, v) {
                break;
            }
            steps += 1;
        }
        steps as f32 * 0.05
    }

    /// How long a motion from 0 to 1 at rest takes to come to rest ([`Spring::settle_time`]).
    pub fn duration(&self) -> Duration {
        Duration::from_secs_f32(self.settle_time(0., 1., 0.))
    }
}

impl Curve for Spring {
    fn duration(&self) -> Duration {
        Spring::duration(self)
    }

    fn value(&self, t: f32) -> f32 {
        self.at(0., 1., 0., t * Spring::duration(self).as_secs_f32()).0
    }
}

/// An easing curve of a tween: framer-motion's named easings, or a cubic Bézier.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Easing {
    /// `"linear"`
    Linear,
    /// `[x1, y1, x2, y2]`, as CSS's `cubic-bezier()`.
    CubicBezier(f32, f32, f32, f32),
    /// `"circIn"`
    CircIn,
    /// `"circOut"`
    CircOut,
    /// `"circInOut"`
    CircInOut,
    /// `"backIn"`
    BackIn,
    /// `"backOut"`
    BackOut,
    /// `"backInOut"`
    BackInOut,
    /// `"anticipate"`
    Anticipate,
}

impl Easing {
    /// `"easeIn"`
    pub const EASE_IN: Self = Self::CubicBezier(0.42, 0., 1., 1.);
    /// `"easeOut"`
    pub const EASE_OUT: Self = Self::CubicBezier(0., 0., 0.58, 1.);
    /// `"easeInOut"`
    pub const EASE_IN_OUT: Self = Self::CubicBezier(0.42, 0., 0.58, 1.);
    /// CSS's `ease`, a `transition` that names no curve.
    pub const CSS_EASE: Self = Self::CubicBezier(0.25, 0.1, 0.25, 1.);
    /// Tailwind's curve for its `transition-*` and `duration-*` classes (`--default-transition-timing-function`).
    pub const TAILWIND: Self = Self::CubicBezier(0.4, 0., 0.2, 1.);
    /// Tailwind's `ease-in` (`--ease-in`), which is not CSS's [`Easing::EASE_IN`].
    pub const TAILWIND_EASE_IN: Self = Self::CubicBezier(0.4, 0., 1., 1.);
    /// Tailwind's `ease-out` (`--ease-out`), which is not CSS's [`Easing::EASE_OUT`].
    pub const TAILWIND_EASE_OUT: Self = Self::CubicBezier(0., 0., 0.2, 1.);
    /// framer-motion's curve for a tween when the element gives no transition.
    pub const FRAMER_TWEEN: Self = Self::CubicBezier(0.25, 0.1, 0.35, 1.);

    /// The eased progress at `t` (0 to 1).
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0., 1.);
        // framer-motion builds these from `backOut` and `circIn` by reversing (1 - f(1 - t)) and mirroring them.
        let back_out = |t: f32| cubic_bezier(0.33, 1.53, 0.69, 0.99, t);
        let back_in = |t: f32| 1. - back_out(1. - t);
        let circ_in = |t: f32| 1. - (1. - t * t).max(0.).sqrt();
        let mirror = |f: &dyn Fn(f32) -> f32, t: f32| {
            if t <= 0.5 {
                f(2. * t) / 2.
            } else {
                (2. - f(2. * (1. - t))) / 2.
            }
        };
        match self {
            Easing::Linear => t,
            // The curve stays within its control points: clamping there removes only the solver's rounding, which
            // could pass 0 or 1 where GPUI's animations assert it does not.
            Easing::CubicBezier(x1, y1, x2, y2) => {
                cubic_bezier(x1, y1, x2, y2, t).clamp(y1.min(y2).min(0.), y1.max(y2).max(1.))
            }
            Easing::CircIn => circ_in(t),
            Easing::CircOut => 1. - circ_in(1. - t),
            Easing::CircInOut => mirror(&circ_in, t),
            Easing::BackIn => back_in(t),
            Easing::BackOut => back_out(t),
            Easing::BackInOut => mirror(&back_in, t),
            Easing::Anticipate => {
                let t2 = t * 2.;
                if t2 < 1. {
                    0.5 * back_in(t2)
                } else {
                    0.5 * (2. - 2f32.powf(-10. * (t2 - 1.)))
                }
            }
        }
    }
}

fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    if x <= 0. || x >= 1. {
        return x;
    }
    let curve = |a: f32, b: f32, t: f32| 3. * a * t * (1. - t).powi(2) + 3. * b * t * t * (1. - t) + t.powi(3);
    let slope =
        |a: f32, b: f32, t: f32| 3. * a * (1. - t).powi(2) + 6. * (b - a) * t * (1. - t) + 3. * (1. - b) * t * t;
    let mut t = x;
    for _ in 0..8 {
        let d = slope(x1, x2, t);
        if d.abs() < 1e-6 {
            break;
        }
        t -= (curve(x1, x2, t) - x) / d;
    }
    if !(0. ..=1.).contains(&t) || (curve(x1, x2, t) - x).abs() > 1e-4 {
        let (mut lo, mut hi) = (0., 1.);
        t = x;
        for _ in 0..32 {
            if curve(x1, x2, t) < x {
                lo = t;
            } else {
                hi = t;
            }
            t = (lo + hi) / 2.;
        }
    }
    curve(y1, y2, t)
}

/// A tween: `duration` seconds along an [`Easing`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tween {
    /// Seconds.
    pub duration: f32,
    /// The curve.
    pub easing: Easing,
}

impl Tween {
    /// `easeSoft`: colors and opacities.
    pub const EASE_SOFT: Self = Self::new(0.32, Easing::CubicBezier(0.22, 1., 0.36, 1.));
    /// `easeFast`: fast property changes.
    pub const EASE_FAST: Self = Self::new(0.2, Easing::CubicBezier(0.2, 0., 0., 1.));
    /// framer-motion's tween for the values it does not move with a spring (opacity, colors) when the element gives
    /// no transition: 0.3 seconds.
    pub const FRAMER_DEFAULT: Self = Self::new(0.3, Easing::FRAMER_TWEEN);
    /// Tailwind's `transition`, `transition-colors` and the other `transition-*` classes without `duration-*`:
    /// 150ms.
    pub const TAILWIND: Self = Self::tailwind(0.15);

    /// A tween of `duration` seconds.
    pub const fn new(duration: f32, easing: Easing) -> Self {
        Self { duration, easing }
    }

    /// Tailwind's `transition-*` with `duration-*` (`duration` in seconds): its curve, [`Easing::TAILWIND`].
    pub const fn tailwind(duration: f32) -> Self {
        Self::new(duration, Easing::TAILWIND)
    }

    /// A CSS `transition` of `duration` seconds that names no curve: [`Easing::CSS_EASE`].
    pub const fn css(duration: f32) -> Self {
        Self::new(duration, Easing::CSS_EASE)
    }

    /// framer-motion's tween when a transition gives only a `duration` (seconds): `easeInOut`.
    pub const fn ease_in_out(duration: f32) -> Self {
        Self::new(duration, Easing::EASE_IN_OUT)
    }

    /// A one-shot GPUI animation along this tween, for an easing that stays within 0 and 1: GPUI asserts, in debug
    /// builds, that the eased delta does, so the rounding of a curve's ends is clamped. [`WithMotion::with_motion`]
    /// takes any easing.
    pub fn animation(self) -> Animation {
        Animation::new(Duration::from_secs_f32(self.duration))
            .with_easing(move |delta| self.easing.apply(delta).clamp(0., 1.))
    }
}

impl Curve for Tween {
    fn duration(&self) -> Duration {
        Duration::from_secs_f32(self.duration)
    }

    fn value(&self, t: f32) -> f32 {
        self.easing.apply(t)
    }
}

/// A curve a one-shot animation follows: a [`Spring`] or a [`Tween`].
pub trait Curve: Copy + 'static {
    /// How long the curve takes.
    fn duration(&self) -> Duration;

    /// The value at `t`, from 0 at the start to 1 at the end of the duration: from 0 to 1, and past them where the
    /// curve overshoots.
    fn value(&self, t: f32) -> f32;
}

/// GPUI's `with_animation` along a [`Spring`] or a [`Tween`], once.
pub trait WithMotion: IntoElement + 'static {
    /// Draws the element through `animator` with the curve's value, from 0 to 1 (past 1 where a spring overshoots).
    /// GPUI asserts, in debug builds, that an animation's eased delta stays within 0 and 1, so the animation here
    /// runs in time and the curve is applied in the animator.
    fn with_motion(
        self,
        id: impl Into<ElementId>,
        curve: impl Curve,
        animator: impl Fn(Self, f32) -> Self + 'static,
    ) -> AnimationElement<Self>
    where
        Self: Sized,
    {
        self.with_animation(id, Animation::new(curve.duration()), move |element, t| {
            animator(element, curve.value(t))
        })
    }
}

impl<E: IntoElement + 'static> WithMotion for E {}

/// How a value moves to a new target: a spring or a tween, after an optional delay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    /// The motion.
    pub kind: TransitionKind,
    /// Seconds to wait before moving (framer-motion's `delay`).
    pub delay: f32,
}

/// The motion of a [`Transition`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TransitionKind {
    /// A spring.
    Spring(Spring),
    /// A tween.
    Tween(Tween),
}

impl Transition {
    /// Waits `seconds` before moving.
    pub fn delay(mut self, seconds: f32) -> Self {
        self.delay = seconds;
        self
    }
}

impl From<Spring> for Transition {
    fn from(spring: Spring) -> Self {
        Self {
            kind: TransitionKind::Spring(spring),
            delay: 0.,
        }
    }
}

impl From<Tween> for Transition {
    fn from(tween: Tween) -> Self {
        Self {
            kind: TransitionKind::Tween(tween),
            delay: 0.,
        }
    }
}

struct Motion {
    from: f32,
    velocity: f32,
    to: f32,
    started: Instant,
    transition: Transition,
    /// Seconds a spring runs for, from its start ([`Spring::settle_time`]).
    settle: f32,
}

impl Motion {
    fn new(from: f32, velocity: f32, to: f32, started: Instant, transition: Transition) -> Self {
        let settle = match transition.kind {
            TransitionKind::Spring(spring) => spring.settle_time(from, to, velocity),
            TransitionKind::Tween(_) => 0.,
        };
        Self {
            from,
            velocity,
            to,
            started,
            transition,
            settle,
        }
    }

    /// The value and the velocity at `now`, and whether the motion has ended.
    fn sample(&self, now: Instant) -> (f32, f32, bool) {
        if self.from == self.to && self.velocity == 0. {
            return (self.to, 0., true);
        }
        let t = now.saturating_duration_since(self.started).as_secs_f32() - self.transition.delay;
        if t <= 0. {
            return (self.from, 0., false);
        }
        match self.transition.kind {
            TransitionKind::Spring(spring) => {
                let (value, velocity) = spring.at(self.from, self.to, self.velocity, t);
                if t >= self.settle {
                    (self.to, 0., true)
                } else {
                    (value, velocity, false)
                }
            }
            TransitionKind::Tween(tween) => {
                let progress = if tween.duration > 0. { t / tween.duration } else { 1. };
                if progress >= 1. {
                    return (self.to, 0., true);
                }
                let value = |p: f32| self.from + (self.to - self.from) * tween.easing.apply(p);
                let h = 0.001;
                let velocity = (value(progress + h) - value(progress)) / (h * tween.duration);
                (value(progress), velocity, false)
            }
        }
    }
}

/// framer-motion's `animate`: the value to draw now for `target`. The first frame `key` is drawn, it is `target`;
/// when a later frame asks for another target, it moves there with `transition` (a spring keeps its velocity) and
/// draws frames until it arrives. As in framer-motion, a transition that changes while the target stays the same
/// does not restart the motion: it is used from the next target on.
///
/// `key` names the value among the others drawn in the same view: give each value its own.
pub fn animate(
    window: &mut Window,
    cx: &mut App,
    key: impl Into<ElementId>,
    target: f32,
    transition: impl Into<Transition>,
) -> f32 {
    animate_from(window, cx, key, target, target, transition)
}

/// [`animate`] with framer-motion's `initial`: the first frame `key` is drawn, it starts at `initial` and moves to
/// `target`.
pub fn animate_from(
    window: &mut Window,
    cx: &mut App,
    key: impl Into<ElementId>,
    initial: f32,
    target: f32,
    transition: impl Into<Transition>,
) -> f32 {
    let now = cx.background_executor().now();
    animate_at(window, cx, key, (initial, target), transition, now)
}

/// [`animate_from`] (`initial` and `target` in `from_to`) with the time now, for a motion that runs by the app's clock
/// (GPUI's background executor, which a test can move: `animate_from` and [`transition_color`] read it too).
pub(crate) fn animate_at(
    window: &mut Window,
    cx: &mut App,
    key: impl Into<ElementId>,
    (initial, target): (f32, f32),
    transition: impl Into<Transition>,
    now: Instant,
) -> f32 {
    let transition = transition.into();
    let state = window.use_keyed_state(key, cx, |_, _| Motion::new(initial, 0., target, now, transition));
    let (value, done) = state.update(cx, |motion, _| {
        if motion.to != target {
            let (value, velocity, _) = motion.sample(now);
            *motion = Motion::new(value, velocity, target, now, transition);
        }
        let (value, _, done) = motion.sample(now);
        (value, done)
    });
    if !done {
        window.request_animation_frame();
    }
    value
}

struct ColorMotion {
    from: Hsla,
    to: Hsla,
    started: Instant,
}

/// CSS's `transition` of a color (Tailwind's `transition-colors`, `transition-all`): the color to draw now for
/// `target`. The first frame `key` is drawn, it is `target`; when a later frame asks for another color, it moves there
/// along `tween` from the color it is at, mixed as CSS mixes it ([`mix_css`]), and draws frames until it arrives.
///
/// `key` names the color among the others drawn in the same view: give each its own.
pub fn transition_color(
    window: &mut Window,
    cx: &mut App,
    key: impl Into<ElementId>,
    target: Hsla,
    tween: Tween,
) -> Hsla {
    let now = cx.background_executor().now();
    let state = window.use_keyed_state(key, cx, |_, _| ColorMotion {
        from: target,
        to: target,
        started: now,
    });
    let at = |motion: &ColorMotion| {
        let t = now.saturating_duration_since(motion.started).as_secs_f32() / tween.duration.max(1e-6);
        if t >= 1. {
            (motion.to, true)
        } else {
            (mix_css(motion.from, motion.to, tween.easing.apply(t)), false)
        }
    };
    let (color, done) = state.update(cx, |motion, _| {
        if motion.to != target {
            let (current, _) = at(motion);
            *motion = ColorMotion {
                from: current,
                to: target,
                started: now,
            };
        }
        at(motion)
    });
    if !done {
        window.request_animation_frame();
    }
    color
}

/// framer-motion's `AnimatePresence`: while `shown`, or while leaving after `shown` turned false, the progress from 0
/// (hidden) to 1 (shown); `None` once it has left. The first frame it is shown, it enters from 0.
pub fn presence(
    window: &mut Window,
    cx: &mut App,
    key: impl Into<ElementId>,
    shown: bool,
    transition: impl Into<Transition>,
) -> Option<f32> {
    presence_with_initial(window, cx, key, shown, true, transition)
}

/// [`presence`] with `AnimatePresence`'s `initial`: with `initial` false (`initial={false}`), an element shown on the
/// first frame is drawn shown at once, and only later changes move.
pub fn presence_with_initial(
    window: &mut Window,
    cx: &mut App,
    key: impl Into<ElementId>,
    shown: bool,
    initial: bool,
    transition: impl Into<Transition>,
) -> Option<f32> {
    let target = if shown { 1. } else { 0. };
    let start = if initial { 0. } else { target };
    let value = animate_from(window, cx, key, start, target, transition);
    (shown || value != 0.).then_some(value)
}

/// framer-motion's keyframes without `times`: the value at progress `t` (0 to 1) through `values`, spaced evenly,
/// each step along `easing`. A transition with no `ease` eases keyframes by framer-motion's `easeOut`
/// ([`Easing::EASE_OUT`], measured frame by frame on easyui.site).
pub fn keyframes(values: &[f32], t: f32, easing: Easing) -> f32 {
    let steps = values.len().saturating_sub(1);
    if steps == 0 {
        return values.first().copied().unwrap_or(0.);
    }
    let t = t.clamp(0., 1.) * steps as f32;
    let step = (t.floor() as usize).min(steps - 1);
    values[step] + (values[step + 1] - values[step]) * easing.apply(t - step as f32)
}

/// framer-motion's keyframes of `opacity` with one `easing`, at progress `t` (0 to 1). framer-motion runs `opacity`
/// with the Web Animations API, which eases the whole run once and goes straight between the keyframes (measured frame
/// by frame on easyui.site); [`keyframes`] eases each step, as framer-motion does for the values it runs itself (`x`,
/// `y`, `scale`) and as CSS's `@keyframes` (`animate-pulse`) do. A transition with no `ease` eases them by
/// framer-motion's `easeOut` ([`Easing::EASE_OUT`]), as for [`keyframes`].
pub fn opacity_keyframes(values: &[f32], t: f32, easing: Easing) -> f32 {
    keyframes(values, easing.apply(t.clamp(0., 1.)), Easing::Linear)
}

/// `a` at `t` = 0 and `b` at `t` = 1, in between on the line between them (and past them when `t` overshoots).
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Two colors mixed as the framer-motion of easyui.site mixes the colors it animates: each sRGB channel and the alpha on
/// the line between them. (Measured frame by frame on its Expandable Search and Draw Checkbox; mixing in linear light,
/// as framer-motion's `mix` does, comes out lighter in between.)
pub fn mix(a: impl Into<Hsla>, b: impl Into<Hsla>, t: f32) -> Hsla {
    let (a, b): (Rgba, Rgba) = (a.into().into(), b.into().into());
    Rgba {
        r: lerp(a.r, b.r, t).clamp(0., 1.),
        g: lerp(a.g, b.g, t).clamp(0., 1.),
        b: lerp(a.b, b.b, t).clamp(0., 1.),
        a: lerp(a.a, b.a, t).clamp(0., 1.),
    }
    .into()
}

/// Two colors mixed as a CSS `transition` mixes them: in sRGB as written, with the alpha premultiplied, so a
/// transparent end takes no color of its own.
pub fn mix_css(a: impl Into<Hsla>, b: impl Into<Hsla>, t: f32) -> Hsla {
    let (a, b): (Rgba, Rgba) = (a.into().into(), b.into().into());
    let alpha = lerp(a.a, b.a, t);
    if alpha <= 0. {
        return Rgba { a: 0., ..b }.into();
    }
    let channel = |x: f32, y: f32| (lerp(x * a.a, y * b.a, t) / alpha).clamp(0., 1.);
    Rgba {
        r: channel(a.r, b.r),
        g: channel(a.g, b.g),
        b: channel(a.b, b.b),
        a: alpha,
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestBackgroundExecutorExt as _;

    // Measured on easyui.site's Expandable Search: its border's red, from #1F1F1F to #4A4A4A, frame by frame. Mixing in
    // linear light, as framer-motion's own `mix` reads, gives 44, 58, 66 and 72 instead.
    #[test]
    fn colors_mix_as_easyui_site_animates_them() {
        for (t, red) in [(0.22, 40.), (0.52, 52.), (0.73, 62.), (0.89, 70.)] {
            let mixed: Rgba = mix(gpui::rgb(0x1f1f1f), gpui::rgb(0x4a4a4a), t).into();
            assert!((mixed.r * 255. - red).abs() < 1.6, "{t}: {}", mixed.r * 255.);
        }
    }

    // The springs are solved in closed form for three regimes; a sign wrong in one of them still type-checks.
    // framer-motion looks for rest at every 50ms of a spring and ends it, at its target, at the first one found.
    #[test]
    fn a_spring_ends_at_the_first_50ms_it_is_at_rest_by() {
        for (spring, millis) in [(Spring::GENTLE, 800), (Spring::RESPONSIVE, 450), (Spring::SNAPPY, 450)] {
            let lasts = spring.duration().as_secs_f32();
            assert!((lasts - millis as f32 / 1000.).abs() < 1e-4, "{spring:?}: {lasts}s");
            // Rest is not yet found at the step before.
            let before = (millis - 50) as f32 / 1000.;
            let (x, v) = spring.at(0., 1., 0., before);
            assert!(!Spring::at_rest(0., 1., x, v), "{spring:?} at {before}s");
        }
    }

    #[test]
    fn springs_start_where_asked_and_come_to_rest_at_the_target() {
        for spring in [
            Spring::DEFAULT,
            Spring::SNAPPY,
            Spring::new(100., 20., 1.),
            Spring::new(100., 40., 1.),
        ] {
            let (x0, v0) = spring.at(0., 1., 3., 0.);
            assert!(
                (x0 - 0.).abs() < 1e-5 && (v0 - 3.).abs() < 1e-3,
                "{spring:?}: {x0} {v0}"
            );
            let (x, v) = spring.at(0., 1., 3., 8.);
            assert!((x - 1.).abs() < 1e-3 && v.abs() < 1e-2, "{spring:?}: {x} {v}");
        }
    }

    // Values of framer-motion's findSpring for transitions EasyUI writes; a slip in Newton's step still converges
    // to some spring.
    #[test]
    fn keyframes_pass_each_value_at_its_time() {
        let values = [0., -12., 10., 0.];
        assert_eq!(keyframes(&values, 0., Easing::EASE_IN_OUT), 0.);
        assert!((keyframes(&values, 1. / 3., Easing::EASE_IN_OUT) + 12.).abs() < 1e-4);
        assert!((keyframes(&values, 2. / 3., Easing::EASE_IN_OUT) - 10.).abs() < 1e-4);
        assert_eq!(keyframes(&values, 1., Easing::EASE_IN_OUT), 0.);
        assert!((keyframes(&values, 1. / 6., Easing::Linear) + 6.).abs() < 1e-4);
        // Eased once over the whole run, a keyframe comes when the eased progress reaches it.
        let pulse = [1., 0.5, 1.];
        assert!((opacity_keyframes(&pulse, 0.5, Easing::EASE_IN_OUT) - 0.5).abs() < 1e-3);
        let eased = Easing::EASE_IN_OUT.apply(0.25);
        assert!((opacity_keyframes(&pulse, 0.25, Easing::EASE_IN_OUT) - (1. - eased)).abs() < 1e-4);
    }

    #[test]
    fn duration_springs_match_framer_motion() {
        let near = |spring: Spring, stiffness: f32, damping: f32| {
            (spring.stiffness - stiffness).abs() < 0.5 && (spring.damping - damping).abs() < 0.1
        };
        assert!(near(Spring::from_duration(0.34, 0.), 737.5, 54.3));
        assert!(near(Spring::from_duration(0.3, 0.08), 790.7, 51.7));
        assert!(near(Spring::from_duration(0.45, 0.08), 351.4, 34.5));
    }

    #[test]
    fn cubic_bezier_matches_css_at_its_middle() {
        // CSS's `ease-in-out` is symmetric about (0.5, 0.5).
        assert!((Easing::EASE_IN_OUT.apply(0.5) - 0.5).abs() < 1e-3);
        assert!(Easing::EASE_OUT.apply(0.25) > 0.25);
    }

    // The motions run by the app's clock (GPUI's background executor), which a test moves with `advance_clock`.
    #[gpui::test]
    fn motions_come_to_an_end_as_the_clock_of_a_test_moves(cx: &mut gpui::TestAppContext) {
        use std::cell::Cell;
        use std::rc::Rc;

        use gpui::{IntoElement, ParentElement};

        struct Probe {
            target: Rc<Cell<f32>>,
            color: Rc<Cell<Hsla>>,
            drawn: Rc<Cell<(f32, Hsla)>>,
        }
        impl gpui::Render for Probe {
            fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
                let value = animate(window, cx, "value", self.target.get(), Spring::SNAPPY);
                let shade = transition_color(window, cx, "shade", self.color.get(), Tween::TAILWIND);
                self.drawn.set((value, shade));
                gpui::div().child("probe")
            }
        }

        let target = Rc::new(Cell::new(0.));
        let color = Rc::new(Cell::new(gpui::black()));
        let drawn = Rc::new(Cell::new((0., gpui::black())));
        let (_, mut cx) = cx.add_window_view({
            let (target, color, drawn) = (target.clone(), color.clone(), drawn.clone());
            move |_, _| Probe { target, color, drawn }
        });
        let cx = &mut cx;
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked_with_frame();
            cx.update(|window, _| window.refresh());
            cx.run_until_parked_with_frame();
        };
        draw(cx);
        assert_eq!(drawn.get(), (0., gpui::black()));
        target.set(1.);
        color.set(gpui::white());
        draw(cx);
        // Set off, and nothing has gone by on the test's clock.
        assert_eq!(drawn.get(), (0., gpui::black()));
        cx.background_executor().advance_clock(Duration::from_millis(60));
        draw(cx);
        let (value, shade) = drawn.get();
        assert!(value > 0. && value < 1.2, "{value}");
        assert!(shade.l > 0. && shade.l < 1., "{shade:?}");
        cx.background_executor().advance_clock(Duration::from_secs(2));
        draw(cx);
        assert_eq!(drawn.get(), (1., gpui::white()));
    }
}
