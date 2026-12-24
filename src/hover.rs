//! CSS's `:hover` for GPUI elements, with the colors moving over a transition: the colors an element has at rest and
//! under the pointer ([`HoverColors`]), the colors of what it holds ([`HoverColorsExt::hover_along`]), and styles it
//! takes at once ([`HoverColorsExt::hover_now`], [`HoverColorsExt::hover_group`], [`GroupHoverExt::group_hover_now`]).
//!
//! GPUI's `hover` changes colors at once, and finds nothing under the pointer from a key's press until the pointer
//! moves. A browser's `:hover` stays on what is under the pointer through key presses, and so does everything here.
//!
//! In place of `.hover(|b| b.bg(..))` on an element with an id, give the colors it has at rest and under the pointer
//! (GPUI does not let the color an element was given be read back, so the one at rest is given again):
//!
//! ```no_run
//! use egpui::hover::{HoverColors, HoverColorsExt};
//! use gpui::{div, prelude::*, rgb};
//! # fn view(active: bool) -> impl IntoElement {
//! div()
//!     .id("row")
//!     .when(active, |b| b.bg(rgb(0x262626)))
//!     .hover_colors(HoverColors::default().bg(
//!         if active { rgb(0x262626) } else { gpui::transparent_black().into() },
//!         rgb(0x333333),
//!     ))
//! # }
//! ```
//!
//! Where it is not to change (a disabled button), give it the same color at rest and under the pointer. Opacity and
//! underlines are not colors: CSS changes them at once under `hover:`, and so does `hover_now`.
//!
//! The colors mix in sRGB as CSS mixes `#hex` and `rgb()` colors; [`HoverColors::color_space`] mixes them in Oklab, as
//! CSS mixes `oklch()` colors (Tailwind v4's palette). The transition reads the time from GPUI's clock
//! (`cx.background_executor().now()`).
//!
//! While the colors move, the view the element is drawn in is drawn again on each frame
//! (`Window::request_animation_frame`): in a cached view, that is the whole view.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, DispatchPhase, Element, ElementId, GlobalElementId, Hitbox, HitboxBehavior, Hsla,
    InspectorElementId, InteractiveElement, Interactivity, IntoElement, LayoutId, MouseMoveEvent, ParentElement,
    Pixels, Refineable, SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Window,
};

use crate::motion::{ColorSpace, Course, Tween};

/// The colors an element has at rest and under the pointer: each pair `(at rest, under the pointer)`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HoverColors {
    bg: Option<(Hsla, Hsla)>,
    text: Option<(Hsla, Hsla)>,
    border: Option<(Hsla, Hsla)>,
    space: ColorSpace,
}

impl HoverColors {
    /// The background (`hover:bg-*`).
    pub fn bg(self, rest: impl Into<Hsla>, hovered: impl Into<Hsla>) -> Self {
        Self {
            bg: Some((rest.into(), hovered.into())),
            ..self
        }
    }

    /// The text's color (`hover:text-*`), which what it holds takes unless given its own.
    pub fn text(self, rest: impl Into<Hsla>, hovered: impl Into<Hsla>) -> Self {
        Self {
            text: Some((rest.into(), hovered.into())),
            ..self
        }
    }

    /// The border's color (`hover:border-*`).
    pub fn border(self, rest: impl Into<Hsla>, hovered: impl Into<Hsla>) -> Self {
        Self {
            border: Some((rest.into(), hovered.into())),
            ..self
        }
    }

    /// The space the colors mix in as they move: sRGB unless given ([`ColorSpace::Oklab`] for `oklch()` colors).
    pub fn color_space(self, space: ColorSpace) -> Self {
        Self { space, ..self }
    }

    /// Whether any of them changes under the pointer.
    fn change(&self) -> bool {
        [self.bg, self.text, self.border]
            .into_iter()
            .flatten()
            .any(|(rest, hovered)| rest != hovered)
    }

