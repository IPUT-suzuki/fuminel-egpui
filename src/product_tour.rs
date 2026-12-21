//! EasyUI's Product Tour (<https://easyui.site/components/product-tour>).
//!
//! ## EasyUI との違い
//!
//! - step の `target`（CSS の selector か要素を返す関数）の代わりに、対象の要素の子に [`TourTarget`] を置き、その名前を
//!   [`TourStep::target`] に渡す。[`TourTarget`] は、置かれた要素の位置を毎フレーム記録する。対象の角の丸み（EasyUI は
//!   `border-top-left-radius` を読む）は [`TourTarget::radius`] で渡す。
//! - 対象が見えないときに見える所までスクロールする動き（`scrollIntoView`、step の `scroll`）と、対象が現れるまで待つ動き
//!   は無い。まだ描かれていない対象の step は、対象の無い step と同じく画面の中央に出す。
//! - 暗い幕と穴（SVG の `mask`）は、canvas に、画面の四角と穴の角の丸い四角を 1 つの形（even-odd）として塗る。
//! - 幕はページを覆ってマウスとスクロールを受け取らせない（EasyUI は `wheel`・`touchmove` を止める）。
//! - カードの `scale` 0.96 と、中身の入れ替わりの `filter: blur(3px)` は無い。ボタンの `active:scale-[0.97]` も無い。
//! - `env(safe-area-inset-bottom)`・`useReducedMotion`・`tabular-nums`・`aria-*` は無い。
//! - `sm:`・`max-sm:`（640px）は、ウィンドウの幅で分ける。

use std::collections::HashMap;
use std::rc::Rc;
use web_time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, ElementId, FocusHandle, FontWeight, Global, Hsla, IntoElement, KeyDownEvent,
    ParentElement, PathBuilder, Pixels, RenderOnce, SharedString, Styled, Window, canvas, div, point, prelude::*, px,
    rgb, white,
};

use crate::focus::{self, keyed_focus};
use crate::layout;
use crate::layout::{slot_probe, use_slots};
use crate::motion::{self, Easing, Spring, Transition, Tween};
use crate::nav_layout::{fixed, key, key_n, on_window_key, ring};
use crate::tailwind::TailwindText;
use crate::tailwind::{
    BREAKPOINT_SM, NEUTRAL_50, NEUTRAL_100, NEUTRAL_200, NEUTRAL_300, NEUTRAL_400, NEUTRAL_500, NEUTRAL_600,
    NEUTRAL_700, NEUTRAL_800, NEUTRAL_900, NEUTRAL_950,
};
use crate::text::TrackedText;
use crate::theme::ActiveTheme;
use {crate::pointer::Hover, crate::tailwind::ShadowSize};

const CARD_W: f32 = 340.;
const SHEET_W: f32 = 440.;
const EASE_OUT: Easing = Easing::CubicBezier(0.23, 1., 0.32, 1.);
const SPOT: Spring = Spring::new(380., 38., 0.9);
const CARD: Spring = Spring::new(320., 34., 0.9);
const FADE: Tween = Tween::new(0.2, EASE_OUT);
/// Tailwind's `transition-[width,background-color] duration-200 ease-out`.
const DOT: Tween = Tween::new(0.2, Easing::CubicBezier(0., 0., 0.2, 1.));
/// How long after a step change the spotlight and the card spring to new places, instead of following at once.
const MOVING: Duration = Duration::from_millis(700);

fn hsla(color: u32) -> Hsla {
    rgb(color).into()
}

fn card_width(viewport_width: f32) -> f32 {
    if px(viewport_width) < BREAKPOINT_SM {
        SHEET_W.min(viewport_width - 24.)
    } else {
        CARD_W
    }
}

/// Where a [`TourStep`]'s card goes next to its target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum TourPlacement {
    /// The first side with room: below, above, right, left.
    #[default]
    Auto,
    /// Above the target.
    Top,
    /// Below the target.
    Bottom,
    /// Left of the target.
    Left,
    /// Right of the target.
    Right,
}

