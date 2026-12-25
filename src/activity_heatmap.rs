//! EasyUI's Activity Heatmap (<https://easyui.site/components/activity-heatmap>).
//!
//! # EasyUI との違い
//!
//! - The SVG cells are drawn on GPUI's `canvas`. Their CSS entrance (`cj-cell`: scale from 0.4 and fade in) is
//!   computed each frame from the time the heatmap was first drawn; cells added later by a wider layout appear
//!   without it.
//! - Dates are `YYYY-MM-DD` strings (a JavaScript `Date` has no counterpart). Without `end_date` and data, the last
//!   day is today in UTC, where EasyUI takes the local date.
//! - `role="img"`, `ariaLabel`, the live region for screen readers and `className` are left out: EGPUI fills no
//!   accessibility tree.
//! - `prefers-reduced-motion` is not read: turn the motion off with [`ActivityHeatmap::animated`].
//! - [`HeatmapMode::Month`] and [`ActivityHeatmap::grid_only`] are not EasyUI's; they were added for Fuminel's library.
//! - Escape with a day chosen drops the choice and is not passed on to what holds the chart.

use std::{collections::HashMap, rc::Rc};
use web_time::Instant;

use gpui::{
    App, ElementId, FocusHandle, FontWeight, Hsla, IntoElement, KeyDownEvent, ParentElement, RenderOnce, SharedString,
    Styled, Window, canvas, div, point, prelude::*, px, relative,
};

use crate::chart::{self, Anchor, Baseline, EASE_OUT, TextStyle, Tooltip, key, muted, strong};
use crate::focus;
use crate::layout::Measured;
use crate::motion;
use crate::motion::Tween;
use crate::tailwind::TailwindText;
use crate::tailwind::{NEUTRAL_400, NEUTRAL_900, WHITE};
use crate::text;
use crate::theme::{ActiveTheme, Theme};

type Format = Rc<dyn Fn(f64) -> String>;
type Summary = Rc<dyn Fn(&str, usize) -> String>;
type BestPrefix = Rc<dyn Fn(&str) -> String>;
type DayTitle = Rc<dyn Fn(i64, u32, u32, usize) -> String>;
type ColorsEdit = Box<dyn Fn(&mut ActivityHeatmapColors)>;
type AppearedAt = Rc<dyn Fn(&str) -> Instant>;

/// The colors of an [`ActivityHeatmap`], as [`ActivityHeatmap::colors`] gets them.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct ActivityHeatmapColors {
    /// The cells, from no activity to the most.
    pub levels: [Hsla; 5],
    /// The line above the grid with the total.
    pub summary: Hsla,
    /// The month and weekday names, the best day, the legend's words.
    pub muted: Hsla,
    /// The frame around the cell being read.
    pub cursor: Hsla,
    /// The row and column bands of [`HeatmapMode::Hours`].
    pub band: Hsla,
    /// A 1px ring around the tooltip. Transparent is none.
    pub tooltip_ring: Hsla,
    /// The ring around a grid that a key has the focus on.
    pub focus_ring: Hsla,
    /// The page's outline around that ring. Transparent hides it.
    pub focus_outline: Hsla,
}

/// A day's value in an [`ActivityHeatmap`] calendar.
#[derive(Clone, Debug)]
pub struct HeatDay {
    date: SharedString,
    value: f64,
}

impl HeatDay {
    /// The value of the day `date` (`YYYY-MM-DD`).
    pub fn new(date: impl Into<SharedString>, value: f64) -> Self {
        Self {
            date: date.into(),
            value,
        }
    }
}

/// What an [`ActivityHeatmap`] shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum HeatmapMode {
    /// One cell per day, a column per week.
    #[default]
    Calendar,
    /// A weekday × hour grid.
    Hours,
    /// The month of the last day as a wall calendar: a row per week, and each day's number in its cell.
    Month,
}

/// The first day of the calendar's weeks: the same type as the calendar's.
pub use crate::calendar::WeekStart;

/// A grid of cells shaded by value: a calendar of days, a month, or a week of hours. Narrow screens show fewer weeks; hovering
/// a cell shows its value.
///
/// ```no_run
/// use egpui::{ActivityHeatmap, HeatDay};
/// # fn view() -> impl gpui::IntoElement {
/// ActivityHeatmap::new("activity").data(vec![HeatDay::new("2026-10-21", 4.), HeatDay::new("2026-10-20", 9.)])
/// # }
/// ```
#[derive(IntoElement)]
pub struct ActivityHeatmap {
    id: ElementId,
    mode: HeatmapMode,
    data: Vec<HeatDay>,
    matrix: Vec<Vec<f64>>,
    row_labels: Vec<SharedString>,
    weeks: usize,
    end_date: Option<SharedString>,
    week_start: WeekStart,
    color: Hsla,
    unit: SharedString,
    min_cell: f32,
    animated: bool,
    label_width: Option<f32>,
    month_names: [SharedString; 12],
    weekday_names: [SharedString; 7],
    legend: (SharedString, SharedString),
    summary: Option<Summary>,
    best_prefix: Option<BestPrefix>,
    day_title: Option<DayTitle>,
    format: Format,
    skip_short_first_month: bool,
    cursor_motion: Tween,
    focus: Option<FocusHandle>,
    colors: Option<ColorsEdit>,
    tooltip_in_window: bool,
    appeared_at: Option<AppearedAt>,
    grid_only: bool,
}

