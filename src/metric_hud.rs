//! EasyUI's Metric HUD (<https://easyui.site/components/metric-hud>).
//!
//! # EasyUI との違い
//!
//! - The sparkline is drawn on GPUI's `canvas`. EasyUI stretches a 400×120 SVG to the box with
//!   `preserveAspectRatio="none"`, so its strokes and dots stretch too: the line's outline is built in the 400×120
//!   space and stretched the same way, and the dots are ellipses.
//! - The value, its unit and the delta badge sit on one baseline (`items-baseline`). GPUI's text gives taffy no
//!   baseline, so they are aligned at the top with margins that put their baselines on one line.
//! - The time range switch draws no pill under the chosen range. EasyUI's pill has `-z-10` and is painted under the
//!   switch's background, which is opaque, so easyui.site shows only the chosen range's text color.
//! - `role="region"`, `aria-label`, `aria-pressed`, `title` and the HTML attributes passed through (`...props`) are
//!   left out: EGPUI fills no accessibility tree. `className` is left out too.

use std::{f32::consts::PI, time::Duration};

use gpui::{
    App, ClipboardItem, ElementId, FillOptions, FillRule, FontWeight, Hsla, IntoElement, ParentElement, PathBuilder,
    PathStyle, RenderOnce, SharedString, Styled, Window, canvas, div, linear_color_stop, linear_gradient, point,
    prelude::*, px, relative,
};

use crate::chart::{self, P, PillStyle, PillSwitch, key, key_at};
use crate::focus;
use crate::icon::{Icon, IconName};
use crate::layout::Measured;
use crate::motion::Tween;
use crate::motion::{self, Easing, Spring};
use crate::tailwind::ShadowSize;
use crate::tailwind::TailwindText;
use crate::tailwind::{AMBER_400, EMERALD_400, EMERALD_500, ROSE_400, ROSE_500, WHITE};
use crate::text;
use crate::theme::{ActiveTheme, Theme, shadow};
use crate::truncate::TruncatedText;

/// Which way a [`MetricDelta`] went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum MetricTrend {
    /// Up.
    Up,
    /// Down.
    Down,
    /// Flat.
    #[default]
    Neutral,
}

/// The state of a [`MetricItem`], shown by the dot after the HUD's title.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum MetricStatus {
    /// Green.
    #[default]
    Normal,
    /// Amber.
    Warning,
    /// Red, pinging.
    Critical,
}

/// The change of a [`MetricItem`]: its text (`-18.4%`) and which way it went.
#[derive(Clone, Debug)]
pub struct MetricDelta {
    value: SharedString,
    trend: MetricTrend,
    is_positive_good: bool,
}

impl MetricDelta {
    /// A change written `value`, going `trend`.
    pub fn new(value: impl Into<SharedString>, trend: MetricTrend) -> Self {
        Self {
            value: value.into(),
            trend,
            is_positive_good: true,
        }
    }

    /// Whether rising is good news (by default it is).
    pub fn is_positive_good(mut self, good: bool) -> Self {
        self.is_positive_good = good;
        self
    }
}

/// A metric of a [`MetricHUD`]: its value, its change, and a series for each time range.
#[derive(Clone, Debug)]
pub struct MetricItem {
    id: SharedString,
    label: SharedString,
    value: SharedString,
    unit: Option<SharedString>,
    delta: MetricDelta,
    time_series: Vec<(SharedString, Vec<f64>)>,
    status: MetricStatus,
    description: Option<SharedString>,
}

impl MetricItem {
    /// The metric `id`, named `label`, now at `value`, changed by `delta`.
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        value: impl Into<SharedString>,
        delta: MetricDelta,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            value: value.into(),
            unit: None,
            delta,
            time_series: Vec::new(),
            status: MetricStatus::default(),
            description: None,
        }
    }

    /// The unit after the value (`ms`).
    pub fn unit(mut self, unit: impl Into<SharedString>) -> Self {
        self.unit = Some(unit.into());
        self
    }

    /// The series of a time range (`24h`), oldest first.
    pub fn series(mut self, range: impl Into<SharedString>, values: Vec<f64>) -> Self {
        self.time_series.push((range.into(), values));
        self
    }

    /// Its state.
    pub fn status(mut self, status: MetricStatus) -> Self {
        self.status = status;
        self
    }

    /// A description (EasyUI takes it and does not show it).
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }
}

