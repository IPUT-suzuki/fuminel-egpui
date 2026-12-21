//! EasyUI's Interactive Area Chart (<https://easyui.site/components/interactive-area-chart>).
//!
//! # EasyUI との違い
//!
//! - The SVG is drawn on GPUI's `canvas`; the left-to-right reveal is a clip of the same width.
//! - When the range changes twice within 0.2s, only the last two axes cross-fade (`AnimatePresence` can fade out
//!   more than one).
//! - The value's `tracking-tight`: GPUI has no letter spacing, so it is drawn by `text::TrackedText`, which paints each glyph after the spacing of the characters before it.
//! - The range buttons' `active:scale-[0.97]` is left out: GPUI has no transform.
//! - `role="img"`, `aria-label`s and `className` are left out: EGPUI fills no accessibility tree.
//! - `prefers-reduced-motion` is not read. The caller can skip the entrance and customize the date and amount
//!   formats, calendar ticks, change colors and stacked header.

use std::rc::Rc;
use web_time::Instant;

use gpui::{
    App, ContentMask, CursorStyle, ElementId, FocusHandle, FontWeight, IntoElement, KeyDownEvent, ParentElement,
    RenderOnce, SharedString, Styled, Window, canvas, div, linear_color_stop, linear_gradient, prelude::*, px,
    relative,
};

use crate::chart::{self, Anchor, Baseline, EASE_OUT, P, PillStyle, PillSwitch, TextStyle, key, muted};
use crate::focus;
use crate::layout::Measured;
use crate::motion::{self, Easing, Spring, Tween};
use crate::tailwind::{
    EMERALD_400, EMERALD_600, NEUTRAL_50, NEUTRAL_100, NEUTRAL_200, NEUTRAL_300, NEUTRAL_400, NEUTRAL_600, NEUTRAL_800,
    NEUTRAL_900, NEUTRAL_950, ROSE_400, ROSE_600, WHITE,
};
use crate::tailwind::{ShadowSize, TailwindShadow, TailwindText};
use crate::text;
use crate::theme::{ActiveTheme, Theme};

/// A point of an [`InteractiveAreaChart`]: a day (milliseconds since the epoch, UTC) and its value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartPoint {
    /// The day, in milliseconds since the epoch (UTC).
    pub date: f64,
    /// The value.
    pub value: f64,
}

const N: usize = 72;
const PAD_T: f32 = 48.;
const PAD_R: f32 = 12.;
const PAD_B: f32 = 28.;
const PAD_L: f32 = 48.;
const TIP_W: f32 = 124.;
const EASE_IN_OUT: Easing = Easing::CubicBezier(0.77, 0., 0.175, 1.);
const CURSOR: Spring = Spring::new(520., 42., 0.6);
const DAY_MS: f64 = 86_400_000.;

/// `makeSeries`: `n` days up to 2026-10-13 of a seeded random walk.
pub fn make_series(n: usize, seed: u32, start: f64, drift: f64, vol: f64) -> Vec<ChartPoint> {
    let mut r = crate::canvas_2d::mulberry32(seed);
    let end = chart::days_from_civil(2026, 10, 13) as f64 * DAY_MS;
    let mut v = start;
    (0..n)
        .map(|i| {
            v += drift + (r() - 0.5) * vol + (i as f64 / (n as f64 / 6.)).sin() * vol * 0.15;
            v = v.max(start * 0.4);
            ChartPoint {
                date: end - (n - 1 - i) as f64 * DAY_MS,
                value: chart::js_round(v),
            }
        })
        .collect()
}

/// `DEFAULT_AREA_CHART_DATA`: the `7D`, `30D` and `1Y` ranges of the sample portfolio.
pub fn default_area_chart_data() -> Vec<(SharedString, Vec<ChartPoint>)> {
    vec![
        ("7D".into(), make_series(7, 11, 11800., 180., 900.)),
        ("30D".into(), make_series(30, 7, 9200., 95., 1100.)),
        ("1Y".into(), make_series(365, 3, 4200., 28., 700.)),
    ]
}

/// Which direction makes a change favorable. A zero change always has a neutral color when set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AreaGoodWhen {
    /// An increase is favorable.
    Up,
    /// A decrease is favorable.
    Down,
    /// Leave changes neutral.
    Neither,
}

