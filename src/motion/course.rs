//! Values that move to where they are set, as a CSS transition or framer-motion moves one: [`Course`] keeps one value
//! (the app drives it with its own clock), and [`TransitionExt::with_transition`] draws an element at values that move.
//!
//! [`animate`](super::animate) keeps a value for a component's state and moves it as framer-motion does. A [`Course`]
//! also moves one as a CSS transition does, and as framer-motion moves a spring set by its time and bounce:
//!
//! - [`Timing::Css`]: set back to where it set off from while it moves, it goes back in as much of its time as it had
//!   come (CSS Transitions Level 1's reversing shortening). Set anywhere else, it takes its whole time from where it is.
//! - [`Timing::Tween`]: a framer-motion tween. Set anew while it moves, it takes its whole time from where it is.
//! - [`Timing::Spring`]: a spring set by its physics. Set anew while it moves, it goes on as fast as it went.
//! - [`Timing::DurationSpring`]: a spring set by its time and bounce. It ends at its time, whatever the distance, and set
//!   anew while it moves, it sets off from rest, as framer-motion sets off one that is to end at its time.

use web_time::Instant;

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels,
    Window,
};

use super::{Spring, Tween};

/// A spring set by its time and bounce (framer-motion's `{ type: "spring", duration, bounce }`).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct DurationSpring {
    /// Seconds it takes, held within 0.01 and 10 as framer-motion holds it.
    pub duration: f32,
    /// How much it passes its target: 0 does not pass it, and the nearer to 1, the more.
    pub bounce: f32,
}

impl DurationSpring {
    /// A spring that ends at `duration` seconds, bouncing by `bounce`.
    pub const fn new(duration: f32, bounce: f32) -> Self {
        Self { duration, bounce }
    }

    /// The seconds it runs: [`DurationSpring::duration`] held within 0.01 and 10.
    pub fn seconds(self) -> f32 {
        self.duration.clamp(0.01, 10.)
    }

    /// The spring of the physics framer-motion finds for it ([`Spring::from_duration`]).
    pub fn spring(self) -> Spring {
        Spring::from_duration(self.seconds(), self.bounce)
    }

    /// How far a run of it from rest has come to its target (0 to 1, and past 1 where it bounces) `delta` of the way
    /// through its time: 1 from the end on, where framer-motion puts it at its target.
    pub fn at(self, delta: f32) -> f32 {
        if delta >= 1. {
            return 1.;
        }
        self.spring().at(0., 1., 0., delta.max(0.) * self.seconds()).0
    }
}

/// How a [`Course`] moves to where it is set.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Timing {
    /// A CSS transition ([`Tween`] is one): set back to where it set off from while it moves, it goes back in as much of
    /// its time as it had come.
    Css(Tween),
    /// A framer-motion tween: set anew while it moves, it takes its whole time from where it is.
    Tween(Tween),
    /// A framer-motion spring set by its physics, run for as long as framer-motion runs it over the distance moved. Set
    /// anew while it moves, it goes on as fast as it went.
    Spring(Spring),
    /// A framer-motion spring set by its time and bounce. Set anew while it moves, it sets off from rest.
    DurationSpring(DurationSpring),
}

impl From<Tween> for Timing {
    fn from(tween: Tween) -> Self {
        Self::Css(tween)
    }
}

impl From<Spring> for Timing {
    fn from(spring: Spring) -> Self {
        Self::Spring(spring)
    }
}

impl From<DurationSpring> for Timing {
    fn from(spring: DurationSpring) -> Self {
        Self::DurationSpring(spring)
    }
}

/// A value, and where it is going and how it gets there: CSS Transitions Level 1's starting of a transition and its
/// shortening of one that goes back to where it set off from; framer-motion's start of a new animation from where the
/// value is.
///
/// A course reads no clock of its own: give it the time now (`cx.background_executor().now()`, which a test moves with
/// `advance_clock`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Course {
    to: f32,
    run: Option<Run>,
}

/// A transition, from where the value was when it was set.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    from: f32,
    /// Where a CSS transition back is shortened to (the reversing-adjusted start value).
    back_to: f32,
    /// The part of the full time a CSS transition back takes (the reversing shortening factor).
    shortening: f32,
    start: Instant,
    ride: Ride,
}

/// The curve a run takes, over its time.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ride {
    Css(Tween),
    Tween(Tween),
    /// A spring of physics set off at a speed (units a second), run for `settle` seconds.
    Moved {
        spring: Spring,
        velocity: f32,
        settle: f32,
    },
    /// A spring set by its time, set off from rest.
    Sprung(DurationSpring),
}

