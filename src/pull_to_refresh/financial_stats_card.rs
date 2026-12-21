//! EasyUI's `FinancialStatsCard`, the card [`super::PullToRefresh`] shows when given no children.

use std::rc::Rc;
use web_time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, ElementId, FontWeight, Hsla, IntoElement, MouseButton,
    ParentElement, PathBuilder, Pixels, Point, RenderOnce, SharedString, Styled, Window, canvas, div,
    linear_color_stop, linear_gradient, point, prelude::*, px, relative, rgb, rgba,
};

use crate::canvas_2d;
use crate::focus::{focus_ring, focus_visible, is_focus_visible, keyed_focus};
use crate::icon::{Icon, IconName};
use crate::layout;
use crate::layout::Measured;
use crate::motion::{self, Easing, Spring, Tween};
use crate::pointer::Pointer;
use crate::showcase::child_id;
use crate::tailwind::TailwindShadow;
use crate::tailwind::TailwindText;
use crate::tailwind::{
    BREAKPOINT_SM, NEUTRAL_100, NEUTRAL_200, NEUTRAL_300, NEUTRAL_400, NEUTRAL_500, NEUTRAL_800, NEUTRAL_900, WHITE,
};
use crate::text::{TrackedText, baseline, baseline_margins};
use crate::theme::{ActiveTheme, Theme, shadow};

/// A time range's figures and chart.
#[derive(Clone, Debug, PartialEq)]
pub struct FinancialDataPoint {
    /// The value, from which the scrubbed values are worked out.
    pub value: f64,
    /// The value as shown.
    pub display_value: SharedString,
    /// The change, as `+982.55 · 2.3%`; red when it starts with a minus sign.
    pub change: SharedString,
    /// What the change is over, as `today`.
    pub context: SharedString,
    /// The range's high.
    pub high: Option<SharedString>,
    /// The range's low.
    pub low: Option<SharedString>,
    /// The range's volume.
    pub volume: Option<SharedString>,
    /// The chart's values.
    pub points: Vec<f32>,
    /// When each value was, shown while scrubbing.
    pub timestamps: Vec<SharedString>,
}

