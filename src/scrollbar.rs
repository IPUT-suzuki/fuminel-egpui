//! easyui.site's scrollbar: `src/styles/index.css`'s `::-webkit-scrollbar`, which Chrome puts at the end of every box
//! that scrolls and overflows. GPUI draws no scrollbar of its own.
//!
//! A scrolling box shows it like this, in a `relative` parent of the box's size:
//!
//! ```ignore
//! let shown = Scrollbar::shown(&scroll, true);
//! div()
//!     .relative()
//!     .child(scrolling_box.when(shown, |list| list.pr(px(scrollbar::WIDTH))))
//!     .when(shown, |parent| parent.child(Scrollbar::new(id.clone(), &scroll, true)))
//!     .child(scrollbar::watch_overflow(id, &scroll, true, shown, window, cx))
//! ```

use gpui::{
    App, Bounds, ElementId, Entity, FillOptions, FillRule, HitboxBehavior, Hsla, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathBuilder, PathStyle, Pixels, Point, ScrollHandle, Task, Window, canvas, div,
    point, prelude::*, px,
};
use std::{rc::Rc, sync::Arc};
use web_time::{Duration, Instant};

use crate::layout;
use crate::motion::Tween;
use crate::theme::ActiveTheme;

/// How thick easyui.site's scrollbars are: `::-webkit-scrollbar { width: 6px; height: 6px }`. Chrome takes it from the
/// box's content: the box's content is this much narrower (or lower) while the bar is shown.
pub const WIDTH: f32 = 6.;

/// Held on the track, it pages again after this…
const FIRST_REPEAT: Duration = Duration::from_millis(250);
/// …and then this often.
const REPEAT: Duration = Duration::from_millis(50);

/// How a page on the track moves: the time and the curve for going a distance in px.
type PageMotion = Rc<dyn Fn(f32) -> Tween>;

/// easyui.site's scrollbar for the box behind `scroll`: a track of `--bg` [`WIDTH`] px thick, with a fully rounded
/// thumb of `--border` (`--border-hover` under the pointer, and while dragged). The thumb is as long as the track's
/// share that the box shows ([`thumb`]), and can be dragged; a press on the track pages toward the press, by 87.5% of
/// the box as Page Up and Page Down do, and held there pages on until the thumb comes under the pointer (not while the
/// pointer is off the bar). A press with Shift or the middle button brings the thumb's middle under the pointer, and
/// drags it from there. As in Chrome, a press on the bar leaves the focus where it was (a text field
/// that blurs on a press outside it gets it back).
///
/// It lays itself over the last [`WIDTH`] px of its parent (along the right edge, or the bottom edge when not
/// `vertical`), as long as the parent: put it in a `relative` parent of the scrolling box's size while
/// [`Scrollbar::shown`]. The content behind `scroll` is the track's length plus the scroll's `max_offset`.
#[derive(IntoElement)]
pub struct Scrollbar {
    id: ElementId,
    scroll: ScrollHandle,
    vertical: bool,
    start_corner: Pixels,
    end_corner: Pixels,
    colors: Option<(Hsla, Hsla, Hsla)>,
    min_thumb: f32,
    page_motion: Option<PageMotion>,
}

impl Scrollbar {
    /// The bar of the box behind `scroll`, along its right edge (`vertical`) or its bottom edge; `id` keys its
    /// drag.
    pub fn new(id: ElementId, scroll: &ScrollHandle, vertical: bool) -> Self {
        Self {
            id,
            scroll: scroll.clone(),
            vertical,
            start_corner: px(0.),
            end_corner: px(0.),
            colors: None,
            min_thumb: WIDTH,
            page_motion: None,
        }
    }

    /// The radius of the box's corner at the start of the track (its top right, or its bottom left when not
    /// `vertical`), which the box's `overflow: hidden` and `border-radius` cut the track and the thumb by. GPUI's
    /// `overflow_hidden` cuts only to the box's rectangle, so the bar cuts itself.
    pub fn corner(mut self, radius: Pixels) -> Self {
        self.start_corner = radius;
        self
    }

    /// The radius of the box's corner at the end of the track (its bottom right), as [`Scrollbar::corner`].
    pub fn end_corner(mut self, radius: Pixels) -> Self {
        self.end_corner = radius;
        self
    }