    /// Sets `style`'s colors `along` of the way from rest to under the pointer.
    fn put(&self, style: &mut StyleRefinement, along: f32) {
        let at = |(rest, hovered): (Hsla, Hsla)| self.space.mix(rest, hovered, along);
        if let Some(bg) = self.bg {
            style.background = Some(at(bg).into());
        }
        if let Some(text) = self.text {
            style.text.color = Some(at(text));
        }
        if let Some(border) = self.border {
            style.border_color = Some(at(border));
        }
    }
}

/// What an element holds, drawn `along` of the way from rest to under the pointer.
type DrawAlong<E> = Box<dyn FnOnce(E, f32) -> E>;

/// An element whose colors change as the pointer comes over it and leaves it ([`HoverColorsExt::hover_colors`]), or
/// what it holds ([`HoverColorsExt::hover_along`]).
pub struct Hovered<E> {
    /// The element's own id, under which it keeps where its colors are.
    id: Option<ElementId>,
    element: Option<E>,
    colors: HoverColors,
    draw: Option<DrawAlong<E>>,
    /// Whether it was given `draw`, which is taken as it is laid out.
    draws: bool,
    tween: Tween,
    /// The style it takes at once under the pointer ([`HoverColorsExt::hover_now`]).
    now: Option<Box<StyleRefinement>>,
    /// The group whose members it lights under the pointer ([`HoverColorsExt::hover_group`]).
    group: Option<SharedString>,
}

/// gpui's `hover`, with the colors changing over time.
pub trait HoverColorsExt: Element + Styled + Sized {
    /// The element with `colors` at rest, moving to theirs under the pointer and back over Tailwind's
    /// `transition-colors`. It keeps where they are under its id.
    fn hover_colors(self, colors: HoverColors) -> Hovered<Self> {
        Hovered {
            id: Element::id(&self),
            element: Some(self),
            colors,
            draw: None,
            draws: false,
            tween: Tween::TAILWIND,
            now: None,
            group: None,
        }
    }

    /// gpui's `hover`: the element takes `f`'s style at once under the pointer, and leaves it at once. It keeps under
    /// its id whether the pointer is over it.
    fn hover_now(self, f: impl FnOnce(StyleRefinement) -> StyleRefinement) -> Hovered<Self> {
        self.hover_colors(HoverColors::default()).hover_now(f)
    }

    /// gpui's `group`: the members of `group` it holds ([`GroupHoverExt::group_hover_now`]) take their style while
    /// the pointer is over it. It keeps under its id whether the pointer is over it.
    fn hover_group(self, group: impl Into<SharedString>) -> Hovered<Self> {
        self.hover_colors(HoverColors::default()).hover_group(group)
    }

    /// The element as `draw` draws it, `along` of the way from rest (0) to under the pointer (1): what it holds
    /// changes as Tailwind's `group-hover:` changes it over `transition-colors`. It keeps where it is under its id.
    fn hover_along(self, draw: impl FnOnce(Self, f32) -> Self + 'static) -> Hovered<Self> {
        Hovered {
            draw: Some(Box::new(draw)),
            draws: true,
            ..self.hover_colors(HoverColors::default())
        }
    }
}

impl<E: StatefulInteractiveElement + Element + Styled> HoverColorsExt for E {}

impl<E> Hovered<E> {
    /// Whether anything of it moves as the pointer comes and goes.
    fn moves(&self) -> bool {
        self.draws || self.colors.change()
    }

    /// Whether anything of it, or of what it holds, changes under the pointer.
    fn change(&self) -> bool {
        self.moves() || self.now.is_some() || self.group.is_some()
    }

    /// As [`HoverColorsExt::hover_now`], along with its colors.
    pub fn hover_now(mut self, f: impl FnOnce(StyleRefinement) -> StyleRefinement) -> Self {
        self.now = Some(Box::new(f(StyleRefinement::default())));
        self
    }

    /// As [`HoverColorsExt::hover_group`], along with its colors.
    pub fn hover_group(mut self, group: impl Into<SharedString>) -> Self {
        self.group = Some(group.into());
        self
    }

