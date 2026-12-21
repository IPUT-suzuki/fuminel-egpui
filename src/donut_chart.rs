//! EasyUI's Donut Chart (<https://easyui.site/components/donut-chart>).
//!
//! # EasyUI との違い
//!
//! - The legend row height can be set in pixels instead of the default 2.5rem.
//! - The SVG arcs are drawn on GPUI's `canvas` as filled outlines of the same round-ended strokes.
//! - The centre value's `tracking-[-0.03em]`: GPUI has no letter spacing, so it is drawn by `text::TrackedText`, which paints each glyph after the spacing of the characters before it.
//! - `role="img"`, `ariaLabel` and the legend's `aria-pressed` are left out: EGPUI fills no accessibility tree.
//!   `className` is left out too.
//! - The chart is drawn from its second frame, once its width is known: React measures it before the first paint.
//! - `prefers-reduced-motion` is not read: turn the motion off with [`DonutChart::animated`].

use std::{f32::consts::PI, rc::Rc};
use web_time::Instant;

use gpui::{
    App, CursorStyle, ElementId, FocusHandle, FontWeight, Hsla, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, Window, canvas, div, prelude::*, px, relative,
};

use crate::chart::{self, Dot, EASE_OUT, P, chart_color, key, key_at, muted, polar, round_arc, strong};
use crate::focus;
use crate::layout::Measured;
use crate::motion::Spring;
use crate::motion::{self, Transition, Tween};
use crate::tailwind::TailwindText;
use crate::tailwind::{NEUTRAL_50, NEUTRAL_900};
use crate::text;
use crate::theme::ActiveTheme;
use crate::truncate::TruncatedText;

/// A slice of a [`DonutChart`].
#[derive(Clone, Debug)]
pub struct DonutDatum {
    label: SharedString,
    value: f64,
    color: Option<Hsla>,
}

impl DonutDatum {
    /// A slice named `label` of `value`.
    pub fn new(label: impl Into<SharedString>, value: f64) -> Self {
        Self {
            label: label.into(),
            value,
            color: None,
        }
    }

    /// Its color (the chart's palette by default).
    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }
}

/// The shape of a [`DonutChart`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum DonutChartVariant {
    /// A full ring.
    #[default]
    Donut,
    /// A half ring, as a gauge.
    Semi,
}

type Format = Rc<dyn Fn(f64) -> String>;

/// A ring (or half ring) of slices with the total in the middle. Hovering a slice or its legend row shows its value
/// in the middle; clicking a legend row leaves the slice out.
///
/// ```no_run
/// use egpui::{DonutChart, DonutDatum};
/// # fn view() -> impl gpui::IntoElement {
/// DonutChart::new("spend")
///     .data(vec![DonutDatum::new("Compute", 5240.), DonutDatum::new("Storage", 3180.)])
///     .center_label("Total spend")
/// # }
/// ```
#[derive(IntoElement)]
pub struct DonutChart {
    id: ElementId,
    data: Vec<DonutDatum>,
    variant: DonutChartVariant,
    size: f32,
    thickness: f32,
    center_label: SharedString,
    format_value: Format,
    show_legend: bool,
    legend_row_height: Option<f32>,
    animated: bool,
}