/// A telemetry panel: a card per metric, a time range switch, and a sparkline of the chosen metric to scrub
/// through.
///
/// ```no_run
/// use egpui::{MetricDelta, MetricHUD, MetricItem, MetricTrend};
/// # fn view() -> impl gpui::IntoElement {
/// MetricHUD::new("hud").metrics(vec![
///     MetricItem::new("latency", "p99 API Latency", "14.2", MetricDelta::new("-18.4%", MetricTrend::Down))
///         .unit("ms")
///         .series("24h", vec![26., 24., 21., 19., 18., 16., 14.2]),
/// ])
/// # }
/// ```
#[derive(IntoElement)]
pub struct MetricHUD {
    id: ElementId,
    metrics: Vec<MetricItem>,
    time_ranges: Vec<SharedString>,
    default_time_range: SharedString,
}

impl MetricHUD {
    /// A HUD with no metrics yet, on the `24h` range of `1h`, `24h`, `7d` and `30d`.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            metrics: Vec::new(),
            time_ranges: ["1h", "24h", "7d", "30d"].into_iter().map(SharedString::from).collect(),
            default_time_range: "24h".into(),
        }
    }

    /// The metrics, in the order of their cards.
    pub fn metrics(mut self, metrics: Vec<MetricItem>) -> Self {
        self.metrics = metrics;
        self
    }

    /// The time ranges on the switch.
    pub fn time_ranges(mut self, ranges: Vec<SharedString>) -> Self {
        self.time_ranges = ranges;
        self
    }

    /// The range chosen first (`24h` by default).
    pub fn default_time_range(mut self, range: impl Into<SharedString>) -> Self {
        self.default_time_range = range.into();
        self
    }
}

struct HudState {
    metric: Option<SharedString>,
    range: SharedString,
    hover: Option<usize>,
    /// The cards whose value was copied less than 2s ago: each copy clears its own after 2s.
    copied: Option<SharedString>,
    copy_hover: Option<usize>,
}

const VIEW_W: f32 = 400.;
const VIEW_H: f32 = 120.;
const SPARK_H: f32 = 110.;
const BLUE: u32 = 0x3b82f6;

/// The sparkline's points in the 400×120 view, and its bottom and top values.
fn view_points(data: &[f64]) -> (Vec<P>, f64, f64) {
    let min = data.iter().copied().fold(0., f64::min);
    let max = data.iter().copied().fold(1., f64::max);
    if data.len() < 2 {
        return (Vec::new(), min, max);
    }
    let span = if max - min == 0. { 1. } else { max - min };
    let points = data
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let x = 10. + i as f32 / (data.len() - 1) as f32 * (VIEW_W - 20.);
            let y = VIEW_H - 10. - ((v - min) / span) as f32 * (VIEW_H - 20.);
            (x, y)
        })
        .collect();
    (points, min, max)
}

