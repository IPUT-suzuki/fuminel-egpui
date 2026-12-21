//! Schedule Planner: a calendar of tasks by the day, the week or the month. In the day and week views the pointer
//! moves a task's time block (to another time or day) and stretches it by its bottom edge; next to the calendar, the
//! chosen day's agenda reorders by dragging (the tasks swap their time slots), an overview counts the week's tasks by
//! status, and a dialog adds, edits and deletes a task. EasyUI's `SchedulePlanner`.
//!
//! It keeps the tasks itself, starting from [`SchedulePlanner::default_tasks`] (EasyUI's demo tasks unless given),
//! or shows the ones its owner gives with [`SchedulePlanner::tasks`] and [`SchedulePlanner::set_tasks`]. Either way
//! [`SchedulePlanner::on_tasks_change`] hears of each change.
//!
//! ```ignore
//! let planner = cx.new(|cx| {
//!     SchedulePlanner::new("planner", cx)
//!         .initial_date("2026-11-22")
//!         .initial_view(ScheduleViewMode::Week)
//! });
//! ```
//!
//! # EasyUI との違い
//!
//! - The day headers of the time grid stay above the hours as a row of their own instead of `sticky top-0` inside
//!   the scrolled area, which shows the same. The time grid draws easyui.site's 6px scrollbar (its
//!   `::-webkit-scrollbar` style) at its right edge, past the day headers too; the agenda beside the calendar (`xl`)
//!   scrolls without one.
//! - A title cut with "…" takes the width its box had in the frame before, so the first frame of a new width cuts it
//!   at the old one.
//! - The month view's weeks are each as tall as the fullest day (at least 96px) instead of `grid-rows-6`, whose
//!   `minmax(0, 1fr)` rows taffy leaves with no height in a calendar of unset height.
//! - The dialog's date, start and duration fields are text fields that take `YYYY-MM-DD`, `HH:MM` and a number
//!   (↑ and ↓ step it by 15 as the number field does): GPUI has no date or time picker. A value that does not parse
//!   leaves the task's value as it was.
//! - `scale` is drawn on grounds only: a pressed button, a dragged agenda row (`whileDrag` 1.02) and the chosen
//!   color swatch grow or shrink their background and border, not their text; the dialog's `scale` 0.96 is not drawn
//!   (it still fades and rises 8px). The view tabs' `layoutId` moves the highlight to the bounds the tabs had in the
//!   previous frame.
//! - `ring-inset` is a 1px border laid over a task block; the backdrop is not blurred (`backdrop-blur-xs`).
//! - The stripes of the overview's bar are polygons clipped to each rounded segment.
//! - `tracking-*` is drawn with `text::TrackedText` on the one-line texts that carry it; the letter spacing the other
//!   texts take from easyui.site's `body` (-0.011em) is left out, so their lines are about 2% longer.
//! - The `title` and `aria-*` attributes, `className` and `MotionConfig`'s `reducedMotion` are left out.
//! - The drop that framer-motion's `Reorder.Item` makes when let go keeps no velocity from the drag.
//! - The overview's title and dates sit on one baseline (`items-baseline`) by the top margins
//!   `text::baseline_margins` gives: GPUI's text gives taffy no baseline, and `items_baseline()` lines the bottoms up.

use std::collections::HashMap;
use std::rc::Rc;
use web_time::{SystemTime, UNIX_EPOCH};

use gpui::{
    AnyElement, App, Background, Bounds, ClickEvent, ColorSpace, Context, CursorStyle, Div, ElementId, Entity,
    FocusHandle, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Point, Render, ScrollHandle, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Subscription, Window, canvas, deferred, div, linear_color_stop,
    linear_gradient, point, prelude::*, px, relative,
};

use crate::data::{self, ButtonLook, Ground, child_id, hex};
use crate::focus::keyed_focus;
use crate::icon::{Icon, IconName};
use crate::layout;
use crate::motion::{self, Easing, Spring, Tween, transition_color};
use crate::overlay::{self, SpringValue};
use crate::pointer::{self, Pointer};
use crate::pressable;
use crate::scrollbar::{self, Scrollbar};
use crate::tailwind::{self as tw, ShadowSize, TailwindShadow, TailwindText};
use crate::text::{TrackedText, baseline, baseline_margins};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{ActiveTheme, Theme, shadow};
use crate::vector::P;

// ---------------------------------------------------------------------------------------------------------------
// Tasks

/// Which span of days the calendar shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ScheduleViewMode {
    /// One day, by the hour.
    Day,
    /// Seven days from Sunday, by the hour.
    #[default]
    Week,
    /// The weeks of a month, six rows of seven days.
    Month,
}

/// The color of a task.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ScheduleTaskColor {
    /// Blue.
    #[default]
    Sky,
    /// Indigo.
    Indigo,
    /// Violet.
    Violet,
    /// Pink.
    Pink,
    /// Red.
    Rose,
    /// Orange.
    Orange,
    /// Amber.
    Amber,
    /// Green.
    Emerald,
    /// Teal.
    Teal,
    /// Gray.
    Slate,
}

impl ScheduleTaskColor {
    /// The colors in the order the dialog shows them.
    pub const ALL: [Self; 10] = [
        Self::Sky,
        Self::Indigo,
        Self::Violet,
        Self::Pink,
        Self::Rose,
        Self::Orange,
        Self::Amber,
        Self::Emerald,
        Self::Teal,
        Self::Slate,
    ];

    /// The name a user reads for it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Sky => "Blue",
            Self::Indigo => "Indigo",
            Self::Violet => "Violet",
            Self::Pink => "Pink",
            Self::Rose => "Red",
            Self::Orange => "Orange",
            Self::Amber => "Amber",
            Self::Emerald => "Green",
            Self::Teal => "Teal",
            Self::Slate => "Gray",
        }
    }

    /// Tailwind's 50, 100, 200, 300, 400, 500, 900 and 950 of it.
    fn scale(self) -> [u32; 8] {
        match self {
            Self::Sky => [
                tw::SKY_50,
                tw::SKY_100,
                tw::SKY_200,
                tw::SKY_300,
                tw::SKY_400,
                tw::SKY_500,
                tw::SKY_900,
                tw::SKY_950,
            ],
            Self::Indigo => [
                tw::INDIGO_50,
                tw::INDIGO_100,
                tw::INDIGO_200,
                tw::INDIGO_300,
                tw::INDIGO_400,
                tw::INDIGO_500,
                tw::INDIGO_900,
                tw::INDIGO_950,
            ],
            Self::Violet => [
                tw::VIOLET_50,
                tw::VIOLET_100,
                tw::VIOLET_200,
                tw::VIOLET_300,
                tw::VIOLET_400,
                tw::VIOLET_500,
                tw::VIOLET_900,
                tw::VIOLET_950,
            ],
            Self::Pink => [
                tw::PINK_50,
                tw::PINK_100,
                tw::PINK_200,
                tw::PINK_300,
                tw::PINK_400,
                tw::PINK_500,
                tw::PINK_900,
                tw::PINK_950,
            ],
            Self::Rose => [
                tw::ROSE_50,
                tw::ROSE_100,
                tw::ROSE_200,
                tw::ROSE_300,
                tw::ROSE_400,
                tw::ROSE_500,
                tw::ROSE_900,
                tw::ROSE_950,
            ],
            Self::Orange => [
                tw::ORANGE_50,
                tw::ORANGE_100,
                tw::ORANGE_200,
                tw::ORANGE_300,
                tw::ORANGE_400,
                tw::ORANGE_500,
                tw::ORANGE_900,
                tw::ORANGE_950,
            ],
            Self::Amber => [
                tw::AMBER_50,
                tw::AMBER_100,
                tw::AMBER_200,
                tw::AMBER_300,
                tw::AMBER_400,
                tw::AMBER_500,
                tw::AMBER_900,
                tw::AMBER_950,
            ],
            Self::Emerald => [
                tw::EMERALD_50,
                tw::EMERALD_100,
                tw::EMERALD_200,
                tw::EMERALD_300,
                tw::EMERALD_400,
                tw::EMERALD_500,
                tw::EMERALD_900,
                tw::EMERALD_950,
            ],
            Self::Teal => [
                tw::TEAL_50,
                tw::TEAL_100,
                tw::TEAL_200,
                tw::TEAL_300,
                tw::TEAL_400,
                tw::TEAL_500,
                tw::TEAL_900,
                tw::TEAL_950,
            ],
            Self::Slate => [
                tw::SLATE_50,
                tw::SLATE_100,
                tw::SLATE_200,
                tw::SLATE_300,
                tw::SLATE_400,
                tw::SLATE_500,
                tw::SLATE_900,
                tw::SLATE_950,
            ],
        }
    }
}

/// A task on the calendar.
#[derive(Clone, Debug, PartialEq)]
pub struct ScheduleTask {
    /// What tells it from the others.
    pub id: SharedString,
    /// What it is.
    pub title: SharedString,
    /// Its day, `YYYY-MM-DD`.
    pub date: SharedString,
    /// When it starts, in minutes from midnight; `None` for all day.
    pub start: Option<u32>,
    /// How long it takes, in minutes.
    pub duration: u32,
    /// Whether it is done.
    pub done: bool,
    /// Its color; blue when `None`.
    pub color: Option<ScheduleTaskColor>,
    /// The focus time tracked for it, in minutes (a badge in the agenda).
    pub logged_minutes: Option<u32>,
    /// Whether the overview counts it overdue though it is not done and its day has not passed.
    pub overdue: bool,
}

impl ScheduleTask {
    /// The all-day task `title` on `date` (`YYYY-MM-DD`), an hour long, not done.
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>, date: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            date: date.into(),
            start: None,
            duration: 60,
            done: false,
            color: None,
            logged_minutes: None,
            overdue: false,
        }
    }

    /// When it starts, in minutes from midnight.
    pub fn start(mut self, minutes: u32) -> Self {
        self.start = Some(minutes);
        self
    }

    /// How long it takes, in minutes.
    pub fn duration(mut self, minutes: u32) -> Self {
        self.duration = minutes;
        self
    }

    /// Whether it is done.
    pub fn done(mut self, done: bool) -> Self {
        self.done = done;
        self
    }

    /// Its color.
    pub fn color(mut self, color: ScheduleTaskColor) -> Self {
        self.color = Some(color);
        self
    }

    /// The focus time tracked for it, in minutes.
    pub fn logged_minutes(mut self, minutes: u32) -> Self {
        self.logged_minutes = Some(minutes);
        self
    }

    /// Whether the overview counts it overdue.
    pub fn overdue(mut self, overdue: bool) -> Self {
        self.overdue = overdue;
        self
    }
}

/// EasyUI's `DEFAULT_SCHEDULE_TASKS`: eight tasks from 2026-11-22 to 2026-11-24.
pub fn default_schedule_tasks() -> Vec<ScheduleTask> {
    use ScheduleTaskColor::*;
    vec![
        ScheduleTask::new("t-1", "Tree revn", "2026-11-22")
            .start(12 * 60 + 30)
            .duration(105)
            .done(true)
            .color(Sky)
            .logged_minutes(30),
        ScheduleTask::new("t-2", "Trees qns", "2026-11-22")
            .start(15 * 60)
            .duration(135)
            .done(true)
            .color(Emerald),
        ScheduleTask::new("t-3", "Algohunt v2 final checks", "2026-11-22")
            .start(17 * 60 + 15)
            .duration(75)
            .done(true)
            .color(Sky),
        ScheduleTask::new("t-4", "System design article", "2026-11-22")
            .start(22 * 60)
            .duration(90)
            .done(true)
            .color(Pink)
            .logged_minutes(240),
        ScheduleTask::new("t-5", "Tree qns contd.", "2026-11-23")
            .start(11 * 60 + 30)
            .duration(180)
            .done(true)
            .color(Sky),
        ScheduleTask::new("t-6", "Project", "2026-11-23")
            .start(18 * 60)
            .duration(105)
            .color(Orange)
            .overdue(true),
        ScheduleTask::new("t-7", "System design", "2026-11-24")
            .start(11 * 60 + 15)
            .duration(120)
            .done(true)
            .color(Orange),
        ScheduleTask::new("t-8", "DSA", "2026-11-24")
            .start(13 * 60 + 30)
            .duration(195)
            .color(Sky)
            .overdue(true),
    ]
}

// ---------------------------------------------------------------------------------------------------------------
// Dates, kept as `YYYY-MM-DD` as EasyUI keeps them

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// A day, as days since 1970-01-01.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Day(i32);

impl Day {
    /// JavaScript's `new Date(year, month - 1, day)`: a month or day past its end runs on into the next.
    fn from_ymd(year: i32, month: i32, day: i32) -> Self {
        let month0 = month - 1;
        let year = year + month0.div_euclid(12);
        let month = month0.rem_euclid(12) + 1;
        // Howard Hinnant's days_from_civil.
        let y = if month <= 2 { year - 1 } else { year };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let doy = (153 * ((month + 9) % 12) + 2) / 5;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        Self(era * 146_097 + doe - 719_468 + day - 1)
    }

    /// EasyUI's `fromISO`: the numbers between the dashes.
    fn parse(iso: &str) -> Self {
        let mut parts = iso.split('-').map(|part| part.trim().parse::<i32>().unwrap_or(0));
        let year = parts.next().unwrap_or(0);
        let month = parts.next().unwrap_or(0);
        let day = parts.next().unwrap_or(0);
        Self::from_ymd(year, month, day)
    }

    fn ymd(self) -> (i32, i32, i32) {
        let z = self.0 + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + i32::from(month <= 2);
        (year, month, day)
    }

    /// EasyUI's `toISO`.
    fn iso(self) -> SharedString {
        let (year, month, day) = self.ymd();
        format!("{year}-{month:02}-{day:02}").into()
    }

    /// 0 for Sunday.
    fn weekday(self) -> usize {
        (self.0 + 4).rem_euclid(7) as usize
    }
}