fn favorable(direction: Option<AreaGoodWhen>, delta: f64) -> Option<bool> {
    match direction {
        None => Some(delta >= 0.),
        Some(AreaGoodWhen::Neither) => None,
        Some(_) if delta == 0. => None,
        Some(direction) => Some((delta > 0.) == (direction == AreaGoodWhen::Up)),
    }
}

type Format = Rc<dyn Fn(f64) -> String>;
type AxisDate = Rc<dyn Fn(f64, usize, bool) -> String>;

/// An area chart of a value over a few ranges (`7D`, `30D`, `1Y`) that morphs between them. Scrubbing snaps to the
/// nearest day and shows its value.
///
/// ```no_run
/// use egpui::InteractiveAreaChart;
/// # fn view() -> impl gpui::IntoElement {
/// InteractiveAreaChart::new("portfolio").title("Portfolio Valuation").height(260.)
/// # }
/// ```
#[derive(IntoElement)]
pub struct InteractiveAreaChart {
    id: ElementId,
    data: Vec<(SharedString, Vec<ChartPoint>)>,
    default_range: SharedString,
    title: SharedString,
    height: f32,
    format: Format,
    format_tick: Format,
    format_date: Format,
    format_axis_date: AxisDate,
    range_prefix: SharedString,
    calendar_ticks: bool,
    good_when: Option<AreaGoodWhen>,
    animated: bool,
    stacked_header: bool,
}

impl InteractiveAreaChart {
    /// A chart of [`default_area_chart_data`], 280px high, on its `30D` range.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            data: default_area_chart_data(),
            default_range: "30D".into(),
            title: "Revenue".into(),
            height: 280.,
            format: Rc::new(|n| chart::usd(n, 0, 0)),
            format_tick: Rc::new(|n| format!("${}", chart::compact(n, 1))),
            format_date: Rc::new(tip_date),
            format_axis_date: Rc::new(axis_date),
            range_prefix: "last ".into(),
            calendar_ticks: false,
            good_when: None,
            animated: true,
            stacked_header: false,
        }
    }

    /// The ranges, in the order of their buttons: each a name and its points, oldest first.
    pub fn data(mut self, data: Vec<(SharedString, Vec<ChartPoint>)>) -> Self {
        self.data = data.into_iter().filter(|(_, points)| !points.is_empty()).collect();
        self
    }

    /// The range shown first (`30D` by default; the first range if there is none of that name).
    pub fn default_range(mut self, range: impl Into<SharedString>) -> Self {
        self.default_range = range.into();
        self
    }

    /// The title above the value (`Revenue` by default).
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = title.into();
        self
    }

    /// Formats the value at the top and in the tooltip.
    pub fn format(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format = Rc::new(format);
        self
    }

    /// Formats the value ticks at the left of the chart.
    pub fn format_tick(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format_tick = Rc::new(format);
        self
    }

    /// Formats a date (UTC milliseconds) in the tooltip and beside the change.
    pub fn format_date(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format_date = Rc::new(format);
        self
    }

    /// Formats a date tick given UTC milliseconds, point count and whether the plot is under 380px wide.
    pub fn format_axis_date(mut self, format: impl Fn(f64, usize, bool) -> String + 'static) -> Self {
        self.format_axis_date = Rc::new(format);
        self
    }

    /// The text before the current range, including any separating space (default `"last "`).
    pub fn range_prefix(mut self, prefix: impl Into<SharedString>) -> Self {
        self.range_prefix = prefix.into();
        self
    }

    /// Suppress repeated date labels and use month boundaries on long, wide plots.
    pub fn calendar_ticks(mut self, enabled: bool) -> Self {
        self.calendar_ticks = enabled;
        self
    }

    /// Color changes by direction. By default increases and zero are green and decreases are red.
    pub fn good_when(mut self, direction: AreaGoodWhen) -> Self {
        self.good_when = Some(direction);
        self
    }

    /// Whether the line sweeps in and the initial axes fade in. Range changes stay interactive.
    pub fn animated(mut self, animated: bool) -> Self {
        self.animated = animated;
        self
    }

    /// Put the range buttons below a smaller value, with tighter spacing.
    pub fn stacked_header(mut self, stacked: bool) -> Self {
        self.stacked_header = stacked;
        self
    }

    /// The height of the chart (280 by default).
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }
}

