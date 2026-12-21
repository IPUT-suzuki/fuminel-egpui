//! EasyUI's Sheet (<https://easyui.site/components/sheet>): a panel that slides in from a side of the window over a
//! dimmed backdrop, and that a sheet from the top or the bottom can be dragged away by its grab handle.
//!
//! [`Sheet`] is EasyUI's `Sheet` and `SheetContent` in one: its children are the panel's. Lay them out with
//! [`SheetHeader`] (holding [`SheetTitle`] and [`SheetDescription`]), [`SheetBody`] and [`SheetFooter`].
//!
//! # EasyUI との違い
//!
//! - The parent keeps whether the sheet is open ([`Sheet::open`] and [`Sheet::on_open_change`]): there is no
//!   `defaultOpen`, `SheetTrigger` or `SheetClose`. Open and close it from your own buttons' clicks.
//! - A sheet from the left or the right cannot be dragged: EasyUI drags those by touch only, and GPUI has no touch
//!   input. A sheet from the top or the bottom is dragged by its grab handle with the mouse, as in EasyUI.
//! - The backdrop is not blurred (`backdrop-blur-[2px]`): GPUI has no `backdrop-filter`.
//! - The close button does not shrink while pressed (`active:scale-95`).
//! - `role="dialog"`, `aria-labelledby` and `aria-describedby` are not set: EGPUI fills no accessibility tree.
//! - Tab moves among GPUI's tab stops (`FocusHandle::tab_stop(true)`) on the panel, as in [`crate::dialog`].

use std::collections::VecDeque;
use std::rc::Rc;
use web_time::{Duration, Instant};

use gpui::{
    AnyElement, App, CursorStyle, ElementId, FontWeight, Hsla, IntoElement, MouseButton, MouseMoveEvent, MouseUpEvent,
    ParentElement, Pixels, Point, Refineable, RenderOnce, StyleRefinement, Styled, Window, black, div, prelude::*, px,
    rgb,
};

use crate::focus::{is_focus_visible, keyed_focus};
use crate::icon::{Icon, IconName};
use crate::layout;
use crate::motion::{self, Spring, Tween};
use crate::overlay::{Ring, child_id, focus_rings, modal_focus, modal_keys, overlay_at};
use crate::tailwind::TailwindText;
use crate::tailwind::{
    NEUTRAL_100, NEUTRAL_200, NEUTRAL_400, NEUTRAL_500, NEUTRAL_600, NEUTRAL_800, NEUTRAL_900, NEUTRAL_950, WHITE,
};
use crate::theme::ActiveTheme;
use {crate::pointer, crate::tailwind::TailwindShadow};

/// The side of the window a [`Sheet`] slides in from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum SheetSide {
    /// As high as the window, up to 416px wide, at its right.
    #[default]
    Right,
    /// As high as the window, up to 416px wide, at its left.
    Left,
    /// Up to 512px wide and 85% of the window high, at its top, with a grab handle under the content.
    Top,
    /// Up to 512px wide and 85% of the window high, at its bottom, with a grab handle above the content.
    Bottom,
}

impl SheetSide {
    fn horizontal(self) -> bool {
        matches!(self, SheetSide::Left | SheetSide::Right)
    }
}

type OpenChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App) + 'static>;
type ColorsEdit = Box<dyn Fn(&mut SheetColors)>;
type MotionEdit = Box<dyn Fn(&mut SheetMotion)>;

/// The colors of a [`Sheet`]'s panel and backdrop, as [`Sheet::colors`] gets them.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct SheetColors {
    /// The panel's ground.
    pub panel: Hsla,
    /// The panel's border, on the sides toward the window.
    pub border: Hsla,
    /// The panel's text.
    pub text: Hsla,
    /// The grab handle of a sheet from the top or the bottom.
    pub handle: Hsla,
    /// The backdrop behind the panel, once it has faded in.
    pub backdrop: Hsla,
    /// The outline around the panel while a key has its focus. Transparent hides it.
    pub focus_outline: Hsla,
}

/// How a [`Sheet`] moves, as [`Sheet::motion`] gets it.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct SheetMotion {
    /// The panel sliding in and out.
    pub slide: Spring,
    /// The backdrop fading in and out.
    pub backdrop: Tween,
    /// The panel going back after a drag that did not close it.
    pub drag_back: Spring,
}

