//! EasyUI's DirectionalTooltip (<https://easyui.site/components/directional-tooltip>): a tooltip that comes from the
//! side it shows on, starting a little toward its trigger and springing out into place.
//!
//! The tooltip shows a moment ([`DirectionalTooltip::delay_duration`]) after the pointer comes over the trigger, and
//! hides as soon as it leaves. It is drawn over the rest of the window.
//!
//! # EasyUI との違い
//!
//! - The tooltip's `scale` (0.94 when it shows, 0.96 when it hides) is not drawn: GPUI cannot scale a `div` and its
//!   text. It still fades and moves on `springSnappy`.
//! - It shows when the focus goes to an element inside the trigger and hides when the focus leaves it, as React's
//!   `onFocus` and `onBlur` (which bubble) do: the element needs a focus handle of its own, as a
//!   [`crate::Button`] has.
//! - `role="tooltip"` and `aria-describedby` are not set: EGPUI fills no accessibility tree.
//! - A tooltip inside an overlay (a [`crate::Sheet`], a [`crate::Dialog`]) is drawn under that overlay's later
//!   elements: GPUI draws an overlay's elements in order, and another overlay cannot be drawn from inside one.
//!
//! The tooltip keeps EasyUI's placement: `margin: offset` on every side puts it `offset` from the trigger, and moves a
//! centered tooltip `offset` along its side too (to the right on the top and the bottom, down on the left and the
//! right).

use std::time::Duration;

use gpui::{
    AnyElement, App, ElementId, Entity, Hsla, IntoElement, ParentElement, PathBuilder, Pixels, Refineable, RenderOnce,
    StyleRefinement, Styled, Task, Window, canvas, deferred, div, point, prelude::*, px, relative,
};

use crate::focus::keyed_focus;
use crate::motion::{self, Spring};
use crate::overlay::child_id;
use crate::tailwind::TailwindText;
use crate::theme::ActiveTheme;

/// The side of its trigger a [`DirectionalTooltip`] shows on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum TooltipSide {
    /// Above.
    #[default]
    Top,
    /// At the right.
    Right,
    /// Below.
    Bottom,
    /// At the left.
    Left,
}

/// Where along its side a [`DirectionalTooltip`] is placed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum TooltipAlign {
    /// From the trigger's left (or top) edge.
    Start,
    /// At the trigger's middle.
    #[default]
    Center,
    /// To the trigger's right (or bottom) edge.
    End,
}

/// A tooltip around a trigger. See the [module](self).
///
/// ```no_run
/// use egpui::{DirectionalTooltip, TooltipSide};
/// use gpui::{div, prelude::*};
/// # fn view() -> impl gpui::IntoElement {
/// DirectionalTooltip::new("save")
///     .side(TooltipSide::Top)
///     .content("Save your changes")
///     .child(div().child("Save"))
/// # }
/// ```
#[derive(IntoElement)]
pub struct DirectionalTooltip {
    id: ElementId,
    children: Vec<AnyElement>,
    content: Option<AnyElement>,
    side: TooltipSide,
    align: TooltipAlign,
    delay_duration: Duration,
    show_arrow: bool,
    offset: Pixels,
    force_open: bool,
    disabled: bool,
    style: StyleRefinement,
}

impl DirectionalTooltip {
    /// A tooltip above its trigger, with nothing in it yet. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            children: Vec::new(),
            content: None,
            side: TooltipSide::default(),
            align: TooltipAlign::default(),
            delay_duration: Duration::from_millis(150),
            show_arrow: true,
            offset: px(8.),
            force_open: false,
            disabled: false,
            style: StyleRefinement::default(),
        }
    }

    /// What the tooltip says.
    pub fn content(mut self, content: impl IntoElement) -> Self {
        self.content = Some(content.into_any_element());
        self
    }

    /// The side of the trigger it shows on.
    pub fn side(mut self, side: TooltipSide) -> Self {
        self.side = side;
        self
    }

    /// Where along its side it is placed.
    pub fn align(mut self, align: TooltipAlign) -> Self {
        self.align = align;
        self
    }

    /// How long the pointer is over the trigger before it shows (150ms).
    pub fn delay_duration(mut self, delay: Duration) -> Self {
        self.delay_duration = delay;
        self
    }

    /// Whether a small triangle marks the edge toward the trigger (`true`).
    pub fn show_arrow(mut self, show: bool) -> Self {
        self.show_arrow = show;
        self
    }

    /// How far it is from the trigger (8px).
    pub fn offset(mut self, offset: Pixels) -> Self {
        self.offset = offset;
        self
    }

    /// Shows it all the time (for design previews).
    pub fn force_open(mut self, force: bool) -> Self {
        self.force_open = force;
        self
    }

    /// Whether it stays hidden, as when what it says is already on screen.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl Styled for DirectionalTooltip {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for DirectionalTooltip {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

#[derive(Default)]
struct TooltipState {
    open: bool,
    pending: Option<Task<()>>,
    /// Whether the focus was inside the trigger when last drawn.
    focus_within: bool,
}

/// Where the tooltip starts from (`initial`), toward its trigger; it leaves to half of it.
fn entry(side: TooltipSide) -> (f32, f32) {
    match side {
        TooltipSide::Top => (0., 8.),
        TooltipSide::Right => (-8., 0.),
        TooltipSide::Bottom => (0., -8.),
        TooltipSide::Left => (8., 0.),
    }
}