fn add_days(iso: &str, days: i32) -> SharedString {
    Day(Day::parse(iso).0 + days).iso()
}

/// The same day `months` later, or that month's last day when it has fewer.
fn add_months(iso: &str, months: i32) -> SharedString {
    let (year, month, day) = Day::parse(iso).ymd();
    let (year, month, _) = Day::from_ymd(year, month + months, 1).ymd();
    let last = Day::from_ymd(year, month + 1, 1).0 - Day::from_ymd(year, month, 1).0;
    Day::from_ymd(year, month, day.min(last)).iso()
}

fn start_of_week(iso: &str) -> SharedString {
    add_days(iso, -(Day::parse(iso).weekday() as i32))
}

fn week_days(iso: &str) -> Vec<SharedString> {
    let start = start_of_week(iso);
    (0..7).map(|offset| add_days(&start, offset)).collect()
}

/// The 42 days of the month view: from the Sunday on or before the 1st.
fn month_grid_days(iso: &str) -> Vec<SharedString> {
    let (year, month, _) = Day::parse(iso).ymd();
    let start = start_of_week(&Day::from_ymd(year, month, 1).iso());
    (0..42).map(|offset| add_days(&start, offset)).collect()
}

/// The ISO 8601 week of the year.
fn iso_week_number(iso: &str) -> i32 {
    let date = Day::parse(iso);
    let weekday = match date.weekday() {
        0 => 7,
        weekday => weekday as i32,
    };
    let thursday = Day(date.0 + 4 - weekday);
    let year_start = Day::from_ymd(thursday.ymd().0, 1, 1);
    ((thursday.0 - year_start.0 + 1) as f32 / 7.).ceil() as i32
}

fn same_month(a: &str, b: &str) -> bool {
    a.get(..7) == b.get(..7)
}

fn format_month_year(iso: &str) -> String {
    let (year, month, _) = Day::parse(iso).ymd();
    format!("{}, {year}", MONTHS[(month - 1) as usize])
}

fn format_month_day(iso: &str) -> String {
    let (_, month, day) = Day::parse(iso).ymd();
    format!("{} {day}", &MONTHS[(month - 1) as usize][..3])
}

fn format_weekday_short(iso: &str) -> String {
    WEEKDAYS[Day::parse(iso).weekday()][..3].to_uppercase()
}

fn format_weekday_long(iso: &str) -> &'static str {
    WEEKDAYS[Day::parse(iso).weekday()]
}

fn day_of_month(iso: &str) -> i32 {
    Day::parse(iso).ymd().2
}

fn format_time(minutes: i32) -> String {
    format!("{:02}:{:02}", (minutes / 60) % 24, minutes % 60)
}

fn format_range(start: i32, duration: i32) -> String {
    format!("{} – {}", format_time(start), format_time(start + duration))
}

fn format_duration(minutes: u32) -> String {
    let (hours, minutes) = (minutes / 60, minutes % 60);
    let parts: Vec<String> = [(hours, "h"), (minutes, "m")]
        .into_iter()
        .filter(|(value, _)| *value > 0)
        .map(|(value, unit)| format!("{value}{unit}"))
        .collect();
    if parts.is_empty() { "0m".into() } else { parts.join(" ") }
}

/// A `YYYY-MM-DD` the date field holds, if it is a real day.
fn parse_date_field(text: &str) -> Option<SharedString> {
    let text = text.trim();
    let parts: Vec<&str> = text.split(['-', '/']).collect();
    let [year, month, day] = parts[..] else {
        return None;
    };
    if year.len() != 4 || !(1..=2).contains(&month.len()) || !(1..=2).contains(&day.len()) {
        return None;
    }
    let (year, month, day): (i32, i32, i32) = (year.parse().ok()?, month.parse().ok()?, day.parse().ok()?);
    let date = Day::from_ymd(year, month, day);
    (date.ymd() == (year, month, day)).then(|| date.iso())
}

/// The minutes from midnight an `HH:MM` the start field holds stands for.
fn parse_time_field(text: &str) -> Option<i32> {
    let (hours, minutes) = text.trim().split_once(':')?;
    let (hours, minutes): (i32, i32) = (hours.parse().ok()?, minutes.parse().ok()?);
    ((0..24).contains(&hours) && (0..60).contains(&minutes)).then_some(hours * 60 + minutes)
}

/// The next value of a `min={15} step={15}` number field from `value`, up or down, as ↑ and ↓ step it.
fn step_duration(value: i32, up: bool) -> i32 {
    let steps = (value - 15) as f32 / 15.;
    let step = if up { steps.floor() + 1. } else { steps.ceil() - 1. };
    (15 + step as i32 * 15).max(15)
}

// ---------------------------------------------------------------------------------------------------------------
// Layout

const MINUTES_PER_DAY: f32 = 24. * 60.;
const SNAP_MINUTES: f32 = 15.;
const HOUR_PX: f32 = 56.;
const PX_PER_MIN: f32 = HOUR_PX / 60.;
const DRAG_THRESHOLD_PX: f32 = 4.;
/// framer-motion's `PanSession` starts a drag once the pointer is this far from where it went down.
const PAN_THRESHOLD_PX: f32 = 3.;

/// JavaScript's `Math.round`: halves go up.
fn js_round(value: f32) -> f32 {
    (value + 0.5).floor()
}

/// EasyUI's `clamp`, which gives `max` when `min` is above it.
fn clamp(value: f32, min: f32, max: f32) -> f32 {
    max.min(min.max(value))
}

fn snap(minutes: f32) -> f32 {
    js_round(minutes / SNAP_MINUTES) * SNAP_MINUTES
}

/// EasyUI's `tasksOn`: the tasks of `date`, all-day ones first, then by start.
fn tasks_on<'a>(tasks: &'a [ScheduleTask], date: &str) -> Vec<&'a ScheduleTask> {
    let mut day: Vec<&ScheduleTask> = tasks.iter().filter(|task| task.date.as_str() == date).collect();
    day.sort_by_key(|task| task.start.map_or(-1, |start| start as i64));
    day
}

/// A timed task in its day's column: the `col`th of `cols` side by side.
#[derive(Clone, Debug, PartialEq)]
struct Placed {
    task: ScheduleTask,
    col: usize,
    cols: usize,
}

/// EasyUI's `layoutDay`: tasks that overlap share the column, each in the first sub-column free at its start, and
/// every task of a cluster of overlapping ones is as narrow as the cluster's widest row needs.
fn layout_day(day_tasks: Vec<ScheduleTask>) -> Vec<Placed> {
    let mut sorted: Vec<ScheduleTask> = day_tasks.into_iter().filter(|task| task.start.is_some()).collect();
    sorted.sort_by(|a, b| a.start.cmp(&b.start).then(b.duration.cmp(&a.duration)));
    let mut placed: Vec<Placed> = Vec::new();
    let mut cluster: Vec<usize> = Vec::new();
    let mut cluster_end = -1_i64;
    let mut col_ends: Vec<i64> = Vec::new();
    let flush = |placed: &mut Vec<Placed>, cluster: &mut Vec<usize>, col_ends: &mut Vec<i64>| {
        let total = col_ends.len().max(1);
        for &index in cluster.iter() {
            placed[index].cols = total;
        }
        cluster.clear();
        col_ends.clear();
    };
    for task in sorted {
        let start = i64::from(task.start.unwrap_or(0));
        let end = start + i64::from(task.duration.max(15));
        if !cluster.is_empty() && start >= cluster_end {
            flush(&mut placed, &mut cluster, &mut col_ends);
        }
        let col = match col_ends.iter().position(|&end| end <= start) {
            Some(col) => {
                col_ends[col] = end;
                col
            }
            None => {
                col_ends.push(end);
                col_ends.len() - 1
            }
        };
        cluster_end = cluster_end.max(end);
        cluster.push(placed.len());
        placed.push(Placed { task, col, cols: 1 });
    }
    flush(&mut placed, &mut cluster, &mut col_ends);
    placed
}

/// Where a row of the agenda is laid out: its top in the list and its height.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Slot {
    top: f32,
    height: f32,
}

/// framer-motion's `checkReorder`: the index the dragged row at `index` moves to, `offset` from where it is laid out
/// and moving by `velocity`, when its edge has passed the middle of the next row that way.
fn reorder_target(slots: &[Slot], index: usize, offset: f32, velocity: f32) -> Option<usize> {
    if velocity == 0. {
        return None;
    }
    let next = if velocity > 0. {
        index + 1
    } else {
        index.checked_sub(1)?
    };
    let (item, next_slot) = (slots.get(index)?, slots.get(next)?);
    let center = next_slot.top + next_slot.height / 2.;
    let passed = if velocity > 0. {
        item.top + item.height + offset > center
    } else {
        item.top + offset < center
    };
    passed.then_some(next)
}

// ---------------------------------------------------------------------------------------------------------------
// Colors

#[derive(Clone, Copy)]
struct Colors {
    dark: bool,
    /// `text-neutral-900`, `dark:text-text-primary`.
    fg: Hsla,
    /// `border-neutral-200`, `dark:border-[#222222]`.
    border: Hsla,
    /// `bg-white`, `dark:bg-surface`.
    card: Hsla,
    /// `bg-white`, `dark:bg-surface-raised`.
    raised: Hsla,
    /// `text-neutral-500`, `dark:text-[#8E8E8E]`.
    muted: Hsla,
    /// `text-neutral-400`, `dark:text-[#737373]`.
    faint: Hsla,
}

impl Colors {
    fn new(theme: &Theme) -> Self {
        let dark = theme.is_dark();
        let pick = |light: Hsla, dark_color: Hsla| if dark { dark_color } else { light };
        Self {
            dark,
            fg: pick(hex(tw::NEUTRAL_900), theme.text_primary),
            border: pick(hex(tw::NEUTRAL_200), hex(0x222222)),
            card: pick(gpui::white(), theme.surface),
            raised: pick(gpui::white(), theme.surface_raised),
            muted: pick(hex(tw::NEUTRAL_500), hex(0x8e8e8e)),
            faint: pick(hex(tw::NEUTRAL_400), hex(0x737373)),
        }
    }

    fn pick(&self, light: Hsla, dark: Hsla) -> Hsla {
        if self.dark { dark } else { light }
    }

    fn hex(&self, light: u32, dark: u32) -> Hsla {
        hex(if self.dark { dark } else { light })
    }
}

/// What a task block (`TASK_COLORS[…].event`) is drawn in.
#[derive(Clone, Copy)]
struct EventLook {
    from: Hsla,
    to: Hsla,
    text: Hsla,
    ring: Hsla,
}

fn event_look(color: ScheduleTaskColor, dark: bool) -> EventLook {
    let scale = color.scale().map(hex);
    match (color, dark) {
        (ScheduleTaskColor::Slate, true) => EventLook {
            from: scale[3].opacity(0.2),
            to: scale[3].opacity(0.05),
            text: scale[0],
            ring: scale[3].opacity(0.2),
        },
        (ScheduleTaskColor::Slate, false) => EventLook {
            from: scale[2],
            to: scale[0],
            text: scale[6],
            ring: scale[3].opacity(0.6),
        },
        (_, true) => EventLook {
            from: scale[4].opacity(0.3),
            to: scale[4].opacity(0.1),
            text: scale[0],
            ring: scale[4].opacity(0.25),
        },
        (_, false) => EventLook {
            from: scale[2],
            to: scale[0],
            text: scale[7],
            ring: scale[3].opacity(0.6),
        },
    }
}

/// The top and bottom of a color's swatch in the dialog.
fn swatch_colors(color: ScheduleTaskColor, dark: bool) -> (Hsla, Hsla) {
    let scale = color.scale().map(hex);
    match (color, dark) {
        (ScheduleTaskColor::Slate, true) => (scale[3].opacity(0.55), scale[3].opacity(0.2)),
        (_, true) => (scale[4].opacity(0.7), scale[4].opacity(0.25)),
        (_, false) => (scale[3], scale[1]),
    }
}

fn dot_color(color: ScheduleTaskColor) -> Hsla {
    let scale = color.scale().map(hex);
    if color == ScheduleTaskColor::Slate {
        scale[4]
    } else {
        scale[5]
    }
}

/// `bg-gradient-to-b from-… to-…`, which Tailwind v4 mixes in Oklab.
fn gradient(from: Hsla, to: Hsla) -> Background {
    linear_gradient(180., linear_color_stop(from, 0.), linear_color_stop(to, 1.)).color_space(ColorSpace::Oklab)
}

/// `ring-1 ring-inset`: a 1px line just inside a box of `radius`.
fn inset_ring(radius: Pixels, color: Hsla) -> Div {
    div()
        .absolute()
        .inset_0()
        .rounded(radius)
        .border_1()
        .border_color(color)
}

fn semibold<E: Styled>(element: E) -> E {
    element.font_weight(FontWeight::SEMIBOLD)
}

fn medium<E: Styled>(element: E) -> E {
    element.font_weight(FontWeight::MEDIUM)
}

/// How tall a day of the month view is with `count` tasks: its bottom border, its `p-1.5`, the day's number (24px and
/// `mb-1`), up to three chips (`py-0.5` round an 11px line, `gap-1` apart) and the "+N more" line after them.
fn month_cell_height(count: usize) -> f32 {
    let chips = count.min(3) as f32;
    let more = if count > 3 { 4. + 15.75 } else { 0. };
    1. + 12. + 24. + 4. + chips * (2. + 16.5 + 2.) + (chips - 1.).max(0.) * 4. + more
}

/// `text-[size]`, whose line is 1.5 times as tall (the page's `line-height`).
fn text<E: Styled>(element: E, size: f32) -> E {
    element.text_size(px(size)).line_height(px(size * 1.5))
}

// ---------------------------------------------------------------------------------------------------------------
// The planner

type TasksHandler = Rc<dyn Fn(&[ScheduleTask], &mut Window, &mut App)>;

/// What the dialog was opened for (EasyUI's `composer`).
#[derive(Clone)]
struct Draft {
    task: Option<ScheduleTask>,
    date: SharedString,
    start: Option<i32>,
    duration: Option<i32>,
}