    /// Changing over `seconds` (`duration-200` is 0.2) in place of Tailwind's 150ms.
    pub fn duration(mut self, seconds: f32) -> Self {
        self.tween.duration = seconds;
        self
    }

    fn element(&mut self) -> &mut E {
        self.element
            .as_mut()
            .expect("an element is built before it is laid out")
    }
}

impl<E: Styled> Styled for Hovered<E> {
    fn style(&mut self) -> &mut StyleRefinement {
        self.element().style()
    }
}

impl<E: InteractiveElement> InteractiveElement for Hovered<E> {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.element().interactivity()
    }
}

impl<E: StatefulInteractiveElement> StatefulInteractiveElement for Hovered<E> {}

impl<E: ParentElement> ParentElement for Hovered<E> {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.element().extend(elements);
    }
}

/// Whether the pointer is over the element, as its last frame found, and where its colors are going.
struct HoverState {
    hovered: Rc<Cell<bool>>,
    course: Course,
}

impl Default for HoverState {
    fn default() -> Self {
        Self {
            hovered: Rc::default(),
            course: Course::at(0.),
        }
    }
}

impl<E: Element + Styled + 'static> Element for Hovered<E> {
    type RequestLayoutState = (AnyElement, Rc<Cell<bool>>);
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        self.id.clone()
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
    ) -> (LayoutId, Self::RequestLayoutState) {
        let now = cx.background_executor().now();
        let id = id.expect("an element with hover colors has an id");
        let tween = self.tween;
        let (along, moving, hovered) = window.with_element_state(id, |state: Option<HoverState>, _| {
            let mut state = state.unwrap_or_default();
            let to = if state.hovered.get() { 1. } else { 0. };
            state.course.set(to, tween, now);
            let drawn = (state.course.value(now), state.course.moving(now), state.hovered.clone());
            (drawn, state)
        });
        if moving && self.moves() {
            #[cfg(any(test, feature = "test-support"))]
            frames::count(window.current_view());
            window.request_animation_frame();
        }
        let mut element = self.element.take().expect("an element is laid out once");
        if let Some(draw) = self.draw.take() {
            element = draw(element, along);
        }
        self.colors.put(element.style(), along);
        // Not while something is dragged, as gpui's `hover` and `group_hover`.
        let lit = hovered.get() && !cx.has_active_drag();
        #[cfg(any(test, feature = "test-support"))]
        if let Some(id) = &self.id {
            seen::lay(id, lit);
        }
        if lit && let Some(now) = &self.now {
            element.style().refine(now);
        }
        let mut element = element.into_any_element();
        let layout = groups::within(self.group.clone(), lit, || element.request_layout(window, cx));
        (layout, (element, hovered))
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (element, _): &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(id) = &self.id {
            seen::place(id, bounds);
        }
        element.prepaint(window, cx);
        // Over what it holds, as `:hover` is on an element while the pointer is over anything in it, though what
        // holds the pointer back (`occlude`) is; under what is drawn after it.
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (element, hovered): &mut Self::RequestLayoutState,
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        element.paint(window, cx);
        if !self.change() {
            return;
        }
        let view = window.current_view();
        if window.last_input_was_keyboard() {
            // From a key's press until the pointer moves, gpui's `is_hovered` finds nothing under the pointer. What is
            // under it whatever the keys did, gpui finds in a frame drawn: in this one, once it is, as gpui's
            // `on_hover` does.
            let (hitbox, hovered) = (hitbox.clone(), hovered.clone());
            window.defer(cx, move |window, cx| {
                if hitbox.is_hovered_at(window.mouse_position(), window) != hovered.get() {
                    hovered.set(!hovered.get());
                    cx.notify(view);
                }
            });
        } else if hitbox.is_hovered(window) != hovered.get() {
            // Drawn under the pointer, or away from it, without the pointer moving.
            hovered.set(!hovered.get());
            window.request_animation_frame();
        }
        let (hitbox, hovered) = (hitbox.clone(), hovered.clone());
        window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && hitbox.is_hovered(window) != hovered.get() {
                hovered.set(!hovered.get());
                cx.notify(view);
            }
        });
    }
}