impl Default for SheetMotion {
    fn default() -> Self {
        Self {
            slide: SPRING,
            backdrop: Tween::ease_in_out(0.2),
            drag_back: BOUNCE,
        }
    }
}

// `{ type: "spring", stiffness: 380, damping: 38, mass: 0.9 }`
const SPRING: Spring = Spring::new(380., 38., 0.9);
// `dragTransition={{ bounceStiffness: 700, bounceDamping: 45 }}`
const BOUNCE: Spring = Spring::new(700., 45., 1.);
// `dragElastic` toward closing; the other way is 0.
const ELASTIC: f32 = 0.6;
// A drag closes the sheet past 96px or faster than 500px a second toward closing.
const DISMISS_OFFSET: f32 = 96.;
const DISMISS_VELOCITY: f32 = 500.;

/// A sheet that slides in from a side of the window. See the [module](self).
///
/// ```no_run
/// use egpui::sheet::{Sheet, SheetBody, SheetDescription, SheetHeader, SheetSide, SheetTitle};
/// use gpui::prelude::*;
/// # fn view(open: bool) -> impl gpui::IntoElement {
/// Sheet::new("profile")
///     .open(open)
///     .on_open_change(|open, _, _| { /* keep `open` */ })
///     .side(SheetSide::Right)
///     .child(
///         SheetHeader::new()
///             .child(SheetTitle::new().child("Edit profile"))
///             .child(SheetDescription::new().child("Make changes, then save.")),
///     )
///     .child(SheetBody::new().child("…"))
/// # }
/// ```
#[derive(IntoElement)]
pub struct Sheet {
    id: ElementId,
    open: bool,
    on_open_change: Option<OpenChangeHandler>,
    side: SheetSide,
    show_close: bool,
    dismiss_on_press: bool,
    drag_threshold: f32,
    priority: usize,
    colors: Option<ColorsEdit>,
    motion: Option<MotionEdit>,
    style: StyleRefinement,
    children: Vec<AnyElement>,
}