    /// The colors of the track, of the thumb, and of the thumb under the pointer or while dragged, in place of
    /// `--bg`, `--border` and `--border-hover`.
    pub fn colors(mut self, track: Hsla, thumb: Hsla, thumb_hover: Hsla) -> Self {
        self.colors = Some((track, thumb, thumb_hover));
        self
    }

    /// The shortest the thumb gets, [`WIDTH`] by default.
    pub fn min_thumb(mut self, length: f32) -> Self {
        self.min_thumb = length;
        self
    }

    /// Moves the content over a page pressed on the track, with the time and the curve `motion` gives for that
    /// distance in px. Without it, or with no time, the content is there at once.
    pub fn page_motion(mut self, motion: impl Fn(f32) -> Tween + 'static) -> Self {
        self.page_motion = Some(Rc::new(motion));
        self
    }

    /// Whether the box behind `scroll` overflows (as its last layout found), so that Chrome gives it a scrollbar.
    pub fn shown(scroll: &ScrollHandle, vertical: bool) -> bool {
        let max = scroll.max_offset();
        (if vertical { max.y } else { max.x }) > px(0.5)
    }
}

/// An empty element to put after a scrolling box, which draws the view again when the box starts or stops
/// overflowing (`drawn` tells whether its [`Scrollbar`] is drawn this frame), so that the view adds the scrollbar or
/// takes it away. The box knows whether it overflows only after its layout; `id` keys the state that draws the view
/// again.
pub fn watch_overflow(
    id: ElementId,
    scroll: &ScrollHandle,
    vertical: bool,
    drawn: bool,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let redraw = window.use_keyed_state(ElementId::NamedChild(Arc::new(id), "overflow".into()), cx, |_, _| ());
    let scroll = scroll.clone();
    layout::write_bounds(&redraw, move |_, _| Scrollbar::shown(&scroll, vertical) != drawn)
}

/// Where a scrollbar's thumb lies along a track `track` long, for content `max` longer than the track, scrolled `at`
/// along it: its start and its length. Chrome makes the thumb the track's share that the box shows (the track's
/// length squared over the content's), and no shorter than `shortest`, which is how thick the bar is
/// in Chrome.
pub(crate) fn thumb(shortest: f32, track: f32, max: f32, at: f32) -> (f32, f32) {
    if track <= 0. || max <= 0. {
        return (0., track.max(0.));
    }
    let length = (track * track / (track + max)).clamp(shortest.min(track), track);
    let start = (track - length) * (at / max).clamp(0., 1.);
    (start, length)
}

/// Where the content is scrolled to when the thumb, pressed at `from` with the content scrolled `scrolled`, is
/// dragged to `pointer` (all along the track): the thumb follows the pointer, its free room standing for `max`.
pub(crate) fn dragged(from: f32, scrolled: f32, pointer: f32, track: f32, length: f32, max: f32) -> f32 {
    let room = (track - length).max(1.);
    (scrolled + (pointer - from) * max / room).clamp(0., max)
}

/// Where a press on the track scrolls the content to: a page of 87.5% of the track from `at`, `forward` toward the end
/// or back.
pub(crate) fn paged(at: f32, forward: bool, track: f32, max: f32) -> f32 {
    let page = track * 0.875;
    let next = if forward { at + page } else { at - page };
    next.clamp(0., max)
}

#[derive(Default)]
struct Drag {
    /// The pointer and the scroll along the track when the thumb was pressed.
    from: Option<(f32, f32)>,
    /// The press on the track that is held.
    paging: Option<Paging>,
    /// The page the content is moving over.
    glide: Option<Glide>,
}

#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    to: f32,
    start: Instant,
    motion: Tween,
    /// Where it was last put, to tell when something else scrolled the content, which stops it.
    put: f32,
}

impl Glide {
    /// Where it is at `now`, and whether it is over.
    fn at(&self, now: Instant) -> (f32, bool) {
        let t = now.saturating_duration_since(self.start).as_secs_f32() / self.motion.duration;
        if t >= 1. {
            (self.to, true)
        } else {
            (self.from + (self.to - self.from) * self.motion.easing.apply(t), false)
        }
    }
}

/// The box a scrollbar scrolls, and how.
#[derive(Clone)]
struct Scrolled {
    scroll: ScrollHandle,
    vertical: bool,
    shortest: f32,
    page_motion: Option<PageMotion>,
}