/// Why a [`ProductTour`] closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TourCloseReason {
    /// Done was pressed on the last step.
    Done,
    /// Skip was pressed.
    Skip,
    /// Esc was pressed, or the dimmed page was clicked.
    Dismiss,
}

/// A step of a [`ProductTour`]: a card next to the target it spotlights, or in the middle without one.
pub struct TourStep {
    target: Option<SharedString>,
    title: SharedString,
    body: AnyElement,
    placement: TourPlacement,
    padding: f32,
    radius: Option<f32>,
}

impl TourStep {
    /// A step titled `title`, with `body` under the title.
    pub fn new(title: impl Into<SharedString>, body: impl IntoElement) -> Self {
        Self {
            target: None,
            title: title.into(),
            body: body.into_any_element(),
            placement: TourPlacement::Auto,
            padding: 8.,
            radius: None,
        }
    }

    /// The name of the [`TourTarget`] to spotlight.
    pub fn target(mut self, name: impl Into<SharedString>) -> Self {
        self.target = Some(name.into());
        self
    }

    /// Where the card goes next to the target.
    pub fn placement(mut self, placement: TourPlacement) -> Self {
        self.placement = placement;
        self
    }

    /// The space between the target and the edge of the spotlight (8px by default).
    pub fn padding(mut self, padding: Pixels) -> Self {
        self.padding = f32::from(padding);
        self
    }

    /// The corner radius of the spotlight (the target's radius and the padding by default).
    pub fn radius(mut self, radius: Pixels) -> Self {
        self.radius = Some(f32::from(radius));
        self
    }
}

#[derive(Default)]
struct TourTargets(HashMap<SharedString, (Bounds<Pixels>, f32)>);

impl Global for TourTargets {}

/// Marks its parent as the target `name` of [`TourStep::target`] (EasyUI's `data-tour` attribute): put it among the
/// children of the element to spotlight.
#[derive(IntoElement)]
pub struct TourTarget {
    name: SharedString,
    radius: f32,
}

impl TourTarget {
    /// The mark of the target `name`.
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            radius: 0.,
        }
    }

    /// The corner radius of the element it marks.
    pub fn radius(mut self, radius: Pixels) -> Self {
        self.radius = f32::from(radius);
        self
    }
}

impl RenderOnce for TourTarget {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (name, radius) = (self.name, self.radius);
        layout::on_bounds(move |bounds, window, cx| {
            let targets = &mut cx.default_global::<TourTargets>().0;
            if targets.get(&name) != Some(&(bounds, radius)) {
                targets.insert(name, (bounds, radius));
                window.request_animation_frame();
            }
        })
    }
}

/// The spotlight around a target: its place, size and corner radius.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
}

/// EasyUI's spotlight for a target at `bounds` with corners of `radius`.
fn spot(bounds: Bounds<Pixels>, radius: f32, step: &TourStep) -> Spot {
    let p = step.padding;
    let (w, h) = (
        f32::from(bounds.size.width) + p * 2.,
        f32::from(bounds.size.height) + p * 2.,
    );
    let r = step.radius.unwrap_or_else(|| (radius + p).max(8.).min(w.min(h) / 2.));
    Spot {
        x: f32::from(bounds.left()) - p,
        y: f32::from(bounds.top()) - p,
        w,
        h,
        r,
    }
}