impl Sheet {
    /// A closed sheet from the right. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            open: false,
            on_open_change: None,
            side: SheetSide::default(),
            show_close: true,
            dismiss_on_press: false,
            drag_threshold: 0.,
            priority: 1,
            colors: None,
            motion: None,
            style: StyleRefinement::default(),
            children: Vec::new(),
        }
    }

    /// Whether the sheet is shown.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Runs `handler` with `false` when the sheet asks to close: the close button, Escape, a press on the backdrop, or
    /// a drag far or fast enough.
    pub fn on_open_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_open_change = Some(Rc::new(handler));
        self
    }

    /// The side the sheet slides in from.
    pub fn side(mut self, side: SheetSide) -> Self {
        self.side = side;
        self
    }

    /// Whether the close (X) button is shown at the panel's top right (`true` by default).
    pub fn show_close(mut self, show: bool) -> Self {
        self.show_close = show;
        self
    }

    /// Whether the backdrop closes the sheet as the mouse button goes down on it, not as it is let go.
    pub fn dismiss_on_press(mut self, dismiss_on_press: bool) -> Self {
        self.dismiss_on_press = dismiss_on_press;
        self
    }

    /// How far in px the pointer goes from where it pressed the grab handle before the panel follows it (0 by
    /// default, so that it follows at once).
    pub fn drag_threshold(mut self, pixels: f32) -> Self {
        self.drag_threshold = pixels;
        self
    }

    /// The order among what is drawn over the window (`gpui::deferred`'s priority): the higher, the later. 1 by
    /// default, as the other overlays'.
    pub fn priority(mut self, priority: usize) -> Self {
        self.priority = priority;
        self
    }

    /// Changes the colors of the theme's light or dark sheet.
    pub fn colors(mut self, edit: impl Fn(&mut SheetColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes how the sheet moves.
    pub fn motion(mut self, edit: impl Fn(&mut SheetMotion) + 'static) -> Self {
        self.motion = Some(Box::new(edit));
        self
    }

    fn resolved_colors(&self, dark: bool, outline: Hsla) -> SheetColors {
        let pick = |night: u32, light: u32| hex(if dark { night } else { light });
        let mut colors = SheetColors {
            panel: pick(NEUTRAL_950, WHITE),
            border: pick(NEUTRAL_800, NEUTRAL_200),
            text: pick(NEUTRAL_100, NEUTRAL_900),
            handle: pick(NEUTRAL_800, NEUTRAL_200),
            backdrop: if dark {
                black().opacity(0.6)
            } else {
                hex(NEUTRAL_950).opacity(0.3)
            },
            focus_outline: outline,
        };
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        colors
    }

    fn resolved_motion(&self) -> SheetMotion {
        let mut motion = SheetMotion::default();
        if let Some(edit) = &self.motion {
            edit(&mut motion);
        }
        motion
    }
}

impl Styled for Sheet {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for Sheet {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// A drag of the grab handle, in pixels toward closing.
#[derive(Default)]
struct Drag {
    /// Where the pointer went down, while dragging.
    start: Option<Point<Pixels>>,
    /// How far the pointer has moved since, toward closing.
    offset: f32,
    /// Whether the pointer has gone far enough to drag.
    dragging: bool,
    /// The recent offsets, for the pointer's velocity.
    samples: VecDeque<(Instant, f32)>,
    /// The panel's displacement when the drag ended without closing, springing back from there.
    release: Option<(f32, Instant)>,
    /// The panel's displacement when the drag closed the sheet: it leaves from there.
    closed_at: f32,
}

impl Drag {
    /// Whether the pointer, `by` from where it was pressed, drags: from the first time it is `threshold` px away.
    fn reaches(&mut self, by: Point<Pixels>, threshold: f32) -> bool {
        self.dragging |= f32::from(by.x).hypot(f32::from(by.y)) >= threshold;
        self.dragging
    }

    /// The panel's displacement now, and whether it is still moving by itself.
    fn displacement(&mut self, now: Instant, back: Spring) -> (f32, bool) {
        if self.start.is_some() {
            return (elastic(self.offset), false);
        }
        if let Some((from, at)) = self.release {
            let (value, velocity) = back.at(from, 0., 0., now.duration_since(at).as_secs_f32());
            // framer-motion's inertia rests within 1px at under 10px a second.
            if value.abs() < 1. && velocity.abs() < 10. {
                self.release = None;
                return (0., false);
            }
            return (value, true);
        }
        (self.closed_at, false)
    }

    fn velocity(&self) -> f32 {
        match (self.samples.front(), self.samples.back()) {
            (Some((t0, x0)), Some((t1, x1))) if t1 > t0 => (x1 - x0) / t1.duration_since(*t0).as_secs_f32(),
            _ => 0.,
        }
    }
}

/// framer-motion's `dragElastic` with constraints at 0: toward closing the panel follows at 60%, the other way not at
/// all.
fn elastic(offset: f32) -> f32 {
    if offset > 0. { offset * ELASTIC } else { 0. }
}

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

impl RenderOnce for Sheet {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let side = self.side;
        let motions = self.resolved_motion();
        let focus = modal_focus(window, cx, child_id(&id, "focus"), self.open);
        let panel_progress = motion::presence(window, cx, child_id(&id, "panel"), self.open, motions.slide);
        let backdrop_opacity = motion::presence(window, cx, child_id(&id, "backdrop"), self.open, motions.backdrop);
        let drag = window.use_keyed_state(child_id(&id, "drag"), cx, |_, _| Drag::default());
        let viewport = window.viewport_size();
        let height = window.use_keyed_state(child_id(&id, "height"), cx, move |_, _| viewport.height * 0.85);
        if panel_progress.is_none() && backdrop_opacity.is_none() {
            drag.update(cx, |drag, _| *drag = Drag::default());
            return div().absolute().into_any_element();
        }
        let progress = panel_progress.unwrap_or(0.);

        let (displacement, springing) = drag.update(cx, |drag, _| drag.displacement(Instant::now(), motions.drag_back));
        if springing {
            window.request_animation_frame();
        }
        let dragging = drag.read(cx).start.is_some();

        let on_open_change = self.on_open_change.clone();
        let close = Rc::new(move |window: &mut Window, cx: &mut App| {
            if let Some(handler) = &on_open_change {
                handler(&false, window, cx);
            }
        });

        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let colors = self.resolved_colors(dark, theme.indicator_active);

        // `x: "100%"` / `y: "100%"`: hidden is the panel's own size off its side.
        let width = match side {
            SheetSide::Left | SheetSide::Right => (viewport.width * 0.88).min(px(416.)),
            SheetSide::Top | SheetSide::Bottom => viewport.width.min(px(512.)),
        };
        let size = if side.horizontal() {
            f32::from(width)
        } else {
            f32::from(*height.read(cx))
        };
        let offset = px(motion::lerp(displacement, size, 1. - progress));

        let mut panel = div()
            .id(child_id(&id, "panel"))
            .track_focus(&focus)
            .on_key_down(modal_keys(focus.clone(), {
                let close = close.clone();
                move |window, cx| close(window, cx)
            }))
            // The backdrop under the panel is not pressed through it.
            .occlude()
            .absolute()
            .flex()
            .flex_col()
            .overflow_hidden()
            .w(width)
            .border_color(colors.border)
            .bg(colors.panel)
            .text_color(colors.text)
            .tw_shadow_2xl();
        panel = match side {
            SheetSide::Right => panel.top_0().h_full().right(-offset).border_l_1(),
            SheetSide::Left => panel.top_0().h_full().left(-offset).border_r_1(),
            SheetSide::Top => panel
                .left((viewport.width - width) / 2.)
                .max_h(viewport.height * 0.85)
                .top(-offset)
                .rounded_b(theme.rounded_2xl())
                .border_x_1()
                .border_b_1(),
            SheetSide::Bottom => panel
                .left((viewport.width - width) / 2.)
                .max_h(viewport.height * 0.85)
                .bottom(-offset)
                .rounded_t(theme.rounded_2xl())
                .border_x_1()
                .border_t_1(),
        };
        panel.style().refine(&self.style);

        let handle = (!side.horizontal()).then(|| {
            let drag = drag.clone();
            div()
                .id(child_id(&id, "handle"))
                .flex()
                .h_7()
                .flex_none()
                .items_center()
                .justify_center()
                .cursor(if dragging {
                    CursorStyle::ClosedHand
                } else {
                    CursorStyle::OpenHand
                })
                .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                    drag.update(cx, |drag, cx| {
                        *drag = Drag {
                            start: Some(event.position),
                            ..Drag::default()
                        };
                        drag.samples.push_back((Instant::now(), 0.));
                        cx.notify();
                    });
                })
                .child(div().h_1().w_9().rounded_full().bg(colors.handle))
        });

        let close_button = self.show_close.then(|| {
            let close = close.clone();
            let group = "sheet-close";
            let focus = keyed_focus(window, cx, child_id(&id, "close-focus"), true);
            // `outline-none` leaves the page's outline; `focus-visible:ring-2` draws a ring inside it.
            let rings = [
                Ring::page(&theme),
                Ring::tailwind(
                    2.,
                    if dark {
                        hex(NEUTRAL_600).opacity(0.6)
                    } else {
                        hex(NEUTRAL_400).opacity(0.5)
                    },
                ),
            ];
            div()
                .id(child_id(&id, "close"))
                .track_focus(&focus)
                .group(group)
                .absolute()
                .right_3()
                .top_3()
                .size_8()
                .flex()
                .items_center()
                .justify_center()
                .rounded(theme.rounded_lg())
                .cursor_pointer()
                .hover(|style| style.bg(hex(if dark { NEUTRAL_800 } else { NEUTRAL_100 })))
                .on_click(move |_, window, cx| close(window, cx))
                .child(
                    Icon::new(IconName::X)
                        .size(px(16.))
                        .color(hex(NEUTRAL_400))
                        .group_hover_color(group, hex(if dark { WHITE } else { NEUTRAL_900 })),
                )
                .children(focus_rings(
                    is_focus_visible(&focus, window, cx),
                    theme.rounded_lg(),
                    0.,
                    &rings,
                ))
        });

        // The panel's height, for how far a sheet from the top or the bottom moves.
        let measure = {
            let height = height.clone();
            layout::on_bounds(move |bounds, _, cx| {
                height.update(cx, |height, _| *height = bounds.size.height);
            })
        };

        let panel = panel
            .child(measure)
            .map(|panel| match side {
                SheetSide::Bottom => panel.children(handle).children(self.children),
                _ => panel.children(self.children).children(handle),
            })
            .children(close_button);

        // While the handle is dragged, the pointer is followed anywhere in the window.
        let drag_listener = dragging.then(|| {
            let drag = drag.clone();
            let close = close.clone();
            let toward_closing = move |position: Point<Pixels>, start: Point<Pixels>| -> f32 {
                match side {
                    SheetSide::Bottom => f32::from(position.y - start.y),
                    SheetSide::Top => f32::from(start.y - position.y),
                    SheetSide::Right => f32::from(position.x - start.x),
                    SheetSide::Left => f32::from(start.x - position.x),
                }
            };
            let threshold = self.drag_threshold;
            let moved = drag.clone();
            let on_move = move |event: &MouseMoveEvent, _: &mut Window, cx: &mut App| {
                moved.update(cx, |drag, cx| {
                    let Some(start) = drag.start else { return };
                    if !drag.reaches(event.position - start, threshold) {
                        return;
                    }
                    let now = Instant::now();
                    drag.offset = toward_closing(event.position, start);
                    drag.samples.push_back((now, drag.offset));
                    while drag
                        .samples
                        .front()
                        .is_some_and(|(at, _)| now.duration_since(*at) > Duration::from_millis(100))
                    {
                        drag.samples.pop_front();
                    }
                    cx.notify();
                });
            };
            let on_up = move |event: &MouseUpEvent, window: &mut Window, cx: &mut App| {
                let dismissed = drag.update(cx, |drag, cx| {
                    let start = drag.start.take()?;
                    if !drag.reaches(event.position - start, threshold) {
                        cx.notify();
                        return None;
                    }
                    drag.offset = toward_closing(event.position, start);
                    let velocity = drag.velocity();
                    let displacement = elastic(drag.offset);
                    let dismissed = drag.offset > DISMISS_OFFSET || velocity > DISMISS_VELOCITY;
                    if dismissed {
                        drag.closed_at = displacement;
                    } else {
                        drag.release = Some((displacement, Instant::now()));
                    }
                    cx.notify();
                    Some(dismissed)
                });
                if dismissed == Some(true) {
                    close(window, cx);
                }
            };
            pointer::follow(on_move, on_up)
        });

        let backdrop = div()
            .id(child_id(&id, "backdrop"))
            .absolute()
            .inset_0()
            .opacity(backdrop_opacity.unwrap_or(0.))
            .bg(colors.backdrop)
            .map(|backdrop| {
                let close = close.clone();
                if self.dismiss_on_press {
                    backdrop.on_mouse_down(MouseButton::Left, move |_, window, cx| close(window, cx))
                } else {
                    backdrop.on_click(move |_, window, cx| close(window, cx))
                }
            });

        // The panel's `outline-none` leaves the page's `:focus-visible` outline, which a key opening the sheet shows.
        // It is drawn beside the panel, whose `overflow-hidden` would clip it.
        let panel_outline = is_focus_visible(&focus, window, cx).then(|| {
            let (left, top, panel_width, panel_height) = match side {
                SheetSide::Right => (viewport.width - width + offset, px(0.), width, viewport.height),
                SheetSide::Left => (-offset, px(0.), width, viewport.height),
                SheetSide::Top => ((viewport.width - width) / 2., -offset, width, *height.read(cx)),
                SheetSide::Bottom => (
                    (viewport.width - width) / 2.,
                    viewport.height - *height.read(cx) + offset,
                    width,
                    *height.read(cx),
                ),
            };
            let out = px(4.);
            let radius = theme.rounded_2xl() + out;
            div()
                .absolute()
                .left(left - out)
                .top(top - out)
                .w(panel_width + out * 2.)
                .h(panel_height + out * 2.)
                .border_2()
                .border_color(colors.focus_outline)
                .map(|outline| match side {
                    SheetSide::Top => outline.rounded_b(radius),
                    SheetSide::Bottom => outline.rounded_t(radius),
                    SheetSide::Left | SheetSide::Right => outline,
                })
        });

        let layer = div()
            .id(id)
            .absolute()
            .inset_0()
            .occlude()
            .child(backdrop)
            .when(panel_progress.is_some(), |layer| {
                layer.child(panel).children(panel_outline)
            })
            .children(drag_listener);

        div()
            .absolute()
            .child(overlay_at(window, self.priority, layer))
            .into_any_element()
    }
}