impl Ride {
    fn seconds(self) -> f32 {
        match self {
            Self::Css(tween) | Self::Tween(tween) => tween.duration,
            Self::Moved { settle, .. } => settle,
            Self::Sprung(spring) => spring.seconds(),
        }
    }
}

impl Run {
    /// A run from `from` to `to` by `timing`, set off at `velocity` a second where a spring of physics goes on as fast
    /// as the value went.
    fn new(from: f32, to: f32, timing: Timing, velocity: f32, start: Instant) -> Self {
        let ride = match timing {
            Timing::Css(tween) => Ride::Css(tween),
            Timing::Tween(tween) => Ride::Tween(tween),
            Timing::Spring(spring) => Ride::Moved {
                spring,
                velocity,
                settle: spring.settle_time(from, to, velocity),
            },
            Timing::DurationSpring(spring) => Ride::Sprung(spring),
        };
        Self {
            from,
            back_to: from,
            shortening: 1.,
            start,
            ride,
        }
    }

    fn progress(&self, now: Instant) -> f32 {
        let seconds = self.ride.seconds();
        if seconds <= 0. {
            return 1.;
        }
        self.secs(now) / seconds
    }

    fn secs(&self, now: Instant) -> f32 {
        now.saturating_duration_since(self.start).as_secs_f32()
    }

    /// Where the value is at `now`, while the run goes on.
    fn value(&self, to: f32, now: Instant) -> f32 {
        let along = |part: f32| self.from + (to - self.from) * part;
        match self.ride {
            Ride::Css(tween) | Ride::Tween(tween) => along(tween.easing.apply(self.progress(now))),
            Ride::Sprung(spring) => along(spring.at(self.progress(now))),
            Ride::Moved { spring, velocity, .. } => spring.at(self.from, to, velocity, self.secs(now)).0,
        }
    }
}

impl Course {
    /// The value at rest at `to`, as it is first drawn.
    pub fn at(to: f32) -> Self {
        Self { to, run: None }
    }

    /// Sets the value to go to `to` at `now`, from where it is, by `timing`. A CSS transition back to where it set off
    /// from takes as much of its time as it had come.
    pub fn set(&mut self, to: f32, timing: impl Into<Timing>, now: Instant) {
        if to == self.to {
            return;
        }
        let timing = timing.into();
        let from = self.value(now);
        let velocity = self.velocity(now);
        let running = self.run.filter(|run| run.progress(now) < 1.);
        self.run = match (running, timing) {
            _ if from == to => None,
            (
                Some(
                    old @ Run {
                        ride: Ride::Css(old_tween),
                        ..
                    },
                ),
                Timing::Css(tween),
            ) if old.back_to == to => {
                let come = old_tween.easing.apply(old.progress(now));
                let shortening = (come * old.shortening + 1. - old.shortening).abs().clamp(0., 1.);
                Some(Run {
                    from,
                    back_to: self.to,
                    shortening,
                    start: now,
                    ride: Ride::Css(Tween {
                        duration: tween.duration * shortening,
                        ..tween
                    }),
                })
            }
            _ => Some(Run::new(from, to, timing, velocity, now)),
        };
        self.to = to;
    }

    /// Where the value is at `now`.
    pub fn value(&self, now: Instant) -> f32 {
        match self.run {
            Some(run) if run.progress(now) < 1. => run.value(self.to, now),
            _ => self.to,
        }
    }

    /// Where the value is going.
    pub fn target(&self) -> f32 {
        self.to
    }

    /// How fast the value goes at `now`, a second, where a spring of physics moves it: only such a spring is set off as
    /// fast as the value goes.
    pub fn velocity(&self, now: Instant) -> f32 {
        match self.run {
            Some(
                run @ Run {
                    ride: Ride::Moved { spring, velocity, .. },
                    ..
                },
            ) if run.progress(now) < 1. => spring.at(run.from, self.to, velocity, run.secs(now)).1,
            _ => 0.,
        }
    }

    /// Whether the value still moves at `now`: until then, what shows it is to be drawn again at each frame.
    pub fn moving(&self, now: Instant) -> bool {
        self.run.is_some_and(|run| run.progress(now) < 1.)
    }
}