impl Draft {
    fn new(date: SharedString, start: Option<i32>, duration: Option<i32>) -> Self {
        Self {
            task: None,
            date,
            start,
            duration,
        }
    }

    fn task(task: &ScheduleTask) -> Self {
        Self {
            task: Some(task.clone()),
            date: task.date.clone(),
            start: task.start.map(|start| start as i32),
            duration: None,
        }
    }
}

/// The dialog's own state (`TaskComposerModal`), which stays while it is open even when the draft changes.
struct Composer {
    draft: Draft,
    title: Entity<TextInput>,
    date_field: Entity<TextInput>,
    start_field: Entity<TextInput>,
    duration_field: Entity<TextInput>,
    date: SharedString,
    start: i32,
    duration: i32,
    color: ScheduleTaskColor,
    _subscriptions: Vec<Subscription>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DragMode {
    Move,
    Resize,
}

/// A task block the pointer is moving or stretching (EasyUI's `DragState`).
struct GridDrag {
    task: ScheduleTask,
    mode: DragMode,
    grab_offset: f32,
    origin: Point<Pixels>,
    start: f32,
    duration: f32,
    day_index: usize,
    days: Vec<SharedString>,
    moved: bool,
}

/// An agenda row the pointer is dragging by its handle.
struct AgendaDrag {
    id: SharedString,
    origin_y: Pixels,
    /// Where the row was drawn when it was grabbed.
    start_top: f32,
    dy: f32,
    started: bool,
}

/// Where an agenda row is drawn, which springs to where it is laid out.
struct RowMotion {
    value: SpringValue,
    target: f32,
}

#[derive(Clone, Default)]
struct TabBounds {
    list: Bounds<Pixels>,
    tabs: [Bounds<Pixels>; 3],
}

const VIEWS: [(ScheduleViewMode, &str); 3] = [
    (ScheduleViewMode::Day, "Day"),
    (ScheduleViewMode::Week, "Week"),
    (ScheduleViewMode::Month, "Month"),
];

/// EasyUI's `SchedulePlanner`. Make it with `cx.new(|cx| SchedulePlanner::new(id, cx))`.
pub struct SchedulePlanner {
    id: ElementId,
    controlled: Option<Vec<ScheduleTask>>,
    internal: Vec<ScheduleTask>,
    on_tasks_change: Option<TasksHandler>,
    sync_label: SharedString,
    today: SharedString,
    view: ScheduleViewMode,
    cursor: SharedString,
    selected: SharedString,
    composer: Option<Composer>,
    composer_open: bool,
    scroll: ScrollHandle,
    scrolled_for: Option<(SharedString, usize)>,
    columns: Entity<Bounds<Pixels>>,
    tabs: Entity<TabBounds>,
    grid_drag: Option<GridDrag>,
    agenda_drag: Option<AgendaDrag>,
    agenda_rows: HashMap<SharedString, RowMotion>,
    agenda_heights: Entity<HashMap<SharedString, f32>>,
    agenda_layout: Vec<(SharedString, Slot)>,
}

impl SchedulePlanner {
    /// A planner on 2026-11-22 (its "today" too), by the week, with EasyUI's demo tasks.
    pub fn new(id: impl Into<ElementId>, cx: &mut Context<Self>) -> Self {
        let today: SharedString = "2026-11-22".into();
        Self {
            id: id.into(),
            controlled: None,
            internal: default_schedule_tasks(),
            on_tasks_change: None,
            sync_label: "Synced".into(),
            today: today.clone(),
            view: ScheduleViewMode::Week,
            cursor: today.clone(),
            selected: today,
            composer: None,
            composer_open: false,
            scroll: ScrollHandle::new(),
            scrolled_for: None,
            columns: cx.new(|_| Bounds::default()),
            tabs: cx.new(|_| TabBounds::default()),
            grid_drag: None,
            agenda_drag: None,
            agenda_rows: HashMap::new(),
            agenda_heights: cx.new(|_| HashMap::new()),
            agenda_layout: Vec::new(),
        }
    }

    /// Shows `tasks`, which only its owner changes (with [`SchedulePlanner::set_tasks`], after
    /// [`SchedulePlanner::on_tasks_change`]).
    pub fn tasks(mut self, tasks: impl IntoIterator<Item = ScheduleTask>) -> Self {
        self.controlled = Some(tasks.into_iter().collect());
        self
    }

    /// The tasks it starts with when it keeps them itself.
    pub fn default_tasks(mut self, tasks: impl IntoIterator<Item = ScheduleTask>) -> Self {
        self.internal = tasks.into_iter().collect();
        self
    }

    /// Called with all the tasks after a task is added, moved, stretched, reordered, edited or deleted.
    pub fn on_tasks_change(mut self, handler: impl Fn(&[ScheduleTask], &mut Window, &mut App) + 'static) -> Self {
        self.on_tasks_change = Some(Rc::new(handler));
        self
    }

    /// The day it opens on (`YYYY-MM-DD`), which it also takes for today.
    pub fn initial_date(mut self, date: impl Into<SharedString>) -> Self {
        let date = date.into();
        self.today = date.clone();
        self.cursor = date.clone();
        self.selected = date;
        self
    }

    /// The view it opens in.
    pub fn initial_view(mut self, view: ScheduleViewMode) -> Self {
        self.view = view;
        self
    }

    /// The status next to the subtitle; an empty one hides it.
    pub fn sync_label(mut self, label: impl Into<SharedString>) -> Self {
        self.sync_label = label.into();
        self
    }

    /// Shows `tasks` from now on, which only its owner changes.
    pub fn set_tasks(&mut self, tasks: impl IntoIterator<Item = ScheduleTask>, cx: &mut Context<Self>) {
        self.controlled = Some(tasks.into_iter().collect());
        cx.notify();
    }

    /// The tasks it shows.
    pub fn current_tasks(&self) -> &[ScheduleTask] {
        self.controlled.as_deref().unwrap_or(&self.internal)
    }

    // -- Changing tasks ---------------------------------------------------------------------------------------

    fn commit(&mut self, next: Vec<ScheduleTask>, window: &mut Window, cx: &mut Context<Self>) {
        if self.controlled.is_none() {
            self.internal = next.clone();
        }
        if let Some(handler) = self.on_tasks_change.clone() {
            // The owner may update this planner from the handler, which it cannot while this update runs.
            window.defer(cx, move |window, cx| handler(&next, window, cx));
        }
        cx.notify();
    }

    fn update_task(
        &mut self,
        id: &str,
        patch: impl Fn(&mut ScheduleTask),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let next = self
            .current_tasks()
            .iter()
            .cloned()
            .map(|mut task| {
                if task.id == id {
                    patch(&mut task);
                }
                task
            })
            .collect();
        self.commit(next, window, cx);
    }

    fn toggle_done(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.update_task(id, |task| task.done = !task.done, window, cx);
    }

    /// EasyUI's `handleReorder`: the timed tasks of the agenda's day in the order `ids`, given the day's start times
    /// from the earliest.
    fn reorder(&mut self, ids: &[SharedString], window: &mut Window, cx: &mut Context<Self>) {
        let mut slots: Vec<u32> = tasks_on(self.current_tasks(), &self.selected)
            .into_iter()
            .filter_map(|task| task.start)
            .collect();
        slots.sort_unstable();
        let starts: HashMap<SharedString, Option<u32>> = ids
            .iter()
            .enumerate()
            .map(|(index, id)| (id.clone(), slots.get(index).copied()))
            .collect();
        let next = self
            .current_tasks()
            .iter()
            .cloned()
            .map(|mut task| {
                if let Some(start) = starts.get(&task.id) {
                    task.start = *start;
                }
                task
            })
            .collect();
        self.commit(next, window, cx);
    }

    // -- Navigation ---------------------------------------------------------------------------------------------

    fn days(&self) -> Vec<SharedString> {
        if self.view == ScheduleViewMode::Day {
            vec![self.cursor.clone()]
        } else {
            week_days(&self.cursor)
        }
    }

    fn step(&mut self, dir: i32, cx: &mut Context<Self>) {
        let next = match self.view {
            ScheduleViewMode::Day => add_days(&self.cursor, dir),
            ScheduleViewMode::Week => add_days(&self.cursor, 7 * dir),
            ScheduleViewMode::Month => add_months(&self.cursor, dir),
        };
        self.selected = match self.view {
            ScheduleViewMode::Month if same_month(&next, &self.today) => self.today.clone(),
            ScheduleViewMode::Month => format!("{}01", next.get(..8).unwrap_or(&next)).into(),
            ScheduleViewMode::Week => add_days(&self.selected, 7 * dir),
            ScheduleViewMode::Day => next.clone(),
        };
        self.cursor = next;
        cx.notify();
    }

    fn go_today(&mut self, cx: &mut Context<Self>) {
        self.cursor = self.today.clone();
        self.selected = self.today.clone();
        cx.notify();
    }

    fn subtitle(&self, days: &[SharedString]) -> String {
        let week = iso_week_number(&add_days(&start_of_week(&self.cursor), 1));
        match self.view {
            ScheduleViewMode::Day => format!(
                "Week {week} · {}, {}",
                format_weekday_long(&self.cursor),
                format_month_day(&self.cursor)
            ),
            ScheduleViewMode::Week => {
                let (first, last) = (&days[0], &days[6]);
                let end = if same_month(first, last) {
                    day_of_month(last).to_string()
                } else {
                    format_month_day(last)
                };
                format!("Week {week} · {} – {end}", format_month_day(first))
            }
            ScheduleViewMode::Month => {
                let in_month: Vec<SharedString> = month_grid_days(&self.cursor)
                    .into_iter()
                    .filter(|day| same_month(day, &self.cursor))
                    .collect();
                let (first, last) = (in_month.first(), in_month.last());
                format!(
                    "{} – {}",
                    first.map(|day| format_month_day(day)).unwrap_or_default(),
                    last.map(|day| day_of_month(day)).unwrap_or_default()
                )
            }
        }
    }

    // -- The dialog -------------------------------------------------------------------------------------------