impl Scrolled {
    /// How far the box is scrolled.
    fn at(&self) -> f32 {
        let offset = self.scroll.offset();
        -f32::from(if self.vertical { offset.y } else { offset.x })
    }

    /// Scrolls a page along a track `track` long from where the content is, or is on its way to.
    fn page(&self, drag: &mut Drag, forward: bool, track: f32, max: f32, now: Instant) {
        let at = self.at();
        let to = paged(drag.glide.map_or(at, |glide| glide.to), forward, track, max);
        match self.page_motion.as_ref().map(|motion| motion((to - at).abs())) {
            Some(motion) if motion.duration > 0. => {
                drag.glide = Some(Glide {
                    from: at,
                    to,
                    start: now,
                    motion,
                    put: at,
                });
            }
            _ => {
                drag.glide = None;
                set_along(&self.scroll, self.vertical, to);
            }
        }
    }
}

struct Paging {
    /// The pointer along the track, from its start.
    pointer: f32,
    /// Toward the end of the track, or back.
    forward: bool,
    /// The track's length as last drawn.
    track: f32,
    /// Waits for the next page; none while the pointer is off the bar.
    next: Option<Task<()>>,
}

/// Pages again `after` from now, and then every [`REPEAT`], until the thumb comes under the pointer.
fn page_on(drag: &Entity<Drag>, scrolled: &Scrolled, after: Duration, window: &Window, cx: &App) -> Task<()> {
    let drag = drag.downgrade();
    let scrolled = scrolled.clone();
    window.spawn(cx, async move |cx| {
        let mut wait = after;
        loop {
            cx.background_executor().timer(wait).await;
            wait = REPEAT;
            let paged_on = cx.update(|window, cx| {
                drag.update(cx, |drag, cx| {
                    let Some(paging) = &drag.paging else { return false };
                    let (pointer, forward, track) = (paging.pointer, paging.forward, paging.track);
                    let max = scrolled.scroll.max_offset();
                    let max = f32::from(if scrolled.vertical { max.y } else { max.x });
                    // Where the thumb will be once the content is there.
                    let at = drag.glide.map_or_else(|| scrolled.at(), |glide| glide.to);
                    let (start, length) = thumb(scrolled.shortest, track, max, at);
                    if max <= 0. || (start..start + length).contains(&pointer) {
                        drag.paging = None;
                        return false;
                    }
                    scrolled.page(drag, forward, track, max, cx.background_executor().now());
                    window.refresh();
                    true
                })
                .unwrap_or(false)
            });
            if !matches!(paged_on, Ok(true)) {
                break;
            }
        }
    })
}

fn set_along(scroll: &ScrollHandle, vertical: bool, at: f32) {
    let offset = scroll.offset();
    scroll.set_offset(if vertical {
        point(offset.x, px(-at))
    } else {
        point(px(-at), offset.y)
    });
}