/// How far a run from rest by `timing` has come to its target `secs` after it set off (0 at the start, 1 at the target,
/// and past 1 where a spring bounces), and whether it still runs.
///
/// A spring of physics is run as framer-motion runs a layout animation: over a distance of 1000, whatever the distance
/// moved, so its rest is found by the measure for a long move and it ends at the same time for any distance.
pub(crate) fn run_from_rest(timing: Timing, secs: f32) -> (f32, bool) {
    match timing {
        Timing::Css(tween) | Timing::Tween(tween) => {
            if tween.duration <= 0. || secs >= tween.duration {
                (1., false)
            } else {
                (tween.easing.apply(secs / tween.duration), true)
            }
        }
        Timing::Spring(spring) => {
            if secs >= spring.settle_time(0., LAYOUT_DISTANCE, 0.) {
                (1., false)
            } else {
                (spring.at(0., LAYOUT_DISTANCE, 0., secs).0 / LAYOUT_DISTANCE, true)
            }
        }
        Timing::DurationSpring(spring) => {
            if secs >= spring.seconds() {
                (1., false)
            } else {
                (spring.at(secs / spring.seconds()), true)
            }
        }
    }
}

/// The distance framer-motion's layout animations run over (`animateSingleValue(motionValue, [0, 1000], ..)`).
const LAYOUT_DISTANCE: f32 = 1000.;

/// An element with a value that moves to where it is set: drawn first at it, and moving from where it is by `timing`
/// each time it is set elsewhere.
pub trait TransitionExt: IntoElement + Sized + 'static {
    /// `animator` draws the element at the value, which goes to `to`. `id` keeps where the value is, among the
    /// element's siblings: it does not change with `to`.
    fn with_transition(
        self,
        id: impl Into<ElementId>,
        to: f32,
        timing: impl Into<Timing>,
        animator: impl Fn(Self, f32) -> Self + 'static,
    ) -> Transitioned<Self> {
        self.with_transitions(id, [to], [timing.into()], move |element, [value]| {
            animator(element, value)
        })
    }

    /// As [`Self::with_transition`], for values that each go to their `to` by their `timing`.
    fn with_transitions<const N: usize>(
        self,
        id: impl Into<ElementId>,
        to: [f32; N],
        timing: [Timing; N],
        animator: impl Fn(Self, [f32; N]) -> Self + 'static,
    ) -> Transitioned<Self, N> {
        Transitioned {
            id: id.into(),
            to,
            timing,
            entering: None,
            element: Some(self),
            animator: Box::new(animator),
        }
    }
}

impl<E: IntoElement + 'static> TransitionExt for E {}

/// An element drawn at values that move to where they are set ([`TransitionExt::with_transition`]).
pub struct Transitioned<E, const N: usize = 1> {
    id: ElementId,
    to: [f32; N],
    timing: [Timing; N],
    /// Where the values set off from as the element is first drawn, and how they go from there.
    entering: Option<([f32; N], [Timing; N])>,
    element: Option<E>,
    animator: Box<dyn Fn(E, [f32; N]) -> E>,
}

impl<E, const N: usize> Transitioned<E, N> {
    /// The values drawn first at `from`, going from there to their `to` by `timing` (framer-motion's `initial`).
    pub fn entering(mut self, from: [f32; N], timing: [Timing; N]) -> Self {
        self.entering = Some((from, timing));
        self
    }

    /// Its values' courses at `now`: each set to go to its `to` from where `courses` had it, or, at first, from where
    /// they enter or there.
    fn courses(&self, courses: Option<[Course; N]>, now: Instant) -> [Course; N] {
        let (mut courses, timing) = match (courses, self.entering) {
            (Some(courses), _) => (courses, self.timing),
            (None, Some((from, timing))) => (from.map(Course::at), timing),
            (None, None) => (self.to.map(Course::at), self.timing),
        };
        for ((course, to), timing) in courses.iter_mut().zip(self.to).zip(timing) {
            course.set(to, timing, now);
        }
        courses
    }

    /// Its values `after` it sets off from `from`, as a window draws them once it was drawn at `from`.
    #[cfg(test)]
    fn drawn_after(&self, from: [f32; N], after: std::time::Duration) -> [f32; N] {
        let start = Instant::now();
        self.courses(Some(from.map(Course::at)), start)
            .map(|course| course.value(start + after))
    }
}