    fn open_composer(&mut self, draft: Draft, window: &mut Window, cx: &mut Context<Self>) {
        if self.composer_open
            && let Some(composer) = self.composer.as_mut()
        {
            // React keeps the open dialog's fields when the draft changes under it.
            composer.draft = draft;
            cx.notify();
            return;
        }
        let task = draft.task.as_ref();
        let title = task.map(|task| task.title.to_string()).unwrap_or_default();
        let date = task.map_or(draft.date.clone(), |task| task.date.clone());
        let start = task
            .and_then(|task| task.start.map(|start| start as i32))
            .or(draft.start)
            .unwrap_or(9 * 60);
        let duration = task.map(|task| task.duration as i32).or(draft.duration).unwrap_or(60);
        let color = task.and_then(|task| task.color).unwrap_or_default();

        let title_field = cx.new(|cx| {
            TextInput::new(window, cx)
                .placeholder("Task title (e.g. System design)")
                .default_value(&title)
        });
        let date_field = cx.new(|cx| TextInput::new(window, cx).default_value(&date));
        let start_field = cx.new(|cx| TextInput::new(window, cx).default_value(format_time(start)));
        let duration_field = cx.new(|cx| TextInput::new(window, cx).default_value(duration.to_string()));
        let subscriptions = vec![
            cx.subscribe_in(
                &title_field,
                window,
                |this, _, event: &TextInputEvent, window, cx| match event {
                    TextInputEvent::Enter => this.submit(window, cx),
                    TextInputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &date_field,
                window,
                |this, field, event: &TextInputEvent, window, cx| match event {
                    TextInputEvent::Enter => this.submit(window, cx),
                    TextInputEvent::Change => {
                        let value = parse_date_field(field.read(cx).value());
                        if let (Some(value), Some(composer)) = (value, this.composer.as_mut()) {
                            composer.date = value;
                        }
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &start_field,
                window,
                |this, field, event: &TextInputEvent, window, cx| match event {
                    TextInputEvent::Enter => this.submit(window, cx),
                    TextInputEvent::Change => {
                        let value = parse_time_field(field.read(cx).value());
                        if let (Some(value), Some(composer)) = (value, this.composer.as_mut()) {
                            composer.start = value;
                        }
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &duration_field,
                window,
                |this, field, event: &TextInputEvent, window, cx| {
                    let Some(current) = this.composer.as_ref().map(|composer| composer.duration) else {
                        return;
                    };
                    let next = match event {
                        TextInputEvent::Enter => {
                            this.submit(window, cx);
                            return;
                        }
                        // A number field's value is "" while it holds no number, which `Number` makes 0.
                        TextInputEvent::Change => {
                            field.read(cx).value().trim().parse::<f64>().unwrap_or(0.).max(15.) as i32
                        }
                        TextInputEvent::Up => step_duration(current, true),
                        TextInputEvent::Down => step_duration(current, false),
                        _ => return,
                    };
                    if let Some(composer) = this.composer.as_mut() {
                        composer.duration = next;
                    }
                    let shown = next.to_string();
                    if field.read(cx).value() != shown {
                        field.update(cx, |field, cx| field.set_value(&shown, cx));
                    }
                    cx.notify();
                },
            ),
        ];
        title_field.update(cx, |input, cx| input.focus(window, cx));
        self.composer = Some(Composer {
            draft,
            title: title_field,
            date_field,
            start_field,
            duration_field,
            date,
            start,
            duration,
            color,
            _subscriptions: subscriptions,
        });
        self.composer_open = true;
        cx.notify();
    }

    fn close_composer(&mut self, cx: &mut Context<Self>) {
        self.composer_open = false;
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.composer_open {
            return;
        }
        let Some(composer) = self.composer.as_ref() else {
            return;
        };
        let title: SharedString = composer.title.read(cx).value().trim().to_string().into();
        if title.is_empty() {
            return;
        }
        let (date, start, duration, color) = (
            composer.date.clone(),
            composer.start.max(0) as u32,
            composer.duration.max(0) as u32,
            composer.color,
        );
        let editing = composer.draft.task.clone();
        match editing {
            Some(task) => {
                let (id, date) = (task.id.clone(), date.clone());
                self.update_task(
                    &id,
                    move |edited| {
                        edited.title = title.clone();
                        edited.date = date.clone();
                        edited.start = Some(start);
                        edited.duration = duration;
                        edited.done = task.done;
                        edited.color = Some(color);
                        edited.logged_minutes = task.logged_minutes;
                    },
                    window,
                    cx,
                );
            }
            None => {
                let mut next = self.current_tasks().to_vec();
                next.push(ScheduleTask {
                    id: new_task_id(),
                    title,
                    date: date.clone(),
                    start: Some(start),
                    duration,
                    done: false,
                    color: Some(color),
                    logged_minutes: None,
                    overdue: false,
                });
                self.commit(next, window, cx);
            }
        }
        self.selected = date;
        self.close_composer(cx);
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(task) = self.composer.as_ref().and_then(|composer| composer.draft.task.clone()) else {
            return;
        };
        let next = self
            .current_tasks()
            .iter()
            .filter(|other| other.id != task.id)
            .cloned()
            .collect();
        self.commit(next, window, cx);
        self.close_composer(cx);
    }

    // -- Dragging task blocks ---------------------------------------------------------------------------------

    fn begin_grid_drag(
        &mut self,
        task: &ScheduleTask,
        mode: DragMode,
        position: Point<Pixels>,
        days: &[SharedString],
        cx: &mut Context<Self>,
    ) {
        // The bottom edge's handler starts a stretch before the block's own handler sees the same press.
        if self.grid_drag.is_some() {
            return;
        }
        let Some(start) = task.start else {
            return;
        };
        let columns = *self.columns.read(cx);
        if columns.size.width <= px(0.) {
            return;
        }
        self.grid_drag = Some(GridDrag {
            task: task.clone(),
            mode,
            grab_offset: f32::from(position.y - columns.origin.y) / PX_PER_MIN - start as f32,
            origin: position,
            start: start as f32,
            duration: task.duration as f32,
            day_index: days.iter().position(|day| *day == task.date).unwrap_or(0),
            days: days.to_vec(),
            moved: false,
        });
        cx.notify();
    }

    fn drag_grid(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let columns = *self.columns.read(cx);
        let Some(drag) = self.grid_drag.as_mut() else {
            return;
        };
        let distance = position - drag.origin;
        if !drag.moved && f32::from(distance.x).hypot(f32::from(distance.y)) < DRAG_THRESHOLD_PX {
            return;
        }
        let pointer_minutes = f32::from(position.y - columns.origin.y) / PX_PER_MIN;
        match drag.mode {
            DragMode::Move => {
                drag.start = clamp(
                    snap(pointer_minutes - drag.grab_offset),
                    0.,
                    MINUTES_PER_DAY - drag.duration,
                );
                let across = f32::from(position.x - columns.origin.x) / f32::from(columns.size.width);
                let last = drag.days.len().saturating_sub(1) as f32;
                drag.day_index = clamp((across * drag.days.len() as f32).floor(), 0., last) as usize;
            }
            DragMode::Resize => {
                drag.duration = clamp(snap(pointer_minutes), drag.start + SNAP_MINUTES, MINUTES_PER_DAY) - drag.start;
            }
        }
        drag.moved = true;
        cx.notify();
    }

    fn end_grid_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.grid_drag.take() else {
            return;
        };
        cx.notify();
        if drag.moved {
            let date = drag.days[drag.day_index.min(drag.days.len() - 1)].clone();
            let (start, duration) = (drag.start as u32, drag.duration as u32);
            self.update_task(
                &drag.task.id,
                move |task| {
                    task.start = Some(start);
                    task.duration = duration;
                    task.date = date.clone();
                },
                window,
                cx,
            );
        } else {
            self.open_composer(Draft::task(&drag.task), window, cx);
        }
    }

    // -- Reordering the agenda --------------------------------------------------------------------------------

    fn begin_agenda_drag(&mut self, id: &SharedString, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(top) = self
            .agenda_layout
            .iter()
            .find(|(row, _)| row == id)
            .map(|(_, slot)| slot.top)
        else {
            return;
        };
        let start_top = self.agenda_rows.get(id).map_or(top, |row| row.value.value().0);
        self.agenda_drag = Some(AgendaDrag {
            id: id.clone(),
            origin_y: position.y,
            start_top,
            dy: 0.,
            started: false,
        });
        cx.notify();
    }

    fn drag_agenda(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.agenda_drag.as_mut() else {
            return;
        };
        let dy = f32::from(position.y - drag.origin_y);
        if !drag.started && dy.abs() < PAN_THRESHOLD_PX {
            return;
        }
        drag.started = true;
        let velocity = dy - drag.dy;
        drag.dy = dy;
        let (id, visual_top) = (drag.id.clone(), drag.start_top + dy);
        cx.notify();
        let slots: Vec<Slot> = self.agenda_layout.iter().map(|(_, slot)| *slot).collect();
        let Some(index) = self.agenda_layout.iter().position(|(row, _)| *row == id) else {
            return;
        };
        let offset = visual_top - slots[index].top;
        let Some(target) = reorder_target(&slots, index, offset, velocity) else {
            return;
        };
        let mut ids: Vec<SharedString> = self.agenda_layout.iter().map(|(row, _)| row.clone()).collect();
        let moved = ids.remove(index);
        ids.insert(target, moved);
        // Lay the rows out in the new order now: another move may come before the next frame does.
        let heights: Vec<f32> = ids
            .iter()
            .map(|id| {
                self.agenda_layout
                    .iter()
                    .find(|(row, _)| row == id)
                    .map_or(0., |(_, slot)| slot.height)
            })
            .collect();
        self.agenda_layout = stack(&ids, &heights);
        self.reorder(&ids, window, cx);
    }

    fn end_agenda_drag(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.agenda_drag.take() else {
            return;
        };
        let top = self
            .agenda_layout
            .iter()
            .find(|(row, _)| *row == drag.id)
            .map(|(_, slot)| slot.top);
        if let (Some(top), Some(row)) = (top, self.agenda_rows.get_mut(&drag.id))
            && drag.started
        {
            // `dragSnapToOrigin`'s inertia toward 0, with `dragElastic`'s bounce spring.
            row.value.spring_to(top, Spring::new(200., 40., 1.));
            row.target = top;
        }
        cx.notify();
    }
}

/// The tops of rows of `heights` stacked 6px apart (`space-y-1.5`).
fn stack(ids: &[SharedString], heights: &[f32]) -> Vec<(SharedString, Slot)> {
    let mut top = 0.;
    ids.iter()
        .zip(heights)
        .map(|(id, &height)| {
            let slot = Slot { top, height };
            top += height + 6.;
            (id.clone(), slot)
        })
        .collect()
}

/// EasyUI's ``task-${Date.now()}-${4 random base-36 digits}``.
fn new_task_id() -> SharedString {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let mut seed = (now.as_nanos() as u64) ^ 0x9e37_79b9_7f4a_7c15;
    let suffix: String = (0..4)
        .map(|_| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            char::from_digit(((seed >> 33) % 36) as u32, 36).unwrap_or('0')
        })
        .collect();
    format!("task-{}-{suffix}", now.as_millis()).into()
}

// ---------------------------------------------------------------------------------------------------------------
// Buttons

/// A `<button>` without a press scale: the pointer over it, and whether it shows `:focus-visible` (a key moved the
/// focus to it). Style it and add the focus outline then.
fn plain_button(window: &mut Window, cx: &mut App, id: &ElementId) -> (Stateful<Div>, Pointer, bool) {
    let state = Pointer::of(window, cx, id);
    let pointer = state.clone();
    let focus = button_focus(window, cx, id);
    let focused = crate::focus::is_focus_visible(&focus, window, cx);
    let element = div().id(id.clone()).relative().cursor_pointer();
    (data::tab_button(state.track(element), &focus), pointer, focused)
}

/// The focus handle of the [`plain_button`] `id`.
fn button_focus(window: &mut Window, cx: &mut App, id: &ElementId) -> FocusHandle {
    keyed_focus(window, cx, child_id(id, "focus"), true)
}

fn hovered(window: &mut Window, cx: &mut App, id: &ElementId) -> bool {
    Pointer::of(window, cx, id).hovered
}

// ---------------------------------------------------------------------------------------------------------------
// Drawing

impl Render for SchedulePlanner {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let colors = Colors::new(&theme);
        let tasks = self.current_tasks().to_vec();
        let enter = motion::animate_from(window, cx, child_id(&self.id, "enter"), 0., 1., Spring::SNAPPY);
        let xl = window.viewport_size().width >= tw::BREAKPOINT_XL;
        let days = self.days();

        let toolbar = self.toolbar(&days, colors, &theme, window, cx);
        let calendar = if self.view == ScheduleViewMode::Month {
            self.scrolled_for = None;
            self.month_grid(&tasks, colors, &theme, xl, window, cx)
        } else {
            self.time_grid(&days, &tasks, colors, &theme, window, cx)
        };
        let agenda = self.agenda(&tasks, colors, &theme, xl, window, cx);
        let composer = self.composer_layer(colors, &theme, window, cx);
        let tracker = self.pointer_tracker(cx);

        div()
            .relative()
            .top(px(8. * (1. - enter)))
            .opacity(enter.clamp(0., 1.))
            .overflow_hidden()
            .rounded(theme.rounded_2xl())
            .border_1()
            .border_color(colors.border)
            .bg(colors.card)
            .text_color(colors.fg)
            .tw_shadow_sm()
            .child(toolbar)
            .child(
                div()
                    .flex()
                    .map(|split| if xl { split.flex_row() } else { split.flex_col() })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .when(xl, |calendar| calendar.flex_1())
                            .child(calendar),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .border_color(colors.border)
                            .map(|aside| {
                                if xl {
                                    aside.w(px(316.)).flex_none().border_l_1()
                                } else {
                                    aside.border_t_1()
                                }
                            })
                            .children(agenda),
                    ),
            )
            .children(composer)
            .children(tracker)
    }
}

impl SchedulePlanner {
    /// Follows the pointer anywhere in the window while a block or a row is dragged. It comes last, so its release
    /// comes before the click of the column under it, as a `pointerup` comes before a `click`.
    fn pointer_tracker(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.grid_drag.is_some() {
            Some(
                pointer::follow(
                    cx.listener(|this, event: &MouseMoveEvent, _, cx| this.drag_grid(event.position, cx)),
                    cx.listener(|this, _: &MouseUpEvent, window, cx| this.end_grid_drag(window, cx)),
                )
                .into_any_element(),
            )
        } else if self.agenda_drag.is_some() {
            Some(
                pointer::follow(
                    cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                        this.drag_agenda(event.position, window, cx)
                    }),
                    cx.listener(|this, _: &MouseUpEvent, _, cx| this.end_agenda_drag(cx)),
                )
                .into_any_element(),
            )
        } else {
            None
        }
    }

    // -- Toolbar ----------------------------------------------------------------------------------------------

    fn toolbar(
        &mut self,
        days: &[SharedString],
        colors: Colors,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let emerald = colors.hex(tw::EMERALD_600, tw::EMERALD_400);
        let sync = (!self.sync_label.is_empty()).then(|| {
            medium(text(div(), 11.5))
                .flex()
                .items_center()
                .gap_1()
                .text_color(emerald)
                .child(Icon::new(IconName::CloudCheck).size(px(14.)).color(emerald))
                .child(self.sync_label.clone())
        });
        // `mr-auto` as the room left on the line: taffy 0.9 drops the line's `gap` when an auto margin takes that
        // room, and packs the buttons together.
        let heading = div()
            .flex_grow_1()
            .min_w_0()
            // `tracking-tight`
            .child(semibold(text(div(), 19.)).child(TrackedText::new(format_month_year(&self.cursor), -0.025)))
            .child(
                div()
                    .mt(px(2.))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x(px(10.))
                    .gap_y(px(4.))
                    .child(text(div(), 13.).text_color(colors.muted).child(self.subtitle(days)))
                    .children(sync),
            );

        let today = self.today_button(colors, theme, window, cx);
        let arrows = self.arrows(colors, theme, window, cx);
        let tabs = self.view_tabs(colors, theme, window, cx);
        let add = self.add_button(theme, window, cx);
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .border_b_1()
            .border_color(colors.border)
            .px_5()
            .py_4()
            .child(heading)
            .child(today)
            .child(arrows)
            .child(tabs)
            .child(add)
    }

