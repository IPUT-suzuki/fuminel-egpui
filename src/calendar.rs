//! EasyUI's Calendar (<https://easyui.site/components/calendar>).
//!
//! ## Differences from EasyUI
//!
//! - Dates are [`CalendarDate`]s (a year, a month and a day) instead of JavaScript `Date`s. Today is the local date
//!   of the computer on Unix (macOS and Linux) and the UTC date elsewhere.
//! - `locale` is not offered: month and weekday names are English (`en-US`), as the gallery's page shows them.
//! - The selected day's `layoutId` pill slides between the days of one month; it does not follow the selection
//!   across months.
//! - The days are one tab stop, as EasyUI's roving `tabIndex` makes them, and the grid keeps the focus while the keys
//!   move it from day to day. Enter and Space pick the focused day on key down.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, ElementId, Entity, FontWeight, Hsla, IntoElement, KeyDownEvent, MouseButton, ParentElement,
    RenderOnce, SharedString, Styled, Window, div, prelude::*, px, relative,
};

use crate::card_canvas::{flag, hex, hexa, indexed_key, key};
use crate::focus::{focus_visible, is_focus_visible, keyed_focus, outline};
use crate::icon::{Icon, IconName};
use crate::layout;
use crate::motion::{self, Spring, Tween};
use crate::tailwind::{
    NEUTRAL_100, NEUTRAL_200, NEUTRAL_400, NEUTRAL_500, NEUTRAL_600, NEUTRAL_700, NEUTRAL_800, NEUTRAL_900,
    TailwindText,
};
use crate::theme::ActiveTheme;

/// A day of the proleptic Gregorian calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CalendarDate {
    year: i32,
    month: u32,
    day: u32,
}

impl CalendarDate {
    /// The `day` of `month` (1 to 12) of `year`. Out-of-range months and days roll over as JavaScript's
    /// `new Date(year, month - 1, day)` does: day 0 is the last day of the month before.
    pub fn new(year: i32, month: i32, day: i32) -> Self {
        let months = year as i64 * 12 + (month as i64 - 1);
        let (year, month) = (months.div_euclid(12) as i32, months.rem_euclid(12) as u32 + 1);
        Self::from_days(days_from_civil(year, month, 1) + day as i64 - 1)
    }

    /// Today, on the computer's clock.
    pub fn today() -> Self {
        local_today()
    }

    /// The year.
    pub fn year(&self) -> i32 {
        self.year
    }

    /// The month, 1 (January) to 12.
    pub fn month(&self) -> u32 {
        self.month
    }

    /// The day of the month, from 1.
    pub fn day(&self) -> u32 {
        self.day
    }

    /// The day of the week: 0 for Sunday to 6 for Saturday (JavaScript's `getDay()`).
    pub fn weekday(&self) -> u32 {
        (self.days() + 4).rem_euclid(7) as u32
    }

    /// The day `n` days later (or earlier, for a negative `n`).
    pub fn add_days(&self, n: i64) -> Self {
        Self::from_days(self.days() + n)
    }

    /// The same day `n` months later, or the month's last day when it is shorter.
    pub fn add_months(&self, n: i32) -> Self {
        let first = Self::new(self.year, self.month as i32 + n, 1);
        let last = days_in_month(first.year, first.month);
        Self {
            day: self.day.min(last),
            ..first
        }
    }

    fn first_of_month(&self) -> Self {
        Self { day: 1, ..*self }
    }

    fn same_month(&self, other: &Self) -> bool {
        self.year == other.year && self.month == other.month
    }

    fn days(&self) -> i64 {
        days_from_civil(self.year, self.month, self.day)
    }

    fn from_days(days: i64) -> Self {
        let (year, month, day) = civil_from_days(days);
        Self { year, month, day }
    }
}

/// Days since 1970-01-01 (Howard Hinnant's `days_from_civil`).
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = year as i64 - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((yoe + era * 400 + i64::from(month <= 2)) as i32, month, day)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