impl RenderOnce for Scrollbar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (track_color, thumb_color, thumb_hover) =
            self.colors.unwrap_or((theme.bg, theme.border, theme.border_hover));
        let min_thumb = self.min_thumb;
        let drag = window.use_keyed_state(
            ElementId::NamedChild(Arc::new(self.id.clone()), "drag".into()),
            cx,
            |_, _| Drag::default(),
        );
        let Self {
            scroll,
            vertical,
            start_corner,
            end_corner,
            page_motion,
            ..
        } = self;
        let scrolled = Scrolled {
            scroll: scroll.clone(),
            vertical,
            shortest: min_thumb,
            page_motion,
        };
        // Moved on here, before the box lays itself out in the same frame.
        if let Some(glide) = drag.read(cx).glide {
            let other = (scrolled.at() - glide.put).abs() > 0.5;
            let (at, over) = glide.at(cx.background_executor().now());
            if !other {
                set_along(&scroll, vertical, at);
            }
            drag.update(cx, |drag, _| {
                drag.glide = (!other && !over).then_some(Glide { put: at, ..glide });
            });
            if !other && !over {
                window.request_animation_frame();
            }
        }
        let bar = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox, window, cx| {
                let along = move |p: Point<Pixels>| f32::from(if vertical { p.y } else { p.x });
                let max = f32::from(if vertical {
                    scroll.max_offset().y
                } else {
                    scroll.max_offset().x
                });
                if max <= 0. {
                    return;
                }
                let origin = along(bounds.origin);
                let track = f32::from(if vertical {
                    bounds.size.height
                } else {
                    bounds.size.width
                });
                let at = -along(scroll.offset());
                let (start, length) = thumb(min_thumb, track, max, at);
                let thumb = if vertical {
                    Bounds::new(
                        point(bounds.origin.x, bounds.origin.y + px(start)),
                        gpui::size(bounds.size.width, px(length)),
                    )
                } else {
                    Bounds::new(
                        point(bounds.origin.x + px(start), bounds.origin.y),
                        gpui::size(px(length), bounds.size.height),
                    )
                };
                let dragging = drag.read(cx).from.is_some();
                if drag
                    .read(cx)
                    .paging
                    .as_ref()
                    .is_some_and(|paging| paging.track != track)
                {
                    drag.update(cx, |drag, _| {
                        if let Some(paging) = drag.paging.as_mut() {
                            paging.track = track;
                        }
                    });
                }
                let hovered = dragging || (hitbox.is_hovered(window) && thumb.contains(&window.mouse_position()));
                let corners = (f32::from(start_corner), f32::from(end_corner));
                let focused = window.focused(cx);
                fill(window, &clipped_bar(bounds, bounds, 0., corners, vertical), track_color);
                fill(
                    window,
                    &clipped_bar(thumb, bounds, WIDTH / 2., corners, vertical),
                    if hovered { thumb_hover } else { thumb_color },
                );

                // The thumb's color follows the pointer.
                let over = hitbox.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, _| {
                    if phase.bubble()
                        && !dragging
                        && hovered != (over.is_hovered(window) && thumb.contains(&event.position))
                    {
                        window.refresh();
                    }
                });
                let press = hitbox.clone();
                let handle = scroll.clone();
                let state = drag.clone();
                let pressed = scrolled.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    let button = matches!(event.button, MouseButton::Left | MouseButton::Middle);
                    if !phase.bubble() || !button || !press.is_hovered(window) {
                        return;
                    }
                    if let Some(focused) = focused.as_ref().filter(|focused| !focused.is_focused(window)) {
                        window.focus(focused, cx);
                    }
                    let pointer = along(event.position);
                    if thumb.contains(&event.position) {
                        state.update(cx, |drag, _| {
                            drag.from = Some((pointer, at));
                            drag.glide = None;
                        });
                    } else if event.button == MouseButton::Middle || event.modifiers.shift {
                        // The thumb's middle comes under the pointer, and it is held there.
                        let start = (pointer - origin - length / 2.).clamp(0., (track - length).max(0.));
                        let to = dragged(0., 0., start, track, length, max);
                        set_along(&handle, vertical, to);
                        state.update(cx, |drag, _| {
                            drag.from = Some((origin + start + length / 2., to));
                            drag.glide = None;
                        });
                    } else {
                        let pointer = pointer - origin;
                        let forward = pointer >= start;
                        let next = page_on(&state, &pressed, FIRST_REPEAT, window, cx);
                        state.update(cx, |drag, cx| {
                            pressed.page(drag, forward, track, max, cx.background_executor().now());
                            drag.paging = Some(Paging {
                                pointer,
                                forward,
                                track,
                                next: Some(next),
                            })
                        });
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                    window.refresh();
                });
                // Listened for whether or not anything is held yet: a press and its release can both come before the
                // next frame.
                let state = drag.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    let held = state.read(cx).from.is_some() || state.read(cx).paging.is_some();
                    if phase.capture() && held && matches!(event.button, MouseButton::Left | MouseButton::Middle) {
                        // A page on its way goes on to its end.
                        state.update(cx, |drag, _| (drag.from, drag.paging) = (None, None));
                        window.refresh();
                    }
                });
                if let Some((from, scrolled)) = drag.read(cx).from {
                    let handle = scroll.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, _| {
                        if phase.capture() {
                            let next = dragged(from, scrolled, along(event.position), track, length, max);
                            set_along(&handle, vertical, next);
                            window.refresh();
                        }
                    });
                }
                if drag.read(cx).paging.is_some() {
                    let over = hitbox.clone();
                    let waiting_on = scrolled.clone();
                    let state = drag.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if !phase.capture() {
                            return;
                        }
                        let on_bar = over.is_hovered(window);
                        let Some(waiting) = state.read(cx).paging.as_ref().map(|paging| paging.next.is_some()) else {
                            return;
                        };
                        // Back on the bar, it pages on; off it, it waits.
                        let next = (on_bar && !waiting).then(|| page_on(&state, &waiting_on, REPEAT, window, cx));
                        state.update(cx, |drag, _| {
                            if let Some(paging) = drag.paging.as_mut() {
                                paging.pointer = along(event.position) - origin;
                                if !on_bar {
                                    paging.next = None;
                                } else if let Some(next) = next {
                                    paging.next = Some(next);
                                }
                            }
                        });
                    });
                }
            },
        )
        .size_full();
        let edge = div().absolute().right_0().bottom_0().child(bar);
        if vertical {
            edge.top_0().w(px(WIDTH))
        } else {
            edge.left_0().h(px(WIDTH))
        }
    }
}