    fn today_button(
        &mut self,
        colors: Colors,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = child_id(&self.id, "today");
        let over = hovered(window, cx, &id);
        let bg = transition_color(
            window,
            cx,
            child_id(&id, "bg"),
            match (over, colors.dark) {
                (true, true) => theme.surface_hover,
                (true, false) => hex(tw::NEUTRAL_50),
                (false, _) => colors.raised,
            },
            Tween::tailwind(0.15),
        );
        let (button, _) = ButtonLook {
            enabled: true,
            radius: theme.rounded_lg(),
            press_scale: 0.97,
            press: Tween::tailwind(0.15).into(),
            ring: None,
            outline: true,
            shadow: ShadowSize::Xs,
        }
        .build(window, cx, id, |_| Ground {
            bg,
            border: Some(colors.border),
            ring: None,
        });
        medium(text(button, 13.))
            .h(px(36.))
            .px(px(15.))
            .text_color(colors.pick(hex(tw::NEUTRAL_800), theme.text_primary))
            .child("Today")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.go_today(cx)))
    }

    fn arrows(&mut self, colors: Colors, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let inner = theme.rounded_lg() - px(1.);
        let buttons: Vec<Stateful<Div>> = [-1, 1]
            .into_iter()
            .map(|dir| {
                let id = child_id(&self.id, if dir < 0 { "previous" } else { "next" });
                let (button, pointer, focused) = plain_button(window, cx, &id);
                let bg = transition_color(
                    window,
                    cx,
                    child_id(&id, "bg"),
                    match (pointer.hovered, colors.dark) {
                        (true, true) => theme.surface_hover,
                        (true, false) => hex(tw::NEUTRAL_50),
                        (false, _) => colors.raised,
                    },
                    Tween::tailwind(0.15),
                );
                let color = transition_color(
                    window,
                    cx,
                    child_id(&id, "color"),
                    if pointer.hovered {
                        colors.pick(hex(tw::NEUTRAL_900), theme.text_primary)
                    } else {
                        colors.muted
                    },
                    Tween::tailwind(0.15),
                );
                let icon = if dir < 0 {
                    IconName::ArrowLeft
                } else {
                    IconName::ArrowRight
                };
                button
                    .w(px(36.))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(bg)
                    .map(|button| {
                        if dir < 0 {
                            button.rounded_l(inner).border_r_1().border_color(colors.border)
                        } else {
                            button.rounded_r(inner)
                        }
                    })
                    .child(Icon::new(icon).size(px(16.)).color(color))
                    .when(focused, |button| {
                        let outline = crate::focus::focus_visible(px(0.), theme.indicator_active);
                        // GPUI places it inside the left button's right border, which CSS's outline goes round.
                        button.child(if dir < 0 { outline.right(px(-5.)) } else { outline })
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.step(dir, cx)))
            })
            .collect();
        div()
            .flex()
            .h(px(36.))
            .overflow_hidden()
            .rounded(theme.rounded_lg())
            .border_1()
            .border_color(colors.border)
            .children(buttons)
    }

    fn view_tabs(&mut self, colors: Colors, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let radius = theme.rounded_md();
        let measured = self.tabs.read(cx).clone();
        let active = VIEWS.iter().position(|(view, _)| *view == self.view).unwrap_or(0);
        let ready = measured.tabs.iter().all(|tab| tab.size.width > px(0.));
        let indicator_bg = colors.pick(gpui::white(), hex(0x242424));
        let indicator_ring = colors.pick(hex(tw::NEUTRAL_200).opacity(0.8), hex(0x333333));
        let indicator = || {
            let mut shadows = vec![shadow(0., 0., 0., 1., indicator_ring)];
            shadows.extend(ShadowSize::Xs.shadows());
            div().absolute().rounded(radius).bg(indicator_bg).shadow(shadows)
        };
        // framer-motion's `layoutId`: the highlight springs from the tab it left to the one it is in.
        let moving = ready.then(|| {
            let tab = measured.tabs[active];
            let target = Bounds {
                origin: tab.origin - measured.list.origin,
                size: tab.size,
            };
            let bounds = layout::animate_bounds(window, cx, &child_id(&self.id, "tab"), target, Spring::SNAPPY);
            indicator()
                .left(bounds.left())
                .top(bounds.top())
                .w(bounds.size.width)
                .h(bounds.size.height)
        });
        let tabs: Vec<Stateful<Div>> = VIEWS
            .iter()
            .enumerate()
            .map(|(index, (view, label))| {
                let view = *view;
                let id = child_id(&self.id, format!("view-{label}"));
                let (button, pointer, focused) = plain_button(window, cx, &id);
                let is_active = index == active;
                let color = transition_color(
                    window,
                    cx,
                    child_id(&id, "color"),
                    if is_active || pointer.hovered {
                        colors.pick(hex(tw::NEUTRAL_900), theme.text_primary)
                    } else {
                        colors.muted
                    },
                    Tween::tailwind(0.15),
                );
                let tabs = self.tabs.clone();
                medium(text(button, 13.))
                    .flex()
                    .items_center()
                    .rounded(radius)
                    .px_3()
                    .text_color(color)
                    .child(layout::write_bounds(&tabs, move |tabs, bounds| {
                        layout::set(&mut tabs.tabs[index], bounds)
                    }))
                    .when(is_active && !ready, |button| button.child(indicator().inset_0()))
                    .child(div().relative().child(*label))
                    .when(focused, |button| {
                        button.child(crate::focus::focus_visible(radius, theme.indicator_active))
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.view = view;
                        cx.notify();
                    }))
            })
            .collect();
        let list = self.tabs.clone();
        div()
            .relative()
            .flex()
            .h(px(36.))
            .gap(px(2.))
            .rounded(theme.rounded_lg())
            .bg(colors.pick(hex(tw::NEUTRAL_100), theme.surface_raised))
            .p(px(3.))
            .child(layout::write_bounds(&list, |tabs, bounds| {
                layout::set(&mut tabs.list, bounds)
            }))
            .children(moving)
            .children(tabs)
    }

    fn add_button(&mut self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = child_id(&self.id, "add");
        let over = hovered(window, cx, &id);
        let bg = transition_color(
            window,
            cx,
            child_id(&id, "bg"),
            hex(if over { tw::TEAL_700 } else { tw::TEAL_600 }),
            Tween::tailwind(0.15),
        );
        let (button, _) = ButtonLook {
            enabled: true,
            radius: theme.rounded_lg(),
            press_scale: 0.97,
            press: Tween::tailwind(0.15).into(),
            ring: None,
            outline: true,
            shadow: ShadowSize::Sm,
        }
        .build(window, cx, id, |_| Ground::from(bg));
        medium(text(button, 13.))
            .h(px(36.))
            .gap(px(6.))
            .px(px(14.))
            .text_color(gpui::white())
            .child(Icon::new(IconName::Plus).size(px(16.)).color(gpui::white()))
            .child("Add task")
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                let draft = Draft::new(this.selected.clone(), Some(9 * 60), None);
                this.open_composer(draft, window, cx);
            }))
    }

    // -- Day and week views -----------------------------------------------------------------------------------

    fn time_grid(
        &mut self,
        days: &[SharedString],
        tasks: &[ScheduleTask],
        colors: Colors,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // EasyUI's effect on `[days[0], days.length]`: scroll to an hour and a half before the first task.
        let key = (days[0].clone(), days.len());
        if self.scrolled_for.as_ref() != Some(&key) {
            let first = tasks
                .iter()
                .filter(|task| days.contains(&task.date))
                .filter_map(|task| task.start)
                .min();
            let target = first.map_or(8. * 60., |start| start as f32 - 90.);
            self.scroll
                .set_offset(point(px(0.), px(-(target * PX_PER_MIN).max(0.))));
            self.scrolled_for = Some(key);
        }

        let header = self.day_headers(days, colors, theme, window, cx);
        let all_day = self.all_day_strip(days, tasks, colors, theme, window, cx);
        let hours = self.hour_grid(days, tasks, colors, theme, window, cx);
        // Chrome gives the overflowing box easyui.site's 6px scrollbar, past the sticky day headers and the hours.
        let shown = Scrollbar::shown(&self.scroll, true);
        let bar_id = child_id(&self.id, "scrollbar");
        div()
            .relative()
            .flex()
            .flex_col()
            .max_h(px(600.))
            .when(shown, |grid| grid.pr(px(scrollbar::WIDTH)))
            .child(header)
            .child(
                div()
                    .id(child_id(&self.id, "hours"))
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(all_day)
                    .child(hours),
            )
            .when(shown, |grid| {
                grid.child(Scrollbar::new(bar_id.clone(), &self.scroll, true))
            })
            .child(scrollbar::watch_overflow(bar_id, &self.scroll, true, shown, window, cx))
            .into_any_element()
    }

    fn day_headers(
        &mut self,
        days: &[SharedString],
        colors: Colors,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let buttons: Vec<Stateful<Div>> = days
            .iter()
            .enumerate()
            .map(|(index, day)| {
                let id = child_id(&self.id, format!("day-{day}"));
                let (button, pointer, focused) = plain_button(window, cx, &id);
                let (selected, today) = (*day == self.selected, *day == self.today);
                let bg = transition_color(
                    window,
                    cx,
                    child_id(&id, "bg"),
                    if selected {
                        colors.pick(hex(tw::TEAL_50).opacity(0.7), hex(tw::TEAL_950).opacity(0.25))
                    } else if pointer.hovered {
                        colors.pick(hex(tw::NEUTRAL_50), theme.surface_raised)
                    } else {
                        gpui::transparent_black()
                    },
                    Tween::tailwind(0.15),
                );
                let day = day.clone();
                button
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_3()
                    .bg(bg)
                    .when(index > 0, |button| button.border_l_1().border_color(colors.border))
                    .child(
                        medium(text(div(), 11.))
                            .text_color(if today {
                                colors.hex(tw::TEAL_600, tw::TEAL_400)
                            } else {
                                colors.faint
                            })
                            // `tracking-[0.06em]`
                            .child(TrackedText::new(format_weekday_short(&day), 0.06)),
                    )
                    .child(
                        semibold(text(div(), 15.))
                            .tw_tabular_nums()
                            .text_color(if today {
                                colors.hex(tw::TEAL_700, tw::TEAL_300)
                            } else {
                                colors.fg
                            })
                            .child(day_of_month(&day).to_string()),
                    )
                    .when(focused, |button| {
                        button.child(crate::focus::focus_visible(px(0.), theme.indicator_active))
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if this.view == ScheduleViewMode::Day {
                            this.cursor = day.clone();
                        } else {
                            this.selected = day.clone();
                        }
                        cx.notify();
                    }))
            })
            .collect();
        div()
            .flex()
            .flex_none()
            .border_b_1()
            .border_color(colors.border)
            .bg(colors.card)
            .child(div().w(px(64.)).flex_none().border_r_1().border_color(colors.border))
            .child(div().flex_1().flex().children(buttons))
    }

    fn all_day_strip(
        &mut self,
        days: &[SharedString],
        tasks: &[ScheduleTask],
        colors: Colors,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let cells: Vec<Stateful<Div>> = days
            .iter()
            .enumerate()
            .map(|(index, day)| {
                let chips: Vec<Stateful<Div>> = tasks_on(tasks, day)
                    .into_iter()
                    .filter(|task| task.start.is_none())
                    .map(|task| {
                        self.task_chip(task, theme.rounded_md(), px(8.), 1., colors, theme, window, cx)
                            .mb_1()
                    })
                    .collect();
                let day = day.clone();
                div()
                    .id(child_id(&self.id, format!("all-day-{day}")))
                    .flex_1()
                    .min_w_0()
                    .min_h(px(34.))
                    .cursor_pointer()
                    .p_1()
                    .when(index > 0, |cell| cell.border_l_1().border_color(colors.border))
                    .children(chips)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.open_composer(Draft::new(day.clone(), None, None), window, cx);
                    }))
            })
            .collect();
        div()
            .flex()
            .border_b_1()
            .border_color(colors.border)
            .bg(colors.pick(hex(tw::NEUTRAL_50).opacity(0.6), hex(0x121212)))
            .child(
                medium(text(div(), 10.))
                    .w(px(64.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_end()
                    .border_r_1()
                    .border_color(colors.border)
                    .px_2()
                    .py_2()
                    .text_color(colors.faint)
                    // `tracking-wider`
                    .child(TrackedText::new("ALL DAY", 0.05)),
            )
            .child(div().flex_1().flex().children(cells))
    }

    /// A task as a one-line button (the all-day strip's and the month view's), which opens it in the dialog.
    #[allow(clippy::too_many_arguments)]
    fn task_chip(
        &mut self,
        task: &ScheduleTask,
        radius: Pixels,
        pad_x: Pixels,
        pad_y: f32,
        colors: Colors,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let look = event_look(task.color.unwrap_or_default(), colors.dark);
        let id = child_id(&self.id, format!("chip-{}", task.id));
        let (button, _, focused) = plain_button(window, cx, &id);
        let open = task.clone();
        medium(text(button, 11.))
            .w_full()
            .px(pad_x)
            .py(px(pad_y))
            .rounded(radius)
            .bg(gradient(look.from, look.to))
            .text_color(look.text)
            .when(task.done, |chip| chip.opacity(0.6).line_through())
            .child(crate::truncate::truncated(task.title.clone()))
            .child(inset_ring(radius, look.ring))
            .when(focused, |chip| {
                chip.child(crate::focus::focus_visible(radius, theme.indicator_active))
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_composer(Draft::task(&open), window, cx);
            }))
    }

    fn hour_grid(
        &mut self,
        days: &[SharedString],
        tasks: &[ScheduleTask],
        colors: Colors,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let gutter = div()
            .w(px(64.))
            .flex_none()
            .border_r_1()
            .border_color(colors.border)
            .children((0..24).map(|hour| {
                text(div(), 11.)
                    .tw_tabular_nums()
                    .h(px(HOUR_PX))
                    .flex()
                    .justify_end()
                    .pr_2()
                    .text_color(colors.faint)
                    .child(div().relative().top(px(-8.)).child(if hour == 0 {
                        String::new()
                    } else {
                        format!("{hour:02}:00")
                    }))
            }));
        let lines = div().absolute().inset_0().children((0..24).map(|_| {
            div()
                .h(px(HOUR_PX))
                .border_b_1()
                .border_color(colors.hex(tw::NEUTRAL_100, 0x1b1b1b))
        }));
        let drag = self
            .grid_drag
            .as_ref()
            .filter(|drag| drag.moved)
            .map(|drag| (drag.task.id.clone(), drag.day_index, drag.start, drag.duration));
        let columns: Vec<Stateful<Div>> = days
            .iter()
            .enumerate()
            .map(|(index, day)| {
                let mut day_tasks: Vec<ScheduleTask> = tasks
                    .iter()
                    .filter(|task| {
                        task.date == *day && task.start.is_some() && drag.as_ref().is_none_or(|(id, ..)| *id != task.id)
                    })
                    .cloned()
                    .collect();
                if let Some((id, day_index, start, duration)) = &drag
                    && *day_index == index
                    && let Some(task) = tasks.iter().find(|task| task.id == *id)
                {
                    let mut task = task.clone();
                    task.start = Some(*start as u32);
                    task.duration = *duration as u32;
                    task.date = day.clone();
                    day_tasks.push(task);
                }
                let blocks: Vec<Div> = layout_day(day_tasks)
                    .into_iter()
                    .map(|placed| self.task_block(&placed, days, colors, theme, window, cx))
                    .collect();
                let create_day = day.clone();
                div()
                    .id(child_id(&self.id, format!("column-{day}")))
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .when(index > 0, |column| column.border_l_1().border_color(colors.border))
                    .when(*day == self.selected, |column| {
                        column.bg(colors.pick(hex(tw::TEAL_50).opacity(0.2), hex(tw::TEAL_950).opacity(0.1)))
                    })
                    .children(blocks)
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        let Some(position) = event.mouse_position() else {
                            return;
                        };
                        let top = this.columns.read(cx).origin.y;
                        let minutes = snap(clamp(
                            f32::from(position.y - top) / PX_PER_MIN,
                            0.,
                            MINUTES_PER_DAY - 60.,
                        ));
                        let draft = Draft::new(create_day.clone(), Some(minutes as i32), Some(60));
                        this.open_composer(draft, window, cx);
                    }))
            })
            .collect();
        div().relative().flex().h(px(24. * HOUR_PX)).child(gutter).child(
            div()
                .relative()
                .flex_1()
                .flex()
                .child(layout::write_bounds(&self.columns, layout::set))
                .child(lines)
                .children(columns),
        )
    }

    fn task_block(
        &mut self,
        placed: &Placed,
        days: &[SharedString],
        colors: Colors,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let task = &placed.task;
        let look = event_look(task.color.unwrap_or_default(), colors.dark);
        let start = task.start.unwrap_or(0) as f32;
        let height = (task.duration as f32 * PX_PER_MIN).max(24.);
        let width = 1. / placed.cols as f32;
        let radius = theme.rounded_xl();
        let id = child_id(&self.id, format!("block-{}", task.id));
        let state = Pointer::of(window, cx, &id);
        let over = state.hovered;
        let dragged = self
            .grid_drag
            .as_ref()
            .filter(|drag| drag.task.id == task.id)
            .map(|drag| drag.mode);

        let toggle_id = child_id(&id, "done");
        let (toggle, _, toggle_focused) = plain_button(window, cx, &toggle_id);
        let toggle_focus = button_focus(window, cx, &toggle_id);
        let toggle_opacity = motion::animate(
            window,
            cx,
            child_id(&toggle_id, "opacity"),
            if task.done || over { 1. } else { 0. },
            Tween::tailwind(0.15),
        );
        let toggle_task = task.id.clone();
        let toggle = toggle
            .size(px(16.))
            .flex_none()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .opacity(toggle_opacity)
            .map(|toggle| {
                if task.done {
                    toggle
                        .bg(colors.pick(hex(tw::NEUTRAL_500).opacity(0.6), gpui::white().opacity(0.25)))
                        .child(
                            Icon::new(IconName::Check)
                                .size(px(10.))
                                .stroke_width(3.)
                                .color(gpui::white()),
                        )
                } else {
                    toggle.border_1().border_color(look.text.opacity(0.3))
                }
            })
            .when(toggle_focused, |toggle| {
                let border = if task.done { 0. } else { 1. };
                toggle.child(crate::focus::outline_with_border(
                    px(8.),
                    border,
                    2.,
                    2.,
                    theme.indicator_active,
                ))
            })
            // `onPointerDown={stopPropagation}` keeps the block from starting a drag; the press still focuses the button.
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&toggle_focus, cx);
                cx.stop_propagation();
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.toggle_done(&toggle_task, window, cx);
            }));

        let move_task = task.clone();
        let move_days = days.to_vec();
        let resize_task = task.clone();
        let resize_days = days.to_vec();
        let block = div()
            .id(id.clone())
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(radius)
            .px(px(10.))
            .py(px(6.))
            .bg(gradient(look.from, look.to))
            .text_color(look.text)
            .map(|block| match dragged {
                Some(DragMode::Move) => block.cursor_grabbing(),
                _ => block.cursor_grab().active(|style| style.cursor_grabbing()),
            })
            .when(task.done, |block| block.opacity(0.75))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.begin_grid_drag(&move_task, DragMode::Move, event.position, &move_days, cx);
                }),
            )
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(6.))
                    .child(
                        semibold(crate::truncate::truncated(task.title.clone()))
                            .flex_1()
                            .text_size(px(12.))
                            .line_height(px(15.))
                            .when(task.done, |title| title.line_through().opacity(0.75)),
                    )
                    .child(toggle),
            )
            .when(height >= 38., |block| {
                block.child(
                    text(div(), 11.)
                        .tw_tabular_nums()
                        .mt(px(2.))
                        .opacity(0.75)
                        .child(format_range(start as i32, task.duration as i32)),
                )
            })
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(8.))
                    .cursor(CursorStyle::ResizeUpDown)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            this.begin_grid_drag(&resize_task, DragMode::Resize, event.position, &resize_days, cx);
                        }),
                    ),
            )
            .child(inset_ring(radius, look.ring));
        div()
            .absolute()
            .top(px(start * PX_PER_MIN + 1.))
            .h(px(height - 2.))
            .left(relative(placed.col as f32 * width))
            .w(relative(width))
            .px(px(3.))
            .child(state.track(block))
    }

    // -- Month view -------------------------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn month_grid(
        &mut self,
        tasks: &[ScheduleTask],
        colors: Colors,
        theme: &Theme,
        xl: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let days = month_grid_days(&self.cursor);
        let header = div()
            .grid()
            .grid_cols(7)
            .border_b_1()
            .border_color(colors.border)
            .children(days[..7].iter().enumerate().map(|(index, day)| {
                medium(text(div(), 11.))
                    .when(index > 0, |cell| cell.border_l_1().border_color(colors.border))
                    .px_3()
                    .py(px(10.))
                    .text_color(colors.faint)
                    // `tracking-[0.06em]`
                    .child(TrackedText::new(format_weekday_short(day), 0.06))
            }));
        // CSS makes each `minmax(0, 1fr)` row of `grid-rows-6` as tall as the tallest cell in a grid of unset height;
        // taffy 0.9 gives those rows no height there and draws the weeks over each other. So the rows are left to their
        // cells, which are all at least as tall as the tallest one's content.
        let tallest = days
            .iter()
            .map(|day| month_cell_height(tasks_on(tasks, day).len()))
            .fold(96., f32::max);
        let cells: Vec<Stateful<Div>> = days
            .iter()
            .enumerate()
            .map(|(index, day)| self.month_cell(index, day, tasks, tallest, colors, theme, xl, window, cx))
            .collect();
        div()
            .flex()
            .flex_grow_1()
            .flex_col()
            .child(header)
            .child(div().flex_grow_1().grid().grid_cols(7).children(cells))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn month_cell(
        &mut self,
        index: usize,
        day: &SharedString,
        tasks: &[ScheduleTask],
        height: f32,
        colors: Colors,
        theme: &Theme,
        xl: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let in_month = same_month(day, &self.cursor);
        let id = child_id(&self.id, format!("month-{day}"));
        let bg = transition_color(
            window,
            cx,
            child_id(&id, "bg"),
            if *day == self.selected {
                colors.pick(hex(tw::TEAL_50).opacity(0.5), hex(tw::TEAL_950).opacity(0.2))
            } else if !in_month {
                colors.pick(hex(tw::NEUTRAL_50).opacity(0.6), hex(0x121212))
            } else {
                gpui::transparent_black()
            },
            Tween::tailwind(0.15),
        );

        let number_id = child_id(&id, "number");
        let (number, pointer, focused) = plain_button(window, cx, &number_id);
        let is_today = *day == self.today;
        let open_day = day.clone();
        let number = medium(number.text_size(px(12.)).line_height(px(18.)))
            .tw_tabular_nums()
            .size(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .map(|number| {
                if is_today {
                    number.bg(hex(tw::TEAL_600)).text_color(gpui::white())
                } else {
                    number
                        .text_color(colors.pick(hex(tw::NEUTRAL_700), theme.text_secondary))
                        .when(pointer.hovered, |number| {
                            number.bg(colors.pick(hex(tw::NEUTRAL_200).opacity(0.7), hex(0x222222)))
                        })
                }
            })
            .child(day_of_month(day).to_string())
            .when(focused, |number| {
                number.child(crate::focus::focus_visible(px(12.), theme.indicator_active))
            });
        let number = number.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.cursor = open_day.clone();
            this.view = ScheduleViewMode::Day;
            cx.notify();
        }));

        let day_tasks = tasks_on(tasks, day);
        let more = day_tasks.len().saturating_sub(3);
        let chips: Vec<Stateful<Div>> = day_tasks
            .into_iter()
            .take(3)
            .map(|task| self.task_chip(task, theme.rounded(), px(6.), 2., colors, theme, window, cx))
            .collect();
        let select = day.clone();
        div()
            .id(id)
            .min_h(px(height))
            .cursor_pointer()
            .border_b_1()
            .border_color(colors.border)
            .when(index > 0, |cell| cell.border_l_1())
            // The calendar fills the card's rounded corner there; clip what would show past it.
            .when(xl && index == 35, |cell| cell.rounded_bl(theme.rounded_2xl() - px(1.)))
            .p(px(6.))
            .bg(bg)
            .when(!in_month, |cell| cell.opacity(0.5))
            .child(div().mb_1().flex().items_center().justify_between().child(number))
            .child(div().flex().flex_col().gap_1().children(chips).when(more > 0, |list| {
                list.child(
                    div()
                        .px_1()
                        .text_size(px(10.5))
                        .line_height(px(15.75))
                        .text_color(hex(tw::NEUTRAL_400))
                        .child(format!("+{more} more")),
                )
            }))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.selected = select.clone();
                cx.notify();
                if event.click_count() == 2 {
                    this.open_composer(Draft::new(select.clone(), Some(9 * 60), None), window, cx);
                }
            }))
    }

    // -- Agenda -----------------------------------------------------------------------------------------------

    fn agenda(
        &mut self,
        tasks: &[ScheduleTask],
        colors: Colors,
        theme: &Theme,
        xl: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let date = self.selected.clone();
        let day_tasks: Vec<ScheduleTask> = tasks_on(tasks, &date).into_iter().cloned().collect();
        let all_day: Vec<&ScheduleTask> = day_tasks.iter().filter(|task| task.start.is_none()).collect();
        let timed: Vec<&ScheduleTask> = day_tasks.iter().filter(|task| task.start.is_some()).collect();
        let done = day_tasks.iter().filter(|task| task.done).count();
        let label = if date == self.today {
            "Today"
        } else if date == add_days(&self.today, 1) {
            "Tomorrow"
        } else {
            format_weekday_long(&date)
        };
        let heading = format!("{label}, {}", format_month_day(&date));
        let add_id = child_id(&self.id, "agenda-add");
        let (add, pointer, focused) = plain_button(window, cx, &add_id);
        let add_color = transition_color(
            window,
            cx,
            child_id(&add_id, "color"),
            if pointer.hovered {
                colors.pick(hex(tw::NEUTRAL_900), theme.text_primary)
            } else {
                colors.muted
            },
            Tween::tailwind(0.15),
        );
        let add = add
            .size(px(32.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme.rounded_lg())
            .border_1()
            .border_color(colors.border)
            .bg(colors.pick(hex(tw::NEUTRAL_50), theme.surface_raised))
            .child(Icon::new(IconName::Plus).size(px(16.)).color(add_color))
            .when(focused, |add| {
                add.child(crate::focus::outline_with_border(
                    theme.rounded_lg(),
                    1.,
                    2.,
                    2.,
                    theme.indicator_active,
                ))
            })
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                let draft = Draft::new(this.selected.clone(), Some(9 * 60), None);
                this.open_composer(draft, window, cx);
            }));
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .border_b_1()
            .border_color(colors.border)
            .px_5()
            .py_4()
            .child(
                div()
                    .min_w_0()
                    .child(
                        // `tracking-tight`, the date after the label in a span of its own color and weight.
                        semibold(text(div(), 15.))
                            .flex()
                            .child(TrackedText::new(label, -0.025))
                            .child(
                                div()
                                    .text_color(colors.muted)
                                    .font_weight(FontWeight::NORMAL)
                                    .child(TrackedText::new(heading[label.len()..].to_string(), -0.025)),
                            ),
                    )
                    .child(
                        text(div(), 12.)
                            .mt(px(2.))
                            .text_color(colors.muted)
                            .child(if day_tasks.is_empty() {
                                "Nothing planned".to_string()
                            } else {
                                format!("{} planned · {done} done", day_tasks.len())
                            }),
                    ),
            )
            .child(add);

        let body = if day_tasks.is_empty() {
            self.agenda_rows.clear();
            self.agenda_layout.clear();
            div()
                .flex()
                .flex_col()
                .items_center()
                .px_4()
                .py_10()
                .child(
                    div()
                        .size(px(40.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(theme.rounded_xl())
                        .border_1()
                        .border_color(colors.border)
                        .bg(colors.pick(hex(tw::NEUTRAL_50), theme.surface_raised))
                        .child(
                            Icon::new(IconName::CalendarClock)
                                .size(px(20.))
                                .stroke_width(1.6)
                                .color(hex(tw::NEUTRAL_400)),
                        ),
                )
                .child(medium(text(div(), 13.)).mt_3().child("A free day"))
                .child(
                    text(div(), 12.)
                        .mt_1()
                        .text_center()
                        .text_color(colors.muted)
                        .child("Click the + button or any slot on the grid to schedule a task."),
                )
        } else {
            let all_day_rows: Vec<Div> = all_day
                .iter()
                .map(|task| self.agenda_row(task, false, 0., colors, theme, window, cx))
                .collect();
            let timed_rows = self.timed_rows(&timed, colors, theme, window, cx);
            div()
                .when(!all_day_rows.is_empty(), |body| {
                    body.child(div().mb_2().flex().flex_col().gap(px(6.)).children(all_day_rows))
                })
                .child(div().flex().flex_col().gap(px(6.)).children(timed_rows))
                .when(timed.len() > 1, |body| {
                    body.child(
                        text(div(), 11.)
                            .mt_3()
                            .px_2()
                            .text_color(colors.faint)
                            .child("Drag by the handle to reorder; tasks swap time slots."),
                    )
                })
        };
        let body = div()
            .id(child_id(&self.id, "agenda-body"))
            .px_3()
            .py_3()
            .when(xl, |scroll| scroll.flex_1().min_h_0().overflow_y_scroll())
            .child(body);
        let overview = self.week_overview(tasks, colors, theme, window, cx);
        vec![
            header.into_any_element(),
            body.into_any_element(),
            overview.into_any_element(),
        ]
    }

    /// The agenda's timed rows, each drawn where it springs to (framer-motion's layout animation) and the dragged one
    /// under the pointer, above the others.
    fn timed_rows(
        &mut self,
        timed: &[&ScheduleTask],
        colors: Colors,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let ids: Vec<SharedString> = timed.iter().map(|task| task.id.clone()).collect();
        let heights = self.agenda_heights.read(cx).clone();
        let measured: Option<Vec<f32>> = ids.iter().map(|id| heights.get(id).copied()).collect();
        self.agenda_rows.retain(|id, _| ids.contains(id));
        let mut offsets = vec![0.; ids.len()];
        if let Some(heights) = measured {
            self.agenda_layout = stack(&ids, &heights);
            let mut moving = false;
            for (index, (id, slot)) in self.agenda_layout.iter().enumerate() {
                let row = self.agenda_rows.entry(id.clone()).or_insert_with(|| RowMotion {
                    value: SpringValue::new(slot.top),
                    target: slot.top,
                });
                match self.agenda_drag.as_ref().filter(|drag| drag.id == *id && drag.started) {
                    Some(drag) => {
                        row.value.set(drag.start_top + drag.dy);
                        row.target = slot.top;
                    }
                    None if row.target != slot.top => {
                        row.value.spring_to(slot.top, Spring::SNAPPY);
                        row.target = slot.top;
                    }
                    None => {}
                }
                let (value, still) = row.value.value();
                moving |= still;
                offsets[index] = value - slot.top;
            }
            if moving {
                window.request_animation_frame();
            }
        } else {
            self.agenda_layout.clear();
        }
        timed
            .iter()
            .zip(offsets)
            .map(|(task, offset)| {
                let dragging = self.agenda_drag.as_ref().is_some_and(|drag| drag.id == task.id);
                let lift = motion::animate(
                    window,
                    cx,
                    child_id(&self.id, format!("lift-{}", task.id)),
                    if self
                        .agenda_drag
                        .as_ref()
                        .is_some_and(|drag| drag.id == task.id && drag.started)
                    {
                        1.
                    } else {
                        0.
                    },
                    Spring::SNAPPY,
                );
                let row = self
                    .agenda_row(task, true, lift, colors, theme, window, cx)
                    .top(px(offset));
                if dragging || lift > 0.001 {
                    deferred(row).into_any_element()
                } else {
                    row.into_any_element()
                }
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn agenda_row(
        &mut self,
        task: &ScheduleTask,
        draggable: bool,
        lift: f32,
        colors: Colors,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let radius = theme.rounded_xl();
        let id = child_id(&self.id, format!("agenda-{}", task.id));
        let color = task.color.unwrap_or_default();

        let handle =
            if draggable {
                let grip_id = child_id(&id, "grip");
                let (grip, pointer, focused) = plain_button(window, cx, &grip_id);
                let grab = task.id.clone();
                grip.h(px(28.))
                    .w(px(16.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_grab()
                    .active(|style| style.cursor_grabbing())
                    .child(Icon::new(IconName::GripVertical).size(px(16.)).color(
                        match (pointer.hovered, colors.dark) {
                            (true, true) => theme.text_primary,
                            (true, false) => hex(tw::NEUTRAL_700),
                            (false, true) => hex(0x666666),
                            (false, false) => hex(tw::NEUTRAL_400),
                        },
                    ))
                    .when(focused, |grip| {
                        grip.child(crate::focus::focus_visible(px(0.), theme.indicator_active))
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            this.begin_agenda_drag(&grab, event.position, cx)
                        }),
                    )
                    .into_any_element()
            } else {
                div().w(px(16.)).flex_none().into_any_element()
            };

        let toggle_id = child_id(&id, "done");
        let (toggle, pointer, focused) = plain_button(window, cx, &toggle_id);
        let toggle_bg = transition_color(
            window,
            cx,
            child_id(&toggle_id, "bg"),
            if task.done {
                hex(tw::TEAL_600)
            } else {
                gpui::transparent_black()
            },
            Tween::tailwind(0.15),
        );
        let toggle_border = transition_color(
            window,
            cx,
            child_id(&toggle_id, "border"),
            if task.done {
                gpui::transparent_black()
            } else if pointer.hovered {
                hex(tw::TEAL_500)
            } else {
                colors.hex(tw::NEUTRAL_300, 0x444444)
            },
            Tween::tailwind(0.15),
        );
        let toggle_task = task.id.clone();
        let toggle = toggle
            .size(px(18.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(toggle_bg)
            .when(!task.done, |toggle| toggle.border_1().border_color(toggle_border))
            .when(task.done, |toggle| {
                toggle.child(
                    Icon::new(IconName::Check)
                        .size(px(12.))
                        .stroke_width(3.)
                        .color(gpui::white()),
                )
            })
            .when(focused, |toggle| {
                let border = if task.done { 0. } else { 1. };
                toggle.child(crate::focus::outline_with_border(
                    px(9.),
                    border,
                    2.,
                    2.,
                    theme.indicator_active,
                ))
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.toggle_done(&toggle_task, window, cx)));

        let open_id = child_id(&id, "open");
        let (open, _, focused) = plain_button(window, cx, &open_id);
        let open_task = task.clone();
        let teal = colors.hex(tw::TEAL_600, tw::TEAL_400);
        let badge = task.logged_minutes.filter(|minutes| *minutes > 0).map(|minutes| {
            medium(div().text_size(px(10.5)).line_height(px(15.75)))
                .tw_tabular_nums()
                .flex()
                .items_center()
                .gap(px(2.))
                .rounded(theme.rounded())
                .bg(hex(tw::TEAL_500).opacity(0.1))
                .px(px(6.))
                .py(px(1.))
                .text_color(teal)
                .child(Icon::new(IconName::Timer).size(px(10.)).color(teal))
                .child(format_duration(minutes))
        });
        let open = open
            .min_w_0()
            .flex_1()
            .flex()
            .flex_col()
            .child(
                medium(text(crate::truncate::truncated(task.title.clone()), 13.)).when(task.done, |title| {
                    title.text_color(colors.hex(tw::NEUTRAL_400, 0x737373)).line_through()
                }),
            )
            .child(
                text(div(), 11.5)
                    .mt(px(2.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_color(colors.muted)
                    .child(div().size(px(6.)).flex_none().rounded_full().bg(dot_color(color)))
                    .child(match task.start {
                        None => "All day".to_string(),
                        Some(start) => format_range(start as i32, task.duration as i32),
                    })
                    .children(badge),
            )
            .when(focused, |open| {
                open.child(crate::focus::focus_visible(px(0.), theme.indicator_active))
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.open_composer(Draft::task(&open_task), window, cx)
            }));

        let card_bg = colors.raised;
        let ground = pressable::scaled(1. + 0.02 * lift)
            .rounded(radius)
            .bg(card_bg)
            .border_1()
            .border_color(colors.border)
            .when(lift > 0.001, |ground| {
                ground.shadow(vec![shadow(
                    0.,
                    12. * lift,
                    28. * lift,
                    -10. * lift,
                    gpui::black().opacity(0.25 * lift.clamp(0., 1.)),
                )])
            });
        let heights = self.agenda_heights.clone();
        let row_id = task.id.clone();
        div()
            .relative()
            .child(ground)
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p(px(9.))
                    .child(handle)
                    .child(toggle)
                    .child(open),
            )
            .child(layout::write_bounds(&heights, move |heights, bounds| {
                let height = f32::from(bounds.size.height);
                heights.insert(row_id, height) != Some(height)
            }))
    }

    fn week_overview(
        &mut self,
        tasks: &[ScheduleTask],
        colors: Colors,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let days = week_days(&self.selected);
        let in_week: Vec<&ScheduleTask> = tasks.iter().filter(|task| days.contains(&task.date)).collect();
        let mut counts = [
            ("todo", "Not started", hex(tw::SKY_400), 0_usize),
            ("doing", "In progress", hex(tw::VIOLET_400), 0),
            ("late", "Overdue", hex(tw::AMBER_400), 0),
            ("done", "Completed", hex(tw::EMERALD_500), 0),
        ];
        for task in &in_week {
            let status = if task.done {
                3
            } else if task.overdue || task.date.as_str() < self.today.as_str() {
                2
            } else if task.logged_minutes.is_some_and(|minutes| minutes > 0) {
                1
            } else {
                0
            };
            counts[status].3 += 1;
        }
        let end = if same_month(&days[0], &days[6]) {
            day_of_month(&days[6]).to_string()
        } else {
            format_month_day(&days[6])
        };
        let bar = if in_week.is_empty() {
            vec![
                div()
                    .flex_1()
                    .h_full()
                    .rounded_full()
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.hex(tw::NEUTRAL_100, 0x1d1d1d)),
            ]
        } else {
            counts
                .iter()
                .filter(|(.., count)| *count > 0)
                .map(|(key, _, color, count)| {
                    // `transition-[flex-grow] duration-500 ease-out`.
                    let grow = motion::animate(
                        window,
                        cx,
                        child_id(&self.id, format!("grow-{key}")),
                        *count as f32,
                        Tween::new(0.5, Easing::TAILWIND_EASE_OUT),
                    );
                    let mut segment = div().relative().h_full().min_w(px(10.)).rounded_full().bg(*color);
                    segment.style().flex_grow = Some(grow);
                    segment.style().flex_basis = Some(px(0.).into());
                    segment.child(
                        canvas(|_, _, _| {}, |bounds, _, window, _| paint_stripes(window, bounds))
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full(),
                    )
                })
                .collect()
        };
        let list = counts.iter().enumerate().map(|(index, (_, label, color, count))| {
            text(div(), 12.5)
                .h_8()
                .flex()
                .items_center()
                .gap(px(10.))
                .when(index > 0, |row| {
                    row.border_t_1().border_color(colors.hex(tw::NEUTRAL_100, 0x222222))
                })
                .when(*count == 0, |row| row.opacity(0.55))
                .child(div().size_2().rounded_full().bg(*color))
                .child(div().flex_1().child(*label))
                .child(
                    div()
                        .tw_tabular_nums()
                        .text_color(colors.muted)
                        .child(format!("{count} {}", if *count == 1 { "task" } else { "tasks" })),
                )
        });
        div().border_t_1().border_color(colors.border).p_3().child(
            div()
                .rounded(theme.rounded_xl())
                .border_1()
                .border_color(colors.border)
                .bg(colors.raised)
                .px_4()
                .pb_2()
                .pt(px(14.))
                .child({
                    // `items-baseline` (GPUI aligns the bottoms): the 11.5px title and the 11px dates.
                    let [title, dates] = baseline_margins([baseline(11.5, 17.25), baseline(11., 16.5)]);
                    div()
                        .flex()
                        .items_start()
                        .justify_between()
                        .child(
                            text(div(), 11.5)
                                .mt(title)
                                .text_color(colors.faint)
                                .child("Tasks overview"),
                        )
                        .child(
                            text(div(), 11.)
                                .tw_tabular_nums()
                                .mt(dates)
                                .text_color(colors.faint)
                                .child(format!("{} – {end}", format_month_day(&days[0]))),
                        )
                })
                // `tracking-tight`
                .child(
                    semibold(text(div(), 15.))
                        .mt(px(2.))
                        .child(TrackedText::new("Everything at a glance", -0.025)),
                )
                .child(div().mt_3().flex().h(px(10.)).gap(px(3.)).children(bar))
                .child(div().mt_2().children(list)),
        )
    }

    // -- The dialog -------------------------------------------------------------------------------------------

    fn composer_layer(
        &mut self,
        colors: Colors,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.composer.as_ref()?;
        let open = self.composer_open;
        let fade = motion::presence(
            window,
            cx,
            child_id(&self.id, "composer-fade"),
            open,
            Tween::FRAMER_DEFAULT,
        );
        let rise = motion::presence(window, cx, child_id(&self.id, "composer-rise"), open, Spring::SNAPPY);
        if fade.is_none() && rise.is_none() {
            self.composer = None;
            return None;
        }
        let form = self.composer_form(rise.unwrap_or(0.), colors, theme, window, cx)?;
        let backdrop = div()
            .id(child_id(&self.id, "composer-backdrop"))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            .bg(gpui::black().opacity(0.45))
            .opacity(fade.unwrap_or(0.).clamp(0., 1.))
            .occlude()
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close_composer(cx)))
            .child(form);
        Some(overlay::overlay(window, backdrop).into_any_element())
    }

    fn composer_form(
        &mut self,
        rise: f32,
        colors: Colors,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let (editing, title, date_field, start_field, duration_field, chosen) = {
            let composer = self.composer.as_ref()?;
            (
                composer.draft.task.is_some(),
                composer.title.clone(),
                composer.date_field.clone(),
                composer.start_field.clone(),
                composer.duration_field.clone(),
                composer.color,
            )
        };
        let radius = theme.rounded_lg();
        let field_border = colors.hex(tw::NEUTRAL_200, 0x2a2a2a);
        let field = |input: &Entity<TextInput>, focus_border: Option<Hsla>, window: &mut Window, cx: &mut App| {
            input.update(cx, |input, _| input.set_placeholder_color(colors.fg.opacity(0.5)));
            let focused = input.read(cx).is_focused(window);
            let target = input.clone();
            div()
                .relative()
                .w_full()
                .rounded(radius)
                .border_1()
                .border_color(match focus_border {
                    Some(color) if focused => color,
                    _ => field_border,
                })
                .cursor_text()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    target.update(cx, |input, cx| input.focus(window, cx))
                })
                .child(input.clone())
                .when(focused, |field| {
                    field.child(crate::focus::outline_with_border(
                        radius,
                        1.,
                        2.,
                        2.,
                        theme.indicator_active,
                    ))
                })
        };
        let title_box = text(field(&title, Some(hex(tw::TEAL_500)), window, cx), 13.5)
            .px_3()
            .py_2();
        let labeled = |label: &'static str, input: &Entity<TextInput>, window: &mut Window, cx: &mut App| {
            text(div(), 11.5)
                .flex_1()
                .min_w_0()
                .text_color(hex(tw::NEUTRAL_500))
                .child(label)
                .child(
                    text(field(input, None, window, cx), 12.5)
                        .mt_1()
                        .px_2()
                        .py(px(6.))
                        .text_color(colors.pick(hex(tw::NEUTRAL_900), theme.text_primary)),
                )
        };
        let date_box = labeled("Date", &date_field, window, cx);
        let start_box = labeled("Start", &start_field, window, cx);
        let duration_box = labeled("Duration (m)", &duration_field, window, cx);
        let swatches: Vec<Stateful<Div>> = ScheduleTaskColor::ALL
            .into_iter()
            .map(|color| self.swatch(color, color == chosen, colors, theme, window, cx))
            .collect();

        let close_id = child_id(&self.id, "composer-close");
        let (close, pointer, focused) = plain_button(window, cx, &close_id);
        let close = close
            .rounded(radius)
            .p_1()
            .when(pointer.hovered, |close| close.bg(colors.hex(tw::NEUTRAL_100, 0x1e1e1e)))
            .child(Icon::new(IconName::X).size(px(16.)).color(hex(if pointer.hovered {
                tw::NEUTRAL_700
            } else {
                tw::NEUTRAL_400
            })))
            .when(focused, |close| {
                close.child(crate::focus::focus_visible(radius, theme.indicator_active))
            })
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close_composer(cx)));

        let delete = editing.then(|| {
            let id = child_id(&self.id, "composer-delete");
            let (button, pointer, focused) = plain_button(window, cx, &id);
            let rose = colors.hex(tw::ROSE_600, tw::ROSE_400);
            medium(text(button, 12.5))
                .flex()
                .items_center()
                .gap_1()
                .rounded(radius)
                .px(px(10.))
                .py(px(6.))
                .text_color(rose)
                .when(pointer.hovered, |button| {
                    button.bg(colors.pick(hex(tw::ROSE_50), hex(tw::ROSE_950).opacity(0.3)))
                })
                .child(Icon::new(IconName::Trash2).size(px(14.)).color(rose))
                .child("Delete")
                .when(focused, |button| {
                    button.child(crate::focus::focus_visible(radius, theme.indicator_active))
                })
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.delete(window, cx)))
        });
        let cancel_id = child_id(&self.id, "composer-cancel");
        let (cancel, _, focused) = plain_button(window, cx, &cancel_id);
        let cancel = medium(text(cancel, 13.))
            .rounded(radius)
            .border_1()
            .border_color(field_border)
            .px_3()
            .py(px(6.))
            .child("Cancel")
            .when(focused, |button| {
                button.child(crate::focus::outline_with_border(
                    radius,
                    1.,
                    2.,
                    2.,
                    theme.indicator_active,
                ))
            })
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close_composer(cx)));
        let save_id = child_id(&self.id, "composer-save");
        let (save, pointer, focused) = plain_button(window, cx, &save_id);
        let save = medium(text(save, 13.))
            .rounded(radius)
            .bg(hex(if pointer.hovered { tw::TEAL_700 } else { tw::TEAL_600 }))
            .px(px(14.))
            .py(px(6.))
            .text_color(gpui::white())
            .child("Save")
            .when(focused, |button| {
                button.child(crate::focus::focus_visible(radius, theme.indicator_active))
            })
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.submit(window, cx)));

        Some(
            div()
                .id(child_id(&self.id, "composer-form"))
                .relative()
                .top(px(8. * (1. - rise)))
                .opacity(rise.clamp(0., 1.))
                .w_full()
                .max_w(px(448.))
                .rounded(theme.rounded_2xl())
                .border_1()
                .border_color(colors.border)
                .bg(colors.pick(gpui::white(), hex(0x121212)))
                .p_5()
                .tw_shadow_xl()
                .text_color(colors.fg)
                .occlude()
                .child(
                    div()
                        .mb_4()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(semibold(text(div(), 15.)).child(if editing { "Edit task" } else { "Schedule task" }))
                        .child(close),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(14.))
                        .child(title_box)
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .child(date_box)
                                .child(start_box)
                                .child(duration_box),
                        )
                        .child(div().flex().items_center().gap_2().pt_1().children(swatches)),
                )
                .child(
                    div()
                        .mt_5()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(delete.map_or_else(|| div().into_any_element(), |delete| delete.into_any_element()))
                        .child(div().flex().gap_2().child(cancel).child(save)),
                ),
        )
    }

    fn swatch(
        &mut self,
        color: ScheduleTaskColor,
        chosen: bool,
        colors: Colors,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = child_id(&self.id, format!("swatch-{}", color.label()));
        let (button, _, focused) = plain_button(window, cx, &id);
        let scale = motion::animate(
            window,
            cx,
            child_id(&id, "scale"),
            if chosen { 1.1 } else { 1. },
            Tween::tailwind(0.15),
        );
        let (from, to) = swatch_colors(color, colors.dark);
        let offset = colors.pick(gpui::white(), hex(0x121212));
        button
            .size(px(20.))
            .flex_none()
            .child(
                pressable::scaled(scale)
                    .rounded_full()
                    .bg(gradient(from, to))
                    .when(chosen, |ground| {
                        // `ring-2 ring-offset-2`: the offset's color over the ring, both scaled with the swatch.
                        ground.shadow(vec![
                            shadow(0., 0., 0., 4. * scale, hex(tw::TEAL_500)),
                            shadow(0., 0., 0., 2. * scale, offset),
                        ])
                    }),
            )
            .when(focused, |button| {
                button.child(crate::focus::focus_visible(px(10.), theme.indicator_active))
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if let Some(composer) = this.composer.as_mut() {
                    composer.color = color;
                    cx.notify();
                }
            }))
    }
}

