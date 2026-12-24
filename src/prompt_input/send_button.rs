//! The composer's send button, which turns into a stop button while a reply streams: the arrow goes down and shrinks as
//! a square grows in, the corners round less, and a short arc turns round the button.
//!
//! [`PromptSendButton`] is drawn from what the caller says: whether it stops ([`PromptSendButton::stop`]), whether the
//! arc turns ([`PromptSendButton::ring`]), whether it can be pressed ([`PromptSendButton::ready`]).

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, HoverListenerMode, Hsla, InteractiveElement, IntoElement,
    ParentElement, Pixels, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, canvas, div,
    prelude::*, px,
};

use crate::focus::{self, accepts_click, is_focus_visible};
use crate::motion::{self, Easing, Spring, Tween};
use crate::overlay::arc_points;
use crate::path_icon::PathIcon;
use crate::pointer::Pointer;
use crate::pressable::{child_id, scaled};
use crate::tailwind::{NEUTRAL_400, NEUTRAL_500, NEUTRAL_900};
use crate::theme::ActiveTheme;

use super::{UP, focus_rings, hex, tone};

/// The colors of a [`PromptSendButton`].
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct PromptSendButtonColors {
    /// The ground of a button that cannot be pressed.
    pub ground: Hsla,
    /// The arrow and the square of a button that cannot be pressed.
    pub ink: Hsla,
    /// The ground of a button that can be pressed (that sends, or stops).
    pub ground_ready: Hsla,
    /// The arrow and the square of a button that can be pressed.
    pub ink_ready: Hsla,
    /// The ground of the stop button under the pointer; none leaves it as it is.
    pub ground_hot: Option<Hsla>,
    /// The arc that turns round the button.
    pub ring: Hsla,
    /// The ring of a focus a key moved to.
    pub focus_ring: Hsla,
    /// The page's `:focus-visible` outline around that ring; none draws no outline.
    pub outline: Option<Hsla>,
}

/// The sizes and motions of a [`PromptSendButton`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct PromptSendButtonMetrics {
    /// The width and height.
    pub size: Pixels,
    /// The corners of the send button, and of the stop button.
    pub radius: f32,
    /// The corners of the stop button.
    pub stop_radius: f32,
    /// How large the arrow is.
    pub arrow_size: f32,
    /// What the stop button's face is drawn at while the pointer is over it (`whileHover`), as a share of its size;
    /// none does not grow it. The face is drawn smaller or larger about its center, and the arrow and the square change
    /// with it.
    pub hover_scale: Option<f32>,
    /// What the face is drawn at while a button that can be pressed is pressed (`whileTap`); none does not shrink it.
    pub press_scale: Option<f32>,
    /// The spring of the growing under the pointer.
    pub hover_spring: Spring,
    /// The spring of the shrinking while pressed.
    pub press_spring: Spring,
    /// The spring the corners move by as the button turns into the stop button.
    pub radius_spring: Spring,
    /// The spring the arrow goes down by, and the square comes in by.
    pub arrow_spring: Spring,
    /// The spring of the square.
    pub square_spring: Spring,
    /// The time the colors, and the arc, take to change.
    pub transition: Tween,
    /// How the arc's opacity changes as it comes and goes; none is `transition`'s time, eased in and out.
    pub ring_opacity: Option<Tween>,
    /// How the arc's size changes (from 85%) as it comes and goes; none is `transition`'s time, eased in and out.
    pub ring_scale: Option<Tween>,
}

/// The names a window test finds the parts of a [`PromptSendButton`] by (GPUI's `debug_selector`). None has a name by
/// default.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct PromptSendButtonSelectors {
    /// The button, which the arc turns round.
    pub button: Option<SharedString>,
}

type Edit<T> = Box<dyn Fn(&mut T)>;
type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
type ArrowBuilder = Box<dyn FnOnce(Hsla, f32) -> AnyElement>;
type RingBuilder = Box<dyn FnOnce(&PromptRingState) -> AnyElement>;

