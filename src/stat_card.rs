//! EasyUI's Stat Card (<https://easyui.site/components/stat-card>): [`StatCard`] and [`StatGrid`].
//!
//! # EasyUI との違い
//!
//! - A caller may omit the period and the space reserved for a missing sparkline.
//! - The sparkline is drawn on GPUI's `canvas`; its `pathLength` entrance draws the first part of the line by length.
//! - The number's `tracking-[-0.035em]`: GPUI has no letter spacing, so it is drawn by `text::TrackedText`, which paints each glyph after the spacing of the characters before it.
//! - The card's `overflow-hidden` clips the sparkline to the card's round corners. GPUI clips to a square, so the area
//!   and the line are cut along the corners' curves (`chart::area_in_rounded_bottom`), and the dots that cross them
//!   are drawn as polygons cut the same way (`chart::circle_in_rounded_box`).
//! - [`StatGrid`] measures its width and picks the number of columns that `repeat(auto-fit, minmax(min(100%, 210px),
//!   1fr))` gives (GPUI's grid has no `auto-fit`).
//! - `role="group"`, the `aria-label`s, the live region and `className` are left out: EGPUI fills no accessibility
//!   tree.
//! - `prefers-reduced-motion` is not read: turn the motion off with [`StatCard::animated`].

use std::rc::Rc;

use gpui::{
    AnyElement, AnyView, App, Bounds, BoxShadow, ElementId, FocusHandle, FontWeight, Hsla, IntoElement, KeyDownEvent,
    MouseButton, ParentElement, PathBuilder, Pixels, RenderOnce, SharedString, Styled, Window, canvas, div,
    linear_color_stop, linear_gradient, point, prelude::*, px, relative,
};

use crate::chart::{self, EASE_OUT, P, card_ground, card_shadow, chart_color, key, muted, pct_text};
use crate::focus;
use crate::layout::Measured;
use crate::motion::{self, Easing, Spring, Tween};
use crate::tailwind::TailwindText;
use crate::tailwind::{EMERALD_400, EMERALD_500, EMERALD_600, NEUTRAL_50, NEUTRAL_900, ROSE_400, ROSE_500, ROSE_600};
use crate::text;
use crate::theme::{ActiveTheme, Theme};
use crate::truncate::TruncatedText;

/// Which way is good news for a [`StatCard`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum GoodWhen {
    /// Rising is good (revenue, users).
    #[default]
    Up,
    /// Falling is good (churn, latency, costs).
    Down,
}

type Format = Rc<dyn Fn(f64) -> String>;
type Tooltip = Box<dyn Fn(&mut Window, &mut App) -> AnyView + 'static>;
type MetricsEdit = Box<dyn Fn(&mut StatCardMetrics)>;
type ColorsEdit = Box<dyn Fn(&mut StatCardColors)>;
type MotionEdit = Box<dyn Fn(&mut StatCardMotion)>;

/// The sizes of a [`StatCard`], in px, as [`StatCard::metrics`] gets them.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct StatCardMetrics {
    /// The size of the value.
    pub value_size: f32,
    /// Between the label and the pill.
    pub header_gap: f32,
    /// Whether the pill goes under a label too long to share its line, rather than the label being cut.
    pub wrap_header: bool,
    /// The radius of the dot at the latest point.
    pub latest_radius: f32,
    /// The width of the card-colored ring around that dot.
    pub latest_ring: f32,
    /// How opaque the area under the line is at its top.
    pub area_opacity: f32,
    /// The width of the focus ring around the card.
    pub focus_ring_width: f32,
    /// How far out of the card its focus ring is.
    pub focus_ring_offset: f32,
}

impl Default for StatCardMetrics {
    fn default() -> Self {
        Self {
            value_size: 30.,
            header_gap: 12.,
            wrap_header: false,
            latest_radius: 3.5,
            latest_ring: 0.,
            area_opacity: 0.28,
            focus_ring_width: 2.,
            focus_ring_offset: 2.,
        }
    }
}