impl DonutChart {
    /// A ring at most 240px across, 16px thick, with no data yet.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            data: Vec::new(),
            variant: DonutChartVariant::default(),
            size: 240.,
            thickness: 16.,
            center_label: "Total".into(),
            format_value: Rc::new(chart::full_format),
            show_legend: true,
            legend_row_height: None,
            animated: true,
        }
    }

    /// The slices, in order clockwise from the top (from the left for a gauge).
    pub fn data(mut self, data: Vec<DonutDatum>) -> Self {
        self.data = data;
        self
    }

    /// A full ring or a gauge.
    pub fn variant(mut self, variant: DonutChartVariant) -> Self {
        self.variant = variant;
        self
    }

    /// The largest diameter (it shrinks to fit its container).
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// The width of the ring.
    pub fn thickness(mut self, thickness: f32) -> Self {
        self.thickness = thickness;
        self
    }

    /// The text above the total in the middle (`Total` by default).
    pub fn center_label(mut self, label: impl Into<SharedString>) -> Self {
        self.center_label = label.into();
        self
    }

    /// How the values are written (`1,234.5` by default).
    pub fn format_value(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format_value = Rc::new(format);
        self
    }

    /// Whether to show the legend (by default it is shown).
    pub fn show_legend(mut self, show: bool) -> Self {
        self.show_legend = show;
        self
    }

    /// The height of each legend button in pixels (by default `h-10`, 2.5rem).
    pub fn legend_row_height(mut self, height: f32) -> Self {
        self.legend_row_height = Some(height);
        self
    }

    /// Whether the slices sweep in when first shown (by default they do).
    pub fn animated(mut self, animated: bool) -> Self {
        self.animated = animated;
        self
    }
}

/// What the middle shows: the total, or a slice.
type ReadoutKey = Option<usize>;

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Still,
    Leaving,
    Entering,
}

/// `AnimatePresence mode="wait"` around the middle readout: the old one leaves, then the new one comes in.
struct Readout {
    shown: ReadoutKey,
    phase: Phase,
    started: Instant,
    /// Counts the times the total has come in: it counts up from 0 each time, as React mounts it again.
    total_mounts: usize,
}

const READOUT_SECONDS: f32 = 0.16;

impl Readout {
    /// The readout to draw for `want` at `now`: which one, its opacity, its offset down, and whether it is moving.
    fn frame(&mut self, want: ReadoutKey, now: Instant) -> (ReadoutKey, f32, f32, bool) {
        let shift = |progress: f32| {
            now.checked_sub(std::time::Duration::from_secs_f32(
                progress.clamp(0., 1.) * READOUT_SECONDS,
            ))
            .unwrap_or(now)
        };
        loop {
            let p = now.saturating_duration_since(self.started).as_secs_f32() / READOUT_SECONDS;
            match self.phase {
                Phase::Still if want == self.shown => return (self.shown, 1., 0., false),
                Phase::Still => {
                    self.phase = Phase::Leaving;
                    self.started = now;
                }
                Phase::Leaving if want == self.shown => {
                    self.phase = Phase::Entering;
                    self.started = shift(1. - p);
                }
                Phase::Leaving if p >= 1. => {
                    self.shown = want;
                    if want.is_none() {
                        self.total_mounts += 1;
                    }
                    self.phase = Phase::Entering;
                    self.started = now;
                }
                Phase::Leaving => {
                    let e = EASE_OUT.apply(p);
                    return (self.shown, 1. - e, -4. * e, true);
                }
                Phase::Entering if want != self.shown => {
                    self.phase = Phase::Leaving;
                    self.started = shift(1. - p);
                }
                Phase::Entering if p >= 1. => self.phase = Phase::Still,
                Phase::Entering => {
                    let e = EASE_OUT.apply(p);
                    return (self.shown, e, 4. * (1. - e), true);
                }
            }
        }
    }
}

struct DonutState {
    hidden: Vec<usize>,
    active: Option<usize>,
    /// The slice under the pointer, to clear `active` when the pointer leaves it.
    over: Option<usize>,
    /// Each slice's first angles: it sweeps in on its entrance tween until they change.
    intro: Vec<Option<(f32, f32)>>,
    readout: Readout,
    /// The legend row that had the focus at the last frame.
    focused_row: Option<usize>,
}

struct Segment {
    label: SharedString,
    value: f64,
    color: Hsla,
    off: bool,
    f: f64,
    a0: f32,
    a1: f32,
}

/// A slice as drawn: its animated angles and width, and its opacity.
#[derive(Clone, Copy)]
struct PaintedArc {
    s: f32,
    e: f32,
    width: f32,
    color: Hsla,
    opacity: f32,
}