/// `niceScale`: a range from round numbers around `min` to `max`, and about `count` ticks in it.
fn nice_scale(min: f64, max: f64, count: usize) -> (f64, f64, Vec<f64>) {
    let span = if max - min == 0. { 1. } else { max - min };
    let raw = span / (count as f64 - 1.);
    let mag = 10f64.powf(raw.log10().floor());
    let n = raw / mag;
    let step = if n <= 1. {
        1.
    } else if n <= 2. {
        2.
    } else if n <= 2.5 {
        2.5
    } else if n <= 5. {
        5.
    } else {
        10.
    } * mag;
    let lo = (min / step).floor() * step;
    let hi = (max / step).ceil() * step;
    let mut ticks = Vec::new();
    let mut v = lo;
    while v <= hi + step / 2. {
        ticks.push(v);
        v += step;
    }
    (lo, hi, ticks)
}

/// `spline`: the Catmull-Rom curve through `v` at position `pos` (0 to `v.len() - 1`).
fn spline(v: &[f64], pos: f64) -> f64 {
    let n = v.len();
    if n == 1 {
        return v[0];
    }
    let i = (pos.floor() as usize).min(n - 2);
    let t = pos - i as f64;
    let p0 = v[i.saturating_sub(1)];
    let (p1, p2) = (v[i], v[i + 1]);
    let p3 = v[(i + 2).min(n - 1)];
    p1 + 0.5 * t * (p2 - p0 + t * (2. * p0 - 5. * p1 + 4. * p2 - p3 + t * (3. * (p1 - p2) + p3 - p0)))
}

/// A range made ready to draw: its points, their resampling to `N` points from 0 (`lo`) to 1 (`hi`), and the ticks.
struct RangeModel {
    key: SharedString,
    points: Vec<ChartPoint>,
    ny: Rc<Vec<f64>>,
    lo: f64,
    hi: f64,
    ticks: Vec<f64>,
}

fn build_model(data: &[(SharedString, Vec<ChartPoint>)]) -> Vec<RangeModel> {
    data.iter()
        .map(|(key, points)| {
            let values: Vec<f64> = points.iter().map(|p| p.value).collect();
            let min = values.iter().copied().fold(f64::INFINITY, f64::min);
            let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let (lo, hi, ticks) = nice_scale(min, max, 4);
            let ny = (0..N)
                .map(|k| (spline(&values, k as f64 / (N - 1) as f64 * (values.len() - 1) as f64) - lo) / (hi - lo))
                .collect();
            RangeModel {
                key: key.clone(),
                points: points.clone(),
                ny: Rc::new(ny),
                lo,
                hi,
                ticks,
            }
        })
        .collect()
}

/// `Oct 13, 2026`.
fn tip_date(ms: f64) -> String {
    let (year, month, day) = chart::civil_from_days((ms / DAY_MS).floor() as i64);
    format!("{} {day}, {year}", chart::MONTHS[month as usize - 1])
}

/// `axisFmt`: a weekday for a week, `10/13` when narrow, `Oct 13` for up to two months, else the month.
fn axis_date(ms: f64, len: usize, narrow: bool) -> String {
    let days = (ms / DAY_MS).floor() as i64;
    let (_, month, day) = chart::civil_from_days(days);
    if len <= 10 {
        chart::WEEKDAYS[chart::weekday(days)].to_string()
    } else if narrow {
        format!("{month}/{day}")
    } else if len <= 60 {
        format!("{} {day}", chart::MONTHS[month as usize - 1])
    } else {
        chart::MONTHS[month as usize - 1].to_string()
    }
}