/// The colors of a [`StatCard`], as [`StatCard::colors`] gets them. The chart's is [`StatCard::color`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct StatCardColors {
    /// The card's ground, which also rings the chart's dots.
    pub background: Hsla,
    /// The card's shadows.
    pub shadow: Vec<BoxShadow>,
    /// The text that sets no color of its own.
    pub text: Hsla,
    /// The label.
    pub label: Hsla,
    /// The value.
    pub value: Hsla,
    /// The line under the value.
    pub sub: Hsla,
    /// The pill of a change for the better.
    pub good: Hsla,
    /// That pill's ground.
    pub good_background: Hsla,
    /// The pill of a change for the worse.
    pub bad: Hsla,
    /// That pill's ground.
    pub bad_background: Hsla,
    /// The pill of no change.
    pub flat: Hsla,
    /// That pill's ground.
    pub flat_background: Hsla,
    /// The line through the point being read.
    pub cursor_line: Hsla,
    /// The ring around a card that a key has the focus on.
    pub focus_ring: Hsla,
}

/// The motion of a [`StatCard`]'s chart, as [`StatCard::motion`] gets it.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct StatCardMotion {
    /// The easing of the area fading in.
    pub area_ease: Easing,
    /// The cursor appearing and going.
    pub cursor_fade: Tween,
}

impl Default for StatCardMotion {
    fn default() -> Self {
        Self {
            area_ease: Easing::EASE_IN_OUT,
            cursor_fade: Tween::ease_in_out(0.12),
        }
    }
}

/// A KPI tile: a number that counts up, the change in a pill, and a sparkline to scrub through.
///
/// ```no_run
/// use egpui::StatCard;
/// # fn view() -> impl gpui::IntoElement {
/// StatCard::new("revenue", "Revenue", 48200.).trend(vec![41000., 43500., 48200.]).previous(41000.)
/// # }
/// ```
#[derive(IntoElement)]
pub struct StatCard {
    id: ElementId,
    label: SharedString,
    value: f64,
    trend: Vec<f64>,
    trend_labels: Option<Vec<SharedString>>,
    previous: Option<f64>,
    delta: Option<f64>,
    good_when: GoodWhen,
    period: Option<SharedString>,
    reserve_sparkline: bool,
    format: Format,
    color: Hsla,
    animated: bool,
    keep_on_press_outside: bool,
    tabular_value: bool,
    corner_ground: Option<Hsla>,
    leading: Option<AnyElement>,
    footer: Option<AnyElement>,
    fill: bool,
    delta_pill: bool,
    delta_tooltip: Option<Tooltip>,
    pulse: bool,
    dashed_cursor: bool,
    focus: Option<FocusHandle>,
    metrics: Option<MetricsEdit>,
    colors: Option<ColorsEdit>,
    motion: Option<MotionEdit>,
}