/// Fills the polygon `points` (window pixels) with `color`.
fn fill(window: &mut Window, points: &[(f32, f32)], color: Hsla) {
    if color.a <= 0. || points.len() < 3 {
        return;
    }
    let mut builder = PathBuilder::fill().with_style(PathStyle::Fill(FillOptions {
        fill_rule: FillRule::NonZero,
    }));
    let points: Vec<_> = points.iter().map(|&(x, y)| point(px(x), px(y))).collect();
    builder.add_polygon(&points, true);
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

/// The outline of `bar` (rounded by `round` at its ends) inside `track`, whose corners on the outer edge are rounded
/// by `corners` (at the track's start and at its end), as the scrolling box's `overflow: hidden` rounds it: a polygon
/// in window pixels.
fn clipped_bar(
    bar: Bounds<Pixels>,
    track: Bounds<Pixels>,
    round: f32,
    corners: (f32, f32),
    vertical: bool,
) -> Vec<(f32, f32)> {
    // Work along the bar (`a`) and across it (`b`, toward the box's outer edge).
    let (a0, a1, b0, b1) = if vertical {
        (
            f32::from(bar.top()),
            f32::from(bar.bottom()),
            f32::from(bar.left()),
            f32::from(bar.right()),
        )
    } else {
        (
            f32::from(bar.left()),
            f32::from(bar.right()),
            f32::from(bar.top()),
            f32::from(bar.bottom()),
        )
    };
    let (track_start, track_end, outer) = if vertical {
        (
            f32::from(track.top()),
            f32::from(track.bottom()),
            f32::from(track.right()),
        )
    } else {
        (
            f32::from(track.left()),
            f32::from(track.right()),
            f32::from(track.bottom()),
        )
    };
    let (start_corner, end_corner) = corners;
    let middle = (b0 + b1) / 2.;
    let half = (b1 - b0) / 2.;
    // How far toward the outer edge a corner of `radius` lets the bar reach, `d` before the corner's end.
    let reach = |radius: f32, d: f32| outer - radius + (radius * radius - d * d).max(0.).sqrt();
    // How far across the bar reaches at `a`: its rounded ends, and the box's rounded corners.
    let span = |a: f32| -> (f32, f32) {
        let end = round.min((a1 - a0) / 2.);
        let from_end = (a - a0).min(a1 - a);
        let (mut low, mut high) = if end > 0. && from_end < end {
            let d = end - from_end;
            let w = (end * end - d * d).max(0.).sqrt() * half / end;
            (middle - w, middle + w)
        } else {
            (b0, b1)
        };
        if start_corner > 0. && a < track_start + start_corner {
            high = high.min(reach(start_corner, track_start + start_corner - a));
        }
        if end_corner > 0. && a > track_end - end_corner {
            high = high.min(reach(end_corner, a - (track_end - end_corner)));
        }
        low = low.min(high);
        (low, high)
    };
    let steps = ((a1 - a0) / 0.25).ceil().max(1.) as usize;
    let samples: Vec<(f32, (f32, f32))> = (0..=steps)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / steps as f32;
            (a, span(a))
        })
        .collect();
    let mut points: Vec<(f32, f32)> = samples.iter().map(|&(a, (low, _))| (a, low)).collect();
    points.extend(samples.iter().rev().map(|&(a, (_, high))| (a, high)));
    if vertical {
        points.into_iter().map(|(a, b)| (b, a)).collect()
    } else {
        points
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::Easing;

    #[test]
    fn thumb_is_the_share_of_the_box_shown() {
        // Data Table's demo on easyui.site: a 520px box over 12 rows of 62.9px under a 45px header; Chrome drew a
        // thumb 338px long.
        let content = 45. + 12. * 62.9;
        let (start, length) = thumb(WIDTH, 520., content - 520., 0.);
        assert_eq!(start, 0.);
        assert!((length - 338.).abs() < 1.);
        // Scrolled to the end, the thumb reaches the end of the track.
        let (start, length) = thumb(WIDTH, 520., content - 520., content - 520.);
        assert!((start + length - 520.).abs() < 0.01);
        // Nothing to scroll: the thumb fills the track.
        assert_eq!(thumb(WIDTH, 520., 0., 0.), (0., 520.));
        // Never shorter than the bar is thick.
        assert_eq!(thumb(WIDTH, 100., 100_000., 0.).1, WIDTH);
    }

    // Dragging the thumb over its whole free room scrolls the whole content; a press pages toward itself.
    #[test]
    fn a_drag_and_a_press_on_the_track_scroll_as_in_chrome() {
        let (track, max) = (200., 600.);
        let (_, length) = thumb(WIDTH, track, max, 0.);
        assert_eq!(dragged(10., 0., 10. + (track - length), track, length, max), max);
        assert_eq!(dragged(10., 300., 10., track, length, max), 300.);
        assert_eq!(dragged(10., 300., -500., track, length, max), 0.);
        assert_eq!(paged(100., true, track, max), 275.);
        assert_eq!(paged(100., false, track, max), 0.);
    }

    // The corner at the track's end cuts the bar's outer side there, as the box's rounded corner does.
    #[test]
    fn a_rounded_corner_cuts_the_bar() {
        let track = Bounds::new(point(px(94.), px(0.)), gpui::size(px(6.), px(100.)));
        let points = clipped_bar(track, track, 0., (0., 10.), true);
        let reach_at = |y: f32| {
            points
                .iter()
                .filter(|&&(_, py)| (py - y).abs() < 0.13)
                .map(|&(x, _)| x)
                .fold(f32::MIN, f32::max)
        };
        assert!((reach_at(50.) - 100.).abs() < 1e-3);
        // 1px above the bottom, a corner of 10 reaches 10 - √(10² - 9²) ≈ 5.64 short of the edge.
        assert!((reach_at(99.) - (90. + (100f32 - 81.).sqrt())).abs() < 0.2);
    }

    #[test]
    fn a_callers_shortest_thumb_holds() {
        assert_eq!(thumb(17., 100., 10_000., 0.), (0., 17.));
        // A track shorter than it is all thumb.
        assert_eq!(thumb(17., 12., 100., 0.), (0., 12.));
    }

    /// A box 100px high over 1000px of content, with its scrollbar along x 94 to 100: the thumb is 10px long, and
    /// stands a tenth as far down as the content is scrolled.
    fn scrolling_box(cx: &mut gpui::TestAppContext) -> (ScrollHandle, gpui::VisualTestContext) {
        scrolling_box_with(cx, |bar| bar)
    }

    /// [`scrolling_box`], with `edit` made to its scrollbar.
    fn scrolling_box_with(
        cx: &mut gpui::TestAppContext,
        edit: fn(Scrollbar) -> Scrollbar,
    ) -> (ScrollHandle, gpui::VisualTestContext) {
        let scroll = ScrollHandle::new();
        let (_, mut cx) = cx.add_window_view({
            let scroll = scroll.clone();
            move |_, _| crate::focus::Holder {
                draw: std::rc::Rc::new(move || {
                    div()
                        .relative()
                        .size(px(100.))
                        .child(
                            div()
                                .id("box")
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&scroll)
                                .child(div().h(px(1000.))),
                        )
                        .child(edit(Scrollbar::new("bar".into(), &scroll, true)))
                        .into_any_element()
                }),
                keys: Default::default(),
            }
        });
        redraw(&mut cx);
        (scroll, cx)
    }

    fn redraw(cx: &mut gpui::VisualTestContext) {
        for _ in 0..2 {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked_with_frame();
        }
    }

    fn wait(cx: &mut gpui::VisualTestContext, millis: u64) {
        cx.background_executor().advance_clock(Duration::from_millis(millis));
        redraw(cx);
    }

    fn scrolled(scroll: &ScrollHandle) -> f32 {
        -f32::from(scroll.offset().y)
    }

    #[gpui::test]
    fn a_held_track_pages_on_until_the_thumb_is_under_the_pointer(cx: &mut gpui::TestAppContext) {
        use gpui::Modifiers;

        let (scroll, mut cx) = scrolling_box(cx);
        let cx = &mut cx;
        let at = point(px(97.), px(50.));
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        redraw(cx);
        assert_eq!(scrolled(&scroll), 87.5);
        wait(cx, 249);
        assert_eq!(scrolled(&scroll), 87.5);
        wait(cx, 1);
        assert_eq!(scrolled(&scroll), 175.);
        wait(cx, 50);
        assert_eq!(scrolled(&scroll), 262.5);
        // Off the bar it waits, and back on it goes on.
        cx.simulate_mouse_move(point(px(20.), px(50.)), MouseButton::Left, Modifiers::default());
        wait(cx, 500);
        assert_eq!(scrolled(&scroll), 262.5);
        cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::default());
        wait(cx, 50);
        assert_eq!(scrolled(&scroll), 350.);
        // The thumb reaches from 43.75 to 53.75 after two more pages.
        for _ in 0..10 {
            wait(cx, 50);
        }
        assert_eq!(scrolled(&scroll), 437.5);
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    }

    #[gpui::test]
    fn a_released_track_stops_paging(cx: &mut gpui::TestAppContext) {
        use gpui::Modifiers;

        let (scroll, mut cx) = scrolling_box(cx);
        let cx = &mut cx;
        let at = point(px(97.), px(90.));
        // Released before the next frame.
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        redraw(cx);
        wait(cx, 1000);
        assert_eq!(scrolled(&scroll), 87.5);
    }

    #[gpui::test]
    fn shift_or_the_middle_button_brings_the_thumb_to_the_pointer(cx: &mut gpui::TestAppContext) {
        use gpui::Modifiers;

        let (scroll, mut cx) = scrolling_box(cx);
        let cx = &mut cx;
        for (button, modifiers) in [
            (MouseButton::Left, Modifiers::shift()),
            (MouseButton::Middle, Modifiers::default()),
        ] {
            scroll.set_offset(point(px(0.), px(0.)));
            redraw(cx);
            cx.simulate_mouse_down(point(px(97.), px(50.)), button, modifiers);
            redraw(cx);
            assert_eq!(scrolled(&scroll), 450.);
            wait(cx, 1000);
            assert_eq!(scrolled(&scroll), 450.);
            // Held, the thumb goes with the pointer, as far as the track does.
            cx.simulate_mouse_move(point(px(97.), px(99.)), button, modifiers);
            redraw(cx);
            assert_eq!(scrolled(&scroll), 900.);
            cx.simulate_mouse_move(point(px(97.), px(20.)), button, modifiers);
            redraw(cx);
            assert_eq!(scrolled(&scroll), 150.);
            cx.simulate_mouse_up(point(px(97.), px(20.)), button, modifiers);
            redraw(cx);
            cx.simulate_mouse_move(point(px(97.), px(60.)), None, Modifiers::default());
            assert_eq!(scrolled(&scroll), 150.);
        }
    }

    #[gpui::test]
    fn a_page_moves_over_its_time_when_asked(cx: &mut gpui::TestAppContext) {
        use gpui::Modifiers;

        let (scroll, mut cx) = scrolling_box_with(cx, |bar| bar.page_motion(|_| Tween::new(0.1, Easing::Linear)));
        let cx = &mut cx;
        let at = point(px(97.), px(90.));
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        redraw(cx);
        assert_eq!(scrolled(&scroll), 0.);
        wait(cx, 50);
        assert_eq!(scrolled(&scroll), 43.75);
        wait(cx, 100);
        assert_eq!(scrolled(&scroll), 87.5);
        // Something else scrolling the box stops it.
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        redraw(cx);
        scroll.set_offset(point(px(0.), px(-500.)));
        wait(cx, 200);
        assert_eq!(scrolled(&scroll), 500.);
    }
}