/// An element that takes a style at once while the pointer is over the element of its group it is in
/// ([`GroupHoverExt::group_hover_now`]).
pub struct GroupLit<E> {
    element: Option<E>,
    group: SharedString,
    style: Box<StyleRefinement>,
}

/// gpui's `group_hover`, which keeps the style while keys are pressed.
pub trait GroupHoverExt: Element + Styled + Sized {
    /// The element with `f`'s style while the pointer is over the element it is in that names `group`
    /// ([`HoverColorsExt::hover_group`]), as gpui's `group_hover`.
    fn group_hover_now(
        self,
        group: impl Into<SharedString>,
        f: impl FnOnce(StyleRefinement) -> StyleRefinement,
    ) -> GroupLit<Self> {
        GroupLit {
            element: Some(self),
            group: group.into(),
            style: Box::new(f(StyleRefinement::default())),
        }
    }
}

impl<E: Element + Styled> GroupHoverExt for E {}

impl<E> GroupLit<E> {
    /// What it holds, as `f` changes it.
    pub fn map_element(mut self, f: impl FnOnce(E) -> E) -> Self {
        self.element = self.element.map(f);
        self
    }

    fn element(&mut self) -> &mut E {
        self.element
            .as_mut()
            .expect("an element is built before it is laid out")
    }
}

impl<E: Styled> Styled for GroupLit<E> {
    fn style(&mut self) -> &mut StyleRefinement {
        self.element().style()
    }
}

impl<E: InteractiveElement> InteractiveElement for GroupLit<E> {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.element().interactivity()
    }
}

impl<E: StatefulInteractiveElement> StatefulInteractiveElement for GroupLit<E> {}

impl<E: ParentElement> ParentElement for GroupLit<E> {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.element().extend(elements);
    }
}

impl<E: Element + Styled + 'static> Element for GroupLit<E> {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, AnyElement) {
        let mut element = self.element.take().expect("an element is laid out once");
        if groups::lit(&self.group) {
            element.style().refine(&self.style);
        }
        let mut element = element.into_any_element();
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

/// The groups the element being laid out is in, innermost last, each with whether the pointer is over it: what an
/// element of a group lays out is laid out within it.
mod groups {
    use super::*;

    thread_local! {
        static GROUPS: RefCell<Vec<(SharedString, bool)>> = const { RefCell::new(Vec::new()) };
    }

    /// `lay_out`, within `group` (if any), which the pointer is over if `lit`.
    pub(super) fn within<R>(group: Option<SharedString>, lit: bool, lay_out: impl FnOnce() -> R) -> R {
        let Some(group) = group else {
            return lay_out();
        };
        GROUPS.with_borrow_mut(|groups| groups.push((group, lit)));
        let laid_out = lay_out();
        GROUPS.with_borrow_mut(|groups| groups.pop());
        laid_out
    }

    /// Whether the pointer is over the innermost element named `group` that the element being laid out is in.
    pub(super) fn lit(group: &SharedString) -> bool {
        GROUPS.with_borrow(|groups| {
            groups
                .iter()
                .rev()
                .find(|(name, _)| name == group)
                .is_some_and(|&(_, lit)| lit)
        })
    }
}

/// Whether each element with hover parts was lit as it was last laid out, and where it was placed, by its id: what a test
/// sees of its colors, and where it puts the pointer over it. Kept per thread, as a test runs on one.
///
/// For tests only (the `test-support` feature): its form may change between versions.
#[cfg(any(test, feature = "test-support"))]
pub mod seen {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use gpui::{Bounds, ElementId, Pixels};

    thread_local! {
        static SEEN: RefCell<HashMap<String, (bool, Bounds<Pixels>)>> = RefCell::default();
    }

    pub(super) fn lay(id: &ElementId, lit: bool) {
        SEEN.with_borrow_mut(|seen| seen.entry(id.to_string()).or_default().0 = lit);
    }