fn date_ticks(
    points: &[ChartPoint],
    width: f32,
    calendar: bool,
    format: &dyn Fn(f64, usize, bool) -> String,
) -> Vec<(usize, String)> {
    let len = points.len();
    let narrow = width > 0. && width < 380.;
    let count = if narrow {
        3
    } else if width < 520. {
        4
    } else {
        5
    };
    let mut indices = if calendar && len > 60 && !narrow {
        let month = |p: ChartPoint| chart::civil_from_days((p.date / DAY_MS).floor() as i64).1;
        let starts: Vec<_> = points
            .windows(2)
            .enumerate()
            .filter_map(|(i, p)| (month(p[0]) != month(p[1])).then_some(i + 1))
            .collect();
        let stride = starts.len().div_ceil(count).max(1);
        let mut ticks: Vec<_> = starts.into_iter().step_by(stride).collect();
        if ticks.len() < count
            && ticks
                .first()
                .is_none_or(|i| *i as f32 / (len - 1) as f32 * (width - PAD_L - PAD_R) >= 48.)
        {
            ticks.insert(0, 0);
        }
        ticks
    } else {
        let limit = if calendar { count.min(len) } else { count };
        (0..limit)
            .map(|j| chart::js_round(j as f64 / (count - 1) as f64 * (len - 1) as f64) as usize)
            .collect()
    };
    indices.dedup();
    let mut labels = Vec::new();
    for i in indices {
        let label = format(points[i].date, len, narrow);
        if !calendar || !labels.iter().any(|(_, existing)| existing == &label) {
            labels.push((i, label));
        }
    }
    labels
}

/// The axes of a range as they cross-fade: when they came in, and when they started to leave.
struct Axes {
    range: usize,
    entered: Option<Instant>,
    left: Option<Instant>,
}

impl Axes {
    fn opacity(&self, now: Instant) -> f32 {
        let fade = |since: Instant| EASE_OUT.apply((now.saturating_duration_since(since).as_secs_f32() / 0.2).min(1.));
        match self.left {
            None => self.entered.map_or(1., fade),
            Some(left) => {
                let at_leave = self.entered.map_or(1., |entered| {
                    EASE_OUT.apply((left.saturating_duration_since(entered).as_secs_f32() / 0.2).min(1.))
                });
                at_leave * (1. - fade(left))
            }
        }
    }
}

struct AreaState {
    range: usize,
    hover: Option<usize>,
    last_hover: usize,
    from: Rc<Vec<f64>>,
    to: Rc<Vec<f64>>,
    morph_start: Option<Instant>,
    reveal_start: Option<Instant>,
    axes: Vec<Axes>,
    focus: FocusHandle,
    had_focus: bool,
}

impl AreaState {
    /// The morph's progress: from `from` (0) to `to` (1).
    fn morph(&self, now: Instant) -> f64 {
        self.morph_start.map_or(1., |start| {
            EASE_IN_OUT.apply((now.saturating_duration_since(start).as_secs_f32() / 0.55).min(1.)) as f64
        })
    }

    fn shown(&self, now: Instant) -> Vec<f64> {
        let t = self.morph(now);
        self.from
            .iter()
            .zip(self.to.iter())
            .map(|(a, b)| a + (b - a) * t)
            .collect()
    }

    /// Changes the range, morphing from what is on screen now.
    fn change_range(&mut self, next: usize, ny: Rc<Vec<f64>>) {
        if next == self.range {
            return;
        }
        let now = Instant::now();
        self.from = Rc::new(self.shown(now));
        self.to = ny;
        self.morph_start = Some(now);
        self.range = next;
        self.hover = None;
        self.axes.retain(|axes| axes.left.is_none());
        for axes in &mut self.axes {
            axes.left = Some(now);
        }
        self.axes.push(Axes {
            range: next,
            entered: Some(now),
            left: None,
        });
    }
}

/// The range buttons' look.
fn tabs_style(theme: &Theme, stacked: bool) -> PillStyle {
    let dark = theme.is_dark();
    PillStyle {
        track: chart::pick(theme, NEUTRAL_100, NEUTRAL_900),
        padding: px(2.),
        gap: px(0.),
        radius: px(9999.),
        pill_radius: None,
        height: px(24.),
        padding_x: px(if stacked { 10. } else { 12. }),
        text_size: px(12.),
        mono: false,
        on_text: chart::pick(theme, NEUTRAL_900, NEUTRAL_50),
        off_text: muted(),
        off_hover_text: None,
        pill: if dark {
            chart::hex(NEUTRAL_800)
        } else {
            chart::hex(WHITE)
        },
        pill_border: None,
        pill_shadow: ShadowSize::Sm.shadows(),
        track_border: None,
        spring: Spring::from_duration(0.3, 0.15),
        // `transition-[color,transform] duration-150 ease-out`
        color_transition: Tween::new(0.15, Easing::CubicBezier(0., 0., 0.2, 1.)),
        // `focus-visible:ring-2 focus-visible:ring-neutral-400`
        ring: Some(chart::Ring::Outside(2., chart::hex(NEUTRAL_400))),
        roving: false,
    }
}