#[cfg(all(unix, target_pointer_width = "64"))]
fn local_today() -> CalendarDate {
    use std::ffi::{c_char, c_int, c_long};

    #[repr(C)]
    struct Tm {
        tm_sec: c_int,
        tm_min: c_int,
        tm_hour: c_int,
        tm_mday: c_int,
        tm_mon: c_int,
        tm_year: c_int,
        tm_wday: c_int,
        tm_yday: c_int,
        tm_isdst: c_int,
        tm_gmtoff: c_long,
        tm_zone: *const c_char,
    }
    unsafe extern "C" {
        fn localtime_r(time: *const i64, result: *mut Tm) -> *mut Tm;
    }

    let now = unix_seconds();
    let mut tm = std::mem::MaybeUninit::<Tm>::zeroed();
    // SAFETY: `localtime_r` reads one `time_t` (64 bits on 64-bit Unix) and writes one `struct tm`, whose layout this
    // `Tm` repeats; it keeps no pointer to either.
    let filled = unsafe { !localtime_r(&now, tm.as_mut_ptr()).is_null() };
    if !filled {
        return CalendarDate::from_days(now.div_euclid(86_400));
    }
    // SAFETY: `localtime_r` filled it, and it started zeroed.
    let tm = unsafe { tm.assume_init() };
    CalendarDate::new(tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday)
}

#[cfg(not(all(unix, target_pointer_width = "64")))]
fn local_today() -> CalendarDate {
    CalendarDate::from_days(unix_seconds().div_euclid(86_400))
}

fn unix_seconds() -> i64 {
    web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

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

/// `Intl.DateTimeFormat("en-US", { month: "long", year: "numeric" })`: "December 2026".
fn format_month(date: CalendarDate) -> String {
    format!("{} {}", MONTHS[date.month as usize - 1], date.year)
}

/// `Intl.DateTimeFormat("en-US", { dateStyle: "medium" })`: "Dec 13, 2026".
pub(crate) fn format_medium(date: CalendarDate) -> String {
    format!("{} {}, {}", &MONTHS[date.month as usize - 1][..3], date.day, date.year)
}

/// A range of days (`DateRange`): `to` stays `None` until the second day is picked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DateRange {
    /// The first day.
    pub from: Option<CalendarDate>,
    /// The last day.
    pub to: Option<CalendarDate>,
}

/// The day a week starts on (`weekStartsOn`).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WeekStart {
    /// `0`
    #[default]
    Sunday,
    /// `1`
    Monday,
}

impl WeekStart {
    fn offset(self) -> u32 {
        match self {
            Self::Sunday => 0,
            Self::Monday => 1,
        }
    }
}

/// Whether a click picks one day or the two ends of a range (`mode`).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CalendarMode {
    /// `"single"`
    #[default]
    Single,
    /// `"range"`
    Range,
}

/// The options [`Calendar`], [`DatePicker`](crate::DatePicker) and [`DateRangePicker`](crate::DateRangePicker)
/// share (`CalendarOptions`).
#[derive(Clone, Default)]
pub struct CalendarOptions {
    pub(crate) default_month: Option<CalendarDate>,
    pub(crate) min_date: Option<CalendarDate>,
    pub(crate) max_date: Option<CalendarDate>,
    pub(crate) is_date_disabled: Option<Rc<dyn Fn(CalendarDate) -> bool>>,
    pub(crate) week_starts_on: WeekStart,
}

impl CalendarOptions {
    fn disabled(&self, date: CalendarDate) -> bool {
        self.min_date.is_some_and(|min| date < min)
            || self.max_date.is_some_and(|max| date > max)
            || self.is_date_disabled.as_ref().is_some_and(|disabled| disabled(date))
    }
}

/// The builder methods of [`CalendarOptions`], for each type that has an `options` field.
macro_rules! calendar_options {
    () => {
        /// The month shown first; without it, the selected day's month or today's (`defaultMonth`).
        pub fn default_month(mut self, month: $crate::CalendarDate) -> Self {
            self.options.default_month = Some(month);
            self
        }

        /// The first day that can be picked (`minDate`).
        pub fn min_date(mut self, date: $crate::CalendarDate) -> Self {
            self.options.min_date = Some(date);
            self
        }

        /// The last day that can be picked (`maxDate`).
        pub fn max_date(mut self, date: $crate::CalendarDate) -> Self {
            self.options.max_date = Some(date);
            self
        }

        /// Days for which `disabled` is true cannot be picked (`isDateDisabled`).
        pub fn is_date_disabled(mut self, disabled: impl Fn($crate::CalendarDate) -> bool + 'static) -> Self {
            self.options.is_date_disabled = Some(std::rc::Rc::new(disabled));
            self
        }

        /// The day the weeks start on (`weekStartsOn`).
        pub fn week_starts_on(mut self, start: $crate::WeekStart) -> Self {
            self.options.week_starts_on = start;
            self
        }
    };
}
pub(crate) use calendar_options;