fn data_point(
    value: f64,
    (display_value, change, context): (&'static str, &'static str, &'static str),
    (high, low, volume): (&'static str, &'static str, &'static str),
    points: &[f32],
    timestamps: &[&'static str],
) -> FinancialDataPoint {
    FinancialDataPoint {
        value,
        display_value: display_value.into(),
        change: change.into(),
        context: context.into(),
        high: Some(high.into()),
        low: Some(low.into()),
        volume: Some(volume.into()),
        points: points.to_vec(),
        timestamps: timestamps.iter().map(|&stamp| stamp.into()).collect(),
    }
}

/// EasyUI's figures for `1H`, `4H` and `1D`.
pub fn default_financial_data() -> Vec<(SharedString, FinancialDataPoint)> {
    vec![
        (
            "1H".into(),
            data_point(
                42318.5,
                ("$42,318.50", "+128.30 · 0.3%", "last hour"),
                ("$42,580.00", "$42,012.40", "$180.6M"),
                &[35., 38., 42., 40., 48., 46., 54., 52., 60., 68., 72., 75.],
                &[
                    "11:00 AM", "11:05 AM", "11:10 AM", "11:15 AM", "11:20 AM", "11:25 AM", "11:30 AM", "11:35 AM",
                    "11:40 AM", "11:45 AM", "11:50 AM", "12:00 PM",
                ],
            ),
        ),
        (
            "4H".into(),
            data_point(
                41742.85,
                ("$41,742.85", "+462.10 · 1.1%", "last 4 hrs"),
                ("$42,150.00", "$40,920.50", "$512.4M"),
                &[25., 28., 36., 32., 44., 42., 50., 48., 58., 64., 70., 78.],
                &[
                    "08:00 AM", "08:20 AM", "08:40 AM", "09:00 AM", "09:20 AM", "09:40 AM", "10:00 AM", "10:20 AM",
                    "10:40 AM", "11:00 AM", "11:30 AM", "12:00 PM",
                ],
            ),
        ),
        (
            "1D".into(),
            data_point(
                43128.4,
                ("$43,128.40", "+982.55 · 2.3%", "today"),
                ("$43,510.20", "$41,840.75", "$1.08B"),
                &[16., 20., 26., 24., 32., 36., 34., 52., 46., 60., 56., 62., 68., 80.],
                &[
                    "00:00", "02:00", "04:00", "06:00", "08:00", "10:00", "12:00", "14:00", "16:00", "18:00", "20:00",
                    "21:00", "22:00", "23:59",
                ],
            ),
        ),
    ]
}

/// `value` with thousands separators and two decimals, as `toLocaleString('en-US')` writes money.
pub fn format_money(value: f64) -> String {
    let cents = (value.abs() * 100.).round() as u64;
    let whole = (cents / 100).to_string();
    let mut grouped = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let sign = if value < 0. && cents > 0 { "-" } else { "" };
    format!("{sign}{grouped}.{:02}", cents % 100)
}

type Vec2 = (f32, f32);

/// EasyUI's smooth chart on a `width` × `height` grid: the points, and the Bézier segments (from, control, control,
/// to) through them, whose coordinates are rounded to tenths as EasyUI writes them into the path.
pub fn smooth_path(
    data: &[f32],
    width: f32,
    height: f32,
    padding_x: f32,
    padding_y: f32,
) -> (Vec<Vec2>, Vec<[Vec2; 4]>) {
    if data.len() < 2 {
        return (Vec::new(), Vec::new());
    }
    let min = data.iter().copied().fold(f32::MAX, f32::min);
    let max = data.iter().copied().fold(f32::MIN, f32::max);
    let range = if max - min == 0. { 1. } else { max - min };
    let points: Vec<Vec2> = data
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let x = padding_x + index as f32 / (data.len() - 1) as f32 * (width - padding_x * 2.);
            let y = height - padding_y - (value - min) / range * (height - padding_y * 2.);
            (x, y)
        })
        .collect();
    let tenth = |(x, y): Vec2| ((x * 10.).round() / 10., (y * 10.).round() / 10.);
    let segments = (0..points.len() - 1)
        .map(|i| {
            let p0 = points[i.saturating_sub(1)];
            let (p1, p2) = (points[i], points[i + 1]);
            let p3 = *points.get(i + 2).unwrap_or(&p2);
            let control_a = (p1.0 + (p2.0 - p0.0) / 6., p1.1 + (p2.1 - p0.1) / 6.);
            let control_b = (p2.0 - (p3.0 - p1.0) / 6., p2.1 - (p3.1 - p1.1) / 6.);
            [tenth(p1), tenth(control_a), tenth(control_b), tenth(p2)]
        })
        .collect();
    (points, segments)
}

/// The segments as a line of points close together.
fn flatten(segments: &[[Vec2; 4]]) -> Vec<Vec2> {
    const STEPS: usize = 16;
    let mut points = vec![segments[0][0]];
    for [a, b, c, d] in segments {
        for step in 1..=STEPS {
            let t = step as f32 / STEPS as f32;
            let u = 1. - t;
            let mix = |p: f32, q: f32, r: f32, s: f32| {
                u * u * u * p + 3. * u * u * t * q + 3. * u * t * t * r + t * t * t * s
            };
            points.push((mix(a.0, b.0, c.0, d.0), mix(a.1, b.1, c.1, d.1)));
        }
    }
    points
}

/// The first `fraction` of `line`'s length, as SVG's `pathLength`.
fn line_prefix(line: &[Vec2], fraction: f32) -> Vec<Vec2> {
    let lengths: Vec<f32> = line
        .windows(2)
        .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
        .collect();
    let mut remaining = lengths.iter().sum::<f32>() * fraction.clamp(0., 1.);
    let mut prefix = vec![line[0]];
    for (index, length) in lengths.iter().enumerate() {
        let (a, b) = (line[index], line[index + 1]);
        if remaining >= *length {
            prefix.push(b);
            remaining -= length;
        } else {
            let t = if *length > 0. { remaining / length } else { 0. };
            prefix.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
            break;
        }
    }
    prefix
}

/// What a card's button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FinancialAction {
    /// "Deposit".
    Deposit,
    /// "Transfer".
    Withdraw,
}

type OnRange = Rc<dyn Fn(&SharedString, &mut Window, &mut App) + 'static>;
type OnAction = Rc<dyn Fn(&FinancialAction, &mut Window, &mut App) + 'static>;

