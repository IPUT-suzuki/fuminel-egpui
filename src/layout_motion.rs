//! framer-motion's `layout` prop for the rows of a list (Activity Feed's events, Animated File Upload's files): when the
//! list changes and a row is laid out somewhere else, it is drawn where it was and moves to its new place.
//!
//! It moves as framer-motion moves a layout (`animateSingleValue(motionValue, [0, 1000], ..)`): one progress from 0 to
//! 1000 that both axes follow, from rest, so a spring ends at the same time for any distance (its rest is found over
//! 1000, at every 50ms), and a row laid out elsewhere again while it moves is drawn where it is and sets off from rest.
//! A row moves by the layout without the scrolling of the lists around it, as framer-motion measures it, so scrolling
//! moves it with the list and not out of it.

use std::panic::Location;
use web_time::Instant;

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels,
    Point, Window, point, px,
};

use crate::motion::{Timing, run_from_rest};

/// `child`, moved by its layout animation. `generation` counts the changes of the list: a row moves when it is laid out
/// elsewhere in a frame whose generation differs from the frame before, as framer-motion animates the layouts a render
/// changes. Between changes (a window resized, a row growing as it opens), it follows its layout at once.
///
/// `timing` is a [`Spring`](crate::motion::Spring) or a [`Tween`](crate::motion::Tween) (or any [`Timing`]); it is read
/// as framer-motion reads a layout's transition, from rest and over the whole of the way.
pub fn layout_motion(
    id: impl Into<ElementId>,
    timing: impl Into<Timing>,
    generation: u64,
    child: impl IntoElement,
) -> LayoutMotion {
    LayoutMotion {
        id: id.into(),
        timing: timing.into(),
        generation,
        animated: true,
        child: child.into_any_element(),
    }
}

/// A row that moves to where it is laid out anew ([`layout_motion`]).
pub struct LayoutMotion {
    id: ElementId,
    timing: Timing,
    generation: u64,
    animated: bool,
    child: AnyElement,
}

impl LayoutMotion {
    /// Whether the row moves (the default). Where it does not, as where the OS asks for less motion, it is at its
    /// layout at once.
    pub fn animated(mut self, animated: bool) -> Self {
        self.animated = animated;
        self
    }
}

/// Where a row was laid out, and the offset it moves back to zero from.
struct State {
    layout: Point<Pixels>,
    from: Point<f32>,
    started: Instant,
    generation: u64,
}

impl State {
    /// The offset now, and whether it still moves.
    fn offset(&self, timing: Timing, now: Instant) -> (Point<f32>, bool) {
        if self.from == point(0., 0.) {
            return (self.from, false);
        }
        let (progress, moving) = run_from_rest(timing, now.saturating_duration_since(self.started).as_secs_f32());
        if !moving {
            return (point(0., 0.), false);
        }
        let left = 1. - progress;
        (point(self.from.x * left, self.from.y * left), true)
    }
}

