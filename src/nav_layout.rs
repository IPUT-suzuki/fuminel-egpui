//! What the navigation components share: `AnimatePresence mode="wait"`,
//! smooth scrolling, `position: sticky` and `fixed`, and keys on the browser's `window`. framer-motion's `layoutId`
//! (an element that glides from where it was drawn to where it is drawn now) is in [`crate::layout`]: GPUI has
//! none, and an element's bounds are only known once it is laid out, so they are measured each frame and used the
//! next.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use web_time::Instant;

use std::f32::consts::PI;

use gpui::{
    App, Bounds, ClickEvent, Div, ElementId, Entity, FocusHandle, Hsla, IntoElement, Path, PathBuilder, Pixels, Point,
    ScrollHandle, Window, point, px,
};

use crate::motion::{self, Easing, Transition, Tween};

/// A key for a value of the component `id`, named `name`.
pub(crate) fn key(id: &ElementId, name: &str) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), name.to_owned().into())
}

/// A key for the `n`th value of the component `id` named `name`.
pub(crate) fn key_n(id: &ElementId, name: &str, n: usize) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), format!("{name}-{n}").into())
}

/// Focuses `handle` from the handler of `click`: `:focus-visible` when a key made the click, not a mouse.
pub(crate) fn focus_after_click(handle: &FocusHandle, click: &ClickEvent, window: &mut Window, cx: &mut App) {
    if click.is_keyboard() {
        crate::focus::focus_from_key(handle, window, cx);
    } else {
        window.focus(handle, cx);
    }
}

/// Tailwind's `ring-<width>` in `color`, around a box with corners of `radius`: a `box-shadow` of `width` right
/// outside the box. Put it last in a parent of the box's size, as [`crate::focus::outline`].
pub(crate) fn ring(radius: Pixels, width: f32, color: Hsla) -> Div {
    crate::focus::outline(radius, width, 0., color)
}

/// A capsule (an element with `rounded-full`) `length` long and `thickness` thick, centered on `center` and turned
/// by `angle` radians: for an element that CSS rotates, which a GPUI div cannot be.
pub(crate) fn capsule(center: Point<Pixels>, length: f32, thickness: f32, angle: f32) -> Option<Path> {
    let radius = thickness / 2.;
    let half = (length / 2. - radius).max(0.);
    let (sin, cos) = angle.sin_cos();
    let turned = |x: f32, y: f32| point(center.x + px(x * cos - y * sin), center.y + px(x * sin + y * cos));
    const STEPS: usize = 10;
    let mut points = Vec::with_capacity(2 * (STEPS + 1));
    for (end, start) in [(half, -PI / 2.), (-half, PI / 2.)] {
        for step in 0..=STEPS {
            let a = start + PI * step as f32 / STEPS as f32;
            points.push(turned(end + radius * a.cos(), radius * a.sin()));
        }
    }
    let mut builder = PathBuilder::fill();
    builder.add_polygon(&points, true);
    builder.build().ok()
}

/// framer-motion's `AnimatePresence mode="wait"` around one child keyed by `current`: the child to draw, its
/// progress from 0 (hidden) to 1 (shown), and whether it is leaving. When `current` changes, the child drawn leaves
/// before the next one enters (both with `transition`). `child_key` gives the key of each child's motion.
pub(crate) fn presence_wait<K: Clone + PartialEq + 'static>(
    window: &mut Window,
    cx: &mut App,
    key: &ElementId,
    current: Option<K>,
    child_key: impl Fn(&K) -> ElementId,
    transition: impl Into<Transition>,
) -> Option<(K, f32, bool)> {
    presence_wait_from(window, cx, key, current, child_key, transition, true)
}

/// [`presence_wait`] with `AnimatePresence`'s `initial`: when false, the child drawn the first frame is shown at
/// once.
pub(crate) fn presence_wait_from<K: Clone + PartialEq + 'static>(
    window: &mut Window,
    cx: &mut App,
    key: &ElementId,
    current: Option<K>,
    child_key: impl Fn(&K) -> ElementId,
    transition: impl Into<Transition>,
    initial: bool,
) -> Option<(K, f32, bool)> {
    let transition = transition.into();
    let mut first = false;
    let state = window.use_keyed_state(self::key(key, "presence"), cx, |_, _| {
        first = true;
        None::<K>
    });
    let mut drawn = None;
    if let Some(leaving) = state.read(cx).clone().filter(|shown| Some(shown) != current.as_ref())
        && let Some(progress) = motion::presence(window, cx, child_key(&leaving), false, transition)
    {
        drawn = Some((leaving, progress, true));
    }
    if drawn.is_none()
        && let Some(current) = current
    {
        if first && !initial {
            motion::animate_from(window, cx, child_key(&current), 1., 1., transition);
        }
        let progress = motion::presence(window, cx, child_key(&current), true, transition).unwrap_or(0.);
        drawn = Some((current, progress, false));
    }
    let shown = drawn.as_ref().map(|(child, _, _)| child.clone());
    state.update(cx, |state, _| *state = shown);
    drawn
}

/// A smooth scroll of a [`ScrollHandle`] under way, as the browser's `behavior: "smooth"`.
pub(crate) struct SmoothScroll {
    from: f32,
    to: f32,
    started: Instant,
    last: f32,
}