/// The slice whose 30px-wide hit stroke (round-ended, as the SVG's) is under `p`: the last drawn wins.
fn hit(arcs: &[PaintedArc], c: P, r: f32, p: P, semi: bool) -> Option<usize> {
    let distance = chart::dist(c, p);
    let mut angle = (p.0 - c.0).atan2(-(p.1 - c.1));
    if !semi && angle < 0. {
        angle += 2. * PI;
    }
    arcs.iter().rposition(|arc| {
        let e = arc.e.max(arc.s + 0.0004);
        let on_ring = (distance - r).abs() <= 15. && angle >= arc.s && angle <= e;
        on_ring || chart::dist(polar(c, r, arc.s), p) <= 15. || chart::dist(polar(c, r, e), p) <= 15.
    })
}

impl RenderOnce for DonutChart {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let now = Instant::now();
        let state = window.use_keyed_state(key(&id, "state"), cx, |_, _| DonutState {
            hidden: Vec::new(),
            active: None,
            over: None,
            intro: Vec::new(),
            focused_row: None,
            readout: Readout {
                shown: None,
                phase: Phase::Still,
                started: now,
                total_mounts: 0,
            },
        });
        let size_state = Measured::new(window, cx, key(&id, "size"));
        if self.data.is_empty() {
            return chart::no_data();
        }
        let measured = size_state.is_measured(cx);
        let root_w = size_state.width(cx, 560.);
        let anim = self.animated;
        let (hidden, active) = {
            let s = state.read(cx);
            (s.hidden.clone(), s.active.filter(|a| *a < self.data.len()))
        };

        let semi = self.variant == DonutChartVariant::Semi;
        let side = self.show_legend && root_w >= 520.;
        let d = (if side { root_w * 0.42 } else { root_w })
            .min(self.size)
            .max(120.)
            .round();
        let thickness = self.thickness;
        let grow = thickness + 6.;
        let r = d / 2. - grow / 2. - 1.;
        let cy = if semi { r + grow / 2. + 1. } else { d / 2. };
        let h = if semi { (r + grow + 3.).round() } else { d };
        let centre = (d / 2., cy);