/// The y of `n` (0 at the bottom of the plot, 1 at its top).
fn y_px(n: f64, inner_h: f32) -> f32 {
    PAD_T + (1. - n as f32) * inner_h
}

/// The curve's y at `frac` of the way across.
fn sample_y(shown: &[f64], frac: f32, inner_h: f32) -> f32 {
    let k = frac.clamp(0., 1.) * (N - 1) as f32;
    let i = (k.floor() as usize).min(N - 2);
    let a = shown[i];
    y_px(a + (shown[i + 1] - a) * (k - i as f32) as f64, inner_h)
}

impl RenderOnce for InteractiveAreaChart {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let models = Rc::new(build_model(&self.data));
        if models.is_empty() {
            return chart::no_data();
        }
        let first = models.iter().position(|m| m.key == self.default_range).unwrap_or(0);
        let first_ny = models[first].ny.clone();
        let state = window.use_keyed_state(key(&id, "state"), cx, |_, cx| AreaState {
            range: first,
            hover: None,
            last_hover: 0,
            from: first_ny.clone(),
            to: first_ny,
            morph_start: None,
            reveal_start: None,
            axes: vec![Axes {
                range: first,
                entered: self.animated.then(Instant::now),
                left: None,
            }],
            // `tabIndex={0}`
            focus: cx.focus_handle().tab_stop(true),
            had_focus: false,
        });
        // `onBlur={() => setHover(null)}`
        state.update(cx, |s, cx| {
            if chart::blurred(&mut s.had_focus, &s.focus, window) {
                s.hover = None;
                cx.notify();
            }
        });
        let size_state = Measured::new(window, cx, key(&id, "size"));
        let measured = size_state.is_measured(cx);
        let width = size_state.width(cx, 0.);
        let height = self.height;
        let inner_h = height - PAD_T - PAD_B;
        let bottom = PAD_T + inner_h;
        let iw = (width - PAD_L - PAD_R).max(1.);
        let now = Instant::now();

        let range = state.read(cx).range.min(models.len() - 1);
        let m = &models[range];
        let len = m.points.len();
        let hover = state.read(cx).hover.filter(|h| *h < len);
        let shown_values = state.read(cx).shown(now);
        let morphing = state.read(cx).morph(now) < 1.;
        let reveal = state.update(cx, |s, _| {
            if !self.animated {
                return 1.;
            }
            if !measured {
                return 0.;
            }
            let start = *s.reveal_start.get_or_insert(now);
            EASE_IN_OUT.apply((now.saturating_duration_since(start).as_secs_f32() / 1.1).min(1.))
        });
        let axes: Vec<(usize, f32)> = state.update(cx, |s, _| {
            s.axes.retain(|axes| axes.left.is_none() || axes.opacity(now) > 0.);
            s.axes.iter().map(|axes| (axes.range, axes.opacity(now))).collect()
        });
        if morphing || (measured && reveal < 1.) || axes.iter().any(|(_, o)| *o < 1.) || axes.len() > 1 {
            window.request_animation_frame();
        }

        // The scrubber springs to the day under the pointer; it is placed at once on the first hover.
        let cursor_target = hover.map(|h| PAD_L + if len > 1 { h as f32 / (len - 1) as f32 } else { 0.5 } * iw);
        let cur_x = chart::follow(window, cx, key(&id, "cursor"), cursor_target, CURSOR);
        let cross_opacity = motion::animate(
            window,
            cx,
            key(&id, "cross-o"),
            if hover.is_some() { 1. } else { 0. },
            Tween::new(0.15, EASE_OUT),
        );