    pub(super) fn place(id: &ElementId, bounds: Bounds<Pixels>) {
        SEEN.with_borrow_mut(|seen| seen.entry(id.to_string()).or_default().1 = bounds);
    }

    /// Whether the element of `id` was lit as it was last laid out, and the bounds it was last placed at.
    pub fn get(id: &str) -> Option<(bool, Bounds<Pixels>)> {
        SEEN.with_borrow(|seen| seen.get(id).copied())
    }
}

/// How many frames each view was asked to draw for colors moving: a test's measure of what a hover costs. Kept per
/// thread, as a test runs on one.
///
/// For tests only (the `test-support` feature): its form may change between versions.
#[cfg(any(test, feature = "test-support"))]
pub mod frames {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use gpui::EntityId;

    thread_local! {
        static TIMES: RefCell<HashMap<EntityId, usize>> = RefCell::default();
    }

    pub(super) fn count(view: EntityId) {
        TIMES.with_borrow_mut(|times| *times.entry(view).or_default() += 1);
    }

    /// How many frames `view` was asked to draw for hover colors moving, since the thread began.
    pub fn times(view: EntityId) -> usize {
        TIMES.with_borrow(|times| times.get(&view).copied().unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestBackgroundExecutorExt as _;
    use web_time::{Duration, Instant};

    use gpui::{
        AppContext, Context, Empty, Modifiers, MouseButton, Render, TestAppContext, VisualTestContext, div, point, px,
        rgb, rgba,
    };

    use super::*;
    use crate::motion::mix_oklab;

    const CARD: u32 = 0x171717;
    const SECONDARY: u32 = 0x404040;
    const MUTED_FG: u32 = 0xa3a3a3;
    const FOREGROUND: u32 = 0xfafafa;

    #[test]
    fn the_colors_set_are_those_along_the_way_and_the_rest_are_left() {
        let colors = HoverColors::default()
            .color_space(ColorSpace::Oklab)
            .bg(rgb(CARD), rgb(SECONDARY))
            .border(rgba(0xffffff1a), rgba(0xffffff38));
        let mut style = StyleRefinement::default();
        colors.put(&mut style, 0.3);
        assert_eq!(
            style.background,
            Some(mix_oklab(rgb(CARD).into(), rgb(SECONDARY).into(), 0.3).into())
        );
        assert_eq!(
            style.border_color,
            Some(mix_oklab(rgba(0xffffff1a).into(), rgba(0xffffff38).into(), 0.3))
        );
        assert_eq!(style.text.color, None, "its text keeps the color it was given");
        assert!(colors.change());

        let mut style = StyleRefinement::default();
        HoverColors::default()
            .text(rgb(MUTED_FG), rgb(FOREGROUND))
            .put(&mut style, 1.);
        assert_eq!(style.text.color, Some(rgb(FOREGROUND).into()));
        assert!(!HoverColors::default().bg(rgb(0x262626), rgb(0x262626)).change());
    }

    #[test]
    fn a_hover_asks_for_nine_frames_at_60_hertz_over_tailwind_s_150ms() {
        let start = Instant::now();
        let mut course = Course::at(0.);
        course.set(1., Tween::TAILWIND, start);
        let frame = Duration::from_secs(1) / 60;
        let frames = (0..).take_while(|&i| course.moving(start + frame * i)).count();
        assert_eq!(frames, 9);
    }

    /// A row that lights under the pointer.
    struct Row;

    impl Render for Row {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            // Away from the window's corner, where the pointer is before it moves.
            div().size_full().p_10().child(
                div()
                    .id("row")
                    .debug_selector(|| "row".into())
                    .size_20()
                    .hover_colors(HoverColors::default().bg(rgba(0xffffff00), rgba(0xffffff1a))),
            )
        }
    }

    #[test]
    fn under_the_pointer_and_away_its_view_is_drawn_again_while_the_colors_move_and_then_no_more() {
        let mut app = TestAppContext::single();
        let (view, mut cx) = app.add_window_view(|_, _| Row);
        let cx = &mut cx;
        let view = view.entity_id();
        assert_eq!(frames::times(view), 0, "at rest, it asks for no frames");
        let row = cx.debug_bounds("row").expect("drawn");

        for at in [
            row.center(),
            row.bottom_right() + gpui::point(gpui::px(20.), gpui::px(20.)),
        ] {
            let before = frames::times(view);
            cx.simulate_mouse_move(at, None, Modifiers::none());
            // The window draws the frame the move asked for.
            cx.run_frame();
            assert!(
                frames::times(view) > before,
                "the pointer coming or going sets its colors moving"
            );
            // As the window draws the frames asked for at 60 hertz, until the colors are where they go and on.
            let frame = Duration::from_secs(1) / 60;
            for _ in 0..12 {
                cx.background_executor().advance_clock(frame);
                cx.update(|_, cx| cx.notify(view));
                cx.run_frame();
            }
            let still = frames::times(view);
            cx.update(|_, cx| cx.notify(view));
            cx.run_frame();
            assert_eq!(frames::times(view), still, "at rest again, it asks for no more");
            assert_eq!(still - before, 9, "frames over tailwind's 150ms");
        }
    }

    /// A tile that draws what it holds along the way to under the pointer, over `millis`, and keeps how far.
    struct Tile {
        millis: u64,
        along: Rc<Cell<f32>>,
    }

    impl Render for Tile {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let along = self.along.clone();
            div().size_full().p_10().child(
                div()
                    .id("tile")
                    .debug_selector(|| "tile".into())
                    .size_20()
                    .hover_along(move |tile, at| {
                        along.set(at);
                        tile
                    })
                    .duration(self.millis as f32 / 1000.),
            )
        }
    }