/// The triangle of a `w-2 h-2 border-4` span with one border colored, as EasyUI places it: on the tooltip's edge toward
/// the trigger, inside the tooltip, pointing at the trigger.
fn paint_arrow(side: TooltipSide, bounds: gpui::Bounds<Pixels>, color: Hsla, window: &mut Window) {
    let o = bounds.origin;
    let (w, h) = (bounds.size.width, bounds.size.height);
    let (cx, cy) = (w / 2., h / 2.);
    let four = px(4.);
    let points = match side {
        TooltipSide::Top => [point(cx - four, h - four), point(cx + four, h - four), point(cx, h)],
        TooltipSide::Bottom => [point(cx - four, four), point(cx + four, four), point(cx, px(0.))],
        TooltipSide::Right => [point(four, cy - four), point(four, cy + four), point(px(0.), cy)],
        TooltipSide::Left => [point(w - four, cy - four), point(w - four, cy + four), point(w, cy)],
    };
    let mut path = PathBuilder::fill();
    path.add_polygon(&points.map(|p| o + p), true);
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn show_after(state: &Entity<TooltipState>, delay: Duration, window: &mut Window, cx: &mut App) {
    let target = state.clone();
    let task = window.spawn(cx, async move |cx| {
        cx.background_executor().timer(delay).await;
        target.update(cx, |state, cx| {
            state.open = true;
            cx.notify();
        });
    });
    state.update(cx, |state, _| state.pending = Some(task));
}

impl RenderOnce for DirectionalTooltip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let state = window.use_keyed_state(child_id(&id, "state"), cx, |_, _| TooltipState::default());
        // The trigger's `onFocus` and `onBlur`: the focus moving in or out of the elements inside it. The trigger's own
        // handle takes the focus only from a click on none of them, as the page would.
        let within = keyed_focus(window, cx, child_id(&id, "focus"), false);
        let focus_within = within.contains_focused(window, cx) && !within.is_focused(window);
        if focus_within != state.read(cx).focus_within {
            state.update(cx, |state, _| state.focus_within = focus_within);
            if focus_within {
                show_after(&state, self.delay_duration, window, cx);
            } else {
                state.update(cx, |state, _| {
                    state.pending = None;
                    state.open = false;
                });
            }
        }
        if self.disabled {
            // It does not come up later either, under a pointer that has stayed.
            state.update(cx, |state, _| {
                state.pending = None;
                state.open = false;
            });
        }
        let open = (state.read(cx).open || self.force_open) && !self.disabled;
        let side = self.side;
        let theme = cx.theme().clone();

        let tooltip = motion::presence(window, cx, child_id(&id, "presence"), open, Spring::SNAPPY).map(|shown| {
            let (x, y) = entry(side);
            let travel = (1. - shown) * if open { 1. } else { 0.5 };
            let offset = self.offset;
            let arrow = self.show_arrow.then(|| {
                let color = theme.border;
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| paint_arrow(side, bounds, color, window),
                )
                .absolute()
                .inset_0()
            });

            let mut tooltip = div()
                .relative()
                .left(px(x * travel))
                .top(px(y * travel))
                .opacity(shown.clamp(0., 1.))
                .flex_none()
                .max_w(px(320.))
                .whitespace_nowrap()
                .rounded(theme.rounded_md())
                .border_1()
                .border_color(theme.border)
                .bg(theme.surface)
                .text_color(theme.text_primary)
                .shadow(theme.shadow_elevated.clone())
                .px_2p5()
                .py_1p5()
                .tw_text_xs()
                .line_height(relative(1.625))
                .children(self.content)
                .children(arrow);
            // `margin: offset` on every side: away from the trigger, and along the side for `left-1/2` and `top-1/2`.
            tooltip = match side {
                TooltipSide::Top => tooltip.mb(offset),
                TooltipSide::Bottom => tooltip.mt(offset),
                TooltipSide::Right => tooltip.ml(offset),
                TooltipSide::Left => tooltip.mr(offset),
            };
            let horizontal = matches!(side, TooltipSide::Top | TooltipSide::Bottom);
            tooltip = match (self.align, horizontal) {
                (TooltipAlign::Start, true) => tooltip.ml(offset),
                (TooltipAlign::Center, true) => tooltip.ml(offset * 2.),
                (TooltipAlign::End, true) => tooltip.mr(offset),
                (TooltipAlign::Start, false) => tooltip.mt(offset),
                (TooltipAlign::Center, false) => tooltip.mt(offset * 2.),
                (TooltipAlign::End, false) => tooltip.mb(offset),
            };
            tooltip.style().refine(&self.style);

            // Along the trigger's edge, laid out as EasyUI's `absolute` position puts it.
            let edge = div().absolute().flex();
            let edge = match side {
                TooltipSide::Top => edge.bottom_full().left_0().right_0().items_end(),
                TooltipSide::Bottom => edge.top_full().left_0().right_0().items_start(),
                TooltipSide::Right => edge.left_full().top_0().bottom_0().flex_col(),
                TooltipSide::Left => edge.right_full().top_0().bottom_0().flex_col().items_end(),
            };
            let edge = match self.align {
                TooltipAlign::Start => edge.justify_start(),
                TooltipAlign::Center => edge.justify_center(),
                TooltipAlign::End => edge.justify_end(),
            };
            deferred(edge.child(tooltip)).with_priority(1)
        });

        let delay = self.delay_duration;
        div()
            .id(id)
            .track_focus(&within)
            .relative()
            .flex()
            .on_hover(move |hovered, window, cx| {
                if *hovered {
                    show_after(&state, delay, window, cx);
                } else {
                    state.update(cx, |state, cx| {
                        state.pending = None;
                        state.open = false;
                        cx.notify();
                    });
                }
            })
            .children(self.children)
            .children(tooltip)
    }
}