        let shown = m.points[hover.unwrap_or(len - 1)];
        let tip_point = m.points[state.read(cx).last_hover.min(len - 1)];
        let delta = (shown.value - m.points[0].value) / m.points[0].value;
        let stacked = self.stacked_header;
        let format_tick = self.format_tick;
        let format_axis_date = self.format_axis_date;
        let calendar = self.calendar_ticks;
        let up = delta >= 0.;
        let header = div()
            .mb_4()
            .flex()
            .items_start()
            .map(|header| {
                if stacked {
                    header.flex_col().gap(px(10.))
                } else {
                    header.justify_between().gap_4()
                }
            })
            .child(
                div()
                    .min_w_0()
                    .child(div().text_size(px(13.)).text_color(muted()).child(self.title.clone()))
                    .child(
                        div()
                            .tw_tabular_nums()
                            .mt_0p5()
                            .map(|value| {
                                if stacked {
                                    value.tw_text_2xl()
                                } else {
                                    value.tw_text_3xl()
                                }
                            })
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(chart::pick(&theme, NEUTRAL_900, NEUTRAL_50))
                            // `tracking-tight`
                            .child(text::tracked(
                                &(self.format)(shown.value),
                                if stacked { 24. } else { 30. },
                                -0.025,
                            )),
                    )
                    .child(
                        div()
                            .tw_tabular_nums()
                            .mt_1()
                            .flex()
                            .gap(px(3.5))
                            // `text-xs sm:text-[13px]`: the size from `sm:`, the line height of `text-xs`.
                            .tw_text_xs()
                            .when(!stacked, |delta| delta.text_size(px(13.)))
                            .text_color(match favorable(self.good_when, delta) {
                                Some(true) => chart::pick(&theme, EMERALD_600, EMERALD_400),
                                Some(false) => chart::pick(&theme, ROSE_600, ROSE_400),
                                None => chart::pick(&theme, NEUTRAL_600, NEUTRAL_300),
                            })
                            .child(format!(
                                "{}{}%",
                                if up { "+" } else { "" },
                                chart::to_fixed(delta * 100., 1)
                            ))
                            .child(div().text_color(muted()).child(match hover {
                                Some(_) => (self.format_date)(shown.date),
                                None => format!("{}{}", self.range_prefix, m.key),
                            })),
                    ),
            )
            .child({
                let switch_state = state.clone();
                let switch_models = models.clone();
                PillSwitch::new(
                    key(&id, "range"),
                    range,
                    models.iter().enumerate().map(|(i, m)| (i, m.key.clone())).collect(),
                    tabs_style(&theme, stacked),
                )
                .on_change(move |next: &usize, _, cx| {
                    let ny = switch_models[*next].ny.clone();
                    switch_state.update(cx, |s, cx| {
                        s.change_range(*next, ny);
                        cx.notify();
                    })
                })
            });