impl ActivityHeatmap {
    /// A calendar of the last 53 weeks in emerald, with no data yet.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            mode: HeatmapMode::default(),
            data: Vec::new(),
            matrix: Vec::new(),
            row_labels: ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
                .into_iter()
                .map(SharedString::from)
                .collect(),
            weeks: 53,
            end_date: None,
            week_start: WeekStart::default(),
            color: chart::hex(0x34d399),
            unit: "contributions".into(),
            min_cell: 11.,
            animated: true,
            label_width: None,
            month_names: chart::MONTHS.map(SharedString::from),
            weekday_names: chart::WEEKDAYS.map(SharedString::from),
            legend: ("Less".into(), "More".into()),
            summary: None,
            best_prefix: None,
            day_title: None,
            format: Rc::new(chart::full_format),
            skip_short_first_month: false,
            cursor_motion: Tween::ease_in_out(0.12),
            focus: None,
            colors: None,
            tooltip_in_window: true,
            appeared_at: None,
            grid_only: false,
        }
    }

    /// A calendar of days, a month, or a weekday × hour grid.
    pub fn mode(mut self, mode: HeatmapMode) -> Self {
        self.mode = mode;
        self
    }

    /// The days of the calendar (values of the same day add up).
    pub fn data(mut self, data: Vec<HeatDay>) -> Self {
        self.data = data;
        self
    }

    /// The grid of the hours mode: 7 rows of 24 hours.
    pub fn matrix(mut self, matrix: Vec<Vec<f64>>) -> Self {
        self.matrix = matrix;
        self
    }

    /// The names of the hours mode's rows (`Mon` to `Sun` by default).
    pub fn row_labels(mut self, labels: Vec<SharedString>) -> Self {
        self.row_labels = labels;
        self
    }

    /// The most weeks to show (53 by default); narrow screens show fewer.
    pub fn weeks(mut self, weeks: usize) -> Self {
        self.weeks = weeks.max(1);
        self
    }

    /// The last day shown, `YYYY-MM-DD` (by default the latest day in the data).
    pub fn end_date(mut self, date: impl Into<SharedString>) -> Self {
        self.end_date = Some(date.into());
        self
    }

    /// The first day of each column.
    pub fn week_start(mut self, week_start: WeekStart) -> Self {
        self.week_start = week_start;
        self
    }

    /// The color of the busiest cells.
    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = color.into();
        self
    }

    /// The plural noun of the tooltip and the summary (`contributions` by default).
    pub fn unit(mut self, unit: impl Into<SharedString>) -> Self {
        self.unit = unit.into();
        self
    }

    /// The smallest cell, in px, before weeks are dropped (11 by default).
    pub fn min_cell(mut self, min_cell: f32) -> Self {
        self.min_cell = min_cell;
        self
    }

    /// Whether the cells pop in when first shown (by default they do).
    pub fn animated(mut self, animated: bool) -> Self {
        self.animated = animated;
        self
    }

    /// The room for the weekday names before the grid, in px, in place of the one the mode and the width give.
    pub fn label_width(mut self, width: f32) -> Self {
        self.label_width = Some(width);
        self
    }

    /// The names over the columns, from January.
    pub fn month_names<S: Into<SharedString>>(mut self, names: [S; 12]) -> Self {
        self.month_names = names.map(Into::into);
        self
    }

    /// The names beside the rows of a calendar, from Sunday. A narrow one shows their first character.
    pub fn weekday_names<S: Into<SharedString>>(mut self, names: [S; 7]) -> Self {
        self.weekday_names = names.map(Into::into);
        self
    }

    /// The words before and after the legend's swatches.
    pub fn legend_labels(mut self, less: impl Into<SharedString>, more: impl Into<SharedString>) -> Self {
        self.legend = (less.into(), more.into());
        self
    }

    /// The line above the grid, from the written total and the number of columns shown.
    pub fn summary(mut self, summary: impl Fn(&str, usize) -> String + 'static) -> Self {
        self.summary = Some(Rc::new(summary));
        self
    }

    /// What is written before the best day's value, from that day's title.
    pub fn best_prefix(mut self, prefix: impl Fn(&str) -> String + 'static) -> Self {
        self.best_prefix = Some(Rc::new(prefix));
        self
    }

    /// How a day is written, from its year, month (1 to 12), day and weekday (0 is Sunday).
    pub fn day_title(mut self, title: impl Fn(i64, u32, u32, usize) -> String + 'static) -> Self {
        self.day_title = Some(Rc::new(title));
        self
    }

    /// How a value and a total are written.
    pub fn format(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format = Rc::new(format);
        self
    }

    /// Whether the month the grid starts in goes unnamed when it has fewer than three columns.
    pub fn skip_short_first_month(mut self, skip: bool) -> Self {
        self.skip_short_first_month = skip;
        self
    }

    /// How the frame moves to the cell being read.
    pub fn cursor_motion(mut self, motion: Tween) -> Self {
        self.cursor_motion = motion;
        self
    }

    /// Whether the tooltip is kept in the window (`true` by default), or only over the heatmap's width, past the
    /// window's edges.
    pub fn tooltip_in_window(mut self, in_window: bool) -> Self {
        self.tooltip_in_window = in_window;
        self
    }

    /// When the cell of each day of the calendar, `YYYY-MM-DD`, came: it pops in from then, each week and day a
    /// little after the one before. Without it, every cell pops in from the first frame of the heatmap.
    pub fn appeared_at(mut self, appeared_at: impl Fn(&str) -> Instant + 'static) -> Self {
        self.appeared_at = Some(Rc::new(appeared_at));
        self
    }

    /// Whether to leave out the line above the grid and the legend below it, for a place that writes its own.
    pub fn grid_only(mut self, grid_only: bool) -> Self {
        self.grid_only = grid_only;
        self
    }

    /// The focus handle of the grid, to focus it or to scroll to it, in place of one of its own.
    pub fn focus_handle(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    /// Changes the theme's colors of the heatmap.
    pub fn colors(mut self, edit: impl Fn(&mut ActivityHeatmapColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    fn resolved_colors(&self, theme: &Theme) -> ActivityHeatmapColors {
        let dark = theme.is_dark();
        let empty = if dark { chart::white(0.06) } else { chart::black(0.05) };
        let mut levels = LEVEL_MIX.map(|mix| self.color.opacity(mix / 100.));
        levels[0] = empty;
        let mut colors = ActivityHeatmapColors {
            levels,
            summary: strong(theme),
            muted: muted(),
            cursor: chart::hex(if dark { WHITE } else { NEUTRAL_900 }),
            band: if dark { chart::white(0.04) } else { chart::black(0.035) },
            tooltip_ring: gpui::transparent_black(),
            focus_ring: if dark {
                chart::white(0.3)
            } else {
                chart::hex(NEUTRAL_400).opacity(0.6)
            },
            focus_outline: theme.indicator_active,
        };
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        colors
    }

    /// The line above the grid, for `total` over `cols` columns.
    fn summary_text(&self, total: f64, cols: usize) -> String {
        let total = (self.format)(total);
        if let Some(summary) = &self.summary {
            return summary(&total, cols);
        }
        if self.mode == HeatmapMode::Hours {
            return format!("{total} {} per week", self.unit);
        }
        if self.mode == HeatmapMode::Month {
            return format!("{total} {} this month", self.unit);
        }
        let span = if cols >= 52 {
            "year".to_string()
        } else if cols >= 8 {
            format!("{} months", chart::js_round(cols as f64 / 4.345))
        } else {
            format!("{cols} weeks")
        };
        format!("{total} {} in the last {span}", self.unit)
    }
}

const LEVEL_MIX: [f32; 5] = [0., 28., 52., 76., 100.];
const TOP: f32 = 18.;
/// The weeks of a month's grid: room for a month that starts late in its first week.
const MONTH_WEEKS: usize = 6;

#[derive(Clone)]
struct HeatCell {
    c: usize,
    r: usize,
    v: f64,
    title: String,
    /// The days from 1970-01-01 of a calendar's cell.
    day: Option<i64>,
}

struct Model {
    cells: Vec<HeatCell>,
    thresholds: [f64; 3],
    total: f64,
    best: Option<usize>,
    first: i64,
}

impl Model {
    fn level(&self, v: f64) -> usize {
        let [t1, t2, t3] = self.thresholds;
        if v <= 0. {
            0
        } else if v <= t1 {
            1
        } else if v <= t2 {
            2
        } else if v <= t3 {
            3
        } else {
            4
        }
    }

    fn find(&self, c: usize, r: usize) -> Option<&HeatCell> {
        self.cells.iter().find(|cell| cell.c == c && cell.r == r)
    }
}

/// `dayFmt`: `Wed, Oct 21, 2026`.
/// How far a cell of column `c` and row `r` has popped in, 0 to 1, `since` seconds after it came.
fn entrance(since: f32, c: usize, r: usize) -> f32 {
    let delay = c as f32 * 0.012 + r as f32 * 0.02;
    ((since - delay) / 0.55).clamp(0., 1.)
}

/// `day` as `YYYY-MM-DD`.
fn iso_day(day: i64) -> String {
    let (year, month, d) = chart::civil_from_days(day);
    format!("{year:04}-{month:02}-{d:02}")
}

fn day_title(day: i64, custom: Option<&DayTitle>) -> String {
    let (year, month, d) = chart::civil_from_days(day);
    if let Some(title) = custom {
        return title(year, month, d, chart::weekday(day));
    }
    format!(
        "{}, {} {d}, {year}",
        chart::WEEKDAYS[chart::weekday(day)],
        chart::MONTHS[month as usize - 1]
    )
}

fn today() -> i64 {
    let seconds = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    seconds.div_euclid(86_400)
}

/// The first weekday of a week, from Sunday.
fn first_weekday(week_start: WeekStart) -> usize {
    if week_start == WeekStart::Monday { 1 } else { 0 }
}

/// The value of each day in the data, and the last day to show.
fn calendar_days(heatmap: &ActivityHeatmap) -> (HashMap<i64, f64>, i64) {
    let mut map: HashMap<i64, f64> = HashMap::new();
    let mut max_day = None::<i64>;
    for d in &heatmap.data {
        let Some(day) = chart::parse_day(&d.date) else { continue };
        let v = if d.value.is_finite() { d.value.max(0.) } else { 0. };
        *map.entry(day).or_insert(0.) += v;
        max_day = Some(max_day.map_or(day, |m| m.max(day)));
    }
    let end_day = heatmap
        .end_date
        .as_ref()
        .and_then(|d| chart::parse_day(d))
        .or(max_day)
        .unwrap_or_else(today);
    (map, end_day)
}

/// The cells, their quartile thresholds, the total and the busiest cell, as EasyUI's `model`.
fn build_model(heatmap: &ActivityHeatmap, cols: usize) -> Model {
    let mut cells = Vec::new();
    let mut first = 0;
    match heatmap.mode {
        HeatmapMode::Hours => {
            for r in 0..7 {
                for c in 0..24 {
                    let v = heatmap.matrix.get(r).and_then(|row| row.get(c)).copied().unwrap_or(0.);
                    let v = if v.is_finite() { v.max(0.) } else { 0. };
                    let label = heatmap.row_labels.get(r).map_or("", |l| l.as_ref());
                    cells.push(HeatCell {
                        c,
                        r,
                        v,
                        title: format!("{label} · {c:02}:00"),
                        day: None,
                    });
                }
            }
        }
        HeatmapMode::Month => {
            let (map, end_day) = calendar_days(heatmap);
            let (year, month, _) = chart::civil_from_days(end_day);
            first = chart::days_from_civil(year, month, 1);
            let before = (chart::weekday(first) + 7 - first_weekday(heatmap.week_start)) % 7;
            let days = (first..).take_while(|day| chart::civil_from_days(*day).1 == month);
            for (at, day) in days.enumerate() {
                cells.push(HeatCell {
                    c: (before + at) % 7,
                    r: (before + at) / 7,
                    v: map.get(&day).copied().unwrap_or(0.),
                    title: day_title(day, heatmap.day_title.as_ref()),
                    day: Some(day),
                });
            }
        }
        HeatmapMode::Calendar => {
            let (map, end_day) = calendar_days(heatmap);
            let week_start = first_weekday(heatmap.week_start) as i64;
            let last_col_start = end_day - ((chart::weekday(end_day) as i64 - week_start + 7) % 7);
            first = last_col_start - (cols as i64 - 1) * 7;
            for c in 0..cols {
                for r in 0..7 {
                    let day = first + c as i64 * 7 + r as i64;
                    if day > end_day {
                        continue;
                    }
                    cells.push(HeatCell {
                        c,
                        r,
                        v: map.get(&day).copied().unwrap_or(0.),
                        title: day_title(day, heatmap.day_title.as_ref()),
                        day: Some(day),
                    });
                }
            }
        }
    }
    let mut nz: Vec<f64> = cells.iter().map(|x| x.v).filter(|v| *v > 0.).collect();
    nz.sort_by(|a, b| a.total_cmp(b));
    let q = |p: f64| {
        if nz.is_empty() {
            0.
        } else {
            nz[((p * nz.len() as f64).floor() as usize).min(nz.len() - 1)]
        }
    };
    let thresholds = [q(0.25), q(0.5), q(0.75)];
    let total = cells.iter().map(|x| x.v).sum();
    let mut best: Option<usize> = None;
    for (i, cell) in cells.iter().enumerate() {
        if best.is_none_or(|b| cell.v > cells[b].v) {
            best = Some(i);
        }
    }
    Model {
        cells,
        thresholds,
        total,
        best,
        first,
    }
}

/// The month labels over a calendar's columns: `Oct` where a month starts, spaced at least 3 columns apart.
fn month_labels(first: i64, cols: usize, names: &[SharedString; 12], skip_short_first: bool) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut prev = None;
    let mut last_c: i64 = -9;
    for c in 0..cols {
        let (_, month, _) = chart::civil_from_days(first + c as i64 * 7);
        if prev != Some(month) {
            let text = names[month as usize - 1].to_string();
            let spaced = prev.is_some() && c as i64 - last_c >= 3 && c + 2 <= cols;
            // The third column is still the first month's when that month has room for its name.
            let short = skip_short_first && chart::civil_from_days(first + 14).1 != month;
            if spaced || (prev.is_none() && cols > 6 && !short) {
                out.push((c, text));
                last_c = c as i64;
            }
            prev = Some(month);
        }
    }
    out
}

struct HeatState {
    active: Option<(usize, usize)>,
    focus: FocusHandle,
    had_focus: bool,
}

struct Geometry {
    lw: f32,
    gap: f32,
    cw: f32,
    ch: f32,
    cols: usize,
}

impl Geometry {
    fn gx(&self, c: usize) -> f32 {
        self.lw + c as f32 * (self.cw + self.gap)
    }

    fn gy(&self, r: usize) -> f32 {
        TOP + r as f32 * (self.ch + self.gap)
    }

    /// The cell under `(x, y)`, if any.
    fn locate(&self, model: &Model, (x, y): chart::P) -> Option<(usize, usize)> {
        let c = ((x - self.lw) / (self.cw + self.gap)).floor();
        let r = ((y - TOP) / (self.ch + self.gap)).floor();
        if c < 0. || r < 0. || c as usize >= self.cols || r > 6. {
            return None;
        }
        let (c, r) = (c as usize, r as usize);
        model.find(c, r).map(|_| (c, r))
    }
}

struct PaintedCell {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    color: Hsla,
}

/// A crosshair band: x, y, width, height and opacity.
type Band = (f32, f32, f32, f32, f32);

struct Scene {
    cells: Vec<PaintedCell>,
    top_labels: Vec<(f32, String)>,
    /// Where a label over the grid stands on its place.
    top_anchor: Anchor,
    /// The numbers in the cells of a month: the middle of each, the number and its color.
    numbers: Vec<(f32, f32, String, Hsla)>,
    row_names: Vec<(f32, String)>,
    bands: Option<[Band; 2]>,
    ring: (f32, f32, f32, f32, f32, f32),
}

impl RenderOnce for ActivityHeatmap {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let state = window.use_keyed_state(key(&id, "state"), cx, |_, cx| HeatState {
            active: None,
            // `tabIndex={0}`
            focus: self.focus.clone().unwrap_or_else(|| cx.focus_handle()).tab_stop(true),
            had_focus: false,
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
        let width = size_state.width(cx, 720.);
        let anim = self.animated;

        let hours = self.mode == HeatmapMode::Hours;
        let month = self.mode == HeatmapMode::Month;
        let rows = if month { MONTH_WEEKS } else { 7 };
        let narrow = width < 440.;
        let lw = self.label_width.unwrap_or(match (self.mode, narrow) {
            (HeatmapMode::Month, _) => 0.,
            (HeatmapMode::Hours, true) => 30.,
            (HeatmapMode::Hours, false) => 36.,
            (HeatmapMode::Calendar, true) => 18.,
            (HeatmapMode::Calendar, false) => 30.,
        });
        let colors = self.resolved_colors(&theme);
        let gap = if hours && narrow { 2. } else { 3. };
        let inner_w = (width - lw).max(40.);
        let cols = if hours {
            24
        } else if month {
            7
        } else {
            let fit = ((inner_w + gap) / (self.min_cell + gap)).floor().max(0.) as usize;
            self.weeks.min(fit).clamp(4.min(self.weeks), self.weeks)
        };
        let column_w = (inner_w - (cols as f32 - 1.) * gap) / cols as f32;
        let (cw, ch) = if hours {
            (column_w, column_w.clamp(10., 22.))
        } else if month {
            (column_w, column_w.clamp(10., 16.))
        } else {
            let cell = column_w.min(16.);
            (cell, cell)
        };
        let geo = Geometry { lw, gap, cw, ch, cols };
        let svg_h = TOP + rows as f32 * ch + (rows as f32 - 1.) * gap + 2.;
        let model = Rc::new(build_model(&self, cols));
        let active = state.read(cx).active.filter(|(c, r)| model.find(*c, *r).is_some());
        let cur = active.and_then(|(c, r)| model.find(c, r)).cloned();

        let top_labels: Vec<(f32, String)> = if hours {
            let every = if cw < 14. { 6 } else { 3 };
            (0..24).step_by(every).map(|c| (geo.gx(c), c.to_string())).collect()
        } else if month {
            let start = first_weekday(self.week_start);
            (0..7)
                .map(|c| (geo.gx(c) + cw / 2., self.weekday_names[(start + c) % 7].to_string()))
                .collect()
        } else {
            month_labels(model.first, cols, &self.month_names, self.skip_short_first_month)
                .into_iter()
                .map(|(c, text)| (geo.gx(c), text))
                .collect()
        };
        let row_names: Vec<(f32, String)> = if hours {
            self.row_labels
                .iter()
                .enumerate()
                .filter(|(r, _)| !narrow || r % 2 == 0)
                .map(|(r, l)| {
                    let text = if narrow {
                        l.chars().take(1).collect()
                    } else {
                        l.to_string()
                    };
                    (geo.gy(r) + ch / 2., text)
                })
                .collect()
        } else if month {
            Vec::new()
        } else {
            let week_start = first_weekday(self.week_start);
            [1usize, 3, 5]
                .iter()
                .map(|k| {
                    let r = (k + 7 - week_start) % 7;
                    let name = &self.weekday_names[*k];
                    let text = if narrow {
                        name.chars().take(1).collect()
                    } else {
                        name.to_string()
                    };
                    (geo.gy(r) + ch / 2., text)
                })
                .collect()
        };

        // The cells pop in from 0.4 of their size, each a little after the one before it.
        let t = if anim && measured {
            chart::elapsed(window, cx, key(&id, "clock"))
        } else {
            f32::INFINITY
        };
        let mut entering = false;
        let now = Instant::now();
        let cells: Vec<PaintedCell> = model
            .cells
            .iter()
            .map(|x| {
                let level = model.level(x.v);
                let color = colors.levels[level];
                let since = match (&self.appeared_at, x.day) {
                    (Some(appeared_at), Some(day)) if t.is_finite() => {
                        now.saturating_duration_since(appeared_at(&iso_day(day))).as_secs_f32()
                    }
                    _ => t,
                };
                let p = entrance(since, x.c, x.r);
                if p < 1. {
                    entering = true;
                }
                let e = EASE_OUT.apply(p);
                let scale = motion::lerp(0.4, 1., e);
                let (w, h) = (cw * scale, ch * scale);
                PaintedCell {
                    x: geo.gx(x.c) + (cw - w) / 2.,
                    y: geo.gy(x.r) + (ch - h) / 2.,
                    w,
                    h,
                    radius: 3f32.min(cw / 4.) * scale,
                    color: color.opacity(e),
                }
            })
            .collect();
        if entering {
            window.request_animation_frame();
        }
        let numbers = if month {
            let dark = theme.is_dark();
            let on_cell = |level: usize| match level {
                0 => colors.muted,
                3.. if dark => chart::hex(NEUTRAL_900),
                _ => colors.summary,
            };
            let days = model.cells.iter().filter_map(|x| {
                let (_, _, d) = chart::civil_from_days(x.day?);
                let color = on_cell(model.level(x.v));
                Some((geo.gx(x.c) + cw / 2., geo.gy(x.r) + ch / 2., d.to_string(), color))
            });
            days.collect()
        } else {
            Vec::new()
        };

        let fade = Tween::ease_in_out(0.15);
        let bands = hours.then(|| {
            let band_y = motion::animate(
                window,
                cx,
                key(&id, "band-y"),
                geo.gy(active.map_or(0, |a| a.1)) - 2.,
                fade,
            );
            let band_x = motion::animate(
                window,
                cx,
                key(&id, "band-x"),
                geo.gx(active.map_or(0, |a| a.0)) - 2.,
                fade,
            );
            let opacity = motion::animate(
                window,
                cx,
                key(&id, "band-o"),
                if active.is_some() { 1. } else { 0. },
                fade,
            );
            [
                (lw - 2., band_y, 24. * (cw + gap), ch + 4., opacity),
                (band_x, TOP - 2., cw + 4., 7. * (ch + gap), opacity),
            ]
        });
        let quick = self.cursor_motion;
        let ring = (
            motion::animate(
                window,
                cx,
                key(&id, "ring-x"),
                geo.gx(active.map_or(0, |a| a.0)) - 1.,
                quick,
            ),
            motion::animate(
                window,
                cx,
                key(&id, "ring-y"),
                geo.gy(active.map_or(0, |a| a.1)) - 1.,
                quick,
            ),
            cw + 2.,
            ch + 2.,
            4f32.min(cw / 3.),
            motion::animate(
                window,
                cx,
                key(&id, "ring-o"),
                if active.is_some() { 1. } else { 0. },
                quick,
            ),
        );
        let scene = Rc::new(Scene {
            cells,
            top_labels,
            top_anchor: if month { Anchor::Middle } else { Anchor::Start },
            numbers,
            row_names,
            bands,
            ring,
        });

        let summary = self.summary_text(model.total, cols);
        let header_margins = text::baseline_margins([text::baseline(13., 19.5), text::baseline(12., 18.)]);
        let peak = model.best.map(|b| &model.cells[b]).filter(|b| b.v > 0.).map(|best| {
            div()
                .mt(header_margins[1])
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(match &self.best_prefix {
                    Some(prefix) => prefix(&best.title),
                    None => format!("Peak {} · ", best.title),
                })
                .child(div().tw_tabular_nums().child((self.format)(best.v)))
                .flex()
        });
        let header = div()
            .mb_3()
            .flex()
            .flex_wrap()
            .items_start()
            .justify_between()
            .gap_x_4()
            .gap_y_1()
            .child(
                div()
                    .tw_tabular_nums()
                    .mt(header_margins[0])
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.summary)
                    .child(summary),
            )
            .children(peak);

        let ring_color = colors.cursor;
        let band_color = colors.band;
        let muted_color = colors.muted;
        let plot = {
            let state = state.clone();
            let model = model.clone();
            let surface = (lw, TOP, cols as f32 * (cw + gap), rows as f32 * (ch + gap));
            canvas(
                move |bounds, window, _| {
                    let surface = gpui::Bounds::new(
                        point(bounds.origin.x + px(surface.0), bounds.origin.y + px(surface.1)),
                        gpui::size(px(surface.2), px(surface.3)),
                    );
                    window.insert_hitbox(surface, gpui::HitboxBehavior::Normal)
                },
                move |bounds, hitbox, window, cx| {
                    if !measured {
                        return;
                    }
                    let origin = bounds.origin;
                    let label = TextStyle::new(cx, 11., muted_color);
                    for (x, text) in &scene.top_labels {
                        chart::text(
                            window,
                            cx,
                            origin,
                            (*x, 11.),
                            text,
                            scene.top_anchor,
                            Baseline::Alphabetic,
                            &label,
                        );
                    }
                    let row = TextStyle::new(cx, 10.5, muted_color);
                    for (y, text) in &scene.row_names {
                        chart::text(
                            window,
                            cx,
                            origin,
                            (0., *y),
                            text,
                            Anchor::Start,
                            Baseline::Middle,
                            &row,
                        );
                    }
                    if let Some(bands) = scene.bands {
                        for (x, y, w, h, opacity) in bands {
                            chart::rect(window, origin, x, y, w, h, 5., band_color.opacity(opacity));
                        }
                    }
                    for cell in &scene.cells {
                        chart::rect(window, origin, cell.x, cell.y, cell.w, cell.h, cell.radius, cell.color);
                    }
                    for (x, y, text, color) in &scene.numbers {
                        let number = TextStyle::new(cx, 10., *color);
                        chart::text(
                            window,
                            cx,
                            origin,
                            (*x, *y),
                            text,
                            Anchor::Middle,
                            Baseline::Middle,
                            &number,
                        );
                    }
                    let (x, y, w, h, radius, opacity) = scene.ring;
                    if opacity > 0. {
                        // An SVG stroke is centered on the outline: half of its 1.5px falls outside.
                        chart::rect_outline(
                            window,
                            origin,
                            (x - 0.75, y - 0.75, w + 1.5, h + 1.5),
                            radius + 0.75,
                            1.5,
                            ring_color.opacity(opacity),
                        );
                    }
                    let move_state = state.clone();
                    let move_model = model.clone();
                    let move_geo = Geometry { lw, gap, cw, ch, cols };
                    chart::on_pointer_move(window, &hitbox, bounds, move |p, _, _, cx| {
                        let next = p.and_then(|p| move_geo.locate(&move_model, p));
                        move_state.update(cx, |s, cx| {
                            if s.active != next {
                                s.active = next;
                                cx.notify();
                            }
                        });
                    });
                    let down_state = state.clone();
                    let down_model = model.clone();
                    let down_geo = Geometry { lw, gap, cw, ch, cols };
                    chart::on_pointer_down(window, &hitbox, bounds, move |p, _, _, cx| {
                        let next = p.and_then(|p| down_geo.locate(&down_model, p));
                        down_state.update(cx, |s, cx| {
                            if s.active != next {
                                s.active = next;
                                cx.notify();
                            }
                        });
                    });
                },
            )
            .size_full()
        };

        let tooltip = Tooltip::new(
            key(&id, "tooltip"),
            active.map(|(c, r)| (geo.gx(c) + cw / 2., geo.gy(r))),
            width,
        )
        .ring(colors.tooltip_ring)
        .in_window(self.tooltip_in_window)
        .children(cur.map(|cur| {
            div()
                .child(
                    div()
                        .tw_tabular_nums()
                        .flex()
                        .gap_1()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.summary)
                        .child((self.format)(cur.v))
                        .child(
                            div()
                                .font_weight(FontWeight::NORMAL)
                                .text_color(colors.muted)
                                .child(self.unit.clone()),
                        ),
                )
                .child(div().mt_0p5().text_color(colors.muted).child(cur.title))
        }));

        let legend = div()
            .mt_3()
            .flex()
            .items_center()
            .justify_end()
            .gap_2()
            .text_size(px(11.5))
            .text_color(colors.muted)
            .child(self.legend.0.clone())
            .child(
                div().flex().gap(px(3.)).children(
                    colors
                        .levels
                        .iter()
                        .map(|&color| div().size(px(11.)).rounded(px(3.)).bg(color)),
                ),
            )
            .child(self.legend.1.clone());

        let grid_only = self.grid_only;
        let focus = state.read(cx).focus.clone();
        let focus_visible = focus::is_focus_visible(&focus, window, cx);
        let key_focus = focus.clone();
        let key_state = state.clone();
        let key_model = model.clone();
        div()
            .relative()
            .w_full()
            .line_height(relative(1.5))
            .child(size_state.probe())
            .when(!grid_only, |heatmap| heatmap.child(header))
            .child(
                div()
                    .id(key(&id, "grid"))
                    .relative()
                    .h(px(svg_h))
                    .track_focus(&focus)
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        chart::key_pressed(event, &key_focus, window, cx);
                        if focus::modified_move(&event.keystroke) {
                            return;
                        }
                        let (dc, dr): (i64, i64) = match event.keystroke.key.as_str() {
                            "right" => (1, 0),
                            "left" => (-1, 0),
                            "down" => (0, 1),
                            "up" => (0, -1),
                            // With a day chosen, Escape drops the choice and goes no further; without one, it goes on
                            // to what holds the chart.
                            "escape" => {
                                if key_state.read(cx).active.is_some() {
                                    cx.stop_propagation();
                                    key_state.update(cx, |s, cx| {
                                        s.active = None;
                                        cx.notify();
                                    });
                                }
                                return;
                            }
                            _ => return,
                        };
                        cx.stop_propagation();
                        key_state.update(cx, |s, cx| {
                            let last = key_model.cells.last().filter(|_| month).map(|cell| (cell.c, cell.r));
                            let from = s.active.or(last).unwrap_or((cols - 1, 0));
                            let next = (
                                (from.0 as i64 + dc).clamp(0, cols as i64 - 1) as usize,
                                (from.1 as i64 + dr).clamp(0, 6) as usize,
                            );
                            s.active = Some(if key_model.find(next.0, next.1).is_some() {
                                next
                            } else {
                                from
                            });
                            cx.notify();
                        });
                    })
                    .child(plot)
                    .child(tooltip)
                    .when(focus_visible, |grid| {
                        grid.child(focus::outline(theme.rounded_md(), 2., 0., colors.focus_ring))
                            .child(focus::outline(theme.rounded_md(), 2., 2., colors.focus_outline))
                    }),
            )
            .when(!grid_only, |heatmap| heatmap.child(legend))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendars_end_on_the_last_day() {
        let heatmap =
            ActivityHeatmap::new("t").data(vec![HeatDay::new("2026-10-21", 3.), HeatDay::new("2026-10-21", 2.)]);
        let model = build_model(&heatmap, 53);
        let last = model.cells.last().unwrap();
        // 2026-10-21 is a Wednesday: the last column runs Sunday to Wednesday.
        assert_eq!((last.c, last.r, last.v), (52, 3, 5.));
        assert_eq!(last.title, "Wed, Oct 21, 2026");
        assert_eq!(model.cells.len(), 52 * 7 + 4);
        assert_eq!(model.level(5.), 1);
    }

    #[test]
    fn a_month_starts_on_its_weekday() {
        let heatmap = ActivityHeatmap::new("t")
            .mode(HeatmapMode::Month)
            .data(vec![HeatDay::new("2026-12-22", 3.)]);
        let model = build_model(&heatmap, 7);
        // 2026-12-01 is a Tuesday, and the month goes on to its last day past the last one with a value.
        assert_eq!((model.cells[0].c, model.cells[0].r), (2, 0));
        assert_eq!(model.cells.len(), 31);
        assert_eq!((model.cells[21].c, model.cells[21].r, model.cells[21].v), (2, 3, 3.));
        // From Monday, a Tuesday is the second column.
        let model = build_model(&heatmap.week_start(WeekStart::Monday), 7);
        assert_eq!((model.cells[0].c, model.cells[0].r), (1, 0));
    }

    #[test]
    fn month_labels_skip_crowded_months() {
        // Sunday 2025-10-19: Oct, then Nov would start two columns later, too close, so Dec (Dec 7) comes next.
        let first = chart::days_from_civil(2025, 10, 19);
        let months = chart::MONTHS.map(SharedString::from);
        let labels = month_labels(first, 53, &months, false);
        assert_eq!(labels[0], (0, "Oct".to_string()));
        assert_eq!(labels[1], (7, "Dec".to_string()));
        assert!(labels.windows(2).all(|w| w[1].0 - w[0].0 >= 3));
    }

    #[test]
    fn a_first_month_with_too_few_columns_can_go_unnamed() {
        let months = chart::MONTHS.map(SharedString::from);
        // Two columns of March, then April.
        let first = chart::days_from_civil(2026, 3, 22);
        assert_eq!(month_labels(first, 20, &months, false)[0], (0, "Mar".to_string()));
        assert_eq!(month_labels(first, 20, &months, true)[0], (2, "Apr".to_string()));
    }

    #[test]
    fn words_values_and_colors_take_the_callers() {
        let theme = Theme::dark();
        let plain = ActivityHeatmap::new("t").unit("commits");
        assert_eq!(plain.summary_text(1200., 53), "1,200 commits in the last year");
        assert_eq!(plain.resolved_colors(&theme).levels[4], plain.color);
        let custom = ActivityHeatmap::new("t")
            .format(|v| format!("{v:.0}x"))
            .summary(|total, cols| format!("{cols}: {total}"))
            .day_title(|y, m, d, weekday| format!("{y}/{m}/{d} {weekday}"))
            .data(vec![HeatDay::new("2026-10-21", 3.)])
            .colors(|colors| colors.cursor = gpui::red());
        assert_eq!(custom.summary_text(3., 8), "8: 3x");
        assert_eq!(build_model(&custom, 8).cells.last().unwrap().title, "2026/10/21 3");
        assert_eq!(custom.resolved_colors(&theme).cursor, gpui::red());
    }

    #[test]
    fn a_cell_pops_in_after_its_week_and_day() {
        assert_eq!(entrance(0., 0, 0), 0.);
        assert_eq!(entrance(0.55, 0, 0), 1.);
        assert!(entrance(0.063, 2, 2) == 0. && entrance(0.1, 2, 2) > 0.);
        assert_eq!(iso_day(0), "1970-01-01");
    }

    #[gpui::test]
    fn each_day_of_the_calendar_is_asked_when_it_came(cx: &mut gpui::TestAppContext) {
        use gpui::IntoElement;

        let asked: std::rc::Rc<std::cell::RefCell<std::collections::HashSet<String>>> = Default::default();
        let (_, mut cx) = cx.add_window_view({
            let asked = asked.clone();
            move |_, _| crate::focus::Holder {
                draw: std::rc::Rc::new(move || {
                    let asked = asked.clone();
                    ActivityHeatmap::new("map")
                        .end_date("2026-03-07")
                        .weeks(1)
                        .appeared_at(move |day| {
                            asked.borrow_mut().insert(day.to_string());
                            web_time::Instant::now()
                        })
                        .into_any_element()
                }),
                keys: Default::default(),
            }
        });
        let cx = &mut cx;
        // The cells are drawn once the width is measured.
        for _ in 0..3 {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked_with_frame();
        }
        let mut asked: Vec<String> = asked.borrow().iter().cloned().collect();
        asked.sort();
        assert_eq!(asked.first().map(String::as_str), Some("2026-03-01"));
        assert_eq!(asked.len(), 7);
    }
}