    #[gpui::test]
    fn what_an_element_holds_is_drawn_along_the_way_to_under_the_pointer_over_its_time(app: &mut TestAppContext) {
        for millis in [150, 200] {
            let along = Rc::new(Cell::new(-1.));
            let tile = {
                let along = along.clone();
                move |_: &mut Window, _: &mut Context<Tile>| Tile { millis, along }
            };
            let (view, mut cx) = app.add_window_view(tile);
            let cx = &mut cx;
            assert_eq!(along.get(), 0., "at rest");
            let bounds = cx.debug_bounds("tile").expect("drawn");
            for (at, to) in [
                (bounds.center(), 1.),
                (bounds.bottom_right() + gpui::point(gpui::px(20.), gpui::px(20.)), 0.),
            ] {
                cx.simulate_mouse_move(at, None, Modifiers::none());
                cx.run_frame();
                let after = |ms: u64, cx: &mut VisualTestContext| {
                    cx.background_executor().advance_clock(Duration::from_millis(ms));
                    cx.update(|_, cx| cx.notify(view.entity_id()));
                    cx.run_frame();
                };
                after(60, cx);
                let part = Tween::TAILWIND.easing.apply(60. / millis as f32);
                let want = if to == 1. { part } else { 1. - part };
                assert!(
                    (along.get() - want).abs() < 1e-4,
                    "on its way after 60ms of {millis}ms: {}, not {want}",
                    along.get()
                );
                after(millis - 60, cx);
                assert_eq!(along.get(), to, "there after {millis}ms");
            }
        }
        let tile = div().id("tile").hover_along(|tile, _| tile);
        assert_eq!(tile.tween, Tween::TAILWIND, "Tailwind's `transition-colors`");
        assert_eq!(tile.duration(0.2).tween, Tween::tailwind(0.2), "`duration-200`");
    }

    /// A box that widens at once under the pointer, a group whose member widens under it, both of which `away`
    /// moves from where they are, and a handle to drag.
    struct Keys {
        away: bool,
    }