/// `repeating-linear-gradient(135deg, rgba(255,255,255,0.34) 0 2px, transparent 2px 7px)` over a pill of `bounds`.
fn paint_stripes(window: &mut Window, bounds: Bounds<Pixels>) {
    let pill = pill_points(bounds);
    if pill.len() < 3 {
        return;
    }
    let (x, y) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let direction = (std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2);
    let length = (width + height) * std::f32::consts::FRAC_1_SQRT_2;
    let start = (
        x + width / 2. - direction.0 * length / 2.,
        y + height / 2. - direction.1 * length / 2.,
    );
    let along = |p: P| (p.0 - start.0) * direction.0 + (p.1 - start.1) * direction.1;
    let mut stripes = Vec::new();
    let mut from = 0.;
    while from < length {
        let band = clip_half_plane(&pill, |p| along(p) - from);
        let band = clip_half_plane(&band, |p| from + 2. - along(p));
        if band.len() >= 3 {
            stripes.push(band);
        }
        from += 7.;
    }
    data::paint_fill(window, &stripes, gpui::white().opacity(0.34));
}

/// The outline of a pill (`rounded-full`) filling `bounds`, clockwise.
fn pill_points(bounds: Bounds<Pixels>) -> Vec<P> {
    let (x, y) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let radius = width.min(height) / 2.;
    if radius <= 0. {
        return Vec::new();
    }
    // The two half circles at its ends: right then left when it is wide, bottom then top when it is tall.
    let (first, second, start) = if width >= height {
        (
            (x + width - radius, y + radius),
            (x + radius, y + radius),
            -std::f32::consts::FRAC_PI_2,
        )
    } else {
        ((x + radius, y + height - radius), (x + radius, y + radius), 0.)
    };
    let mut points = Vec::new();
    for (half, center) in [first, second].into_iter().enumerate() {
        for step in 0..=16 {
            let angle = start + std::f32::consts::PI * (half as f32 + step as f32 / 16.);
            points.push((center.0 + radius * angle.cos(), center.1 + radius * angle.sin()));
        }
    }
    points
}