type SingleHandler = Rc<dyn Fn(&Option<CalendarDate>, &mut Window, &mut App)>;
type RangeHandler = Rc<dyn Fn(&DateRange, &mut Window, &mut App)>;

/// A month of days to pick one day or a range from, with buttons to the months before and after and the arrow keys
/// to move between days.
///
/// ```no_run
/// use egpui::{Calendar, CalendarDate};
/// # fn view() -> impl gpui::IntoElement {
/// Calendar::new("calendar").on_change(|date: &Option<CalendarDate>, _, _| println!("{date:?}"))
/// # }
/// ```
#[derive(IntoElement)]
pub struct Calendar {
    id: ElementId,
    pub(crate) options: CalendarOptions,
    mode: CalendarMode,
    value: Option<DateRange>,
    default_value: DateRange,
    on_change: Option<SingleHandler>,
    on_range_change: Option<RangeHandler>,
}

impl Calendar {
    /// A calendar picking one day, today's month first. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            options: CalendarOptions::default(),
            mode: CalendarMode::Single,
            value: None,
            default_value: DateRange::default(),
            on_change: None,
            on_range_change: None,
        }
    }

    calendar_options!();

    /// One day or a range (`mode`).
    pub fn mode(mut self, mode: CalendarMode) -> Self {
        self.mode = mode;
        self
    }

    /// The picked day, kept by the parent (`value` in `single` mode).
    pub fn value(mut self, date: Option<CalendarDate>) -> Self {
        self.value = Some(DateRange { from: date, to: None });
        self
    }

    /// The day picked at first, when the calendar keeps its own (`defaultValue` in `single` mode).
    pub fn default_value(mut self, date: Option<CalendarDate>) -> Self {
        self.default_value = DateRange { from: date, to: None };
        self
    }

    /// Runs `handler` with the day picked, in `single` mode (`onChange`).
    pub fn on_change(mut self, handler: impl Fn(&Option<CalendarDate>, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// The picked range, kept by the parent (`value` in `range` mode).
    pub fn range_value(mut self, range: DateRange) -> Self {
        self.value = Some(range);
        self
    }

    /// The range picked at first, when the calendar keeps its own (`defaultValue` in `range` mode).
    pub fn default_range_value(mut self, range: DateRange) -> Self {
        self.default_value = range;
        self
    }

    /// Runs `handler` with the range after each pick, in `range` mode (`onChange`).
    pub fn on_range_change(mut self, handler: impl Fn(&DateRange, &mut Window, &mut App) + 'static) -> Self {
        self.on_range_change = Some(Rc::new(handler));
        self
    }
}

/// `{ type: "spring", stiffness: 460, damping: 38, mass: 0.7 }`
const SPRING: Spring = Spring::new(460., 38., 0.7);
const CELL: f32 = 36.;
const LG: f32 = 14.;

#[derive(Clone)]
struct CalendarState {
    internal: DateRange,
    today: CalendarDate,
    /// The first day of the month shown.
    view: CalendarDate,
    dir: f32,
    focus: CalendarDate,
    /// The last day the pointer entered, until it leaves the grid (EasyUI's `hover`).
    hover: Option<CalendarDate>,
    /// The day under the pointer (CSS's `:hover`).
    pointer: Option<CalendarDate>,
    /// The day the mouse is held down on (CSS's `:active`).
    pressed: Option<CalendarDate>,
    keyboard: bool,
    /// Whether a day was clicked since the grid took the focus: the clicked day's `<button>` does not match
    /// `:focus-visible`, though the grid's one focus handle was reached by Tab.
    clicked: bool,
    /// Months sliding out, by their first day.
    leaving: Vec<CalendarDate>,
    /// The month shown when the calendar appeared, which does not slide in (`initial={false}`).
    first_view: Option<CalendarDate>,
}

impl CalendarState {
    /// The day the grid's keys move from: the focused day, or the 1st when it is in another month.
    fn tab_date(&self) -> CalendarDate {
        if self.focus.same_month(&self.view) {
            self.focus
        } else {
            self.view
        }
    }

    fn go(&mut self, target: CalendarDate, direction: Option<f32>) {
        self.dir = direction.unwrap_or(if target > self.view { 1. } else { -1. });
        let view = target.first_of_month();
        if view != self.view {
            if !self.leaving.contains(&self.view) {
                self.leaving.push(self.view);
            }
            self.leaving.retain(|month| *month != view);
            self.view = view;
            self.first_view = None;
        }
    }
}

/// What the event handlers need: the props of this render and the state.
struct CalendarCore {
    options: CalendarOptions,
    mode: CalendarMode,
    value: Option<DateRange>,
    on_change: Option<SingleHandler>,
    on_range_change: Option<RangeHandler>,
    state: Entity<CalendarState>,
}

impl CalendarCore {
    fn selected(&self, cx: &App) -> DateRange {
        self.value.unwrap_or_else(|| self.state.read(cx).internal)
    }

    fn pick(&self, date: CalendarDate, window: &mut Window, cx: &mut App) {
        if self.options.disabled(date) {
            return;
        }
        let DateRange { from, to } = self.selected(cx);
        let next = match (self.mode, from) {
            (CalendarMode::Range, Some(from)) if to.is_none() && date >= from => DateRange {
                from: Some(from),
                to: Some(date),
            },
            _ => DateRange {
                from: Some(date),
                to: None,
            },
        };
        let controlled = self.value.is_some();
        self.state.update(cx, |state, cx| {
            state.focus = date;
            if !controlled {
                state.internal = next;
            }
            cx.notify();
        });
        match self.mode {
            CalendarMode::Range => {
                if let Some(handler) = &self.on_range_change {
                    handler(&next, window, cx);
                }
            }
            _ => {
                if let Some(handler) = &self.on_change {
                    handler(&next.from, window, cx);
                }
            }
        }
    }

    fn key_down(&self, event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
        let state = self.state.read(cx);
        let current = state.tab_date();
        let column = (current.weekday() + 7 - self.options.week_starts_on.offset()) % 7;
        let modifiers = event.keystroke.modifiers;
        let shift = modifiers.shift;
        // Shift turns Page Up and Page Down into years; any other modifier leaves the key to what holds the calendar.
        let years = matches!(event.keystroke.key.as_str(), "pageup" | "pagedown")
            && !(modifiers.control || modifiers.alt || modifiers.platform);
        if crate::focus::modified_move(&event.keystroke) && !years {
            return;
        }
        let next = match event.keystroke.key.as_str() {
            "left" => current.add_days(-1),
            "right" => current.add_days(1),
            "up" => current.add_days(-7),
            "down" => current.add_days(7),
            "home" => current.add_days(-(column as i64)),
            "end" => current.add_days(6 - column as i64),
            "pageup" => current.add_months(if shift { -12 } else { -1 }),
            "pagedown" => current.add_months(if shift { 12 } else { 1 }),
            "enter" | "space" => {
                cx.stop_propagation();
                self.pick(current, window, cx);
                return;
            }
            _ => return,
        };
        cx.stop_propagation();
        let next = match (self.options.min_date, self.options.max_date) {
            (Some(min), _) if next < min => min,
            (_, Some(max)) if next > max => max,
            _ => next,
        };
        self.state.update(cx, |state, cx| {
            state.focus = next;
            state.keyboard = true;
            if !next.same_month(&state.view) {
                state.go(next, None);
            }
            cx.notify();
        });
    }
}

fn update(state: &Entity<CalendarState>, cx: &mut App, change: impl FnOnce(&mut CalendarState)) {
    state.update(cx, |state, cx| {
        change(state);
        cx.notify();
    });
}

fn day_key(id: &ElementId, name: &str, date: CalendarDate) -> ElementId {
    ElementId::NamedChild(
        Arc::new(id.clone()),
        format!("{name}-{}-{}-{}", date.year, date.month, date.day).into(),
    )
}

impl RenderOnce for Calendar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let dark = cx.theme().is_dark();
        let id = self.id.clone();
        let initial = self.value.unwrap_or(self.default_value);
        let (default_value, default_month) = (self.default_value, self.options.default_month);
        let state = window.use_keyed_state(key(&id, "state"), cx, move |_, _| {
            let today = CalendarDate::today();
            let view = default_month.or(initial.from).unwrap_or(today).first_of_month();
            CalendarState {
                internal: default_value,
                today,
                view,
                dir: 1.,
                focus: initial.from.unwrap_or(today),
                hover: None,
                pointer: None,
                pressed: None,
                keyboard: false,
                clicked: false,
                leaving: Vec::new(),
                first_view: Some(view),
            }
        });
        let focus_handle = keyed_focus(window, cx, key(&id, "focus"), true);
        let snapshot = state.read(cx).clone();
        let core = Rc::new(CalendarCore {
            options: self.options.clone(),
            mode: self.mode,
            value: self.value,
            on_change: self.on_change.clone(),
            on_range_change: self.on_range_change.clone(),
            state: state.clone(),
        });
        let selected = core.selected(cx);
        let focused = focus_handle.is_focused(window);
        if !focused && snapshot.clicked {
            state.update(cx, |state, _| state.clicked = false);
        }
        // The focused day's `focus-visible:ring-2` and the page's outline.
        let ring = focused && (snapshot.keyboard || (!snapshot.clicked && is_focus_visible(&focus_handle, window, cx)));
        let indicator = cx.theme().indicator_active;

        let view = snapshot.view;
        let can_prev = self
            .options
            .min_date
            .is_none_or(|min| CalendarDate::new(view.year, view.month as i32, 0) >= min);
        let can_next = self
            .options
            .max_date
            .is_none_or(|max| CalendarDate::new(view.year, view.month as i32 + 1, 1) <= max);

        // Every month on screen: those sliding out, then the one shown.
        let mut months = Vec::new();
        let mut done = Vec::new();
        for month in snapshot.leaving.iter().copied().chain([view]) {
            let shown = month == view;
            let from = if snapshot.first_view == Some(month) { 1. } else { 0. };
            let progress = motion::animate_from(
                window,
                cx,
                day_key(&id, "month", month),
                from,
                if shown { 1. } else { 0. },
                SPRING,
            );
            if !shown && progress == 0. {
                done.push(month);
                continue;
            }
            let side = if shown { snapshot.dir } else { -snapshot.dir };
            months.push((month, progress, side * 24. * (1. - progress)));
        }
        if !done.is_empty() {
            state.update(cx, |state, _| state.leaving.retain(|month| !done.contains(month)));
        }

        let label_color = hex(if dark { NEUTRAL_100 } else { NEUTRAL_900 });
        let label = div()
            .relative()
            .h_5()
            .flex_1()
            .overflow_hidden()
            .tw_text_sm()
            .font_weight(FontWeight::MEDIUM)
            .text_color(label_color)
            .children(months.iter().map(|&(month, progress, x)| {
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(x))
                    .w_full()
                    .opacity(progress)
                    .flex()
                    .justify_center()
                    .child(format_month(month))
            }));

        let prev = {
            let state = state.clone();
            nav_button(&id, 0, IconName::ChevronLeft, can_prev, dark, window, cx, move |cx| {
                update(&state, cx, |s| {
                    let target = s.view.add_months(-1);
                    s.go(target, Some(-1.));
                })
            })
        };
        let next = {
            let state = state.clone();
            nav_button(&id, 1, IconName::ChevronRight, can_next, dark, window, cx, move |cx| {
                update(&state, cx, |s| {
                    let target = s.view.add_months(1);
                    s.go(target, Some(1.));
                })
            })
        };

        let week_start = self.options.week_starts_on.offset();
        let weekdays = div().flex().children((0..7).map(|i| {
            div()
                .h_8()
                .w_9()
                .flex()
                .items_center()
                .justify_center()
                .tw_text_xs()
                .text_color(hex(if dark { NEUTRAL_500 } else { NEUTRAL_400 }))
                .child(["S", "M", "T", "W", "T", "F", "S"][((week_start + i) % 7) as usize])
        }));

        let mut grids = Vec::with_capacity(months.len());
        for &(month, progress, x) in &months {
            let look = MonthLook {
                id: &id,
                month,
                selected,
                snapshot: &snapshot,
                core: &core,
                focus_handle: &focus_handle,
                ring,
                indicator,
                dark,
            };
            grids.push(
                div()
                    .absolute()
                    .top_0()
                    .left(px(x))
                    .w(px(CELL * 7.))
                    .h(px(CELL * 6.))
                    .opacity(progress)
                    .child(look.render(window, cx)),
            );
        }

        let on_key = core.clone();
        let leave = state.clone();
        let release = state.clone();
        let release_out = state.clone();
        let grid = div()
            .id(key(&id, "grid"))
            .track_focus(&focus_handle)
            .relative()
            .w(px(CELL * 7.))
            .h(px(CELL * 6.))
            .on_key_down(move |event, window, cx| on_key.key_down(event, window, cx))
            .on_hover(move |hovered, _, cx| {
                if !hovered {
                    update(&leave, cx, |s| {
                        s.hover = None;
                        s.pointer = None;
                    });
                }
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                update(&release, cx, |s| s.pressed = None)
            })
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                if release_out.read(cx).pressed.is_some() {
                    update(&release_out, cx, |s| s.pressed = None);
                }
            })
            .children(grids);

        div()
            .w(px(CELL * 7. + 24.))
            .p_3()
            .line_height(relative(1.5))
            .child(
                div()
                    .mb_2()
                    .flex()
                    .h_8()
                    .items_center()
                    .gap_1()
                    .child(prev)
                    .child(label)
                    .child(next),
            )
            .child(weekdays)
            .child(div().m(px(-4.)).p_1().overflow_hidden().child(grid))
    }
}