impl StatCard {
    /// A tile for `label` showing `value`, with no sparkline yet.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, value: f64) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            value,
            trend: Vec::new(),
            trend_labels: None,
            previous: None,
            delta: None,
            good_when: GoodWhen::default(),
            period: Some("vs previous period".into()),
            reserve_sparkline: true,
            format: Rc::new(chart::full_format),
            color: chart_color(0),
            animated: true,
            keep_on_press_outside: false,
            tabular_value: true,
            corner_ground: None,
            leading: None,
            footer: None,
            fill: false,
            delta_pill: true,
            delta_tooltip: None,
            pulse: true,
            dashed_cursor: true,
            focus: None,
            metrics: None,
            colors: None,
            motion: None,
        }
    }

    /// The sparkline's points, oldest first.
    pub fn trend(mut self, trend: Vec<f64>) -> Self {
        self.trend = trend;
        self
    }

    /// The name of each point, shown while scrubbing (`Oct 12`).
    pub fn trend_labels(mut self, labels: Vec<SharedString>) -> Self {
        self.trend_labels = Some(labels);
        self
    }

    /// The previous period's value: the change is worked out from it.
    pub fn previous(mut self, previous: f64) -> Self {
        self.previous = Some(previous);
        self
    }

    /// The change in percent, given directly.
    pub fn delta(mut self, delta: f64) -> Self {
        self.delta = Some(delta);
        self
    }

    /// Which way is good news.
    pub fn good_when(mut self, good_when: GoodWhen) -> Self {
        self.good_when = good_when;
        self
    }

    /// The line under the number (`vs previous period` by default).
    pub fn period(mut self, period: impl Into<SharedString>) -> Self {
        self.period = Some(period.into());
        self
    }

    /// Omit the line under the number except when a trend point is selected.
    pub fn without_period(mut self) -> Self {
        self.period = None;
        self
    }

    /// Keep room for a missing sparkline (the default). A supplied footer still takes its place.
    pub fn reserve_sparkline(mut self, reserve: bool) -> Self {
        self.reserve_sparkline = reserve;
        self
    }

    /// How the number is written (`1,234.5` by default).
    pub fn format(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format = Rc::new(format);
        self
    }

    /// The sparkline's color.
    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = color.into();
        self
    }

    /// Whether the number counts up and the line draws itself when first shown (by default they do).
    pub fn animated(mut self, animated: bool) -> Self {
        self.animated = animated;
        self
    }

    /// Whether the digits of the number all take the same width (`tabular-nums`, `true` by default).
    pub fn tabular_value(mut self, tabular: bool) -> Self {
        self.tabular_value = tabular;
        self
    }

    /// The color of what is behind the card. With it, the line and the area under it are drawn whole, and this color
    /// is painted over what lies outside the card's round bottom corners, in place of their shapes being cut along the
    /// corners' curves.
    pub fn corner_ground(mut self, ground: impl Into<Hsla>) -> Self {
        self.corner_ground = Some(ground.into());
        self
    }

    /// Whether the point chosen on the line stays as the mouse is pressed outside the card (`false` by default). It
    /// still goes as the card loses the focus, and as the pointer leaves it.
    pub fn keep_on_press_outside(mut self, keep: bool) -> Self {
        self.keep_on_press_outside = keep;
        self
    }

    /// An element before the label: an icon, for one.
    pub fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading = Some(element.into_any_element());
        self
    }

    /// An element at the card's foot, in place of the chart when the trend has no two points: a meter, for one.
    pub fn footer(mut self, element: impl IntoElement) -> Self {
        self.footer = Some(element.into_any_element());
        self
    }

    /// Whether the card fills its parent: as wide, as tall when the parent is a column, with the chart or the
    /// footer at its foot.
    pub fn fill(mut self, fill: bool) -> Self {
        self.fill = fill;
        self
    }

    /// Whether the pill with the change is shown (it is by default).
    pub fn delta_pill(mut self, delta_pill: bool) -> Self {
        self.delta_pill = delta_pill;
        self
    }

    /// The tooltip of the pill, as GPUI's `tooltip` takes it.
    pub fn delta_tooltip(mut self, build: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.delta_tooltip = Some(Box::new(build));
        self
    }

    /// Whether a ring pulses out of the latest point (it does by default, while the card is animated).
    pub fn pulse(mut self, pulse: bool) -> Self {
        self.pulse = pulse;
        self
    }

    /// Whether the line through the point being read is dashed (it is by default).
    pub fn dashed_cursor(mut self, dashed: bool) -> Self {
        self.dashed_cursor = dashed;
        self
    }

    /// The focus handle of the card, to focus it or to scroll to it, in place of one of its own.
    pub fn focus_handle(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    /// Changes the card's sizes.
    pub fn metrics(mut self, edit: impl Fn(&mut StatCardMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }

    /// Changes the theme's colors of the card.
    pub fn colors(mut self, edit: impl Fn(&mut StatCardColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes the motion of the chart.
    pub fn motion(mut self, edit: impl Fn(&mut StatCardMotion) + 'static) -> Self {
        self.motion = Some(Box::new(edit));
        self
    }

    fn resolved(&self, theme: &Theme) -> (StatCardMetrics, StatCardColors, StatCardMotion) {
        let mut metrics = StatCardMetrics::default();
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        let dark = theme.is_dark();
        let mut colors = StatCardColors {
            background: card_ground(theme),
            shadow: card_shadow(18., 36., -28., 0.2),
            text: chart::body(theme),
            label: muted(),
            value: chart::pick(theme, NEUTRAL_900, NEUTRAL_50),
            sub: muted(),
            good: chart::pick(theme, EMERALD_600, EMERALD_400),
            good_background: chart::hex(EMERALD_500).opacity(0.1),
            bad: chart::pick(theme, ROSE_600, ROSE_400),
            bad_background: chart::hex(ROSE_500).opacity(0.1),
            flat: muted(),
            flat_background: if dark { chart::white(0.06) } else { chart::black(0.05) },
            cursor_line: if dark { chart::white(0.2) } else { chart::black(0.15) },
            focus_ring: theme.indicator_active,
        };
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        let mut motion = StatCardMotion::default();
        if let Some(edit) = &self.motion {
            edit(&mut motion);
        }
        (metrics, colors, motion)
    }
}

const H: f32 = 52.;
const PAD_T: f32 = 8.;
const PAD_B: f32 = 6.;
const CURSOR: Spring = Spring::new(600., 44., 0.5);

/// The sparkline's points in a box `width` wide.
fn spark_points(trend: &[f64], width: f32) -> Vec<P> {
    let n = trend.len();
    let min = trend.iter().copied().fold(f64::INFINITY, f64::min);
    let max = trend.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = if n == 0 || max - min == 0. { 1. } else { max - min };
    let step = if n > 1 { width / (n - 1) as f32 } else { 0. };
    trend
        .iter()
        .enumerate()
        .map(|(i, v)| {
            (
                i as f32 * step,
                PAD_T + (1. - ((v - min) / span) as f32) * (H - PAD_T - PAD_B),
            )
        })
        .collect()
}

/// The change in percent, rounded to one decimal: given, or from the previous value, or across the trend.
fn rounded_delta(card: &StatCard) -> f64 {
    let n = card.trend.len();
    let pct = card.delta.unwrap_or_else(|| match card.previous {
        Some(previous) if previous != 0. => (card.value - previous) / previous.abs() * 100.,
        _ if n > 1 && card.trend[0] != 0. => (card.trend[n - 1] - card.trend[0]) / card.trend[0].abs() * 100.,
        _ => 0.,
    });
    chart::js_round(pct * 10.) / 10.
}

/// The number counts up to its first target on a slow tween; once the target changes, it moves on a quick one.
#[derive(Clone, Copy, PartialEq)]
enum Intro {
    NotStarted,
    Running(f32),
    Done,
}

struct StatState {
    active: Option<usize>,
    focus: FocusHandle,
    had_focus: bool,
    intro: Intro,
}

impl RenderOnce for StatCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (metrics, colors, motion) = self.resolved(&theme);
        let fill = self.fill;
        let id = self.id.clone();
        let anim = self.animated;
        let state = window.use_keyed_state(key(&id, "state"), cx, |_, cx| StatState {
            active: None,
            // `tabIndex={0}`
            focus: self.focus.clone().unwrap_or_else(|| cx.focus_handle()).tab_stop(true),
            had_focus: false,
            intro: Intro::NotStarted,
        });
        // `onBlur={() => setActive(null)}`
        state.update(cx, |s, cx| {
            if chart::blurred(&mut s.had_focus, &s.focus, window) {
                s.active = None;
                cx.notify();
            }
        });
        let size_state = Measured::new(window, cx, key(&id, "size"));
        let measured = size_state.is_measured(cx);
        let box_bounds = size_state.bounds(cx);
        let width = size_state.width(cx, 220.);
        let n = self.trend.len();
        let active = state.read(cx).active.filter(|a| *a < n);
        let pts = spark_points(&self.trend, width);
        let rounded = rounded_delta(&self);
        let good = (rounded != 0.).then_some(match self.good_when {
            GoodWhen::Down => rounded < 0.,
            _ => rounded > 0.,
        });

        // The number: counts up on the first frame, then follows the scrubber.
        let target = active.map_or(self.value, |a| self.trend[a]) as f32;
        let in_intro = state.update(cx, |s, _| {
            s.intro = match s.intro {
                Intro::NotStarted if anim => Intro::Running(target),
                Intro::Running(first) if first == target => Intro::Running(target),
                _ => Intro::Done,
            };
            s.intro != Intro::Done
        });
        let shown = motion::animate_from(
            window,
            cx,
            key(&id, "number"),
            if anim { 0. } else { target },
            target,
            Tween::new(if in_intro { 1.1 } else { 0.22 }, EASE_OUT),
        );

        let pill = self.delta_pill.then(|| {
            let (ground, color) = match good {
                None => (colors.flat_background, colors.flat),
                Some(true) => (colors.good_background, colors.good),
                Some(false) => (colors.bad_background, colors.bad),
            };
            let down = rounded < 0.;
            let pill = div()
                .tw_tabular_nums()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .rounded_full()
                .px_2()
                .py_0p5()
                .bg(ground)
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .children((rounded != 0.).then(|| {
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _| {
                            // `M5 1.5 9 7.5H1Z` of a 10×10 box drawn at 8px, turned over for a fall.
                            let flip = |y: f32| if down { 8. - y } else { y };
                            let points = [(4., flip(1.2)), (7.2, flip(6.)), (0.8, flip(6.))];
                            chart::fill_polygon(window, bounds.origin, &points, color);
                        },
                    )
                    .size_2()
                }))
                .child(pct_text(rounded.abs()));
            match self.delta_tooltip {
                Some(build) => pill.id(key(&id, "pill")).tooltip(build).into_any_element(),
                None => pill.into_any_element(),
            }
        });

        let sub = match active {
            None => self.period.clone(),
            Some(a) => Some(
                self.trend_labels
                    .as_ref()
                    .and_then(|labels| labels.get(a).cloned())
                    .unwrap_or_else(|| format!("Point {}", a + 1).into()),
            ),
        };

        // The sparkline's motion.
        let t = chart::elapsed(window, cx, key(&id, "clock"));
        let (area_opacity, line_length) = if anim {
            let area = ((t - 0.5) / 0.8).clamp(0., 1.);
            let line = ((t - 0.15) / 1.1).clamp(0., 1.);
            if area < 1. || line < 1. {
                window.request_animation_frame();
            }
            (motion.area_ease.apply(area), EASE_OUT.apply(line))
        } else {
            (1., 1.)
        };
        let pulse = (anim && self.pulse).then(|| {
            window.request_animation_frame();
            let p = Easing::EASE_OUT.apply((t % 1.8) / 1.8);
            (motion::lerp(3.5, 3.5 * 2.8, p), motion::lerp(0.4, 0., p))
        });
        let latest_opacity = motion::animate(
            window,
            cx,
            key(&id, "latest-o"),
            if active.is_none() { 1. } else { 0. },
            Tween::css(0.15),
        );
        let scrub_opacity = motion::animate(
            window,
            cx,
            key(&id, "scrub-o"),
            if active.is_none() { 0. } else { 1. },
            motion.cursor_fade,
        );
        let cursor = active.and_then(|a| pts.get(a).copied());
        let cur_x = chart::follow(window, cx, key(&id, "cur-x"), cursor.map(|p| p.0), CURSOR);
        let cur_y = chart::follow(window, cx, key(&id, "cur-y"), cursor.map(|p| p.1), CURSOR);

        let color = self.color;
        let ring = colors.background;
        let cursor_line = colors.cursor_line;
        let dashed = self.dashed_cursor;
        let radius = f32::from(theme.rounded_2xl());
        let corner_ground = self.corner_ground;
        // The corners cut the sparkline's shapes, unless the ground is painted over them.
        let cut = if corner_ground.is_some() { 0. } else { radius };
        let spark = (n > 1 && measured).then(|| {
            let pts = pts.clone();
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let origin = bounds.origin;
                    let w = f32::from(bounds.size.width);
                    let line = chart::flatten(pts[0], &chart::monotone(&pts));
                    // The sparkline runs into the card's rounded bottom corners, which clip it (`overflow-hidden`).
                    let area = chart::area_in_rounded_bottom(&line, w, H, cut);
                    chart::fill_polygon(
                        window,
                        origin,
                        &area,
                        linear_gradient(
                            180.,
                            linear_color_stop(color.opacity(metrics.area_opacity * area_opacity), 0.),
                            linear_color_stop(color.opacity(0.), 1.),
                        ),
                    );
                    if line_length > 0. {
                        let drawn = crate::svg_path::partial(&line, line_length);
                        for part in chart::line_in_rounded_bottom(&drawn, w, H, cut) {
                            chart::stroke_line(window, origin, &part, 2., color);
                        }
                    }
                    let last = pts[n - 1];
                    let card = (w, H, cut);
                    if let Some((r, opacity)) = pulse {
                        let pulse = color.opacity(opacity * latest_opacity);
                        chart::circle_in_rounded_box(window, origin, last, r, pulse, None, card);
                    }
                    let latest_ring =
                        (metrics.latest_ring > 0.).then(|| (metrics.latest_ring, ring.opacity(latest_opacity)));
                    chart::circle_in_rounded_box(
                        window,
                        origin,
                        last,
                        metrics.latest_radius,
                        color.opacity(latest_opacity),
                        latest_ring,
                        card,
                    );
                    if scrub_opacity > 0. {
                        let bottom = chart::rounded_bottom(cur_x, w, H, cut);
                        let line = cursor_line.opacity(scrub_opacity);
                        if dashed {
                            chart::dashed_line(window, origin, (cur_x, 0.), (cur_x, bottom), 1., &[2., 3.], line);
                        } else {
                            let points = [
                                (cur_x - 0.5, 0.),
                                (cur_x + 0.5, 0.),
                                (cur_x + 0.5, bottom),
                                (cur_x - 0.5, bottom),
                            ];
                            chart::fill_polygon(window, origin, &points, line);
                        }
                        chart::circle_in_rounded_box(
                            window,
                            origin,
                            (cur_x, cur_y),
                            4.5,
                            color.opacity(scrub_opacity),
                            Some((2., ring.opacity(scrub_opacity))),
                            card,
                        );
                    }
                    if let Some(ground) = corner_ground {
                        paint_corners(window, bounds, px(radius), ground);
                    }
                },
            )
            .size_full()
        });

        let step_x = if n > 1 { width / (n - 1) as f32 } else { 0. };
        let pick = move |x: gpui::Pixels| -> Option<usize> {
            let bounds = box_bounds?;
            if n < 2 {
                return None;
            }
            let local = f32::from(x - bounds.origin.x);
            Some(chart::js_round((local / step_x) as f64).clamp(0., n as f64 - 1.) as usize)
        };
        let set = |state: &gpui::Entity<StatState>, next: Option<usize>, cx: &mut App| {
            state.update(cx, |s, cx| {
                if s.active != next {
                    s.active = next;
                    cx.notify();
                }
            })
        };
        let focus = state.read(cx).focus.clone();
        let (move_state, down_state, hover_state, out_state, key_state) = (
            state.clone(),
            state.clone(),
            state.clone(),
            state.clone(),
            state.clone(),
        );
        let value_color = colors.value;
        let keep_on_press_outside = self.keep_on_press_outside;
        let focus_visible = focus::is_focus_visible(&focus, window, cx);
        let key_focus = focus.clone();
        let card = div()
            .id(key(&id, "card"))
            .relative()
            .min_w_0()
            .overflow_hidden()
            .rounded(theme.rounded_2xl())
            .bg(colors.background)
            .pt_4()
            .text_color(colors.text)
            .line_height(relative(1.5))
            .shadow(colors.shadow.clone())
            .track_focus(&focus)
            .on_mouse_move(move |event, _, cx| set(&move_state, pick(event.position.x), cx))
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                set(&down_state, pick(event.position.x), cx);
            })
            .on_hover(move |hovered, _, cx| {
                if !hovered {
                    set(&hover_state, None, cx);
                }
            })
            .when(!keep_on_press_outside, |card| {
                card.on_mouse_down_out(move |_, _, cx| set(&out_state, None, cx))
            })
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                chart::key_pressed(event, &key_focus, window, cx);
                if focus::modified_move(&event.keystroke) {
                    return;
                }
                if n == 0 {
                    return;
                }
                let last = n as i64 - 1;
                let handled = key_state.update(cx, |s, cx| {
                    s.active = match event.keystroke.key.as_str() {
                        "right" => Some((s.active.map_or(last - 1, |a| a as i64) + 1).clamp(0, last) as usize),
                        "left" => Some((s.active.map_or(last + 1, |a| a as i64) - 1).clamp(0, last) as usize),
                        "escape" => None,
                        _ => return false,
                    };
                    cx.notify();
                    true
                });
                if handled {
                    cx.stop_propagation();
                }
            })
            .child({
                let label = div()
                    .min_w_0()
                    .when(!metrics.wrap_header, |label| label.truncate())
                    .text_size(px(12.5))
                    .text_color(colors.label)
                    .child(if metrics.wrap_header {
                        self.label.clone().into_any_element()
                    } else {
                        TruncatedText::new(self.label.clone()).into_any_element()
                    });
                let label = match self.leading {
                    Some(leading) => div()
                        .flex()
                        .min_w_0()
                        .items_center()
                        .gap_1p5()
                        .child(leading)
                        .child(label),
                    None => label,
                };
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(metrics.header_gap))
                    .when(metrics.wrap_header, |header| header.flex_wrap().gap_y_1())
                    .px_4()
                    .child(label)
                    .children(pill)
            })
            .child(
                div()
                    .when(self.tabular_value, |value| value.tw_tabular_nums())
                    .mt_1p5()
                    .px_4()
                    .text_size(px(metrics.value_size))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(relative(1.))
                    .text_color(value_color)
                    // `tracking-[-0.035em]`
                    .child(text::tracked(&(self.format)(shown as f64), metrics.value_size, -0.035)),
            )
            .children(sub.map(|sub| {
                div()
                    .mt_1p5()
                    .px_4()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(colors.sub)
                    .child(TruncatedText::new(sub))
            }));
        let card = card.when(fill, |card| card.flex().flex_col().flex_grow(1.).w_full());
        let card = match self.footer.filter(|_| n < 2) {
            Some(footer) => card
                .pb_4()
                .child(div().when(fill, |foot| foot.mt_auto()).pt_3().px_4().child(footer)),
            None if n < 2 && !self.reserve_sparkline => card.pb_4(),
            None => {
                let chart = div().relative().h(px(H)).child(size_state.probe()).children(spark);
                // The chart sits at the foot of a card taller than its content.
                if fill {
                    card.child(div().mt_auto().pt_3().child(chart))
                } else {
                    card.child(chart.mt_3())
                }
            }
        };
        // The card clips what is inside it (`overflow-hidden`), so its outline is drawn next to it. Its inline
        // `boxShadow` takes the place of `ring` and of `focus`'s `focus-visible:ring-2`: only the page's outline shows.
        let outline = focus_visible.then(|| {
            focus::outline(
                theme.rounded_2xl(),
                metrics.focus_ring_width,
                metrics.focus_ring_offset,
                colors.focus_ring,
            )
        });
        div()
            .relative()
            .min_w_0()
            .when(fill, |root| root.flex().flex_col().flex_grow(1.).w_full())
            .child(card)
            .children(outline)
    }
}