/// A card of an asset's value, its change, and a chart that can be scrubbed, with tabs for time ranges, the range's
/// high, low and volume, and optional buttons.
///
/// ```no_run
/// use egpui::FinancialStatsCard;
/// # fn view() -> impl gpui::IntoElement {
/// FinancialStatsCard::new("asset").show_actions(true)
/// # }
/// ```
#[derive(IntoElement)]
pub struct FinancialStatsCard {
    id: ElementId,
    main_value: Option<SharedString>,
    change: Option<SharedString>,
    context: Option<SharedString>,
    time_ranges: Vec<SharedString>,
    selected_time_range: Option<SharedString>,
    on_time_range_change: Option<OnRange>,
    data_map: Vec<(SharedString, FinancialDataPoint)>,
    is_refreshing: bool,
    show_metrics: bool,
    show_actions: bool,
    on_action_click: Option<OnAction>,
}

impl FinancialStatsCard {
    /// EasyUI's card with its figures, on `1D`.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            main_value: None,
            change: None,
            context: None,
            time_ranges: vec!["1H".into(), "4H".into(), "1D".into()],
            selected_time_range: None,
            on_time_range_change: None,
            data_map: default_financial_data(),
            is_refreshing: false,
            show_metrics: true,
            show_actions: false,
            on_action_click: None,
        }
    }

    /// The value, in place of the range's.
    pub fn main_value(mut self, value: impl Into<SharedString>) -> Self {
        self.main_value = Some(value.into());
        self
    }

    /// The change, in place of the range's.
    pub fn change(mut self, change: impl Into<SharedString>) -> Self {
        self.change = Some(change.into());
        self
    }

    /// What the change is over, in place of the range's.
    pub fn context(mut self, context: impl Into<SharedString>) -> Self {
        self.context = Some(context.into());
        self
    }

    /// The tabs' time ranges.
    pub fn time_ranges(mut self, ranges: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        self.time_ranges = ranges.into_iter().map(Into::into).collect();
        self
    }

    /// Sets the selected range, in place of the card's own.
    pub fn selected_time_range(mut self, range: impl Into<SharedString>) -> Self {
        self.selected_time_range = Some(range.into());
        self
    }

    /// Runs `handler` with the range whose tab is clicked.
    pub fn on_time_range_change(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_time_range_change = Some(Rc::new(handler));
        self
    }

    /// Each range's figures.
    pub fn data_map(mut self, data: impl IntoIterator<Item = (impl Into<SharedString>, FinancialDataPoint)>) -> Self {
        self.data_map = data.into_iter().map(|(range, point)| (range.into(), point)).collect();
        self
    }

    /// Pulses a ring around the chart's last point.
    pub fn is_refreshing(mut self, refreshing: bool) -> Self {
        self.is_refreshing = refreshing;
        self
    }

    /// Shows the high, low and volume.
    pub fn show_metrics(mut self, show: bool) -> Self {
        self.show_metrics = show;
        self
    }

    /// Shows "Deposit" and "Transfer".
    pub fn show_actions(mut self, show: bool) -> Self {
        self.show_actions = show;
        self
    }

    /// Runs `handler` when "Deposit" or "Transfer" is clicked.
    pub fn on_action_click(mut self, handler: impl Fn(&FinancialAction, &mut Window, &mut App) + 'static) -> Self {
        self.on_action_click = Some(Rc::new(handler));
        self
    }
}

/// A text that crossfades when it changes: the one shown, and the one leaving.
#[derive(Default)]
struct Swap {
    shown: Option<SharedString>,
    leaving: Option<SharedString>,
    changes: u32,
}

impl Swap {
    fn show(&mut self, text: &SharedString) {
        match &self.shown {
            Some(shown) if shown == text => {}
            Some(_) => {
                self.leaving = self.shown.replace(text.clone());
                self.changes += 1;
            }
            None => self.shown = Some(text.clone()),
        }
    }
}

#[derive(Default)]
struct CardState {
    range: Option<SharedString>,
    scrub: Option<usize>,
    chart: Bounds<Pixels>,
    main: Swap,
    change: Swap,
    tabs_width: Pixels,
    refreshing_since: Option<Instant>,
}

const SWAP_EASE: Easing = Easing::CubicBezier(0.16, 1., 0.3, 1.);