/// One month's grid of days.
struct MonthLook<'a> {
    id: &'a ElementId,
    month: CalendarDate,
    selected: DateRange,
    snapshot: &'a CalendarState,
    core: &'a Rc<CalendarCore>,
    focus_handle: &'a gpui::FocusHandle,
    ring: bool,
    indicator: Hsla,
    dark: bool,
}

struct Day {
    date: CalendarDate,
    row: usize,
    column: usize,
    picked: Option<&'static str>,
    in_band: bool,
    rounded_left: bool,
    rounded_right: bool,
    off: bool,
    today: bool,
}

impl MonthLook<'_> {
    fn days(&self) -> Vec<Day> {
        let options = &self.core.options;
        let range = self.core.mode == CalendarMode::Range;
        let DateRange { from, to } = self.selected;
        let (year, month) = (self.month.year, self.month.month);
        let count = days_in_month(year, month);
        let offset = (self.month.weekday() + 7 - options.week_starts_on.offset()) % 7;
        let range_end = match (range, from) {
            (true, Some(from)) => to.or(self.snapshot.hover.filter(|hover| *hover > from)),
            _ => None,
        };
        (0..count)
            .map(|i| {
                let date = CalendarDate {
                    year,
                    month,
                    day: i + 1,
                };
                let cell = (offset + i) as usize;
                let column = cell % 7;
                let is_start = from == Some(date);
                let is_end = !is_start && range && to == Some(date);
                let in_band = match (range, from, range_end) {
                    (true, Some(from), Some(end)) => from != end && date >= from && date <= end,
                    _ => false,
                };
                Day {
                    date,
                    row: cell / 7,
                    column,
                    picked: match (is_start, is_end, range) {
                        (true, _, true) => Some("start"),
                        (true, _, false) => Some("sel"),
                        (_, true, _) => Some("end"),
                        _ => None,
                    },
                    in_band,
                    rounded_left: in_band && (is_start || column == 0 || date.day == 1),
                    rounded_right: in_band && (range_end == Some(date) || column == 6 || date.day == count),
                    off: options.disabled(date),
                    today: date == self.snapshot.today,
                }
            })
            .collect()
    }

    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let dark = self.dark;
        let days = self.days();
        let month_id = day_key(self.id, "grid", self.month);
        let place = |day: &Day| (day.column as f32 * CELL, day.row as f32 * CELL);

        // Backgrounds: the range's band, and each day's hover.
        let mut grounds: Vec<AnyElement> = Vec::new();
        for day in &days {
            let hoverable = day.picked.is_none() && !day.off;
            let light = motion::animate(
                window,
                cx,
                day_key(self.id, "hover", day.date),
                if hoverable && self.snapshot.pointer == Some(day.date) {
                    1.
                } else {
                    0.
                },
                Tween::TAILWIND,
            );
            if !day.in_band && light == 0. {
                continue;
            }
            let (x, y) = place(day);
            let hover = if day.in_band {
                if dark {
                    hexa(NEUTRAL_700, 0.6)
                } else {
                    hexa(NEUTRAL_200, 0.8)
                }
            } else if dark {
                hex(NEUTRAL_800)
            } else {
                hex(NEUTRAL_100)
            };
            let mut cell = div().absolute().left(px(x)).top(px(y)).size(px(CELL));
            if day.in_band {
                cell = cell.bg(if dark { hexa(NEUTRAL_800, 0.7) } else { hex(NEUTRAL_100) });
                if day.rounded_left {
                    cell = cell.rounded_l(px(LG));
                }
                if day.rounded_right {
                    cell = cell.rounded_r(px(LG));
                }
            }
            grounds.push(
                cell.child(div().size_full().rounded(px(LG)).bg(hover.opacity(light)))
                    .into_any_element(),
            );
        }

        // The selection's pills, which slide to the day picked.
        let mut pills: Vec<AnyElement> = Vec::new();
        for day in days.iter() {
            let Some(name) = day.picked else { continue };
            let (x, y) = place(day);
            let pill_key = ElementId::NamedChild(Arc::new(month_id.clone()), name.into());
            let target = gpui::Bounds::new(gpui::point(px(x), px(y)), gpui::size(px(CELL), px(CELL)));
            let pill = layout::animate_bounds(window, cx, &pill_key, target, SPRING);
            pills.push(
                div()
                    .absolute()
                    .left(pill.left())
                    .top(pill.top())
                    .size(px(CELL))
                    .rounded(px(LG))
                    .bg(hex(if dark { 0xffffff } else { NEUTRAL_900 }))
                    .opacity(if day.off { 0.3 } else { 1. })
                    .into_any_element(),
            );
        }

        // The numbers, which take the pointer and the keys.
        let tab_date = self.snapshot.tab_date();
        let ring = if dark { hex(NEUTRAL_600) } else { hexa(NEUTRAL_400, 0.6) };
        let mut numbers: Vec<AnyElement> = Vec::new();
        for day in days {
            let (x, y) = place(&day);
            let scale = motion::animate(
                window,
                cx,
                day_key(self.id, "press", day.date),
                if self.snapshot.pressed == Some(day.date) {
                    0.9
                } else {
                    1.
                },
                Tween::TAILWIND,
            );
            let color = match (day.picked.is_some(), dark) {
                (true, true) => hex(NEUTRAL_900),
                (true, false) => hex(0xffffff),
                (false, true) => hex(NEUTRAL_100),
                (false, false) => hex(NEUTRAL_900),
            };
            let date = day.date;
            let (hover_state, press_state) = (self.core.state.clone(), self.core.state.clone());
            let (pick, focus_handle) = (self.core.clone(), self.focus_handle.clone());
            let mut cell = div()
                .id(day_key(self.id, "day", date))
                .absolute()
                .left(px(x))
                .top(px(y))
                .size(px(CELL))
                .rounded(px(LG))
                .flex()
                .items_center()
                .justify_center()
                .opacity(if day.off { 0.3 } else { 1. })
                .text_color(color)
                .child(
                    div()
                        .text_size(px(14. * scale))
                        .line_height(px(20.))
                        .tw_tabular_nums()
                        .child(SharedString::from(date.day.to_string())),
                )
                .on_hover(move |hovered, _, cx| {
                    update(&hover_state, cx, |s| {
                        if *hovered {
                            s.hover = Some(date);
                            s.pointer = Some(date);
                        } else if s.pointer == Some(date) {
                            s.pointer = None;
                        }
                    })
                })
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    window.focus(&focus_handle, cx);
                    update(&press_state, cx, |s| {
                        s.pressed = Some(date);
                        s.keyboard = false;
                        s.clicked = true;
                    });
                })
                .on_click(move |_, window, cx| pick.pick(date, window, cx));
            if day.off {
                cell = cell.cursor_not_allowed();
            }
            if day.today && day.picked.is_none() {
                cell = cell.child(
                    div()
                        .absolute()
                        .bottom_1()
                        .left(px((CELL - 4.) / 2.))
                        .size_1()
                        .rounded_full()
                        .bg(hex(if dark { NEUTRAL_500 } else { NEUTRAL_400 })),
                );
            }
            if self.ring && date == tab_date {
                cell = cell
                    .child(outline(px(LG), 2., 0., ring))
                    .child(focus_visible(px(LG), self.indicator));
            }
            numbers.push(cell.into_any_element());
        }

        div()
            .relative()
            .size_full()
            .children(grounds)
            .children(pills)
            .children(numbers)
    }
}