/// Paints `ground` over what a box with round bottom corners of `radius` does not show of them.
fn paint_corners(window: &mut Window, bounds: Bounds<Pixels>, radius: Pixels, ground: Hsla) {
    for (corner, toward) in [(bounds.bottom_left(), 1.), (bounds.bottom_right(), -1.)] {
        let side = point(corner.x, corner.y - radius);
        let mut path = PathBuilder::fill();
        path.move_to(side);
        path.line_to(corner);
        path.line_to(point(corner.x + radius * toward, corner.y));
        path.arc_to(point(radius, radius), px(0.), false, toward > 0., side);
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, ground);
        }
    }
}

/// `StatGrid`: [`StatCard`]s in as many columns of at least 210px as fit.
#[derive(IntoElement)]
pub struct StatGrid {
    id: ElementId,
    children: Vec<AnyElement>,
}

impl StatGrid {
    /// An empty grid.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            children: Vec::new(),
        }
    }
}

impl ParentElement for StatGrid {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// The columns of `repeat(auto-fit, minmax(min(100%, min_width), 1fr))` for `count` items in `width`.
fn auto_fit_columns(width: f32, min_width: f32, gap: f32, count: usize) -> usize {
    let fit = ((width + gap) / (min_width.min(width) + gap)).floor().max(1.) as usize;
    fit.min(count.max(1))
}

impl RenderOnce for StatGrid {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let size_state = Measured::new(window, cx, key(&self.id, "size"));
        let width = size_state.width(cx, 0.);
        let cols = auto_fit_columns(width, 210., 16., self.children.len());
        div()
            .relative()
            .w_full()
            .grid()
            .grid_cols(cols as u16)
            .gap_4()
            .child(size_state.probe())
            .children(self.children)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_fit_as_auto_fit_does() {
        assert_eq!(auto_fit_columns(1024., 210., 16., 4), 4);
        assert_eq!(auto_fit_columns(700., 210., 16., 4), 3);
        assert_eq!(auto_fit_columns(400., 210., 16., 4), 1);
        assert_eq!(auto_fit_columns(150., 210., 16., 4), 1);
    }