impl Element for LayoutMotion {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // The place in the layout, without the scrolling of the lists around it.
        let layout = bounds.origin - window.element_offset();
        let now = cx.background_executor().now();
        let (timing, generation, animated) = (self.timing, self.generation, self.animated);
        let offset = match id {
            Some(id) => window.with_element_state(id, |state: Option<State>, window| {
                let mut state = state.unwrap_or(State {
                    layout,
                    from: point(0., 0.),
                    started: now,
                    generation,
                });
                if state.layout != layout {
                    if animated && state.generation != generation {
                        // Drawn where it was: its old place and offset, from its new place.
                        let (current, _) = state.offset(timing, now);
                        let moved = state.layout - layout;
                        state.from = point(current.x + f32::from(moved.x), current.y + f32::from(moved.y));
                        state.started = now;
                    } else if !animated {
                        state.from = point(0., 0.);
                    }
                    state.layout = layout;
                }
                state.generation = generation;
                let (offset, moving) = if animated {
                    state.offset(timing, now)
                } else {
                    (point(0., 0.), false)
                };
                if moving {
                    window.request_animation_frame();
                }
                (offset, state)
            }),
            None => point(0., 0.),
        };
        window.with_element_offset(point(px(offset.x), px(offset.y)), |window| {
            self.child.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestBackgroundExecutorExt as _;
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Duration;

    use gpui::{Context, InteractiveElement, ParentElement, Render, Styled, TestAppContext, VisualTestContext, div};

    use super::*;
    use crate::motion::{Easing, Spring, Tween};

    fn state(from: Point<f32>, now: Instant) -> State {
        State {
            layout: point(px(0.), px(0.)),
            from,
            started: now,
            generation: 0,
        }
    }

    #[test]
    fn a_row_is_drawn_where_it_was_and_both_axes_follow_one_progress() {
        let now = Instant::now();
        let from = point(40., -100.);
        let row = state(from, now);
        let spring = Timing::Spring(Spring::GENTLE);
        assert_eq!(row.offset(spring, now), (from, true));
        let at = now + Duration::from_millis(200);
        let (offset, moving) = row.offset(spring, at);
        assert!(moving);
        let left = offset.y / from.y;
        assert!((offset.x / from.x - left).abs() < 1e-5, "{offset:?}");
        let progress = Spring::GENTLE.at(0., 1000., 0., 0.2).0 / 1000.;
        assert!((left - (1. - progress)).abs() < 1e-5, "{left}");
    }

    // Until it ends, a row moves along the same curve as a spring moved over its own distance in pixels: only the time it
    // ends at (found over 1000, as framer-motion finds it) differs from the layout motion that ran over the distance.
    #[test]
    fn a_row_moves_along_the_curve_a_spring_over_its_own_distance_moved() {
        let now = Instant::now();
        let row = state(point(0., 120.), now);
        for millis in [30, 90, 180, 300] {
            let t = millis as f32 / 1000.;
            let (offset, moving) = row.offset(Timing::Spring(Spring::SNAPPY), now + Duration::from_millis(millis));
            assert!(moving);
            let over_its_distance = Spring::SNAPPY.at(120., 0., 0., t).0;
            assert!(
                (offset.y - over_its_distance).abs() < 2e-3,
                "{millis}ms: {} for {over_its_distance}",
                offset.y
            );
        }
    }

    #[test]
    fn a_spring_ends_at_the_same_time_for_any_distance_found_by_the_rest_of_a_move_of_1000() {
        let now = Instant::now();
        let spring = Timing::Spring(Spring::GENTLE);
        let ends = Duration::from_secs_f32(Spring::GENTLE.settle_time(0., 1000., 0.));
        for distance in [3., 40., 400.] {
            let row = state(point(0., distance), now);
            assert!(
                row.offset(spring, now + ends - Duration::from_millis(1)).1,
                "{distance}"
            );
            assert_eq!(row.offset(spring, now + ends), (point(0., 0.), false), "{distance}");
        }
        // Over 1000, rest is found by the measure for a long move: later than over 1.
        assert!(ends > Duration::from_secs_f32(Spring::GENTLE.settle_time(0., 1., 0.)));
    }

    #[test]
    fn a_tween_moves_by_its_curve_and_a_row_not_to_move_stays_where_it_is_laid_out() {
        let now = Instant::now();
        let tween = Timing::Tween(Tween::TAILWIND);
        let row = state(point(0., 80.), now);
        let (offset, moving) = row.offset(tween, now + Duration::from_millis(75));
        assert!(moving);
        assert!(
            (offset.y - 80. * (1. - Easing::TAILWIND.apply(0.5))).abs() < 1e-4,
            "{offset:?}"
        );
        assert_eq!(
            row.offset(tween, now + Duration::from_millis(150)),
            (point(0., 0.), false)
        );
        assert_eq!(state(point(0., 0.), now).offset(tween, now), (point(0., 0.), false));
        let at_once = Timing::Tween(Tween::new(0., Easing::Linear));
        assert_eq!(row.offset(at_once, now), (point(0., 0.), false));
    }

    /// A row that is laid out `shift` px lower once the list has changed (`generation` 1).
    struct List {
        shift: Rc<Cell<f32>>,
        generation: Rc<Cell<u64>>,
        animated: bool,
    }

    impl Render for List {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let row = div().debug_selector(|| "row".into()).w(px(40.)).h(px(20.));
            div()
                .size_full()
                .child(div().h(px(self.shift.get())))
                .child(layout_motion("row", Spring::GENTLE, self.generation.get(), row).animated(self.animated))
        }
    }

    // A row moves by the clock a test moves with `advance_clock`.
    #[gpui::test]
    fn a_row_laid_out_elsewhere_moves_from_where_it_was_as_the_clock_of_a_test_moves(cx: &mut TestAppContext) {
        for animated in [true, false] {
            let (shift, generation) = (Rc::new(Cell::new(0.)), Rc::new(Cell::new(0)));
            let (view, mut cx) = cx.add_window_view({
                let (shift, generation) = (shift.clone(), generation.clone());
                move |_, _| List {
                    shift,
                    generation,
                    animated,
                }
            });
            let cx = &mut cx;
            let top = |cx: &mut VisualTestContext| f32::from(cx.debug_bounds("row").expect("drawn").origin.y);
            let draw = |cx: &mut VisualTestContext| {
                cx.update(|_, cx| cx.notify(view.entity_id()));
                cx.run_until_parked_with_frame();
                cx.update(|window, _| window.refresh());
                cx.run_until_parked_with_frame();
            };
            draw(cx);
            let first = top(cx);
            shift.set(100.);
            generation.set(1);
            draw(cx);
            if animated {
                assert!(
                    (top(cx) - first).abs() < 1e-3,
                    "drawn where it was: {} for {first}",
                    top(cx)
                );
                cx.background_executor().advance_clock(Duration::from_millis(200));
                draw(cx);
                let (mid, ends) = (top(cx), first + 100.);
                assert!(mid > first + 1. && mid < ends - 1., "on its way: {mid}");
                cx.background_executor().advance_clock(Duration::from_secs(5));
                draw(cx);
                assert!((top(cx) - ends).abs() < 1e-3, "there: {}", top(cx));
            } else {
                assert!(
                    (top(cx) - (first + 100.)).abs() < 1e-3,
                    "at its layout at once: {}",
                    top(cx)
                );
            }
        }
    }
}