impl RenderOnce for FinancialStatsCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let id = self.id.clone();
        let sm = window.viewport_size().width >= BREAKPOINT_SM;
        let state = window.use_keyed_state(id.clone(), cx, |_, _| CardState::default());
        let active: SharedString = self
            .selected_time_range
            .clone()
            .or_else(|| state.read(cx).range.clone())
            .unwrap_or("1D".into());
        let data = self
            .data_map
            .iter()
            .find(|(range, _)| *range == active)
            .map(|(_, data)| data.clone())
            .unwrap_or_else(|| default_financial_data().remove(2).1);
        let (points, segments) = smooth_path(&data.points, 320., 110., 12., 14.);
        let scrub = state.read(cx).scrub.filter(|index| *index < points.len());

        let mut display_main = self.main_value.clone().unwrap_or(data.display_value.clone());
        let display_change = self.change.clone().unwrap_or(data.change.clone());
        let display_context = scrub
            .and_then(|index| data.timestamps.get(index).cloned())
            .or(self.context.clone())
            .unwrap_or(data.context.clone());
        if let Some(index) = scrub {
            let min = data.points.iter().copied().fold(f32::MAX, f32::min);
            let max = data.points.iter().copied().fold(f32::MIN, f32::max);
            let span = if max - min == 0. { 1. } else { max - min };
            let share = ((data.points[index] - min) / span) as f64;
            display_main = format!("${}", format_money(data.value * (0.98 + share * 0.04))).into();
        }
        let negative = display_change.starts_with('−') || display_change.starts_with('-');
        let (trend_stroke, trend_fill): (Hsla, Hsla) = if negative {
            (rgb(0xef4444).into(), rgb(0xef4444).into())
        } else {
            (rgb(0xe5e5e5).into(), rgb(0xa3a3a3).into())
        };

        let refreshing = self.is_refreshing;
        let (main_changes, main_leaving, change_changes, refreshing_since) = state.update(cx, |state, _| {
            state.main.show(&display_main);
            state.change.show(&display_change);
            match (refreshing, state.refreshing_since) {
                (true, None) => state.refreshing_since = Some(Instant::now()),
                (false, Some(_)) => state.refreshing_since = None,
                _ => {}
            }
            (
                state.main.changes,
                state.main.leaving.clone(),
                state.change.changes,
                state.refreshing_since,
            )
        });

        let hex = |value: u32| Hsla::from(rgb(value));
        let split = |text: &SharedString| -> (String, String) {
            let mut parts = text.split('.');
            match (parts.next(), parts.next()) {
                (Some(integer), Some(decimal)) => (integer.to_string(), decimal.to_string()),
                _ => (text.to_string(), "00".to_string()),
            }
        };
        // The whole part and the cents on one baseline (`items-baseline`): GPUI aligns the bottoms, so they are
        // aligned at the top with these margins.
        let (integer_size, decimal_size) = if sm { (38., 26.) } else { (34., 24.) };
        let [integer_top, decimal_top] = baseline_margins([
            baseline(integer_size, integer_size),
            baseline(decimal_size, decimal_size),
        ]);
        let value_text = |text: &SharedString| {
            let (integer, decimal) = split(text);
            div()
                .flex()
                .items_start()
                .child(
                    div()
                        .mt(integer_top)
                        .text_size(px(integer_size))
                        .font_weight(FontWeight::BOLD)
                        .line_height(relative(1.))
                        .text_color(if dark { hex(WHITE) } else { hex(NEUTRAL_900) })
                        .child(TrackedText::new(integer, -0.03)),
                )
                .when(!decimal.is_empty(), |value| {
                    value.child(
                        div()
                            .mt(decimal_top)
                            .text_size(px(decimal_size))
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_height(relative(1.))
                            .ml_0p5()
                            .text_color(if dark { hex(0x8a8a8a) } else { hex(NEUTRAL_400) })
                            .child(TrackedText::new(format!(".{decimal}"), -0.02)),
                    )
                })
        };
        let swap = Animation::new(Duration::from_millis(180)).with_easing(|t| SWAP_EASE.apply(t));
        let main_entering = value_text(&display_main);
        let main_entering: AnyElement = if main_changes == 0 {
            main_entering.into_any_element()
        } else {
            main_entering
                .relative()
                .with_animation(
                    child_id(&id, format!("main-in-{main_changes}")),
                    swap.clone(),
                    |value, t| value.top(px(3. * (1. - t))).opacity(t),
                )
                .into_any_element()
        };
        let main_leaving = main_leaving.filter(|_| main_changes > 0).map(|leaving| {
            value_text(&leaving).absolute().left_0().bottom_0().with_animation(
                child_id(&id, format!("main-out-{main_changes}")),
                swap.clone(),
                |value, t| value.top(px(-3. * t)).opacity(1. - t),
            )
        });
        let change_text = div()
            .font_weight(FontWeight::MEDIUM)
            .text_color(if negative { hex(0xef4444) } else { hex(0xe5e5e5) })
            .child(TrackedText::new(display_change.clone(), -0.025));
        let change_text: AnyElement = if change_changes == 0 {
            change_text.into_any_element()
        } else {
            change_text
                .with_animation(
                    child_id(&id, format!("change-{change_changes}")),
                    Animation::new(Duration::from_millis(180)).with_easing(|t| Easing::EASE_IN_OUT.apply(t)),
                    |change, t| change.opacity(motion::lerp(0.4, 1., t)),
                )
                .into_any_element()
        };
        let header = div()
            .flex()
            .flex_col()
            .items_start()
            .gap_1()
            .mb_2()
            .child(
                div()
                    .relative()
                    .flex()
                    .items_baseline()
                    .overflow_hidden()
                    .child(main_entering)
                    .children(main_leaving),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .line_height(relative(1.))
                    .child(change_text)
                    .child(
                        div()
                            .font_weight(FontWeight::NORMAL)
                            .text_color(if dark { hex(0x6f6f6f) } else { hex(NEUTRAL_500) })
                            .child(display_context),
                    ),
            );

        // The chart.
        let area_shown = motion::animate_from(
            window,
            cx,
            child_id(&id, format!("area-{active}")),
            0.,
            1.,
            Tween::ease_in_out(0.4),
        );
        let drawn = motion::animate_from(
            window,
            cx,
            child_id(&id, format!("path-{active}-{display_main}")),
            0.,
            1.,
            Tween::new(0.5, SWAP_EASE),
        );
        let dot_shown = motion::animate_from(
            window,
            cx,
            child_id(&id, format!("point-{active}-{scrub:?}")),
            0.,
            1.,
            Spring::SNAPPY,
        );
        let pulse = refreshing_since.map(|since| {
            window.request_animation_frame();
            Easing::EASE_OUT.apply(since.elapsed().as_secs_f32().fract())
        });
        let active_point = scrub.map(|index| points[index]).or(points.last().copied());
        let dot_fill: Hsla = if dark { hex(0x161616) } else { hex(WHITE) };
        let count = points.len();
        let chart_state = state.clone();
        let chart = canvas(
            move |bounds, _, cx| chart_state.update(cx, |state, _| state.chart = bounds),
            move |bounds, _, window, _| {
                if segments.is_empty() {
                    return;
                }
                let (sx, sy) = (bounds.size.width / px(320.), bounds.size.height / px(110.));
                let unit = (sx + sy) / 2.;
                let at = |(x, y): Vec2| point(bounds.origin.x + px(x * sx), bounds.origin.y + px(y * sy));
                let line = flatten(&segments);
                let top = line.iter().map(|p| p.1).fold(f32::MAX, f32::min);
                let mut area = PathBuilder::fill();
                area.move_to(at(line[0]));
                for p in &line[1..] {
                    area.line_to(at(*p));
                }
                area.line_to(at((line[line.len() - 1].0, 110.)));
                area.line_to(at((line[0].0, 110.)));
                area.close();
                if top < 110.
                    && let Ok(area) = area.build()
                {
                    window.paint_path(
                        area,
                        linear_gradient(
                            180.,
                            linear_color_stop(trend_fill.opacity(0.14 * area_shown), 0.),
                            linear_color_stop(trend_fill.opacity(0.), 1.),
                        ),
                    );
                }
                let drawn_line: Vec<Point<Pixels>> =
                    line_prefix(&line, 0.3 + 0.7 * drawn).into_iter().map(at).collect();
                let opacity = 0.6 + 0.4 * drawn;
                // The glow: `feGaussianBlur stdDeviation="2.5"` under the line, as wider, fainter lines.
                for (grow, alpha) in [(8., 0.06), (5., 0.1), (2., 0.16)] {
                    stroke_line(
                        window,
                        &drawn_line,
                        px((2.5 + grow) * unit),
                        trend_stroke.opacity(alpha * opacity),
                    );
                }
                stroke_line(window, &drawn_line, px(2.5 * unit), trend_stroke.opacity(opacity));
                if let Some(index) = scrub {
                    let x = points[index].0;
                    let mut guide = PathBuilder::stroke(px(1.2 * unit)).dash_array(&[px(3. * unit), px(3. * unit)]);
                    guide.move_to(at((x, 0.)));
                    guide.line_to(at((x, 110.)));
                    if let Ok(guide) = guide.build() {
                        window.paint_path(guide, rgba(0xe5e5e559));
                    }
                }
                if let Some(center) = active_point {
                    let center = at(center);
                    if let Some(t) = pulse {
                        let radius = px(9. * motion::lerp(0.7, 1.7, t) * unit);
                        let ring: Vec<Point<Pixels>> = (0..48)
                            .map(|step| {
                                let angle = step as f32 / 48. * std::f32::consts::TAU;
                                point(center.x + radius * angle.cos(), center.y + radius * angle.sin())
                            })
                            .collect();
                        let mut path = PathBuilder::stroke(px(1.5 * unit));
                        path.add_polygon(&ring, true);
                        if let Ok(path) = path.build() {
                            window.paint_path(path, trend_stroke.opacity(motion::lerp(0.9, 0., t)));
                        }
                    }
                    let radius = if scrub.is_some() { 6. } else { 5.5 } * dot_shown * unit;
                    let alpha = dot_shown.clamp(0., 1.);
                    canvas_2d::circle(
                        window,
                        center,
                        f32::from(px(radius + 1.2 * unit)),
                        trend_stroke.opacity(alpha),
                    );
                    canvas_2d::circle(
                        window,
                        center,
                        f32::from(px((radius - 1.2 * unit).max(0.))),
                        dot_fill.opacity(alpha),
                    );
                }
            },
        )
        .size_full();
        let scrubbing = state.clone();
        let left = state.clone();
        let chart = div()
            .id(child_id(&id, "chart"))
            .relative()
            .w_full()
            .h(px(116.))
            .my_2()
            .cursor_crosshair()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_move(move |event, _, cx| {
                scrubbing.update(cx, |state, cx| {
                    let bounds = state.chart;
                    if count == 0 || bounds.size.width <= px(0.) {
                        return;
                    }
                    let x = (event.position.x - bounds.origin.x).clamp(px(0.), bounds.size.width);
                    let index = ((x / bounds.size.width) * (count - 1) as f32).round() as usize;
                    if state.scrub != Some(index.min(count - 1)) {
                        state.scrub = Some(index.min(count - 1));
                        cx.notify();
                    }
                })
            })
            .on_hover(move |hovered, _, cx| {
                if !*hovered {
                    left.update(cx, |state, cx| {
                        state.scrub = None;
                        cx.notify();
                    })
                }
            })
            .child(chart);

        // The tabs, with a pill that moves to the selected one.
        let ranges = self.time_ranges.clone();
        let selected = ranges.iter().position(|range| *range == active);
        let pill_at = motion::animate(
            window,
            cx,
            child_id(&id, "pill"),
            selected.unwrap_or(0) as f32,
            Spring::SNAPPY,
        );
        let tabs_width = state.read(cx).tabs_width;
        let gap = px(8.);
        let count = ranges.len().max(1) as f32;
        let tab_width = (tabs_width - gap * (count - 1.)) / count;
        let pill = selected.map(|_| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left((tab_width + gap) * pill_at)
                .w(tab_width)
                .rounded_full()
                .bg(if dark { hex(0x282828) } else { hex(NEUTRAL_100) })
                .border_1()
                .border_color(if dark {
                    hex(0x383838)
                } else {
                    hex(NEUTRAL_300).opacity(0.8)
                })
                .tw_shadow_xs()
        });
        let tabs: Vec<AnyElement> = ranges
            .iter()
            .map(|range| {
                let key = child_id(&id, format!("tab-{range}"));
                let pointer = Pointer::new(window, cx, child_id(&key, "pointer"));
                let focus = keyed_focus(window, cx, child_id(&key, "focus"), true);
                let focus_shown = is_focus_visible(&focus, window, cx);
                let is_selected = *range == active;
                let (rest, hover, chosen) = if dark {
                    (hex(0x737373), theme.text_secondary, hex(WHITE))
                } else {
                    (hex(NEUTRAL_500), hex(NEUTRAL_900), hex(NEUTRAL_900))
                };
                let shade = motion::animate(
                    window,
                    cx,
                    child_id(&key, "shade"),
                    if is_selected {
                        2.
                    } else if pointer.hovered {
                        1.
                    } else {
                        0.
                    },
                    Tween::TAILWIND,
                );
                let color = if shade <= 1. {
                    motion::mix_css(rest, hover, shade)
                } else {
                    motion::mix_css(hover, chosen, shade - 1.)
                };
                let state = state.clone();
                let on_change = self.on_time_range_change.clone();
                let controlled = self.selected_time_range.is_some();
                let range = range.clone();
                let tab = div()
                    .id(key)
                    .relative()
                    .flex_1()
                    .flex()
                    .justify_center()
                    .py_1p5()
                    .px_3()
                    .rounded_full()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color)
                    .cursor_pointer()
                    .track_focus(&focus)
                    // The press starts no pull; it focuses the tab, as GPUI's own focusing on a press is skipped.
                    .on_mouse_down(MouseButton::Left, {
                        let focus = focus.clone();
                        move |_, window, cx| {
                            window.focus(&focus, cx);
                            cx.stop_propagation();
                        }
                    })
                    .on_click({
                        let range = range.clone();
                        move |_, window, cx| {
                            state.update(cx, |state, cx| {
                                state.scrub = None;
                                if !controlled {
                                    state.range = Some(range.clone());
                                }
                                cx.notify();
                            });
                            if let Some(on_change) = &on_change {
                                on_change(&range, window, cx);
                            }
                        }
                    })
                    .child(TrackedText::new(range, 0.025))
                    // `focus-ring outline-none`
                    .when(focus_shown, |tab| tab.child(focus_ring(px(9999.), theme.accent_ring)));
                pointer.track(tab).into_any_element()
            })
            .collect();
        let measure = state.clone();
        let tab_row = div()
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .gap(gap)
            .mt_2()
            .pt_1()
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex()
                    .gap(gap)
                    .children(pill)
                    .children(tabs)
                    .child(layout::write_bounds(&measure, |state, bounds| {
                        layout::set(&mut state.tabs_width, bounds.size.width)
                    })),
            );

        let metrics = self.show_metrics.then(|| {
            let metric = |label: &'static str, value: SharedString| {
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if dark { hex(NEUTRAL_500) } else { hex(NEUTRAL_400) })
                            .child(TrackedText::new(label, 0.05)),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .mt_0p5()
                            .text_color(if dark { hex(NEUTRAL_200) } else { hex(NEUTRAL_800) })
                            .child(value),
                    )
            };
            div()
                .grid()
                .grid_cols(3)
                .gap_2()
                .mt_3()
                .pt_3()
                .border_t_1()
                .border_color(if dark { hex(0x242424) } else { hex(NEUTRAL_100) })
                .child(metric("24H HIGH", data.high.clone().unwrap_or("$59,140.00".into())))
                .child(metric("24H LOW", data.low.clone().unwrap_or("$57,410.80".into())))
                .child(metric("VOLUME", data.volume.clone().unwrap_or("$1.42B".into())))
        });

        let actions = self.show_actions.then(|| {
            let deposit = action_button(
                window,
                cx,
                child_id(&id, "deposit"),
                FinancialAction::Deposit,
                self.on_action_click.clone(),
                &theme,
            );
            let withdraw = action_button(
                window,
                cx,
                child_id(&id, "withdraw"),
                FinancialAction::Withdraw,
                self.on_action_click.clone(),
                &theme,
            );
            div()
                .flex()
                .items_center()
                .gap_2()
                .mt(px(14.))
                .pt_2()
                .child(deposit)
                .child(withdraw)
        });

        let shadows = if dark {
            vec![
                shadow(0., 16., 40., 0., rgba(0x0000008c).into()),
                shadow(0., 2., 8., 0., rgba(0x0000004d).into()),
            ]
        } else {
            vec![
                shadow(0., 12., 36., 0., rgba(0x0000000f).into()),
                shadow(0., 2., 8., 0., rgba(0x00000008).into()),
            ]
        };
        div()
            .relative()
            .w_full()
            .max_w(px(360.))
            .rounded(px(28.))
            .bg(if dark { theme.surface_raised } else { hex(WHITE) })
            .border_1()
            .border_color(if dark {
                hex(0x262626)
            } else {
                hex(NEUTRAL_200).opacity(0.8)
            })
            .p(px(if sm { 24. } else { 20. }))
            .text_color(if dark { theme.text_primary } else { hex(NEUTRAL_900) })
            .shadow(shadows)
            .overflow_hidden()
            .child(header)
            .child(chart)
            .child(tab_row)
            .children(metrics)
            .children(actions)
    }
}