/// EasyUI's place of a `cw` × `ch` card in a `vw` × `vh` window: on the first side of the spotlight with room
/// (`placement` first), kept 16px inside the window; in the middle without a spotlight; docked `dock` above the
/// bottom on narrow windows.
fn place(
    spot: Option<Spot>,
    cw: f32,
    ch: f32,
    vw: f32,
    vh: f32,
    placement: TourPlacement,
    dock: Option<f32>,
) -> (f32, f32) {
    const M: f32 = 16.;
    const G: f32 = 14.;
    let Some(r) = spot else {
        return ((vw - cw) / 2., (vh - ch) / 2.);
    };
    if let Some(dock) = dock {
        return ((vw - cw) / 2., (vh - ch - dock).max(12.));
    }
    use TourPlacement::*;
    let room = |side: TourPlacement| match side {
        Bottom => vh - (r.y + r.h) - M - ch - G,
        Top => r.y - M - ch - G,
        Right => vw - (r.x + r.w) - M - cw - G,
        _ => r.x - M - cw - G,
    };
    let all = [Bottom, Top, Right, Left];
    let mut order = Vec::from(all);
    if placement != Auto {
        order.retain(|side| *side != placement);
        order.insert(0, placement);
    }
    let side = order.into_iter().find(|side| room(*side) >= 0.).unwrap_or_else(|| {
        all.into_iter()
            .reduce(|a, b| if room(a) > room(b) { a } else { b })
            .unwrap_or(Bottom)
    });
    let (mut x, mut y) = (r.x + r.w / 2. - cw / 2., r.y + r.h / 2. - ch / 2.);
    match side {
        Bottom => y = r.y + r.h + G,
        Top => y = r.y - G - ch,
        Right => x = r.x + r.w + G,
        _ => x = r.x - G - cw,
    }
    (x.clamp(M, M.max(vw - cw - M)), y.clamp(M, M.max(vh - ch - M)))
}

type Handler<T> = Rc<dyn Fn(&T, &mut Window, &mut App) + 'static>;
type Go = Rc<dyn Fn(isize, &mut Window, &mut App) + 'static>;

/// A walkthrough that dims the window, cuts a springy spotlight around each step's target, and rides a card along.
///
/// ```no_run
/// use egpui::{ProductTour, TourStep};
/// # fn view(open: bool) -> impl gpui::IntoElement {
/// ProductTour::new("tour")
///     .open(open)
///     .steps([
///         TourStep::new("Welcome", "A quick tour."),
///         TourStep::new("Search", "Find anything.").target("search"),
///     ])
///     .on_close(|reason, _, _| println!("closed: {reason:?}"))
/// # }
/// ```
#[derive(IntoElement)]
pub struct ProductTour {
    id: ElementId,
    steps: Vec<TourStep>,
    open: bool,
    on_close: Option<Handler<TourCloseReason>>,
    on_step_change: Option<Handler<usize>>,
    start_at: usize,
    close_on_overlay_click: bool,
}