/// What the caller draws the turning ring from ([`PromptSendButton::ring_element`]).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct PromptRingState {
    /// The ring's opacity, 0 to 1: it follows [`PromptSendButtonMetrics::ring_opacity`] as the ring comes and goes.
    pub opacity: f32,
    /// The ring's size as a multiple of its full size: from 0.85 to 1 as it comes (about its middle), times the growing
    /// under the pointer. Follows [`PromptSendButtonMetrics::ring_scale`].
    pub scale: f32,
    /// How far it has turned, as a fraction of a turn (0 to 1), clockwise from where it starts; 0 while it does not
    /// turn.
    pub turn: f32,
    /// How long it has turned, in seconds; 0 while it does not turn.
    pub seconds: f32,
    /// The ring's color ([`PromptSendButtonColors::ring`]), at full opacity.
    pub color: Hsla,
    /// The box the element is laid out in: the button's size and 3px each side. The ring's own circle has a radius of
    /// 21px when the button is 40px, as it has 3px of room outside it.
    pub size: Pixels,
}

/// The send button. See the [module](self).
#[derive(IntoElement)]
pub struct PromptSendButton {
    id: ElementId,
    stop: bool,
    ring: Option<bool>,
    ready: bool,
    focusable: bool,
    focus: Option<FocusHandle>,
    not_allowed: bool,
    arrow: Option<ArrowBuilder>,
    ring_element: Option<RingBuilder>,
    on_click: Option<ClickHandler>,
    colors: Option<Edit<PromptSendButtonColors>>,
    metrics: Option<Edit<PromptSendButtonMetrics>>,
    selectors: Option<Edit<PromptSendButtonSelectors>>,
}