        let ink = chart::pick(&theme, NEUTRAL_900, NEUTRAL_100);
        let grid = chart::pick(&theme, NEUTRAL_200, NEUTRAL_800);
        let dot_fill = chart::pick(&theme, WHITE, NEUTRAL_950);
        let plot = (measured && width > 0.).then(|| {
            let state = state.clone();
            let models = models.clone();
            canvas(
                move |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
                move |bounds, hitbox, window, cx| {
                    let origin = bounds.origin;
                    // Grid and axes, a set per range as they cross-fade.
                    for (r, opacity) in &axes {
                        let m = &models[*r];
                        let tick_style = TextStyle::new(cx, 11., muted().opacity(*opacity)).tabular();
                        for v in &m.ticks {
                            let y = y_px((v - m.lo) / (m.hi - m.lo), inner_h);
                            chart::rect(
                                window,
                                origin,
                                PAD_L,
                                y - 0.5,
                                width - PAD_R - PAD_L,
                                1.,
                                0.,
                                grid.opacity(*opacity),
                            );
                            let text = format_tick(*v);
                            chart::text(
                                window,
                                cx,
                                origin,
                                (PAD_L - 10., y),
                                &text,
                                Anchor::End,
                                Baseline::Middle,
                                &tick_style,
                            );
                        }
                        let len = m.points.len();
                        let label_style = TextStyle::new(cx, 11., muted().opacity(*opacity));
                        let labels = date_ticks(&m.points, width, calendar, format_axis_date.as_ref());
                        for (j, (idx, text)) in labels.iter().enumerate() {
                            let x = PAD_L
                                + if len > 1 {
                                    *idx as f32 / (len - 1) as f32
                                } else if calendar {
                                    0.5
                                } else {
                                    0.
                                } * iw;
                            let (edge, count) = if calendar { (*idx, len) } else { (j, labels.len()) };
                            let anchor = if edge == 0 {
                                Anchor::Start
                            } else if edge + 1 == count {
                                Anchor::End
                            } else {
                                Anchor::Middle
                            };
                            chart::text(
                                window,
                                cx,
                                origin,
                                (x, height - 6.),
                                text,
                                anchor,
                                Baseline::Alphabetic,
                                &label_style,
                            );
                        }
                    }

                    // The area and the line, revealed from the left.
                    let points: Vec<P> = (0..N)
                        .map(|k| (PAD_L + k as f32 / (N - 1) as f32 * iw, y_px(shown_values[k], inner_h)))
                        .collect();
                    let line = chart::flatten(points[0], &chart::catmull_rom(&points));
                    let clip_w = if reveal >= 0.999 { width } else { PAD_L + iw * reveal };
                    let clip = gpui::Bounds::new(origin, gpui::size(px(clip_w), px(height)));
                    window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                        let mut area = line.clone();
                        area.push((points[N - 1].0, bottom));
                        area.push((points[0].0, bottom));
                        chart::fill_polygon(
                            window,
                            origin,
                            &area,
                            linear_gradient(
                                180.,
                                linear_color_stop(ink.opacity(0.18), 0.),
                                linear_color_stop(ink.opacity(0.), 1.),
                            ),
                        );
                        chart::stroke_line(window, origin, &line, 2., ink);
                    });
                    // The dot at the front of the reveal: in over the first 2%, out over the last 4%.
                    let lead_opacity = if reveal < 0.02 {
                        reveal / 0.02
                    } else if reveal <= 0.96 {
                        1.
                    } else {
                        ((1. - reveal) / 0.04).max(0.)
                    };
                    if lead_opacity > 0. {
                        let lead = (PAD_L + iw * reveal, sample_y(&shown_values, reveal, inner_h));
                        chart::circle(window, origin, lead, 3.5, ink.opacity(lead_opacity), None);
                    }

                    if cross_opacity > 0. {
                        let o = cross_opacity;
                        chart::dashed_line(
                            window,
                            origin,
                            (cur_x, PAD_T - 6.),
                            (cur_x, bottom),
                            1.,
                            &[3., 3.],
                            ink.opacity(0.3 * o),
                        );
                        let dot = (cur_x, sample_y(&shown_values, (cur_x - PAD_L) / iw, inner_h));
                        chart::circle(
                            window,
                            origin,
                            dot,
                            4.5,
                            dot_fill.opacity(o),
                            Some((2., ink.opacity(o))),
                        );
                    }

                    window.set_cursor_style(CursorStyle::Crosshair, &hitbox);
                    let scrub = move |x: f32| -> usize {
                        let frac = ((x - PAD_L) / iw).clamp(0., 1.);
                        chart::js_round(frac as f64 * (len - 1) as f64) as usize
                    };
                    let set = |state: &gpui::Entity<AreaState>, next: Option<usize>, cx: &mut App| {
                        state.update(cx, |s, cx| {
                            if s.hover != next {
                                s.hover = next;
                                if let Some(next) = next {
                                    s.last_hover = next;
                                }
                                cx.notify();
                            }
                        })
                    };
                    let move_state = state.clone();
                    chart::on_pointer_move(window, &hitbox, bounds, move |local, _, _, cx| {
                        set(&move_state, local.map(|p| scrub(p.0)), cx)
                    });
                    let down_state = state.clone();
                    chart::on_pointer_down(window, &hitbox, bounds, move |local, _, _, cx| {
                        let Some(local) = local else {
                            set(&down_state, None, cx);
                            return;
                        };
                        set(&down_state, Some(scrub(local.0)), cx);
                    });
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        });

        let tip_x = (cur_x - TIP_W / 2.).clamp(0., (width - TIP_W).max(0.));
        let tooltip = (measured && width > 0.).then(|| {
            div()
                .absolute()
                .left(px(tip_x))
                .top_0()
                .w(px(TIP_W))
                .rounded(theme.rounded_lg())
                .border_1()
                .border_color(grid)
                .bg(dot_fill)
                .px_2p5()
                .py_1p5()
                .tw_shadow_sm()
                .opacity(cross_opacity)
                .child(
                    div()
                        .text_size(px(11.))
                        .line_height(relative(1.25))
                        .text_color(muted())
                        .child((self.format_date)(tip_point.date)),
                )
                .child(
                    div()
                        .tw_tabular_nums()
                        .tw_text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(chart::pick(&theme, NEUTRAL_900, NEUTRAL_50))
                        .child((self.format)(tip_point.value)),
                )
        });