impl ProductTour {
    /// A closed tour without steps. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            steps: Vec::new(),
            open: false,
            on_close: None,
            on_step_change: None,
            start_at: 0,
            close_on_overlay_click: false,
        }
    }

    /// The steps.
    pub fn steps(mut self, steps: impl IntoIterator<Item = TourStep>) -> Self {
        self.steps = steps.into_iter().collect();
        self
    }

    /// Whether the tour is shown.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Runs `handler` with why the tour is to close.
    pub fn on_close(mut self, handler: impl Fn(&TourCloseReason, &mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` with the index of the step moved to.
    pub fn on_step_change(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_step_change = Some(Rc::new(handler));
        self
    }

    /// The step the tour opens at.
    pub fn start_at(mut self, index: usize) -> Self {
        self.start_at = index;
        self
    }

    /// Whether a click on the dimmed page closes the tour.
    pub fn close_on_overlay_click(mut self, close: bool) -> Self {
        self.close_on_overlay_click = close;
        self
    }
}

struct State {
    was_open: bool,
    index: usize,
    dir: f32,
    first: bool,
    placed: bool,
    epoch: usize,
    moved_at: Instant,
    /// The height of the last measured content, kept while a new step's content is not measured yet.
    content_height: Option<f32>,
    /// The element that had the focus when the tour opened, and whether its focus was visible.
    prev_focus: Option<(FocusHandle, bool)>,
    /// Whether the focus is still to move to Next, once the card is ready.
    focus_next: bool,
    /// Whether a key closed the tour, so that the focus moved back is visible.
    key_close: bool,
}

// Slots: the steps' contents by their index, the card and the scrolled region.
const CARD_SLOT: usize = usize::MAX;
const REGION: usize = usize::MAX - 1;

/// Adds a `w` × `h` rectangle at (`x`, `y`) with corners of `r` to `builder`.
fn add_rounded_rect(builder: &mut PathBuilder, origin: gpui::Point<Pixels>, spot: Spot) {
    const K: f32 = 0.552_284_8;
    let Spot { x, y, w, h, r } = spot;
    let r = r.min(w / 2.).min(h / 2.).max(0.);
    let p = |px_: f32, py: f32| point(origin.x + px(x + px_), origin.y + px(y + py));
    let k = r * (1. - K);
    builder.move_to(p(r, 0.));
    builder.line_to(p(w - r, 0.));
    builder.cubic_bezier_to(p(w, r), p(w - k, 0.), p(w, k));
    builder.line_to(p(w, h - r));
    builder.cubic_bezier_to(p(w - r, h), p(w, h - k), p(w - k, h));
    builder.line_to(p(r, h));
    builder.cubic_bezier_to(p(0., h - r), p(k, h), p(0., h - k));
    builder.line_to(p(0., r));
    builder.cubic_bezier_to(p(r, 0.), p(0., k), p(k, 0.));
    builder.close();
}

impl RenderOnce for ProductTour {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let id = self.id.clone();
        let count = self.steps.len();
        let viewport = window.viewport_size();
        let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
        let small = viewport.width < BREAKPOINT_SM;
        let now = Instant::now();
        let state = window.use_keyed_state(key(&id, "state"), cx, |_, _| State {
            was_open: false,
            index: 0,
            dir: 1.,
            first: true,
            placed: false,
            epoch: 0,
            moved_at: now,
            content_height: None,
            prev_focus: None,
            focus_next: false,
            key_close: false,
        });
        let start_at = self.start_at.min(count.saturating_sub(1));
        // The focus: kept when the tour opens, to move it back when it closes.
        let was_open = state.read(cx).was_open;
        if self.open && !was_open {
            let prev = window
                .focused(cx)
                .map(|prev| (prev.clone(), focus::is_focus_visible(&prev, window, cx)));
            state.update(cx, |state, _| {
                state.prev_focus = prev;
                state.focus_next = true;
                state.key_close = false;
            });
        } else if !self.open && was_open {
            let (prev, key_close) = state.update(cx, |state, _| (state.prev_focus.take(), state.key_close));
            let visible = key_close
                || window
                    .focused(cx)
                    .is_some_and(|focused| focus::is_focus_visible(&focused, window, cx));
            if let Some((prev, _)) = prev {
                window.on_next_frame(move |window, cx| {
                    if visible {
                        focus::focus_from_key(&prev, window, cx);
                    } else {
                        window.focus(&prev, cx);
                    }
                });
            }
        }
        state.update(cx, |state, _| {
            if self.open != state.was_open {
                state.was_open = self.open;
                if self.open {
                    state.index = start_at;
                    state.first = true;
                    state.placed = false;
                    state.epoch += 1;
                    state.moved_at = now;
                    state.content_height = None;
                }
            }
        });
        let shown = motion::presence(window, cx, key(&id, "tour"), self.open, FADE);
        let (Some(shown), Some(_)) = (shown, self.steps.first()) else {
            return div().into_any_element();
        };
        let shown = shown.clamp(0., 1.);
        let (index, dir, first, placed, epoch, moved_at) = {
            let state = state.read(cx);
            (
                state.index.min(count - 1),
                state.dir,
                state.first,
                state.placed,
                state.epoch,
                state.moved_at,
            )
        };
        let moving = now.duration_since(moved_at) < MOVING;
        if moving {
            window.request_animation_frame();
        }
        let instant: Transition = Tween::new(0., Easing::Linear).into();

        let go: Go = {
            let (state, on_close, on_step_change) = (state.clone(), self.on_close.clone(), self.on_step_change.clone());
            Rc::new(move |to, window, cx| {
                let Ok(to) = usize::try_from(to) else {
                    return;
                };
                if to >= count {
                    if let Some(on_close) = &on_close {
                        on_close(&TourCloseReason::Done, window, cx);
                    }
                    return;
                }
                state.update(cx, |state, cx| {
                    state.dir = if to > state.index { 1. } else { -1. };
                    state.index = to;
                    state.first = false;
                    state.moved_at = Instant::now();
                    cx.notify();
                });
                if let Some(on_step_change) = &on_step_change {
                    on_step_change(&to, window, cx);
                }
            })
        };
        let close = {
            let on_close = self.on_close.clone();
            move |reason: TourCloseReason, window: &mut Window, cx: &mut App| {
                if let Some(on_close) = &on_close {
                    on_close(&reason, window, cx);
                }
            }
        };

        let key_close = {
            let state = state.clone();
            move |cx: &mut App| state.update(cx, |state, _| state.key_close = true)
        };
        // ← → move between the steps and Esc closes, wherever the focus is.
        if self.open {
            let (go, close, key_close) = (go.clone(), close.clone(), key_close.clone());
            on_window_key(
                window,
                cx,
                key(&id, "keys"),
                move |keystroke, window, cx| match keystroke.key.as_str() {
                    _ if focus::modified_move(keystroke) => {}
                    "escape" => {
                        key_close(cx);
                        close(TourCloseReason::Dismiss, window, cx);
                    }
                    "right" => {
                        if index + 1 >= count {
                            key_close(cx);
                        }
                        go(index as isize + 1, window, cx);
                    }
                    "left" => go(index as isize - 1, window, cx),
                    _ => {}
                },
            );
        }

        // The spotlight springs over to each step's target; the first one closes in on it from wider.
        let step = &self.steps[index];
        let target = step
            .target
            .as_ref()
            .and_then(|name| cx.try_global::<TourTargets>()?.0.get(name).copied())
            .map(|(bounds, radius)| spot(bounds, radius, step));
        let cut = target.unwrap_or(Spot {
            x: vw / 2.,
            y: vh / 2.,
            w: 0.,
            h: 0.,
            r: 0.,
        });
        let start = match target {
            Some(target) if first => Spot {
                x: target.x - 48.,
                y: target.y - 48.,
                w: target.w + 96.,
                h: target.h + 96.,
                r: target.r + 16.,
            },
            _ => cut,
        };
        let spot_transition: Transition = if moving { SPOT.into() } else { instant };
        let mut values = [0.; 5];
        for (slot, (from, to)) in [
            (start.x, cut.x),
            (start.y, cut.y),
            (start.w, cut.w),
            (start.h, cut.h),
            (start.r, cut.r),
        ]
        .into_iter()
        .enumerate()
        {
            values[slot] = motion::animate_from(
                window,
                cx,
                key_n(&key_n(&id, "spot", slot), "epoch", epoch),
                from,
                to,
                spot_transition,
            );
        }
        let [x, y, w, h, r] = values;
        let hole = Spot {
            x,
            y,
            w: w.max(0.),
            h: h.max(0.),
            r: r.max(0.),
        };
        let overlay = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let mut dim = PathBuilder::fill();
                let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                add_rounded_rect(
                    &mut dim,
                    bounds.origin,
                    Spot {
                        x: 0.,
                        y: 0.,
                        w: width,
                        h: height,
                        r: 0.,
                    },
                );
                let has_hole = hole.w > 0. && hole.h > 0.;
                if has_hole {
                    add_rounded_rect(&mut dim, point(px(0.), px(0.)), hole);
                }
                if let Ok(path) = dim.build() {
                    window.paint_path(path, gpui::black().alpha(0.6));
                }
                if has_hole {
                    let mut ring = PathBuilder::stroke(px(1.5));
                    add_rounded_rect(&mut ring, point(px(0.), px(0.)), hole);
                    if let Ok(path) = ring.build() {
                        window.paint_path(path, white().alpha(0.35));
                    }
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();

        // The card: its region takes the height of the step's content (scrolled when long).
        let measured = use_slots(window, cx, key(&id, "bounds"));
        let content_height = match measured.read(cx).get(index) {
            Some(content) => {
                let height = f32::from(content.size.height);
                state.update(cx, |state, _| state.content_height = Some(height));
                Some(height)
            }
            None => state.read(cx).content_height,
        };
        let ready = content_height.is_some();
        let cap = if small { vh * 0.4 } else { vh - 160. };
        let content_height = content_height.unwrap_or(0.).min(cap.max(96.));
        let chrome = {
            let measured = measured.read(cx);
            measured
                .get(CARD_SLOT)
                .zip(measured.get(REGION))
                // The slot in the card measures inside its 1px border: add the border, top and bottom.
                .map_or(0., |(card, region)| {
                    f32::from(card.size.height - region.size.height) + 2.
                })
        };
        let cw = card_width(vw);
        let (card_x, card_y) = place(
            target,
            cw,
            content_height + chrome,
            vw,
            vh,
            step.placement,
            small.then_some(12.),
        );
        let card_transition: Transition = if placed && moving { CARD.into() } else { instant };
        let card_x = motion::animate(window, cx, key_n(&id, "card-x", epoch), card_x, card_transition);
        let card_y = motion::animate(window, cx, key_n(&id, "card-y", epoch), card_y, card_transition);
        let region_transition: Transition = if placed { CARD.into() } else { instant };
        let region_height = motion::animate(
            window,
            cx,
            key_n(&id, "region", epoch),
            content_height,
            region_transition,
        );
        let card_shown = motion::animate_from(
            window,
            cx,
            key_n(&id, "card-shown", epoch),
            0.,
            if ready { 1. } else { 0. },
            FADE,
        );
        if ready && !placed {
            state.update(cx, |state, _| state.placed = true);
        }

        // `AnimatePresence mode="popLayout" initial={false}`: the step's content slides in while the last slides out.
        let mut contents = Vec::new();
        for (i, step) in self.steps.into_iter().enumerate() {
            let current = i == index;
            let progress = motion::animate(
                window,
                cx,
                key_n(&key_n(&id, "content", i), "epoch", epoch),
                if current { 1. } else { 0. },
                FADE,
            );
            if !current && progress <= 0. {
                continue;
            }
            let offset = if current {
                motion::lerp(dir * 20., 0., progress)
            } else {
                motion::lerp(-dir * 20., 0., progress)
            };
            let content = div()
                .relative()
                .left(px(offset))
                .opacity(progress.clamp(0., 1.))
                .px_4()
                .pb_1()
                .pt_2()
                .child(slot_probe(&measured, i))
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(hsla(if dark { NEUTRAL_50 } else { NEUTRAL_900 }))
                        // `tracking-tight`
                        .child(TrackedText::new(step.title, -0.025).wrap()),
                )
                .child(
                    div()
                        .mt_1()
                        .text_size(px(13.))
                        .line_height(px(13. * 1.625))
                        .text_color(hsla(NEUTRAL_500))
                        .child(step.body),
                );
            contents.push(if current {
                content.into_any_element()
            } else {
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .child(content)
                    .into_any_element()
            });
        }

        // The buttons: `outline-none focus-visible:ring-2 focus-visible:ring-neutral-400`, and `index.css`'s outline,
        // which `outline-none` keeps.
        let ring_color = hsla(NEUTRAL_400);
        let indicator = theme.indicator_active;
        let outline = move |button: gpui::Stateful<gpui::Div>, visible: bool, radius: Pixels| {
            button.when(visible, |button| {
                button
                    .child(ring(radius, 2., ring_color))
                    .child(focus::focus_visible(radius, indicator))
            })
        };
        let skip_focus = keyed_focus(window, cx, key(&id, "skip-focus"), true);
        let next_focus = keyed_focus(window, cx, key(&id, "next-focus"), true);
        let skip_hover = Hover::colors(window, cx, key(&id, "skip-hover"));
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .px_4()
            .pt_3()
            .text_size(px(11.))
            .text_color(hsla(NEUTRAL_500))
            .child(format!("{} of {}", index + 1, count))
            .child(outline(
                div()
                    .id(key(&id, "skip"))
                    .track_focus(&skip_focus)
                    .relative()
                    .my(px(-6.))
                    .mr(px(-8.))
                    .rounded(theme.rounded())
                    .px_2()
                    .py_1p5()
                    .cursor_pointer()
                    .text_color(skip_hover.mix(hsla(NEUTRAL_500), hsla(if dark { NEUTRAL_100 } else { NEUTRAL_900 })))
                    .on_hover(skip_hover.listener())
                    .on_click({
                        let (close, key_close) = (close.clone(), key_close.clone());
                        move |event, window, cx| {
                            if event.is_keyboard() {
                                key_close(cx);
                            }
                            close(TourCloseReason::Skip, window, cx)
                        }
                    })
                    .child("Skip"),
                focus::is_focus_visible(&skip_focus, window, cx),
                theme.rounded(),
            ));
        let region = div()
            .id(key(&id, "region"))
            .relative()
            .h(px(region_height.max(0.)))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .child(slot_probe(&measured, REGION))
            // `flex_none` keeps the content at its own height, which the region springs to.
            .child(div().relative().flex_none().children(contents));

        let mut dots = div().flex().items_center();
        for i in 0..count {
            let active = i == index;
            let progress = motion::animate(window, cx, key_n(&id, "dot", i), if active { 1. } else { 0. }, DOT);
            let go = go.clone();
            // `outline-none` keeps `index.css`'s outline on the button; the dot takes `group-focus-visible:ring-2`.
            let focus = keyed_focus(window, cx, key_n(&id, "dot-focus", i), true);
            let focus_visible = focus::is_focus_visible(&focus, window, cx);
            dots = dots.child(
                div()
                    .id(key_n(&id, "dot-button", i))
                    .track_focus(&focus)
                    .relative()
                    .map(|dot| {
                        if small {
                            dot.px_1().py_3()
                        } else {
                            dot.px(px(3.)).py_2()
                        }
                    })
                    .cursor_pointer()
                    .on_click(move |_, window, cx| go(i as isize, window, cx))
                    .child(
                        div()
                            .relative()
                            .h_1p5()
                            .w(px(motion::lerp(6., 16., progress)))
                            .rounded_full()
                            .bg(motion::mix_css(
                                hsla(if dark { NEUTRAL_700 } else { NEUTRAL_300 }),
                                hsla(if dark { NEUTRAL_100 } else { NEUTRAL_900 }),
                                progress,
                            ))
                            .when(focus_visible, |dot| dot.child(ring(px(9999.), 2., ring_color))),
                    )
                    .when(focus_visible, |dot| dot.child(focus::focus_visible(px(0.), indicator))),
            );
        }
        let button = |name: &str| {
            div()
                .id(key(&id, name))
                .relative()
                .rounded(theme.rounded_lg())
                .map(|button| {
                    if small {
                        button.px_4().py_2p5().tw_text_sm()
                    } else {
                        button.px_3().py_1p5().text_size(px(13.))
                    }
                })
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
        };
        let back = (index > 0).then(|| {
            let hover = Hover::colors(window, cx, key(&id, "back-hover"));
            let bg = hsla(if dark { NEUTRAL_900 } else { NEUTRAL_100 });
            let go = go.clone();
            let focus = keyed_focus(window, cx, key(&id, "back-focus"), true);
            let focus_visible = focus::is_focus_visible(&focus, window, cx);
            outline(
                button("back")
                    .track_focus(&focus)
                    .text_color(hsla(if dark { NEUTRAL_400 } else { NEUTRAL_600 }))
                    .bg(hover.mix(bg.alpha(0.), bg))
                    .on_hover(hover.listener())
                    .on_click(move |_, window, cx| go(index as isize - 1, window, cx))
                    .child("Back"),
                focus_visible,
                theme.rounded_lg(),
            )
        });
        let next = {
            let (go, key_close) = (go.clone(), key_close.clone());
            outline(
                button("next")
                    .track_focus(&next_focus)
                    .bg(hsla(if dark { NEUTRAL_100 } else { NEUTRAL_900 }))
                    .text_color(if dark { hsla(NEUTRAL_900) } else { white() })
                    .on_click(move |event, window, cx| {
                        if event.is_keyboard() && index + 1 >= count {
                            key_close(cx);
                        }
                        go(index as isize + 1, window, cx)
                    })
                    .child(if index == count - 1 { "Done" } else { "Next" }),
                focus::is_focus_visible(&next_focus, window, cx),
                theme.rounded_lg(),
            )
        };
        // Into the card once it is ready: Next takes the focus, visible when the focus before it was.
        if self.open && ready && state.read(cx).focus_next {
            let visible = state.read(cx).prev_focus.as_ref().is_some_and(|(_, visible)| *visible);
            state.update(cx, |state, _| state.focus_next = false);
            let next_focus = next_focus.clone();
            window.on_next_frame(move |window, cx| {
                if visible {
                    focus::focus_from_key(&next_focus, window, cx);
                } else {
                    window.focus(&next_focus, cx);
                }
            });
        }
        let footer = div()
            .flex()
            .items_center()
            .justify_between()
            .px_4()
            .pb_3()
            .pt_2()
            .child(dots)
            .child(div().flex().gap_1p5().children(back).child(next));

        let card = div()
            .id(key(&id, "card"))
            .absolute()
            .left(px(card_x))
            .top(px(card_y))
            .w(px(cw))
            .overflow_hidden()
            .rounded(theme.rounded_2xl())
            .border_1()
            .border_color(hsla(if dark { NEUTRAL_800 } else { NEUTRAL_200 }))
            .bg(if dark { hsla(NEUTRAL_950) } else { white() })
            .shadow(ShadowSize::TwoXl.colored(gpui::black().alpha(0.2)))
            .opacity(card_shown.clamp(0., 1.))
            .occlude()
            // `trapTab`: Tab from the last button goes to the first, Shift-Tab from the first to the last.
            .on_key_down({
                let (skip_focus, next_focus) = (skip_focus.clone(), next_focus.clone());
                move |event: &KeyDownEvent, window, cx| {
                    let keystroke = &event.keystroke;
                    if keystroke.key != "tab" {
                        return;
                    }
                    let shift = keystroke.modifiers.shift;
                    let (from, to) = if shift {
                        (&skip_focus, &next_focus)
                    } else {
                        (&next_focus, &skip_focus)
                    };
                    if from.is_focused(window) {
                        focus::focus_from_key(to, window, cx);
                        cx.stop_propagation();
                    }
                }
            })
            .child(slot_probe(&measured, CARD_SLOT))
            .child(header)
            .child(region)
            .child(footer);

        let close_on_click = self.close_on_overlay_click;
        fixed(
            point(px(0.), px(0.)),
            div()
                .relative()
                .w(viewport.width)
                .h(viewport.height)
                .opacity(shown)
                .child(
                    div()
                        .id(key(&id, "overlay"))
                        .absolute()
                        .inset_0()
                        .occlude()
                        .on_click(move |_, window, cx| {
                            if close_on_click {
                                close(TourCloseReason::Dismiss, window, cx);
                            }
                        })
                        .child(overlay),
                )
                .child(card),
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPOT_AT: Spot = Spot {
        x: 100.,
        y: 100.,
        w: 200.,
        h: 40.,
        r: 12.,
    };

    #[test]
    fn card_takes_the_first_side_with_room() {
        // Below the spotlight when there is room, centered on it.
        assert_eq!(
            place(Some(SPOT_AT), 340., 150., 1200., 800., TourPlacement::Auto, None),
            (30., 154.)
        );
        // The side asked for first, centered on the spotlight's middle.
        assert_eq!(
            place(Some(SPOT_AT), 340., 150., 1200., 800., TourPlacement::Right, None),
            (314., 45.)
        );
        // Without room on that side, the first side with room.
        assert_eq!(
            place(Some(SPOT_AT), 340., 150., 1200., 800., TourPlacement::Left, None),
            (30., 154.)
        );
        // In the middle without a spotlight, docked to the bottom on narrow windows.
        assert_eq!(
            place(None, 340., 150., 1200., 800., TourPlacement::Auto, None),
            (430., 325.)
        );
        assert_eq!(
            place(Some(SPOT_AT), 400., 150., 424., 800., TourPlacement::Auto, Some(12.)),
            (12., 638.)
        );
    }
}