/// The outline of a line through `points`, `width` wide with round ends: the shape SVG strokes, before the view is
/// stretched.
fn stroke_outline(points: &[P], width: f32) -> Vec<P> {
    let n = points.len();
    if n < 2 {
        return Vec::new();
    }
    let h = width / 2.;
    let normal = |a: P, b: P| {
        let d = chart::dist(a, b).max(1e-6);
        (-(b.1 - a.1) / d, (b.0 - a.0) / d)
    };
    let mut left = Vec::with_capacity(n);
    let mut right = Vec::with_capacity(n);
    for i in 0..n {
        let (nx, ny) = if i == 0 {
            normal(points[0], points[1])
        } else if i == n - 1 {
            normal(points[n - 2], points[n - 1])
        } else {
            let (a, b) = (normal(points[i - 1], points[i]), normal(points[i], points[i + 1]));
            let (sx, sy) = (a.0 + b.0, a.1 + b.1);
            let length = (sx * sx + sy * sy).sqrt().max(1e-6);
            // The miter: as far out as the two sides meet, but no further than twice the half width.
            let cos = ((sx / length) * a.0 + (sy / length) * a.1).max(0.5);
            (sx / length / cos, sy / length / cos)
        };
        left.push((points[i].0 + nx * h, points[i].1 + ny * h));
        right.push((points[i].0 - nx * h, points[i].1 - ny * h));
    }
    let cap = |p: P, d: P, nrm: P, out: &mut Vec<P>| {
        for step in 1..12 {
            let theta = step as f32 / 12. * PI;
            out.push((
                p.0 + h * (nrm.0 * theta.cos() + d.0 * theta.sin()),
                p.1 + h * (nrm.1 * theta.cos() + d.1 * theta.sin()),
            ));
        }
    };
    let direction = |a: P, b: P| {
        let d = chart::dist(a, b).max(1e-6);
        ((b.0 - a.0) / d, (b.1 - a.1) / d)
    };
    let mut outline = left.clone();
    let end = normal(points[n - 2], points[n - 1]);
    cap(
        points[n - 1],
        direction(points[n - 2], points[n - 1]),
        end,
        &mut outline,
    );
    outline.extend(right.iter().rev());
    let start = normal(points[0], points[1]);
    let back = direction(points[1], points[0]);
    cap(points[0], back, (-start.0, -start.1), &mut outline);
    outline
}

/// Fills `points` (in the 400×120 view) stretched by `scale` onto the box at `origin`.
fn fill_view(
    window: &mut Window,
    origin: gpui::Point<gpui::Pixels>,
    points: &[P],
    scale: P,
    background: impl Into<gpui::Background>,
) {
    if points.len() < 3 {
        return;
    }
    let at = |p: &P| point(origin.x + px(p.0 * scale.0), origin.y + px(p.1 * scale.1));
    let mut builder = PathBuilder::fill().with_style(PathStyle::Fill(FillOptions {
        fill_rule: FillRule::NonZero,
    }));
    builder.move_to(at(&points[0]));
    for p in &points[1..] {
        builder.line_to(at(p));
    }
    builder.close();
    if let Ok(path) = builder.build() {
        window.paint_path(path, background);
    }
}