    #[test]
    fn empty_rows_are_reserved_unless_omitted() {
        let card = StatCard::new("t", "T", 1.);
        assert_eq!(card.period.as_deref(), Some("vs previous period"));
        assert!(card.reserve_sparkline);
        let card = card.without_period().reserve_sparkline(false);
        assert!(card.period.is_none());
        assert!(!card.reserve_sparkline);
        assert_eq!(card.period("today").period.as_deref(), Some("today"));
    }

    #[test]
    fn deltas_come_from_the_previous_value_first() {
        let card = StatCard::new("t", "T", 110.).previous(100.).trend(vec![50., 110.]);
        assert_eq!(rounded_delta(&card), 10.);
        let card = StatCard::new("t", "T", 110.).trend(vec![50., 110.]);
        assert_eq!(rounded_delta(&card), 120.);
        let pts = spark_points(&[1., 3., 2.], 100.);
        assert_eq!(pts[0], (0., H - PAD_B));
        assert_eq!(pts[1], (50., PAD_T));
    }

    #[test]
    fn the_area_fades_from_the_line_to_the_bottom_where_the_corners_cut_it() {
        // SVG stretches the area's gradient over the whole area, from the line's top to the card's bottom, before
        // `overflow-hidden` clips it. GPUI stretches it over the polygon it paints, which must span the same rows.
        let rows = |points: &[P]| {
            points
                .iter()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(top, bottom), p| {
                    (top.min(p.1), bottom.max(p.1))
                })
        };
        // Flat (low, under the corners' curves), rising, and with both ends low.
        for trend in [[2., 2., 2.], [1., 3., 2.], [1., 3., 1.]] {
            let pts = spark_points(&trend, 200.);
            let line = chart::flatten(pts[0], &chart::monotone(&pts));
            let (top, bottom) = rows(&chart::area_in_rounded_bottom(&line, 200., H, 18.));
            assert!(
                (top - rows(&line).0).abs() < 1e-3 && bottom == H,
                "{trend:?}: the area spans {top}..{bottom}"
            );
        }
    }