macro_rules! sheet_part {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(IntoElement, Default)]
        pub struct $name {
            style: StyleRefinement,
            children: Vec<AnyElement>,
        }

        impl $name {
            #[doc = concat!("An empty `", stringify!($name), "`.")]
            pub fn new() -> Self {
                Self::default()
            }
        }

        impl Styled for $name {
            fn style(&mut self) -> &mut StyleRefinement {
                &mut self.style
            }
        }

        impl ParentElement for $name {
            fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
                self.children.extend(elements);
            }
        }
    };
}

sheet_part!(
    /// The top of a [`Sheet`]: its title and description, clear of the close button.
    SheetHeader
);
sheet_part!(
    /// The heading of a [`Sheet`], in a [`SheetHeader`]. EasyUI's is `tracking-tight`, which GPUI cannot pass down to
    /// the children: give the text as [`TrackedText::new(title, -0.025)`](crate::text::TrackedText).
    SheetTitle
);
sheet_part!(
    /// The text under a [`SheetTitle`].
    SheetDescription
);
sheet_part!(
    /// The middle of a [`Sheet`]: it takes the room left and scrolls on its own.
    SheetBody
);
sheet_part!(
    /// The bottom of a [`Sheet`], above a border: its actions, at the right.
    SheetFooter
);