        let total: f64 = self
            .data
            .iter()
            .enumerate()
            .filter(|(i, _)| !hidden.contains(i))
            .map(|(_, x)| x.value.max(0.))
            .sum();
        let (start, sweep) = if semi { (-PI / 2., PI) } else { (0., PI * 2.) };
        let pad = 3.5 / r + thickness / 2. / r;
        let mut acc = 0.;
        let segs: Vec<Segment> = self
            .data
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let off = hidden.contains(&i);
                let f = if off || total == 0. {
                    0.
                } else {
                    item.value.max(0.) / total
                };
                let a0 = start + acc as f32 * sweep;
                acc += f;
                let a1 = start + acc as f32 * sweep;
                let room = a1 - a0 - 2. * pad;
                let mid = (a0 + a1) / 2.;
                Segment {
                    label: item.label.clone(),
                    value: item.value,
                    color: item.color.unwrap_or_else(|| chart_color(i)),
                    off,
                    f,
                    a0: if room > 0. { a0 + pad } else { mid },
                    a1: if room > 0. { a1 - pad } else { mid },
                }
            })
            .collect();

        let mut arcs = Vec::new();
        if measured {
            for (i, seg) in segs.iter().enumerate() {
                let arc_spring: Transition = Spring::from_duration(0.7, 0.).into();
                let k = key_at(&id, "arc", i);
                let in_intro = state.update(cx, |s, _| {
                    if s.intro.len() <= i {
                        s.intro.push(anim.then_some((seg.a0, seg.a1)));
                    }
                    if s.intro[i] != Some((seg.a0, seg.a1)) {
                        s.intro[i] = None;
                    }
                    s.intro[i].is_some()
                });
                let s = motion::animate(window, cx, key(&k, "s"), seg.a0, arc_spring);
                let e = if in_intro {
                    let tween = Transition::from(Tween::new(1., EASE_OUT)).delay(0.12 + i as f32 * 0.09);
                    motion::animate_from(window, cx, key(&k, "e"), seg.a0, seg.a1, tween)
                } else {
                    motion::animate_from(window, cx, key(&k, "e"), seg.a1, seg.a1, arc_spring)
                };
                let width_target = if seg.off {
                    0.
                } else if active == Some(i) {
                    thickness + 4.
                } else {
                    thickness
                };
                let width = motion::animate(
                    window,
                    cx,
                    key(&k, "w"),
                    width_target,
                    Spring::from_duration(0.35, 0.15),
                );
                let dim = active.is_some() && active != Some(i);
                let opacity = motion::animate(window, cx, key(&k, "dim"), if dim { 0.35 } else { 1. }, Tween::css(0.2));
                arcs.push(PaintedArc {
                    s,
                    e,
                    width,
                    color: seg.color,
                    opacity,
                });
            }
        }

        // The middle readout.
        let (shown, readout_opacity, readout_dy, moving) = state.update(cx, |s, _| s.readout.frame(active, now));
        if moving {
            window.request_animation_frame();
        }
        let total_mounts = state.read(cx).readout.total_mounts;
        let value_size = (d * 0.15).clamp(22., 38.);
        let value_color = if theme.is_dark() {
            chart::hex(NEUTRAL_50)
        } else {
            chart::hex(NEUTRAL_900)
        };
        let shown_seg = shown.and_then(|i| segs.get(i));
        let value_text = match shown_seg {
            Some(seg) => (self.format_value)(seg.value),
            None => {
                let k = key(&id, format!("total-{total_mounts}"));
                let from = if anim { 0. } else { total as f32 };
                let v = motion::animate_from(window, cx, k, from, total as f32, Tween::new(0.8, EASE_OUT));
                (self.format_value)(v as f64)
            }
        };
        let readout = div()
            .absolute()
            .left_0()
            .right_0()
            .flex()
            .flex_col()
            .items_center()
            .text_center()
            .map(|el| {
                if semi {
                    el.bottom_0().justify_end()
                } else {
                    el.top_0().bottom_0().justify_center()
                }
            })
            .child(
                div()
                    .relative()
                    .top(px(readout_dy))
                    .max_w(relative(0.7))
                    .opacity(readout_opacity)
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(
                        div()
                            .max_w_full()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(muted())
                            .child(TruncatedText::new(
                                shown_seg.map_or(self.center_label.clone(), |seg| seg.label.clone()),
                            )),
                    )
                    .child(
                        div()
                            .tw_tabular_nums()
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_height(relative(1.25))
                            .text_size(px(value_size))
                            .text_color(value_color)
                            // `tracking-[-0.03em]`
                            .child(text::tracked(&value_text, value_size, -0.03)),
                    )
                    .children(shown_seg.map(|seg| {
                        div()
                            .tw_tabular_nums()
                            .text_size(px(12.))
                            .text_color(muted())
                            .child(format!("{}%", chart::js_round(seg.f * 100.)))
                    })),
            );

        let track_color = if theme.is_dark() {
            chart::white(0.06)
        } else {
            chart::black(0.05)
        };
        let plot = {
            let state = state.clone();
            let arcs = Rc::new(arcs);
            canvas(
                move |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
                move |bounds, hitbox, window, _| {
                    if !measured {
                        return;
                    }
                    let origin = bounds.origin;
                    if semi {
                        round_arc(
                            window,
                            origin,
                            centre,
                            r,
                            start + pad,
                            start + sweep - pad,
                            thickness,
                            track_color,
                        );
                    } else {
                        chart::circle(
                            window,
                            origin,
                            centre,
                            r,
                            gpui::transparent_black(),
                            Some((thickness, track_color)),
                        );
                    }
                    for arc in arcs.iter() {
                        let e = arc.e.max(arc.s + 0.0004);
                        round_arc(
                            window,
                            origin,
                            centre,
                            r,
                            arc.s,
                            e,
                            arc.width,
                            arc.color.opacity(arc.opacity),
                        );
                    }
                    let mouse = window.mouse_position();
                    let local = (f32::from(mouse.x - origin.x), f32::from(mouse.y - origin.y));
                    if hitbox.is_hovered(window) && hit(&arcs, centre, r, local, semi).is_some() {
                        window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
                    }
                    let move_arcs = arcs.clone();
                    let move_state = state.clone();
                    chart::on_pointer_move(window, &hitbox, bounds, move |local, _, _, cx| {
                        let over = local.and_then(|p| hit(&move_arcs, centre, r, p, semi));
                        move_state.update(cx, |s, cx| {
                            if s.over == over {
                                return;
                            }
                            s.active = over;
                            s.over = over;
                            cx.notify();
                        });
                    });
                    let down_arcs = arcs.clone();
                    let down_state = state.clone();
                    chart::on_pointer_down(window, &hitbox, bounds, move |local, _, _, cx| {
                        let over = local.and_then(|p| hit(&down_arcs, centre, r, p, semi));
                        let Some(i) = over else { return };
                        down_state.update(cx, |s, cx| {
                            s.active = if s.active == Some(i) { None } else { Some(i) };
                            cx.notify();
                        });
                    });
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        };

        // The legend's rows are `<button>`s with `focus` of `chart-primitives`, which show their slice while they have
        // the focus (`onFocus={() => setActive(i)}`, `onBlur={() => setActive(null)}`).
        let row_focus: Vec<FocusHandle> = (0..if self.show_legend { segs.len() } else { 0 })
            .map(|i| {
                window
                    .use_keyed_state(key_at(&id, "legend-focus", i), cx, |_, cx| {
                        cx.focus_handle().tab_stop(true)
                    })
                    .read(cx)
                    .clone()
            })
            .collect();
        let focused_row = row_focus.iter().position(|focus| focus.is_focused(window));
        state.update(cx, |s, cx| {
            if s.focused_row != focused_row {
                if s.focused_row.is_some() {
                    s.active = None;
                }
                if focused_row.is_some() {
                    s.active = focused_row;
                }
                s.focused_row = focused_row;
                cx.notify();
            }
        });
        let legend = self.show_legend.then(|| {
            let count = segs.len();
            div()
                .w_full()
                .map(|el| {
                    if side {
                        el.max_w(px(280.)).flex_1()
                    } else {
                        el.max_w(px(384.))
                    }
                })
                .children(segs.iter().enumerate().map(|(i, seg)| {
                    let opacity = motion::animate(
                        window,
                        cx,
                        key_at(&id, "legend-o", i),
                        if seg.off { 0.45 } else { 1. },
                        Tween::tailwind(0.15),
                    );
                    let hover_state = state.clone();
                    let click_state = state.clone();
                    let mut label = div().min_w_0().flex_1().truncate().text_color(chart::body(&theme));
                    if seg.off {
                        label = label.line_through();
                    }
                    let focus_visible = focus::is_focus_visible(&row_focus[i], window, cx);
                    div()
                        .id(key_at(&id, "legend", i))
                        .relative()
                        .track_focus(&row_focus[i])
                        .flex()
                        .h_10()
                        .when_some(self.legend_row_height, |row, height| row.h(px(height)))
                        .w_full()
                        .items_center()
                        .gap_3()
                        .rounded(theme.rounded_xl())
                        .px_2p5()
                        .text_size(px(13.))
                        .cursor_pointer()
                        .opacity(opacity)
                        .hover(|s| s.bg(chart::hover_ground(&theme)))
                        .child(Dot::new(seg.color))
                        .child(label.child(TruncatedText::new(seg.label.clone())))
                        .child(
                            div()
                                .tw_tabular_nums()
                                .text_color(strong(&theme))
                                .child((self.format_value)(seg.value)),
                        )
                        .child(
                            div()
                                .tw_tabular_nums()
                                .w_9()
                                .text_right()
                                .text_size(px(12.))
                                .text_color(muted())
                                .child(if seg.off {
                                    "—".to_string()
                                } else {
                                    format!("{}%", chart::js_round(seg.f * 100.))
                                }),
                        )
                        .children(chart::focus_outlines(
                            focus_visible,
                            theme.rounded_xl(),
                            Some(chart::button_ring(&theme)),
                            1.,
                            &theme,
                        ))
                        .on_hover(move |hovered, _, cx| {
                            hover_state.update(cx, |s, cx| {
                                s.active = hovered.then_some(i);
                                cx.notify();
                            })
                        })
                        .on_click(move |_, _, cx| {
                            click_state.update(cx, |s, cx| {
                                if let Some(at) = s.hidden.iter().position(|h| *h == i) {
                                    s.hidden.remove(at);
                                } else if count - s.hidden.len() > 1 {
                                    s.hidden.push(i);
                                }
                                cx.notify();
                            })
                        })
                }))
        });

        let outside_state = state.clone();
        div()
            .relative()
            .w_full()
            .flex()
            .line_height(relative(1.5))
            .map(|el| {
                if side {
                    el.items_center().gap_8()
                } else {
                    el.flex_col().items_center().gap_5()
                }
            })
            .child(size_state.probe())
            .child(
                div()
                    .id(key(&id, "ring"))
                    .relative()
                    .flex_none()
                    .w(px(d))
                    .h(px(h))
                    .on_mouse_down_out(move |_, _, cx| {
                        outside_state.update(cx, |s, cx| {
                            if s.active.is_some() {
                                s.active = None;
                                cx.notify();
                            }
                        })
                    })
                    .child(plot)
                    .children(measured.then_some(readout)),
            )
            .children(legend)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legend_rows_keep_their_rem_height_unless_pixels_are_given() {
        let chart = DonutChart::new("t");
        assert_eq!(chart.legend_row_height, None);
        let chart = chart.legend_row_height(44.);
        assert_eq!(chart.legend_row_height, Some(44.));
        assert_eq!(chart.size, 240.);
    }

    #[test]
    fn slices_are_found_under_the_pointer() {
        let arc = |s: f32, e: f32| PaintedArc {
            s,
            e,
            width: 16.,
            color: chart::hex(0),
            opacity: 1.,
        };
        let arcs = [arc(0.1, 1.5), arc(1.7, 6.)];
        let c = (100., 100.);
        // Right of the centre is a quarter turn clockwise from the top.
        assert_eq!(hit(&arcs, c, 80., (180., 100.), false), Some(1));
        assert_eq!(hit(&arcs, c, 80., polar(c, 80., 0.8), false), Some(0));
        // Left of the centre is three quarters of a turn.
        assert_eq!(hit(&arcs, c, 80., (20., 100.), false), Some(1));
        assert_eq!(hit(&arcs, c, 80., (100., 100.), false), None);
    }

    #[test]
    fn the_readout_waits_for_the_old_one_to_leave() {
        let start = Instant::now();
        let mut readout = Readout {
            shown: None,
            phase: Phase::Still,
            started: start,
            total_mounts: 0,
        };
        assert_eq!(readout.frame(None, start).0, None);
        let (shown, opacity, _, moving) = readout.frame(Some(2), start);
        assert_eq!((shown, opacity, moving), (None, 1., true));
        let later = start + std::time::Duration::from_millis(200);
        let (shown, opacity, dy, _) = readout.frame(Some(2), later);
        assert_eq!(shown, Some(2));
        assert!(opacity < 0.01 && dy > 3.9);
    }
}