    impl Render for Keys {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let left = px(if self.away { 300. } else { 0. });
            div()
                .size_full()
                .p_10()
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    div()
                        .id("box")
                        .debug_selector(|| "box".into())
                        // Holding the pointer back from what is under it, not from its own hover.
                        .occlude()
                        .ml(left)
                        .w(px(80.))
                        .h(px(80.))
                        .hover_now(|b| b.w(px(120.))),
                )
                .child(
                    div()
                        .id("group")
                        .debug_selector(|| "group".into())
                        .ml(left)
                        .size(px(80.))
                        .hover_group("g")
                        .child(
                            div()
                                .debug_selector(|| "member".into())
                                .w(px(10.))
                                .h(px(10.))
                                .group_hover_now("g", |b| b.w(px(40.))),
                        ),
                )
                .child(
                    div()
                        .id("handle")
                        .debug_selector(|| "handle".into())
                        .size(px(80.))
                        .on_drag((), |_, _, _, cx| cx.new(|_| Empty)),
                )
        }
    }

    fn width(cx: &mut VisualTestContext, name: &'static str) -> Pixels {
        cx.debug_bounds(name).expect("drawn").size.width
    }

    /// Draws the frame asked for, and the one after it, which runs what waits for a frame drawn.
    fn settle(cx: &mut VisualTestContext) {
        for _ in 0..3 {
            cx.run_until_parked_with_frame();
            cx.run_frame();
        }
    }

    #[gpui::test]
    fn what_lights_under_the_pointer_stays_lit_as_keys_are_pressed_until_it_moves_away(app: &mut TestAppContext) {
        let (view, mut cx) = app.add_window_view(|_, _| Keys { away: false });
        let cx = &mut cx;
        assert_eq!((width(cx, "box"), width(cx, "member")), (px(80.), px(10.)), "at rest");

        let over = cx.debug_bounds("box").expect("drawn").center();
        cx.simulate_mouse_move(over, None, Modifiers::none());
        settle(cx);
        assert_eq!(
            width(cx, "box"),
            px(120.),
            "under the pointer, though it holds the pointer back"
        );
        cx.simulate_keystrokes("a");
        settle(cx);
        assert!(cx.update(|window, _| window.last_input_was_keyboard()));
        assert_eq!(
            width(cx, "box"),
            px(120.),
            "a key leaves it lit, as Chromium's `:hover`"
        );
        let (lit, placed) = seen::get("box").expect("laid out");
        assert!(lit && placed.contains(&over), "seen lit where it is");

        let over = cx.debug_bounds("group").expect("drawn").center();
        cx.simulate_mouse_move(over, None, Modifiers::none());
        settle(cx);
        assert_eq!(
            (width(cx, "box"), width(cx, "member")),
            (px(80.), px(40.)),
            "its group lit"
        );
        cx.simulate_keystrokes("a");
        settle(cx);
        assert_eq!(width(cx, "member"), px(40.), "a key leaves its group lit");

        // Moved from under the pointer that stays, it is no more under it, as Chromium finds once it lays out again.
        view.update(cx, |keys, cx| {
            keys.away = true;
            cx.notify();
        });
        settle(cx);
        assert!(cx.update(|window, _| window.last_input_was_keyboard()));
        assert_eq!(width(cx, "member"), px(10.), "moved away");
    }

    #[gpui::test]
    fn nothing_lights_at_once_while_something_is_dragged_as_with_gpui_s_hover(app: &mut TestAppContext) {
        let (_, mut cx) = app.add_window_view(|_, _| Keys { away: false });
        let cx = &mut cx;
        let handle = cx.debug_bounds("handle").expect("drawn").center();
        let over = cx.debug_bounds("box").expect("drawn").center();
        cx.simulate_mouse_down(handle, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(handle + point(px(10.), px(0.)), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(over, MouseButton::Left, Modifiers::none());
        settle(cx);
        assert!(cx.update(|_, cx| cx.has_active_drag()));
        assert_eq!(width(cx, "box"), px(80.), "not lit while dragged over");
        cx.simulate_mouse_up(over, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(over + point(px(1.), px(0.)), None, Modifiers::none());
        settle(cx);
        assert_eq!(width(cx, "box"), px(120.), "lit once dropped");
    }
}