fn refined(mut element: gpui::Div, style: &StyleRefinement) -> gpui::Div {
    element.style().refine(style);
    element
}

impl RenderOnce for SheetHeader {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let header = div().flex().flex_col().gap_1().px_5().pb_3().pr(px(56.)).pt_5();
        refined(header, &self.style).children(self.children)
    }
}

impl RenderOnce for SheetTitle {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        // An `<h2>`, which easyui.site's own styles give `--text-primary`.
        let title = div()
            .tw_text_base()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(cx.theme().text_primary);
        refined(title, &self.style).children(self.children)
    }
}

impl RenderOnce for SheetDescription {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = if cx.theme().is_dark() { NEUTRAL_400 } else { NEUTRAL_500 };
        let description = div().tw_text_sm().text_color(hex(color));
        refined(description, &self.style).children(self.children)
    }
}

impl RenderOnce for SheetBody {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut body = div()
            .id("sheet-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_5()
            .py_2();
        body.style().refine(&self.style);
        body.children(self.children)
    }
}

impl RenderOnce for SheetFooter {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let border = if cx.theme().is_dark() { NEUTRAL_800 } else { NEUTRAL_200 };
        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .gap_2()
            .border_t_1()
            .border_color(hex(border))
            .px_5()
            .py_4();
        refined(footer, &self.style).children(self.children)
    }
}