/// Strokes `line` with round ends.
fn stroke_line(window: &mut Window, line: &[Point<Pixels>], width: Pixels, color: Hsla) {
    if line.len() < 2 {
        return;
    }
    let mut path = PathBuilder::stroke(width);
    path.add_polygon(line, false);
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
    canvas_2d::circle(window, line[0], f32::from(width / 2.), color);
    canvas_2d::circle(window, line[line.len() - 1], f32::from(width / 2.), color);
}

fn action_button(
    window: &mut Window,
    cx: &mut App,
    key: ElementId,
    action: FinancialAction,
    on_click: Option<OnAction>,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let dark = theme.is_dark();
    let hex = |value: u32| Hsla::from(rgb(value));
    let pointer = Pointer::new(window, cx, child_id(&key, "pointer"));
    let ground = Measured::new(window, cx, child_id(&key, "size"));
    let focus = keyed_focus(window, cx, child_id(&key, "focus"), true);
    let focus_shown = is_focus_visible(&focus, window, cx);
    let hovered = motion::animate(
        window,
        cx,
        child_id(&key, "hover"),
        if pointer.hovered { 1. } else { 0. },
        Tween::TAILWIND,
    );
    let scale = pointer.scale(window, cx, child_id(&key, "scale"), 1., 0.98, Tween::TAILWIND);
    let (rest, hover, text, border, icon, label) = match (action, dark) {
        (FinancialAction::Deposit, true) => (
            hex(WHITE),
            hex(NEUTRAL_100),
            hex(NEUTRAL_900),
            None,
            IconName::ArrowDownLeft,
            "Deposit",
        ),
        (FinancialAction::Deposit, false) => (
            hex(NEUTRAL_900),
            hex(NEUTRAL_800),
            hex(WHITE),
            None,
            IconName::ArrowDownLeft,
            "Deposit",
        ),
        (_, true) => (
            hex(0x252525),
            hex(0x303030),
            hex(NEUTRAL_200),
            Some(hex(0x353535)),
            IconName::ArrowUpRight,
            "Transfer",
        ),
        (_, false) => (
            hex(NEUTRAL_100),
            hex(NEUTRAL_200),
            hex(NEUTRAL_800),
            Some(hex(NEUTRAL_200).opacity(0.8)),
            IconName::ArrowUpRight,
            "Transfer",
        ),
    };
    let grow = ground.bounds_or_default(cx).size.height * (scale - 1.) / 2.;
    let button = div()
        .id(key)
        .relative()
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .gap_1p5()
        .py(px(8.) + grow)
        .my(-grow)
        .px_3()
        .rounded(theme.rounded_xl())
        .tw_text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .bg(motion::mix_css(rest, hover, hovered))
        .text_color(text)
        .when(action == FinancialAction::Deposit, |button| button.tw_shadow_xs())
        .when_some(border, |button, border| button.border_1().border_color(border))
        .cursor_pointer()
        .track_focus(&focus)
        // The press starts no pull; it focuses the button, as GPUI's own focusing on a press is skipped.
        .on_mouse_down(MouseButton::Left, {
            let focus = focus.clone();
            move |_, window, cx| {
                window.focus(&focus, cx);
                cx.stop_propagation();
            }
        })
        .on_click(move |_, window, cx| {
            if let Some(on_click) = &on_click {
                on_click(&action, window, cx);
            }
        })
        .child(Icon::new(icon).size(px(14.)).color(text))
        .child(label)
        // The page's `:focus-visible` outline.
        .when(focus_shown, |button| {
            button.child(focus_visible(theme.rounded_xl(), theme.indicator_active))
        });
    pointer.track(button).child(ground.probe())
}

#[cfg(test)]
mod tests {
    use super::{format_money, line_prefix, smooth_path};

    #[test]
    fn writes_money_as_en_us() {
        assert_eq!(format_money(43128.4), "43,128.40");
        assert_eq!(format_money(980.125), "980.13");
        assert_eq!(format_money(1234567.0), "1,234,567.00");
    }

    #[test]
    fn spans_the_chart_inside_its_padding() {
        let (points, segments) = smooth_path(&[10., 20., 30.], 320., 110., 12., 14.);
        assert_eq!(points[0], (12., 96.));
        assert_eq!(points[2], (308., 14.));
        assert_eq!(segments.len(), 2);
        // The first control point leans a sixth of the way to the next point.
        assert_eq!(segments[0][1], (36.7, 89.2));
    }

    #[test]
    fn cuts_a_line_at_a_share_of_its_length() {
        let prefix = line_prefix(&[(0., 0.), (10., 0.), (10., 10.)], 0.75);
        assert_eq!(prefix.last(), Some(&(10., 5.)));
    }
}