    #[test]
    fn sizes_colors_and_motion_take_the_callers() {
        let theme = Theme::dark();
        let (metrics, colors, motion) = StatCard::new("t", "T", 1.).resolved(&theme);
        assert_eq!(metrics, StatCardMetrics::default());
        assert_eq!(motion, StatCardMotion::default());
        assert_eq!(colors.background, card_ground(&theme));
        let (metrics, colors, motion) = StatCard::new("t", "T", 1.)
            .metrics(|metrics| metrics.value_size = 28.)
            .colors(|colors| colors.value = gpui::red())
            .motion(|motion| motion.area_ease = Easing::EASE_OUT)
            .resolved(&theme);
        assert_eq!((metrics.value_size, metrics.latest_radius), (28., 3.5));
        assert_eq!(colors.value, gpui::red());
        assert_eq!(motion.area_ease, Easing::EASE_OUT);
    }

    #[gpui::test]
    fn an_arrow_with_a_modifier_goes_to_what_holds_the_card(cx: &mut gpui::TestAppContext) {
        use gpui::ParentElement;

        let keys = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let (_, mut cx) = cx.add_window_view({
            let keys = keys.clone();
            move |_, _| crate::focus::Holder {
                draw: std::rc::Rc::new(|| {
                    let card = StatCard::new("s", "Requests", 3.).trend(vec![1., 2., 3.]);
                    div().w(px(300.)).child(card).into_any_element()
                }),
                keys,
            }
        });
        let cx = &mut cx;
        cx.run_until_parked_with_frame();
        cx.update(|window, cx| window.focus_next(cx));
        cx.run_until_parked_with_frame();

        cx.simulate_keystrokes("alt-left");
        assert_eq!(keys.borrow().clone(), vec!["alt-left".to_string()]);
        // Without one, the card moves along its line and keeps the key.
        cx.simulate_keystrokes("left");
        assert_eq!(keys.borrow().len(), 1);
    }