#[cfg(test)]
mod tests {
    use gpui::red;

    use super::{BOUNCE, Drag, Sheet, SheetMotion, Spring};

    #[test]
    fn colors_and_motion_start_from_the_default_and_take_the_callers() {
        let plain = Sheet::new("s");
        let edited = Sheet::new("s")
            .colors(|colors| colors.panel = red())
            .motion(|motion| motion.drag_back = Spring::new(200., 40., 1.));
        assert_eq!(plain.resolved_motion(), SheetMotion::default());
        assert_eq!(edited.resolved_colors(true, red()).panel, red());
        assert_eq!(
            edited.resolved_colors(true, red()).text,
            plain.resolved_colors(true, red()).text
        );
        assert_eq!(edited.resolved_motion().drag_back, Spring::new(200., 40., 1.));
        assert_eq!(edited.resolved_motion().slide, SheetMotion::default().slide);
    }

    #[test]
    fn a_drag_let_go_goes_back_on_the_given_spring() {
        let now = web_time::Instant::now();
        let later = now + std::time::Duration::from_millis(100);
        let at = |spring| {
            let mut drag = Drag {
                release: Some((50., now)),
                ..Drag::default()
            };
            drag.displacement(later, spring).0
        };
        assert_ne!(at(BOUNCE), at(Spring::new(200., 40., 1.)));
    }

    #[test]
    fn a_drag_starts_once_the_pointer_is_far_enough() {
        use gpui::{point, px};

        let mut drag = Drag::default();
        assert!(!drag.reaches(point(px(2.), px(0.)), 3.));
        assert!(drag.reaches(point(px(0.), px(3.)), 3.));
        // And goes on as it comes back.
        assert!(drag.reaches(point(px(0.), px(0.)), 3.));
        assert!(Drag::default().reaches(point(px(0.), px(0.)), 0.));
    }
}