/// What of the convex polygon `points` lies where `side` is at least 0 (Sutherland–Hodgman against one edge).
fn clip_half_plane(points: &[P], side: impl Fn(P) -> f32) -> Vec<P> {
    let mut clipped = Vec::new();
    for (index, &current) in points.iter().enumerate() {
        let previous = points[(index + points.len() - 1) % points.len()];
        let (a, b) = (side(previous), side(current));
        if (a >= 0.) != (b >= 0.) {
            let t = a / (a - b);
            clipped.push((
                previous.0 + (current.0 - previous.0) * t,
                previous.1 + (current.1 - previous.1) * t,
            ));
        }
        if b >= 0. {
            clipped.push(current);
        }
    }
    clipped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_month_day_is_as_tall_as_on_easyui_site() {
        // easyui.site's month view of the demo: a day with four tasks makes every week 130.25px tall.
        assert_eq!(month_cell_height(4), 130.25);
        assert_eq!(month_cell_height(9), 130.25);
        // A day with no tasks keeps to `min-h-[96px]`.
        assert!(month_cell_height(0) < 96.);
        assert_eq!(month_cell_height(1), 61.5);
    }

    #[test]
    fn dates_move_as_javascript_dates_do() {
        assert_eq!(add_days("2026-11-22", 7), "2026-11-29");
        assert_eq!(add_days("2026-12-31", 1), "2027-01-01");
        assert_eq!(add_days("2024-03-01", -1), "2024-02-29");
        assert_eq!(add_months("2026-01-31", 1), "2026-02-28");
        assert_eq!(add_months("2026-11-22", -11), "2025-12-22");
        assert_eq!(start_of_week("2026-11-25"), "2026-11-22");
        assert_eq!(Day::parse("2026-11-22").weekday(), 0);
        let grid = month_grid_days("2026-12-15");
        assert_eq!((grid[0].as_ref(), grid[41].as_ref()), ("2026-11-29", "2027-01-09"));
        assert_eq!(iso_week_number("2026-11-23"), 48);
        assert_eq!(iso_week_number("2027-01-01"), 53);
        assert_eq!(iso_week_number("2026-01-01"), 1);
        assert_eq!(format_month_year("2026-11-22"), "November, 2026");
        assert_eq!(format_month_day("2026-11-22"), "Nov 22");
        assert_eq!(format_weekday_short("2026-11-22"), "SUN");
        assert_eq!(format_duration(240), "4h");
        assert_eq!(format_duration(90), "1h 30m");
        assert_eq!(format_duration(0), "0m");
        assert_eq!(format_range(22 * 60, 150), "22:00 – 00:30");
    }

    #[test]
    fn fields_parse_only_real_values() {
        assert_eq!(
            parse_date_field("2026-02-28").as_ref().map(SharedString::as_str),
            Some("2026-02-28")
        );
        assert_eq!(
            parse_date_field("2026/2/3").as_ref().map(SharedString::as_str),
            Some("2026-02-03")
        );
        assert_eq!(parse_date_field("2026-02-30"), None);
        assert_eq!(parse_date_field("2026-11"), None);
        assert_eq!(parse_time_field("09:05"), Some(545));
        assert_eq!(parse_time_field("24:00"), None);
        assert_eq!(step_duration(60, true), 75);
        assert_eq!(step_duration(50, true), 60);
        assert_eq!(step_duration(50, false), 45);
        assert_eq!(step_duration(15, false), 15);
    }

    #[test]
    fn overlapping_tasks_share_their_column() {
        let task = |id: &str, start: u32, duration: u32| {
            ScheduleTask::new(id.to_string(), id.to_string(), "2026-11-22")
                .start(start)
                .duration(duration)
        };
        let placed = layout_day(vec![
            task("a", 600, 120),
            task("b", 630, 30),
            task("c", 660, 60),
            task("d", 720, 60),
            task("e", 900, 10),
        ]);
        let cols: Vec<(&str, usize, usize)> = placed
            .iter()
            .map(|placed| (placed.task.id.as_ref(), placed.col, placed.cols))
            .collect();
        assert_eq!(
            cols,
            vec![("a", 0, 2), ("b", 1, 2), ("c", 1, 2), ("d", 0, 1), ("e", 0, 1)]
        );
        assert_eq!(snap(37.4), 30.);
        assert_eq!(snap(-7.5), 0.);
        assert_eq!(clamp(5., 10., 0.), 0.);
    }

    #[test]
    fn a_dragged_row_passes_the_middle_of_the_next() {
        let slots = [
            Slot { top: 0., height: 50. },
            Slot { top: 56., height: 50. },
            Slot { top: 112., height: 50. },
        ];
        assert_eq!(reorder_target(&slots, 0, 32., 1.), Some(1));
        assert_eq!(reorder_target(&slots, 0, 32., 0.), None);
        assert_eq!(reorder_target(&slots, 0, 20., 1.), None);
        assert_eq!(reorder_target(&slots, 2, -40., -1.), Some(1));
        assert_eq!(reorder_target(&slots, 2, 40., 1.), None);
    }

    #[test]
    fn stripes_stay_inside_the_pill() {
        let bounds = Bounds::new(point(px(10.), px(20.)), gpui::size(px(60.), px(10.)));
        let pill = pill_points(bounds);
        for &(x, y) in &pill {
            assert!((10. - 1e-3..=70. + 1e-3).contains(&x) && (20. - 1e-3..=30. + 1e-3).contains(&y));
        }
        let band = clip_half_plane(&pill, |p| p.0 - 40.);
        assert!(band.iter().all(|p| p.0 >= 40. - 1e-3));
    }
}