/// An SVG `<circle>` of the 400×120 view, stretched to an ellipse.
fn ellipse(window: &mut Window, origin: gpui::Point<gpui::Pixels>, c: P, r: f32, scale: P, color: Hsla) {
    let (cx, cy, rx, ry) = (c.0 * scale.0, c.1 * scale.1, r * scale.0, r * scale.1);
    let at = |x: f32, y: f32| point(origin.x + px(x), origin.y + px(y));
    let mut builder = PathBuilder::fill();
    builder.move_to(at(cx + rx, cy));
    builder.arc_to(point(px(rx), px(ry)), px(0.), false, true, at(cx - rx, cy));
    builder.arc_to(point(px(rx), px(ry)), px(0.), false, true, at(cx + rx, cy));
    builder.close();
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

/// The time range switch's look.
fn range_style(theme: &Theme) -> PillStyle {
    PillStyle {
        track: theme.surface_raised,
        padding: px(2.),
        gap: px(0.),
        radius: theme.rounded_lg(),
        pill_radius: Some(theme.rounded_md()),
        height: px(24.5),
        padding_x: px(10.),
        text_size: px(11.),
        mono: true,
        on_text: theme.text_primary,
        off_text: theme.text_subtle,
        off_hover_text: Some(theme.text_secondary),
        // EasyUI's pill (`absolute inset-0 bg-surface border border-border -z-10`) is painted under the track's
        // background, which is opaque and not a stacking context: easyui.site shows none.
        pill: gpui::transparent_black(),
        pill_border: None,
        pill_shadow: Vec::new(),
        track_border: Some(theme.border),
        spring: Spring::SNAPPY,
        color_transition: Tween::tailwind(0.15),
        // No `outline-none`: only the page's outline.
        ring: None,
        roving: false,
    }
}

/// The delta pill's ground, text and border.
fn delta_colors(delta: &MetricDelta) -> (Hsla, Hsla, Hsla) {
    let emerald = (
        chart::hex(EMERALD_500).opacity(0.1),
        chart::hex(EMERALD_400),
        chart::hex(EMERALD_500).opacity(0.2),
    );
    let rose = (
        chart::hex(ROSE_500).opacity(0.1),
        chart::hex(ROSE_400),
        chart::hex(ROSE_500).opacity(0.2),
    );
    match delta.trend {
        MetricTrend::Up if delta.is_positive_good => emerald,
        MetricTrend::Up => rose,
        // EasyUI shows a fall as bad news when rising is good, and as good news otherwise.
        MetricTrend::Down if delta.is_positive_good => rose,
        MetricTrend::Down => emerald,
        _ => (chart::hex(0x181818), chart::hex(0x888888), chart::hex(0x252525)),
    }
}

impl RenderOnce for MetricHUD {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let first_metric = self.metrics.first().map(|m| m.id.clone());
        let default_range = self.default_time_range.clone();
        let state = window.use_keyed_state(key(&id, "state"), cx, |_, _| HudState {
            metric: first_metric,
            range: default_range,
            hover: None,
            copied: None,
            copy_hover: None,
        });
        let size_state = Measured::new(window, cx, key(&id, "size"));
        let measured = size_state.is_measured(cx);
        let spark_w = size_state.width(cx, 400.);
        let (selected, range, hover, copied, copy_hover) = {
            let s = state.read(cx);
            (
                s.metric.clone(),
                s.range.clone(),
                s.hover,
                s.copied.clone(),
                s.copy_hover,
            )
        };
        let active = self
            .metrics
            .iter()
            .find(|m| Some(&m.id) == selected.as_ref())
            .or(self.metrics.first());
        let data: Vec<f64> = active
            .map(|m| {
                m.time_series
                    .iter()
                    .find(|(k, v)| *k == range && !v.is_empty())
                    .or(m.time_series.first())
                    .map(|(_, v)| v.clone())
                    .unwrap_or_default()
            })
            .unwrap_or_default();
        let (points, min, max) = view_points(&data);
        let hovered = hover.and_then(|h| points.get(h).copied().map(|p| (p, data[h])));

        let header = {
            let status = active.map_or(MetricStatus::Normal, |m| m.status);
            let dot = match status {
                MetricStatus::Critical => {
                    let t = chart::elapsed(window, cx, key(&id, "ping"));
                    window.request_animation_frame();
                    let e = Easing::CubicBezier(0., 0., 0.2, 1.).apply((t % 1.).min(0.75) / 0.75);
                    let size = motion::lerp(8., 16., e);
                    div().relative().size_2().child(
                        div()
                            .absolute()
                            .left(px(4. - size / 2.))
                            .top(px(4. - size / 2.))
                            .size(px(size))
                            .rounded_full()
                            .bg(chart::hex(ROSE_500).opacity(1. - e)),
                    )
                }
                MetricStatus::Warning => div().size_2().rounded_full().bg(chart::hex(AMBER_400)),
                _ => div().size_2().rounded_full().bg(chart::hex(EMERALD_400)),
            };
            let switch_state = state.clone();
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .pb_4()
                .mb_4()
                .border_b_1()
                .border_color(theme.border)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2p5()
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .size_7()
                                .items_center()
                                .justify_center()
                                .rounded(theme.rounded_lg())
                                .bg(theme.surface_raised)
                                .border_1()
                                .border_color(theme.border)
                                .child(Icon::new(IconName::Activity).size(px(14.)).color(theme.text_primary)),
                        )
                        .child(
                            div()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .tw_text_sm()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.text_primary)
                                                .child("System Telemetry HUD"),
                                        )
                                        .child(dot),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(theme.text_subtle)
                                        .child("Live hardware-accelerated telemetry"),
                                ),
                        ),
                )
                .child(
                    PillSwitch::new(
                        key(&id, "range"),
                        range.clone(),
                        self.time_ranges.iter().map(|r| (r.clone(), r.clone())).collect(),
                        range_style(&theme),
                    )
                    .on_change(move |value: &SharedString, _, cx| {
                        switch_state.update(cx, |s, cx| {
                            s.range = value.clone();
                            cx.notify();
                        })
                    }),
                )
        };

        let cards = div()
            .grid()
            .grid_cols(3)
            .gap_2p5()
            .mb_4()
            .children(self.metrics.iter().enumerate().map(|(i, m)| {
                let on = Some(&m.id) == active.map(|a| &a.id);
                let t = motion::animate(
                    window,
                    cx,
                    key_at(&id, "card", i),
                    if on { 1. } else { 0. },
                    Tween::tailwind(0.15),
                );
                let blue = chart::hex(BLUE);
                let border = motion::mix_css(theme.border, blue.opacity(0.6), t);
                let ground = motion::mix_css(theme.surface, theme.surface_raised, t);
                let (delta_ground, delta_text, delta_border) = delta_colors(&m.delta);
                // `items-baseline` (GPUI aligns the bottoms): the value, the unit, and the badge, whose baseline is the
                // bottom of its first item, the 12px icon centered in a 15px line, inside 1px of border and 2px of padding.
                let baselines = text::baseline_margins([
                    text::mono_baseline(20., 28.),
                    text::mono_baseline(10., 15.),
                    1. + 2. + (15. - 12.) / 2. + 12.,
                ]);
                let trend_icon = match m.delta.trend {
                    MetricTrend::Up => IconName::TrendingUp,
                    MetricTrend::Down => IconName::TrendingDown,
                    _ => IconName::Minus,
                };
                let select_state = state.clone();
                let select_id = m.id.clone();
                let copy_state = state.clone();
                let hover_state = state.clone();
                let copy_id = m.id.clone();
                let copy_text = format!("{} {}", m.value, m.unit.clone().unwrap_or_default());
                let is_copied = copied.as_ref() == Some(&m.id);
                // `<button>`s: the label with `focus-ring rounded`, the copy button with the page's outline.
                let label_focus = window
                    .use_keyed_state(key_at(&id, "label-focus", i), cx, |_, cx| {
                        cx.focus_handle().tab_stop(true)
                    })
                    .read(cx)
                    .clone();
                let copy_focus = window
                    .use_keyed_state(key_at(&id, "copy-focus", i), cx, |_, cx| {
                        cx.focus_handle().tab_stop(true)
                    })
                    .read(cx)
                    .clone();
                let label_visible = focus::is_focus_visible(&label_focus, window, cx);
                let copy_visible = focus::is_focus_visible(&copy_focus, window, cx);
                let copy_color = if copy_hover == Some(i) {
                    chart::hex(WHITE)
                } else {
                    theme.text_subtle
                };
                let mut card = div()
                    .id(key_at(&id, "metric", i))
                    .relative()
                    .flex()
                    .flex_col()
                    .justify_between()
                    .p_3()
                    .rounded(theme.rounded_lg())
                    .border_1()
                    .border_color(border)
                    .bg(ground)
                    .shadow({
                        let mut shadows = vec![shadow(0., 0., 0., 1., blue.opacity(0.2 * t))];
                        shadows.extend(ShadowSize::Xs.colored(chart::black(0.05 * t)));
                        shadows
                    });
                if !on {
                    let (hover_border, hover_ground) = (theme.border_hover, theme.surface_raised);
                    card = card.hover(move |s| s.border_color(hover_border).bg(hover_ground));
                }
                card.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .mb_1p5()
                        .child(
                            // The label clips its text (`truncate`), so its outline is drawn next to it.
                            div()
                                .relative()
                                .min_w_0()
                                .child(
                                    div()
                                        .id(key_at(&id, "metric-label", i))
                                        .track_focus(&label_focus)
                                        .truncate()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text_secondary)
                                        .cursor_pointer()
                                        .child(TruncatedText::new(m.label.clone()))
                                        .on_click(move |_, _, cx| {
                                            select_state.update(cx, |s, cx| {
                                                s.metric = Some(select_id.clone());
                                                cx.notify();
                                            })
                                        }),
                                )
                                .when(label_visible, |el| {
                                    el.child(focus::focus_ring(theme.rounded(), theme.accent_ring))
                                }),
                        )
                        .child(
                            div()
                                .id(key_at(&id, "copy", i))
                                .relative()
                                .track_focus(&copy_focus)
                                .p_0p5()
                                .cursor_pointer()
                                .child(if is_copied {
                                    Icon::new(IconName::Check).size(px(12.)).color(chart::hex(WHITE))
                                } else {
                                    Icon::new(IconName::Copy).size(px(12.)).color(copy_color)
                                })
                                .on_hover(move |hovered, _, cx| {
                                    hover_state.update(cx, |s, cx| {
                                        s.copy_hover = hovered.then_some(i);
                                        cx.notify();
                                    })
                                })
                                .children(chart::focus_outlines(copy_visible, px(0.), None, 1., &theme))
                                .on_click(move |_, _, cx| {
                                    cx.write_clipboard(
                                        gpui::ClipboardKind::Standard,
                                        ClipboardItem::new_string(copy_text.clone()),
                                    );
                                    copy_state.update(cx, |s, cx| {
                                        s.copied = Some(copy_id.clone());
                                        cx.notify();
                                    });
                                    let clear = copy_state.downgrade();
                                    cx.spawn(async move |cx| {
                                        cx.background_executor().timer(Duration::from_secs(2)).await;
                                        let _ = clear.update(cx, |s, cx| {
                                            s.copied = None;
                                            cx.notify();
                                        });
                                    })
                                    .detach();
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_start()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_start()
                                .gap_1()
                                .child(
                                    div()
                                        .tw_text_xl()
                                        .font_weight(FontWeight::BOLD)
                                        .font_family(theme.font_mono.clone())
                                        .text_color(theme.text_primary)
                                        .child(m.value.clone()),
                                )
                                .children(m.unit.clone().map(|unit| {
                                    div()
                                        .mt(baselines[1])
                                        .text_size(px(10.))
                                        .font_family(theme.font_mono.clone())
                                        .text_color(theme.text_subtle)
                                        .child(unit)
                                })),
                        )
                        .child(
                            div()
                                .mt(baselines[2])
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_1p5()
                                .py_0p5()
                                .rounded(theme.rounded())
                                .text_size(px(10.))
                                .font_family(theme.font_mono.clone())
                                .bg(delta_ground)
                                .text_color(delta_text)
                                .border_1()
                                .border_color(delta_border)
                                .child(Icon::new(trend_icon).size(px(12.)).color(delta_text))
                                .child(m.delta.value.clone()),
                        ),
                )
            }));

        let line_length = motion::animate_from(window, cx, key(&id, "draw"), 0., 1., Spring::GENTLE).clamp(0., 1.);
        let spark = active.map(|metric| {
            let unit = metric.unit.clone().unwrap_or_default();
            let readout = match hovered {
                Some((_, value)) => div()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_primary)
                    .bg(theme.surface_raised)
                    .px_2()
                    .py_0p5()
                    .rounded(theme.rounded())
                    .border_1()
                    .border_color(theme.border)
                    .child(format!("Indexed: {} {}", chart::to_fixed(value, 1), unit)),
                None => div()
                    .text_size(px(10.))
                    .text_color(theme.text_subtle)
                    .child("Hover canvas to inspect timeline values"),
            };
            let scale = (spark_w / VIEW_W, SPARK_H / VIEW_H);
            let plot_points = points.clone();
            let plot_state = state.clone();
            let blue = chart::hex(BLUE);
            let plot = canvas(
                move |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
                move |bounds, hitbox, window, _| {
                    if !measured || plot_points.len() < 2 {
                        return;
                    }
                    let origin = bounds.origin;
                    let line = chart::flatten(plot_points[0], &chart::catmull_rom(&plot_points));
                    let mut area = line.clone();
                    area.push((plot_points[plot_points.len() - 1].0, VIEW_H));
                    area.push((plot_points[0].0, VIEW_H));
                    fill_view(
                        window,
                        origin,
                        &area,
                        scale,
                        linear_gradient(
                            180.,
                            linear_color_stop(blue.opacity(0.18), 0.),
                            linear_color_stop(blue.opacity(0.), 1.),
                        ),
                    );
                    if line_length > 0. {
                        fill_view(
                            window,
                            origin,
                            &stroke_outline(&crate::svg_path::partial(&line, line_length), 2.),
                            scale,
                            blue,
                        );
                    }
                    if let Some(((x, y), _)) = hovered {
                        // A 1-unit dashed line of the view: `scale.0` wide, its dashes stretched by `scale.1`.
                        chart::dashed_line(
                            window,
                            origin,
                            (x * scale.0, 0.),
                            (x * scale.0, VIEW_H * scale.1),
                            scale.0,
                            &[3. * scale.1, 3. * scale.1],
                            chart::hex(0x4a4a4a),
                        );
                        ellipse(window, origin, (x, y), 6., scale, blue.opacity(0.2));
                        ellipse(window, origin, (x, y), 3.5 + 0.75, scale, chart::hex(0x050505));
                        ellipse(window, origin, (x, y), 3.5 - 0.75, scale, blue);
                    }
                    let points = plot_points.clone();
                    let move_state = plot_state.clone();
                    chart::on_pointer_move(window, &hitbox, bounds, move |local, _, _, cx| {
                        let next = local.map(|(x, _)| {
                            let relative_x = x / f32::from(bounds.size.width) * VIEW_W;
                            let mut closest = (0, f32::INFINITY);
                            for (i, p) in points.iter().enumerate() {
                                let d = (p.0 - relative_x).abs();
                                if d < closest.1 {
                                    closest = (i, d);
                                }
                            }
                            closest.0
                        });
                        move_state.update(cx, |s, cx| {
                            if s.hover != next {
                                s.hover = next;
                                cx.notify();
                            }
                        });
                    });
                    window.set_cursor_style(gpui::CursorStyle::Crosshair, &hitbox);
                },
            )
            .size_full();
            div()
                .relative()
                .rounded(theme.rounded_lg())
                .border_1()
                .border_color(theme.border)
                .bg(theme.bg)
                .p_3p5()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .mb_2()
                        .tw_text_xs()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .font_family(theme.font_mono.clone())
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text_primary)
                                        .child(metric.label.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(theme.text_subtle)
                                        .child(format!("({range})")),
                                ),
                        )
                        .child(div().font_family(theme.font_mono.clone()).child(readout)),
                )
                .child(
                    div()
                        .relative()
                        .w_full()
                        .h(px(SPARK_H))
                        .child(size_state.probe())
                        .child(plot),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .pt_2()
                        .border_t_1()
                        .border_color(theme.border)
                        .text_size(px(10.))
                        .font_family(theme.font_mono.clone())
                        .text_color(theme.text_subtle)
                        .child(format!("Min: {}", chart::to_fixed(min, 1)))
                        .child(format!("Max: {}", chart::to_fixed(max, 1))),
                )
        });

        div()
            .w_full()
            .rounded(theme.rounded_xl())
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .p_5()
            .text_color(theme.text_primary)
            .line_height(relative(1.5))
            .overflow_hidden()
            .child(header)
            .child(cards)
            .children(spark)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_spans_from_zero_or_below() {
        let (points, min, max) = view_points(&[26., 24., 14.2]);
        assert_eq!((min, max), (0., 26.));
        assert_eq!(points[0], (10., 10.));
        assert_eq!(points[2].0, 390.);
        assert!((points[2].1 - (110. - 14.2 / 26. * 100.) as f32).abs() < 1e-4);
    }

    #[test]
    fn outlines_wrap_the_line() {
        let outline = stroke_outline(&[(0., 0.), (10., 0.)], 2.);
        // Down the left side (y = 1), round the far end, back along y = -1, round the near end.
        assert_eq!(outline[0], (0., 1.));
        assert_eq!(outline[1], (10., 1.));
        assert!(outline.iter().any(|p| (p.0 - 11.).abs() < 0.01 && p.1.abs() < 0.3));
        assert!(outline.iter().all(|p| p.1.abs() <= 1.0001));
    }
}