impl<E: IntoElement + 'static, const N: usize> Element for Transitioned<E, N> {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, AnyElement) {
        let now = cx.background_executor().now();
        let id = id.expect("a transition has an id");
        let (values, moving) = window.with_element_state(id, |courses: Option<[Course; N]>, _| {
            let courses = self.courses(courses, now);
            let moving = courses.iter().any(|course| course.moving(now));
            ((courses.map(|course| course.value(now)), moving), courses)
        });
        if moving {
            window.request_animation_frame();
        }
        let element = self.element.take().expect("an element is laid out once");
        let mut element = (self.animator)(element, values).into_any_element();
        (element.request_layout(window, cx), element)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        element: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        element.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        element: &mut AnyElement,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        element.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestBackgroundExecutorExt as _;
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Duration;

    use gpui::{Context, ParentElement, Render, div};

    use super::*;
    use crate::motion::Easing;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn a_value_is_drawn_first_where_it_is_set_and_moves_only_once_set_elsewhere() {
        let start = Instant::now();
        let mut course = Course::at(0.25);
        assert_eq!(course.value(start), 0.25);
        assert!(!course.moving(start));
        course.set(0.25, Tween::TAILWIND, start + 10 * MS);
        assert!(!course.moving(start + 10 * MS));

        course.set(0., Tween::TAILWIND, start);
        assert!(course.moving(start));
        assert_eq!(course.value(start), 0.25);
        let halfway = course.value(start + 75 * MS);
        assert!(
            (halfway - 0.25 * (1. - Easing::TAILWIND.apply(0.5))).abs() < 1e-6,
            "{halfway}"
        );
        assert_eq!(course.value(start + 150 * MS), 0.);
        assert!(!course.moving(start + 150 * MS));
    }

    #[test]
    fn a_css_transition_set_back_while_moving_goes_back_in_as_much_time_as_it_came() {
        let start = Instant::now();
        let mut course = Course::at(0.);
        course.set(0.25, Tween::TAILWIND, start);
        let set_back = start + 60 * MS;
        let there = course.value(set_back);
        course.set(0., Tween::TAILWIND, set_back);
        assert_eq!(course.value(set_back), there);
        // It had come `ease(60/150)` of the way: going back takes as much of the 150ms.
        let back = Duration::from_secs_f32(0.15 * Easing::TAILWIND.apply(0.4));
        assert!(course.moving(set_back + back - MS));
        assert!(!course.moving(set_back + back + MS));
        assert_eq!(course.value(set_back + back + MS), 0.);

        // Set elsewhere, it takes the full time from where it is.
        let mut course = Course::at(0.);
        course.set(0.25, Tween::TAILWIND, start);
        course.set(0.5, Tween::TAILWIND, start + 60 * MS);
        assert!(course.moving(start + 200 * MS));
        assert_eq!(course.value(start + 210 * MS), 0.5);
    }

    #[test]
    fn a_framer_motion_tween_set_back_while_moving_takes_its_whole_time_from_where_it_is() {
        let start = Instant::now();
        let tween = Timing::Tween(Tween::TAILWIND);
        let mut course = Course::at(0.);
        course.set(1., tween, start);
        let set_back = start + 60 * MS;
        let there = course.value(set_back);
        course.set(0., tween, set_back);
        assert_eq!(course.value(set_back), there);
        assert!(course.moving(set_back + 149 * MS));
        let halfway = course.value(set_back + 75 * MS);
        assert!(
            (halfway - there * (1. - Easing::TAILWIND.apply(0.5))).abs() < 1e-6,
            "{halfway}"
        );
        assert_eq!(course.value(set_back + 150 * MS), 0.);
    }

    #[test]
    fn a_spring_runs_as_long_as_framer_motion_runs_it_over_the_distance_and_bounces() {
        let spring = Spring::new(520., 40., 0.6);
        let start = Instant::now();
        let mut course = Course::at(6.);
        course.set(44., spring, start);
        let settle = Duration::from_secs_f32(spring.settle_time(6., 44., 0.));
        let at = start + settle / 3;
        let want = 6. + 38. * spring.at(0., 1., 0., (settle / 3).as_secs_f32()).0;
        assert!(
            (course.value(at) - want).abs() < 1e-3,
            "{} for {want}",
            course.value(at)
        );
        assert!(course.moving(start + settle - MS));
        assert!(!course.moving(start + settle));
        assert_eq!(course.value(start + settle), 44.);

        // Set by its time, it ends then whatever the distance, and goes past where it is set on the way.
        let corners = DurationSpring::new(0.35, 0.25);
        let mut course = Course::at(20.);
        course.set(14., corners, start);
        let duration = Duration::from_secs_f32(corners.seconds());
        assert!((1..100).any(|i| course.value(start + duration * i / 100) < 14.));
        assert!(course.moving(start + duration - MS));
        assert_eq!(course.value(start + duration), 14.);
    }

    #[test]
    fn a_spring_of_physics_set_anew_goes_on_as_fast_as_it_went_and_one_set_by_its_time_sets_off_from_rest() {
        let spring = Spring::new(520., 40., 0.6);
        let start = Instant::now();
        let turned = start + 60 * MS;

        let mut glide = Course::at(6.);
        glide.set(44., spring, start);
        let (from, velocity) = (glide.value(turned), glide.velocity(turned));
        assert!(velocity > 100., "{velocity}");
        glide.set(6., spring, turned);
        let gone_on = spring.at(from, 6., velocity, 0.03).0;
        assert!((glide.value(turned + 30 * MS) - gone_on).abs() < 1e-3);
        assert!(
            glide.value(turned + 5 * MS) > from,
            "it goes on down before it turns back"
        );
        assert!((glide.velocity(turned) - velocity).abs() < 1e-2);

        let corners = DurationSpring::new(0.35, 0.25);
        let mut course = Course::at(20.);
        course.set(14., corners, start);
        let from = course.value(turned);
        course.set(20., corners, turned);
        let from_rest = from + (20. - from) * corners.at(0.1);
        let at = turned + Duration::from_secs_f32(corners.seconds() * 0.1);
        assert!((course.value(at) - from_rest).abs() < 1e-4, "{}", course.value(at));
        assert_eq!(course.velocity(turned), 0., "it tells no speed to hand on");
    }

    #[test]
    fn a_duration_spring_is_held_within_framer_motions_times() {
        assert_eq!(DurationSpring::new(0., 0.).seconds(), 0.01);
        assert_eq!(DurationSpring::new(60., 0.).seconds(), 10.);
        assert_eq!(DurationSpring::new(0.35, 0.).at(1.), 1.);
        assert_eq!(DurationSpring::new(0.35, 0.).at(0.), 0.);
    }

    #[test]
    fn a_transitioned_value_enters_from_where_it_is_given_and_sets_off_where_it_is_set() {
        let tween = [Timing::Tween(Tween::TAILWIND)];
        let part = div().with_transition("part", 1., Tween::TAILWIND, |element, _| element);
        assert_eq!(part.drawn_after([1.], Duration::ZERO), [1.]);
        assert_eq!(part.drawn_after([0.], Duration::ZERO), [0.]);
        assert_eq!(part.drawn_after([0.], 150 * MS), [1.]);
        let entering = div()
            .with_transitions("part", [1.], tween, |element, _| element)
            .entering([0.], tween);
        assert_eq!(entering.courses(None, Instant::now())[0].target(), 1.);
    }

    // The clock a test moves with `advance_clock` (GPUI's background executor) is the one a transition reads.
    #[gpui::test]
    fn a_transitioned_value_moves_as_the_clock_of_a_test_moves(cx: &mut gpui::TestAppContext) {
        struct Probe {
            to: Rc<Cell<f32>>,
            drawn: Rc<Cell<f32>>,
        }
        impl Render for Probe {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let drawn = self.drawn.clone();
                div().child(
                    div().with_transition("value", self.to.get(), Tween::TAILWIND, move |element, value| {
                        drawn.set(value);
                        element
                    }),
                )
            }
        }

        let to = Rc::new(Cell::new(0.));
        let drawn = Rc::new(Cell::new(-1.));
        let (_, mut cx) = cx.add_window_view({
            let (to, drawn) = (to.clone(), drawn.clone());
            move |_, _| Probe { to, drawn }
        });
        let cx = &mut cx;
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked_with_frame();
            cx.update(|window, _| window.refresh());
            cx.run_until_parked_with_frame();
        };
        draw(cx);
        assert_eq!(drawn.get(), 0.);
        to.set(1.);
        draw(cx);
        assert_eq!(drawn.get(), 0., "set off, and nothing has gone by on the test's clock");
        cx.background_executor().advance_clock(Duration::from_millis(75));
        draw(cx);
        let halfway = Easing::TAILWIND.apply(0.5);
        assert!((drawn.get() - halfway).abs() < 1e-3, "{}", drawn.get());
        cx.background_executor().advance_clock(Duration::from_secs(1));
        draw(cx);
        assert_eq!(drawn.get(), 1.);
    }
}