        let focus = state.read(cx).focus.clone();
        let plot_shown = measured && width > 0.;
        // `outline-none` and no ring: only the page's outline, around the square `<svg>`.
        let focus_visible = plot_shown && focus::is_focus_visible(&focus, window, cx);
        let key_focus = focus.clone();
        let key_state = state.clone();
        div()
            .w_full()
            .line_height(relative(1.5))
            .child(header)
            .child(
                div()
                    .id(key(&id, "chart"))
                    .relative()
                    .h(px(height))
                    // The `<svg tabIndex={0}>` is there once the width is known.
                    .when(plot_shown, |el| el.track_focus(&focus))
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        chart::key_pressed(event, &key_focus, window, cx);
                        if focus::modified_move(&event.keystroke) {
                            return;
                        }
                        key_state.update(cx, |s, cx| {
                            let current = s.hover.unwrap_or(len - 1) as i64;
                            let next = match event.keystroke.key.as_str() {
                                "left" => Some((current - 1).clamp(0, len as i64 - 1) as usize),
                                "right" => Some((current + 1).clamp(0, len as i64 - 1) as usize),
                                "escape" => None,
                                _ => return,
                            };
                            if next.is_some() {
                                cx.stop_propagation();
                            }
                            s.hover = next;
                            if let Some(next) = next {
                                s.last_hover = next;
                            }
                            cx.notify();
                        });
                    })
                    .child(size_state.probe())
                    .children(plot)
                    .children(tooltip)
                    .children(chart::focus_outlines(focus_visible, px(0.), None, 1., &theme)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nice_scales_cover_the_data_with_round_ticks() {
        let (lo, hi, ticks) = nice_scale(9120., 12480., 4);
        // 3360 / 3 = 1120 rounds up to a step of 2000.
        assert_eq!((lo, hi), (8000., 14000.));
        assert_eq!(ticks, vec![8000., 10000., 12000., 14000.]);
    }

    #[test]
    fn splines_go_through_their_points() {
        let v = [1., 4., 2., 8.];
        assert_eq!(spline(&v, 0.), 1.);
        assert_eq!(spline(&v, 2.), 2.);
        assert_eq!(spline(&v, 3.), 8.);
        let model = build_model(&[("7D".into(), make_series(7, 11, 11800., 180., 900.))]);
        assert_eq!(model[0].ny.len(), N);
        assert!(model[0].ny.iter().all(|y| (-0.01..=1.01).contains(y)));
    }

    #[test]
    fn calendar_ticks_start_at_month_boundaries_and_skip_duplicates() {
        let points = make_series(90, 1, 10., 1., 1.);
        let labels = date_ticks(&points, 600., true, &axis_date);
        assert_eq!(
            labels,
            vec![
                (0, "Jul".to_owned()),
                (16, "Aug".to_owned()),
                (47, "Sep".to_owned()),
                (77, "Oct".to_owned())
            ]
        );
        assert_eq!(date_ticks(&points, 300., true, &axis_date).len(), 3);
        let repeated = |_: f64, _: usize, _: bool| "月".to_owned();
        assert_eq!(date_ticks(&points, 600., true, &repeated).len(), 1);
        assert_eq!(date_ticks(&points, 600., false, &repeated).len(), 5);
    }

    #[test]
    fn changes_can_favor_decreases_or_stay_neutral() {
        assert_eq!(favorable(None, 0.), Some(true));
        assert_eq!(favorable(Some(AreaGoodWhen::Up), 0.), None);
        assert_eq!(favorable(Some(AreaGoodWhen::Down), -0.25), Some(true));
        assert_eq!(favorable(Some(AreaGoodWhen::Neither), 0.25), None);
    }

    #[test]
    fn dates_read_as_easyui_writes_them() {
        let day = chart::days_from_civil(2026, 10, 13) as f64 * DAY_MS;
        assert_eq!(tip_date(day), "Oct 13, 2026");
        assert_eq!(axis_date(day, 7, false), "Tue");
        assert_eq!(axis_date(day, 30, true), "10/13");
        assert_eq!(axis_date(day, 30, false), "Oct 13");
        assert_eq!(axis_date(day, 365, false), "Oct");
    }
}