impl PromptSendButton {
    /// A send button `id` tells apart from the others.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            stop: false,
            ring: None,
            ready: false,
            focusable: true,
            focus: None,
            not_allowed: true,
            arrow: None,
            ring_element: None,
            on_click: None,
            colors: None,
            metrics: None,
            selectors: None,
        }
    }

    /// Whether the button is the stop button: a square in place of the arrow.
    pub fn stop(mut self, stop: bool) -> Self {
        self.stop = stop;
        self
    }

    /// Whether the arc turns round the button. It does while the button stops, unless this says otherwise: a reply may
    /// stream while the button sends the next message.
    pub fn ring(mut self, ring: bool) -> Self {
        self.ring = Some(ring);
        self
    }

    /// Whether the button can be pressed: lit, with the pointer's cursor. The stop button is always lit.
    pub fn ready(mut self, ready: bool) -> Self {
        self.ready = ready;
        self
    }

    /// Whether the Tab key reaches the button (`true`). With `false` it has no focus handle and no focus ring.
    pub fn focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
        self
    }

    /// The focus handle of the button, kept by the caller (its own otherwise).
    pub fn focus_handle(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    /// Whether a button that cannot be pressed shows the "not allowed" cursor (`true`).
    pub fn cursor_not_allowed(mut self, not_allowed: bool) -> Self {
        self.not_allowed = not_allowed;
        self
    }

    /// The arrow, which the caller draws: `build` is given the color of the arrow now, and the share of its size it is
    /// drawn at (the arrow shrinks as it goes, and with the button). An icon takes it as [`crate::Icon::scale`], so
    /// that the icon keeps the size it has and is not drawn again at another one. The default is EasyUI's arrow.
    pub fn arrow(mut self, build: impl FnOnce(Hsla, f32) -> AnyElement + 'static) -> Self {
        self.arrow = Some(Box::new(build));
        self
    }

    /// Draws the turning ring from the caller's element (its own svg, say) in place of egpui's arc. `build` is given how
    /// far the ring has come ([`PromptRingState::opacity`], [`PromptRingState::scale`]) and how far it has turned, and
    /// is not called while the ring's opacity is 0. The element is laid out over the button's box and 3px each side,
    /// behind the button.
    pub fn ring_element(mut self, build: impl FnOnce(&PromptRingState) -> AnyElement + 'static) -> Self {
        self.ring_element = Some(Box::new(build));
        self
    }

    /// Runs `handler` on a click of a button that is [`PromptSendButton::ready`], as the stop button or the send button.
    /// A click a key made comes to it only while the button has the focus and a key moved it there.
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// Changes the theme's colors of the button.
    pub fn colors(mut self, edit: impl Fn(&mut PromptSendButtonColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes the sizes and motions of the button.
    pub fn metrics(mut self, edit: impl Fn(&mut PromptSendButtonMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }

    /// Names the parts of the button for a window test.
    pub fn selectors(mut self, edit: impl Fn(&mut PromptSendButtonSelectors) + 'static) -> Self {
        self.selectors = Some(Box::new(edit));
        self
    }
}

impl RenderOnce for PromptSendButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let (ready_ground, ready_ink) = if dark {
            (gpui::white(), hex(NEUTRAL_900))
        } else {
            (hex(NEUTRAL_900), gpui::white())
        };
        let (rest_ground, rest_ink) = if dark {
            (gpui::white().opacity(0.08), hex(NEUTRAL_500))
        } else {
            (gpui::black().opacity(0.06), hex(NEUTRAL_400))
        };
        let mut colors = PromptSendButtonColors {
            ground: rest_ground,
            ink: rest_ink,
            ground_ready: ready_ground,
            ink_ready: ready_ink,
            ground_hot: None,
            ring: hex(NEUTRAL_400),
            focus_ring: tone(dark, hex(NEUTRAL_400).opacity(0.7), gpui::white().opacity(0.4)),
            outline: Some(theme.indicator_active),
        };
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        let mut metrics = PromptSendButtonMetrics {
            size: px(40.),
            radius: 20.,
            stop_radius: 14.,
            arrow_size: 18.,
            hover_scale: None,
            press_scale: None,
            hover_spring: Spring::SNAPPY,
            press_spring: Spring::from_duration(0.35, 0.25),
            radius_spring: Spring::from_duration(0.35, 0.25),
            arrow_spring: Spring::from_duration(0.35, 0.2),
            square_spring: Spring::from_duration(0.35, 0.3),
            transition: Tween::tailwind(0.2),
            ring_opacity: None,
            ring_scale: None,
        };
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        let mut selectors = PromptSendButtonSelectors::default();
        if let Some(edit) = &self.selectors {
            edit(&mut selectors);
        }

        let stop = self.stop;
        let ring_on = self.ring.unwrap_or(stop);
        let ready = stop || self.ready;
        let id = self.id.clone();
        let target = if stop { 1. } else { 0. };
        let eased = Tween::new(metrics.transition.duration, Easing::EASE_IN_OUT);
        let ring = motion::animate(
            window,
            cx,
            child_id(&id, "ring"),
            if ring_on { 1. } else { 0. },
            metrics.ring_opacity.unwrap_or(eased),
        );
        let ring_grown = motion::animate(
            window,
            cx,
            child_id(&id, "ring-scale"),
            if ring_on { 1. } else { 0. },
            metrics.ring_scale.unwrap_or(eased),
        );
        let radius = motion::animate(
            window,
            cx,
            child_id(&id, "radius"),
            if stop { metrics.stop_radius } else { metrics.radius },
            metrics.radius_spring,
        );
        let arrow = motion::animate(window, cx, child_id(&id, "arrow"), target, metrics.arrow_spring);
        let square = motion::animate(window, cx, child_id(&id, "square"), target, metrics.square_spring);
        let tint = motion::animate(
            window,
            cx,
            child_id(&id, "tint"),
            if ready { 1. } else { 0. },
            metrics.transition,
        );
        let pointer = Pointer::of(window, cx, &id);
        let hot = motion::animate(
            window,
            cx,
            child_id(&id, "hot"),
            if stop && pointer.hovered { 1. } else { 0. },
            metrics.transition,
        );
        let grown = metrics.hover_scale.or(metrics.press_scale).is_some();
        let hover = match metrics.hover_scale {
            Some(scale) => motion::animate(
                window,
                cx,
                child_id(&id, "hover"),
                if stop && pointer.hovered { scale } else { 1. },
                metrics.hover_spring,
            ),
            None => 1.,
        };
        let press = match metrics.press_scale {
            Some(scale) => motion::animate(
                window,
                cx,
                child_id(&id, "press"),
                if ready && pointer.pressed { scale } else { 1. },
                metrics.press_spring,
            ),
            None => 1.,
        };
        let scale = hover * press;
        let ink = motion::mix_css(colors.ink, colors.ink_ready, tint);
        let mut ground = motion::mix_css(colors.ground, colors.ground_ready, tint);
        if let Some(hot_ground) = colors.ground_hot {
            ground = motion::mix_css(ground, hot_ground, hot);
        }

        // The arc: `strokeDasharray="34 98"` on a circle of radius 21, turning once each 1.1s while it turns.
        let now = cx.background_executor().now();
        let started = window.use_keyed_state(child_id(&id, "spin"), cx, |_, cx| cx.background_executor().now());
        let seconds = if ring_on {
            window.request_animation_frame();
            now.saturating_duration_since(*started.read(cx)).as_secs_f32()
        } else {
            started.update(cx, |started, _| *started = now);
            0.
        };
        let turn = (seconds / 1.1).fract() * std::f32::consts::TAU;
        let ring_color = colors.ring.opacity(ring.clamp(0., 1.));
        let ring_scale = motion::lerp(0.85, 1., ring_grown) * hover;
        let arc = match self.ring_element {
            Some(build) => {
                let state = PromptRingState {
                    opacity: ring.clamp(0., 1.),
                    scale: ring_scale,
                    turn: turn / std::f32::consts::TAU,
                    seconds,
                    color: colors.ring,
                    size: metrics.size + px(6.),
                };
                div()
                    .absolute()
                    .top(px(-3.))
                    .left(px(-3.))
                    .size(metrics.size + px(6.))
                    .when(state.opacity > 0., |ring| ring.child(build(&state)))
                    .into_any_element()
            }
            None => canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    if ring_color.a <= 0. {
                        return;
                    }
                    let center = bounds.center();
                    let radius = px(21. * ring_scale);
                    let width = 2. * ring_scale;
                    let points = arc_points(center, radius, turn, 34. / 21.);
                    let mut builder = gpui::PathBuilder::stroke(px(width));
                    builder.add_polygon(&points, false);
                    if let Ok(path) = builder.build() {
                        window.paint_path(path, ring_color);
                    }
                    for end in [points.first(), points.last()].into_iter().flatten() {
                        crate::canvas_2d::circle(window, *end, width / 2., ring_color);
                    }
                },
            )
            .absolute()
            .top(px(-3.))
            .left(px(-3.))
            .size(metrics.size + px(6.))
            .into_any_element(),
        };

        let arrow_scale = motion::lerp(1., 0.4, arrow) * scale;
        let square_scale = motion::lerp(0.3, 1., square) * scale;
        let arrow_size = metrics.arrow_size;
        let arrow_view = match self.arrow {
            Some(build) => build(ink, arrow_scale),
            None => PathIcon::stroked(UP, 2.2, px(arrow_size * arrow_scale.max(0.01)), ink).into_any_element(),
        };
        let handle = (self.focusable && ready).then(|| {
            self.focus
                .clone()
                .unwrap_or_else(|| focus::keyed_focus(window, cx, child_id(&id, "focus"), true))
        });
        let radius_now = px(radius);
        let mut button = div()
            .id(id.clone())
            .relative()
            .size(metrics.size)
            .flex()
            .items_center()
            .justify_center()
            .map(|button| {
                if ready {
                    button.cursor_pointer()
                } else if self.not_allowed {
                    button.cursor_not_allowed()
                } else {
                    button
                }
            });
        button = if grown {
            // The face is drawn at the scale about its center, and what it holds is drawn at it too.
            button.child(scaled(scale).rounded(px(radius * scale)).bg(ground))
        } else {
            button.rounded(radius_now).bg(ground)
        };
        // EasyUI's `overflow-hidden` cuts what the button holds (the arrow going down), not the button that grows or its
        // focus ring, which a box-shadow draws outside it.
        let mut button = button
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px(8. * arrow * scale))
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity((1. - arrow).clamp(0., 1.))
                            .child(arrow_view),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(square.clamp(0., 1.))
                            .child(
                                div()
                                    .size(px(12. * square_scale.max(0.)))
                                    .rounded(px(3. * square_scale.max(0.)))
                                    .bg(ink),
                            ),
                    ),
            )
            .when_some(
                handle.clone().filter(|handle| is_focus_visible(handle, window, cx)),
                |button, _| button.children(focus_rings(radius_now, colors.focus_ring, colors.outline)),
            );
        if let Some(selector) = selectors.button.clone() {
            let selector = selector.to_string();
            button = button.debug_selector(move || selector.clone());
        }
        let button = if ready {
            let click = self.on_click;
            let button = pointer
                .track(button)
                .hover_listener_mode(HoverListenerMode::InputModalityIndependent);
            match handle {
                Some(handle) => {
                    let click_handle = handle.clone();
                    button.track_focus(&handle).on_click(move |event, window, cx| {
                        if let Some(click) = click.as_ref().filter(|_| accepts_click(&click_handle, event, cx)) {
                            click(event, window, cx);
                        }
                    })
                }
                None => button.on_click(move |event, window, cx| {
                    if let Some(click) = &click {
                        click(event, window, cx);
                    }
                }),
            }
            .into_any_element()
        } else {
            pointer
                .track(button)
                .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
                .into_any_element()
        };
        div().relative().size(metrics.size).flex_none().child(arc).child(button)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::focus::Holder;

    // The ring the caller draws is given how far it has come and turned, and is not asked for while it is out.
    #[gpui::test]
    fn the_callers_ring_is_given_its_state_while_the_ring_is_in(cx: &mut gpui::TestAppContext) {
        let states: Rc<RefCell<Vec<PromptRingState>>> = Default::default();
        let on = Rc::new(std::cell::Cell::new(false));
        let (_, mut cx) = cx.add_window_view({
            let (states, on) = (states.clone(), on.clone());
            move |_, _| Holder {
                draw: Rc::new(move || {
                    let states = states.clone();
                    PromptSendButton::new("send")
                        .stop(on.get())
                        .metrics(|m| {
                            m.ring_opacity = Some(Tween::new(0.2, Easing::EASE_OUT));
                            m.ring_scale = Some(Tween::new(0.2, Easing::EASE_IN_OUT));
                        })
                        .ring_element(move |state| {
                            states.borrow_mut().push(*state);
                            gpui::div().into_any_element()
                        })
                        .into_any_element()
                }),
                keys: Default::default(),
            }
        });
        let cx = &mut cx;
        for _ in 0..3 {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked_with_frame();
        }
        assert!(states.borrow().is_empty(), "the ring is out");
        on.set(true);
        for _ in 0..6 {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked_with_frame();
            cx.background_executor()
                .advance_clock(std::time::Duration::from_millis(60));
        }
        let states = states.borrow();
        let last = states.last().expect("the ring is asked for");
        assert!(last.opacity > 0. && last.opacity <= 1.);
        assert!((0.85..=1.001).contains(&last.scale), "{}", last.scale);
        assert_eq!(last.size, px(46.));
        assert!((0. ..1.).contains(&last.turn));
    }
}