/// The smooth scroll of the component of `key`, kept while it is drawn.
pub(crate) fn use_smooth_scroll(window: &mut Window, cx: &mut App, key: ElementId) -> Entity<Option<SmoothScroll>> {
    window.use_keyed_state(key, cx, |_, _| None)
}

/// How far `scroll` is scrolled down, and how far it can be.
pub(crate) fn scroll_top(scroll: &ScrollHandle) -> (f32, f32) {
    (-f32::from(scroll.offset().y), f32::from(scroll.max_offset().y))
}

// Browsers do not specify a smooth scroll's timing; Chrome's takes about this long for a short distance.
const SMOOTH_SCROLL: Tween = Tween::new(0.45, Easing::EASE_IN_OUT);

/// Starts scrolling `scroll` smoothly until it is scrolled `top` down (clamped to what it can scroll).
pub(crate) fn scroll_smoothly(state: &Entity<Option<SmoothScroll>>, scroll: &ScrollHandle, top: f32, cx: &mut App) {
    let (from, max) = scroll_top(scroll);
    state.update(cx, |state, cx| {
        *state = Some(SmoothScroll {
            from,
            to: top.clamp(0., max),
            started: Instant::now(),
            last: from,
        });
        cx.notify();
    });
}

/// Moves a smooth scroll under way on, from a component's render (before the scrolled element is laid out). A scroll
/// by the user meanwhile stops it.
pub(crate) fn step_smooth_scroll(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<Option<SmoothScroll>>,
    scroll: &ScrollHandle,
) {
    let (now, _) = scroll_top(scroll);
    state.update(cx, |state, _| {
        let Some(smooth) = state else { return };
        if (now - smooth.last).abs() > 0.5 {
            *state = None;
            return;
        }
        let t = smooth.started.elapsed().as_secs_f32() / SMOOTH_SCROLL.duration;
        let top = motion::lerp(smooth.from, smooth.to, SMOOTH_SCROLL.easing.apply(t));
        let x = scroll.offset().x;
        scroll.set_offset(point(x, px(-top)));
        smooth.last = top;
        if t >= 1. {
            *state = None;
        } else {
            window.request_animation_frame();
        }
    });
}

/// How far an element is moved down to act as CSS's `position: sticky; top: <top>` in the element `scroll` tracks:
/// `measured` holds its laid-out place in `slot` (measured with [`crate::layout::slot_probe_in`]).
pub(crate) fn sticky_offset(measured: &crate::layout::Slots, slot: usize, scroll: &ScrollHandle, top: f32) -> f32 {
    measured.get(slot).map_or(0., |place| {
        let now = place.top() + scroll.offset().y;
        f32::from(scroll.bounds().top() + px(top) - now).max(0.)
    })
}

/// `child`, drawn after the rest of the window (as CSS's `z-index` above its siblings) and clipped to `mask`, as
/// the element it sticks in clips it.
pub(crate) fn on_top(mask: Bounds<Pixels>, child: impl IntoElement) -> impl IntoElement {
    gpui::deferred(Clip {
        mask,
        child: child.into_any_element(),
    })
}

struct Clip {
    mask: Bounds<Pixels>,
    child: gpui::AnyElement,
}

impl gpui::Element for Clip {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let mask = gpui::ContentMask { bounds: self.mask };
        window.with_content_mask(Some(mask), |window| self.child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let mask = gpui::ContentMask { bounds: self.mask };
        window.with_content_mask(Some(mask), |window| self.child.paint(window, cx));
    }
}

/// CSS's `position: fixed` at `position` in the window: `child` is drawn there over everything else.
pub(crate) fn fixed(position: Point<Pixels>, child: impl IntoElement) -> impl IntoElement {
    gpui::deferred(gpui::ParentElement::child(gpui::anchored().position(position), child))
}

type KeyHandler = Rc<dyn Fn(&gpui::Keystroke, &mut Window, &mut App) + 'static>;

struct WindowKeys {
    handler: Rc<RefCell<Option<KeyHandler>>>,
    _subscription: gpui::Subscription,
}

/// A `keydown` listener on the browser's `window`: `handler` gets the keys pressed in this window while the
/// element of `key` is drawn, wherever the focus is (GPUI's key listeners only get the keys of the focused element
/// and its parents).
pub(crate) fn on_window_key(
    window: &mut Window,
    cx: &mut App,
    key: ElementId,
    handler: impl Fn(&gpui::Keystroke, &mut Window, &mut App) + 'static,
) {
    let this_window = window.window_handle();
    let keys = window.use_keyed_state(key, cx, |_, cx| {
        let handler: Rc<RefCell<Option<KeyHandler>>> = Rc::default();
        let current = handler.clone();
        let app: &mut App = cx;
        let subscription = app.observe_keystrokes(move |event, window, cx| {
            if window.window_handle() != this_window {
                return;
            }
            let handler = current.borrow().clone();
            if let Some(handler) = handler {
                handler(&event.keystroke, window, cx);
            }
        });
        WindowKeys {
            handler,
            _subscription: subscription,
        }
    });
    *keys.read(cx).handler.borrow_mut() = Some(Rc::new(handler));
}