    #[gpui::test]
    fn a_press_outside_drops_the_chosen_point_unless_told(cx: &mut gpui::TestAppContext) {
        use gpui::{Modifiers, ParentElement, point};

        for keep in [false, true] {
            let shown = std::rc::Rc::new(std::cell::Cell::new(0.));
            let (_, mut cx) = cx.add_window_view({
                let shown = shown.clone();
                move |_, _| crate::focus::Holder {
                    draw: std::rc::Rc::new(move || {
                        let shown = shown.clone();
                        let card = StatCard::new("s", "Requests", 3.)
                            .trend(vec![1., 2., 3.])
                            .animated(false)
                            .keep_on_press_outside(keep)
                            .format(move |value| {
                                shown.set(value);
                                value.to_string()
                            });
                        div().w(px(300.)).child(card).into_any_element()
                    }),
                    keys: Default::default(),
                }
            });
            let cx = &mut cx;
            let redraw = |cx: &mut gpui::VisualTestContext| {
                for _ in 0..2 {
                    // The number goes to its value by the clock of the test.
                    cx.background_executor()
                        .advance_clock(std::time::Duration::from_millis(250));
                    cx.update(|window, _| window.refresh());
                    cx.run_until_parked_with_frame();
                }
            };
            // Off the card: GPUI takes a key pressed with the pointer over it as the pointer leaving.
            cx.simulate_mouse_move(point(px(600.), px(600.)), None, Modifiers::default());
            redraw(cx);
            cx.update(|window, cx| window.focus_next(cx));
            redraw(cx);
            // The first ← chooses the last point, the second the one before it.
            for _ in 0..2 {
                cx.simulate_keystrokes("left");
                redraw(cx);
            }
            assert_eq!(shown.get(), 2., "{keep}");
            cx.simulate_click(point(px(600.), px(600.)), Modifiers::default());
            redraw(cx);
            assert_eq!(shown.get(), if keep { 2. } else { 3. }, "{keep}");
        }
    }
}