/// `NavButton`: a 32px square button with a chevron.
#[allow(clippy::too_many_arguments)]
fn nav_button(
    id: &ElementId,
    index: usize,
    icon: IconName,
    enabled: bool,
    dark: bool,
    window: &mut Window,
    cx: &mut App,
    on_click: impl Fn(&mut App) + 'static,
) -> AnyElement {
    let (hovered, hover) = flag(window, cx, indexed_key(id, "nav-hover", index));
    let (pressed, press) = flag(window, cx, indexed_key(id, "nav-press", index));
    let light = motion::animate(
        window,
        cx,
        indexed_key(id, "nav-light", index),
        if hovered && enabled { 1. } else { 0. },
        Tween::TAILWIND,
    );
    let scale = motion::animate(
        window,
        cx,
        indexed_key(id, "nav-scale", index),
        if pressed && enabled { 0.95 } else { 1. },
        Tween::TAILWIND,
    );
    let (rest, lit): (Hsla, Hsla) = if dark {
        (hex(NEUTRAL_400), hex(0xffffff))
    } else {
        (hex(NEUTRAL_500), hex(NEUTRAL_900))
    };
    let ground = hex(if dark { NEUTRAL_800 } else { NEUTRAL_100 });
    let inset = relative(-(scale - 1.) / 2.);
    // A `<button>`, a tab stop unless disabled, with `focus-visible:ring-2` and the page's outline, which
    // `active:scale-95` scales with it.
    let focus = keyed_focus(window, cx, indexed_key(id, "nav-focus", index), enabled);
    let ring = (enabled && is_focus_visible(&focus, window, cx)).then(|| {
        let color = if dark { hex(NEUTRAL_600) } else { hexa(NEUTRAL_400, 0.6) };
        let radius = px(LG * scale);
        [
            outline(radius, 2. * scale, 0., color),
            outline(radius, 2. * scale, 2. * scale, cx.theme().indicator_active),
        ]
    });
    let button = div()
        .id(indexed_key(id, "nav", index))
        .relative()
        .size_8()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .opacity(if enabled { 1. } else { 0.3 })
        .child(
            div()
                .absolute()
                .top(inset)
                .bottom(inset)
                .left(inset)
                .right(inset)
                .rounded(px(LG * scale))
                .bg(ground.opacity(light))
                .children(ring.into_iter().flatten()),
        )
        .child(Icon::new(icon).color(motion::mix_css(rest, lit, light)).scale(scale));
    if !enabled {
        return button.into_any_element();
    }
    let release = press.clone();
    let leave = press.clone();
    button
        .track_focus(&focus)
        .on_hover(move |hovered, _, cx| {
            hover.set(*hovered, cx);
            if !hovered {
                leave.set(false, cx);
            }
        })
        .on_mouse_down(MouseButton::Left, move |_, _, cx| press.set(true, cx))
        .on_mouse_up(MouseButton::Left, move |_, _, cx| release.set(false, cx))
        .on_click(move |_, _, cx| on_click(cx))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_roll_over_as_javascript_dates_do() {
        let d = CalendarDate::new;
        assert_eq!(d(2026, 3, 0), d(2026, 2, 28));
        assert_eq!(d(2024, 3, 0), d(2024, 2, 29));
        assert_eq!(d(2026, 13, 1), d(2027, 1, 1));
        assert_eq!(d(2026, 0, 1), d(2025, 12, 1));
        assert_eq!(d(2026, 12, 32), d(2027, 1, 1));
        assert_eq!(d(1970, 1, 1).days(), 0);
        assert_eq!(d(1969, 12, 31).days(), -1);
    }

    #[test]
    fn weekdays_and_month_lengths_match_the_calendar() {
        // 1 Aug 2021 is a Sunday, as calendar.tsx notes; 13 Dec 2026 too.
        assert_eq!(CalendarDate::new(2021, 8, 1).weekday(), 0);
        assert_eq!(CalendarDate::new(2026, 12, 13).weekday(), 0);
        assert_eq!(CalendarDate::new(2026, 12, 1).weekday(), 2);
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 12), 31);
        assert_eq!(days_in_month(2026, 4), 30);
    }

    #[test]
    fn months_keep_the_day_or_the_last_one() {
        let d = CalendarDate::new;
        assert_eq!(d(2026, 1, 31).add_months(1), d(2026, 2, 28));
        assert_eq!(d(2026, 3, 15).add_months(-12), d(2025, 3, 15));
        assert_eq!(d(2026, 12, 31).add_days(1), d(2027, 1, 1));
    }

    #[test]
    fn dates_format_as_en_us() {
        assert_eq!(format_month(CalendarDate::new(2026, 12, 1)), "December 2026");
        assert_eq!(format_medium(CalendarDate::new(2026, 9, 5)), "Sep 5, 2026");
    }
}
