//! EasyUI's Airport Matrix Clock (<https://easyui.site/components/airport-matrix-clock>).
//!
//! ## EasyUI との違い
//!
//! - A dot-matrix character is 20px wide (28px high), the most of EasyUI's `clamp(10px, 3.4vw, 20px)`, and the
//!   characters are 2px apart, the most of `clamp(0.5px, 0.2vw, 2px)`: GPUI has no viewport units.
//! - The times are computed from the IANA rules of the seven zones the cities are in (India, the UAE and Japan
//!   have no daylight saving time; the US and the UK switch as they have since 2007 and 1996), where EasyUI asks
//!   the browser's `Intl.DateTimeFormat`.
//! - The country and the city selectors are drawn as a button that opens a list below it, where EasyUI uses the
//!   browser's `<select>`. Their keys are those of a closed `<select>` in Chrome on Windows (Up and Down choose the
//!   option before or after; Enter, Space and Alt+Down open the list) and of its open list (Up, Down, Home and End
//!   move the mark; Enter and Space pick; Escape and Tab close). Typing a letter does not jump to an option.
//! - The selectors keep their border color with the focus: EasyUI defines no `accent-blue`, so its
//!   `focus-visible:border-accent-blue` colors nothing on easyui.site.
//! - Letter-spacing (`tracking-[0.18em]`, `tracking-[0.12em]`) is drawn by `text::TrackedText`, which paints each
//!   glyph of the labels after the spacing of the characters before it: GPUI has no letter-spacing.
//! - `prefers-reduced-motion` is not read: GPUI has no such setting. The aria labels are not set: EGPUI fills no
//!   accessibility tree.

use std::rc::Rc;
use web_time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{
    AnyElement, App, Bounds, ContentMask, Context, ElementId, Entity, FontWeight, Hsla, IntoElement, ParentElement,
    Pixels, RenderOnce, Styled, Task, Window, anchored, canvas, deferred, div, fill, point, prelude::*, px, rgb, size,
};

use crate::focus::{focus_visible, is_focus_visible, keyed_focus, outline_with_border};
use crate::icon::{Icon, IconName};
use crate::layout;
use crate::motion::{self, Spring, Transition, Tween};
use crate::showcase::child_id;
use crate::tailwind::TailwindShadow;
use crate::tailwind::TailwindText;
use crate::text;
use crate::theme::{ActiveTheme, Theme};
use crate::truncate::TruncatedText;

/// A country the clock has cities in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AirportMatrixCountry {
    /// India
    India,
    /// United States
    UnitedStates,
    /// United Kingdom
    UnitedKingdom,
    /// United Arab Emirates
    UnitedArabEmirates,
    /// Japan
    Japan,
}

impl AirportMatrixCountry {
    /// The countries, in the order the selector lists them.
    pub const ALL: [Self; 5] = [
        Self::India,
        Self::UnitedStates,
        Self::UnitedKingdom,
        Self::UnitedArabEmirates,
        Self::Japan,
    ];

    /// The country's name, as EasyUI writes it.
    pub fn name(self) -> &'static str {
        match self {
            Self::India => "India",
            Self::UnitedStates => "United States",
            Self::UnitedKingdom => "United Kingdom",
            Self::UnitedArabEmirates => "United Arab Emirates",
            Self::Japan => "Japan",
        }
    }
}

/// The time zones of the cities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Zone {
    Kolkata,
    NewYork,
    Chicago,
    LosAngeles,
    London,
    Dubai,
    Tokyo,
}

macro_rules! cities {
    ($($variant:ident: $id:literal, $name:literal, $country:ident, $zone:ident;)*) => {
        /// A city the clock can show.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum AirportMatrixCity {
            $(
                #[doc = $name]
                $variant,
            )*
        }

        impl AirportMatrixCity {
            /// The cities, in the order EasyUI lists them.
            pub const ALL: &'static [Self] = &[$(Self::$variant),*];

            /// EasyUI's ID of the city (`new-delhi`).
            pub fn id(self) -> &'static str {
                match self { $(Self::$variant => $id,)* }
            }

            /// The city's name.
            pub fn name(self) -> &'static str {
                match self { $(Self::$variant => $name,)* }
            }

            /// The country the city is in.
            pub fn country(self) -> AirportMatrixCountry {
                match self { $(Self::$variant => AirportMatrixCountry::$country,)* }
            }

            fn zone(self) -> Zone {
                match self { $(Self::$variant => Zone::$zone,)* }
            }

            /// The city of an EasyUI ID (`los-angeles`).
            pub fn from_id(id: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|city| city.id() == id)
            }
        }
    };
}

cities! {
    NewDelhi: "new-delhi", "New Delhi", India, Kolkata;
    Mumbai: "mumbai", "Mumbai", India, Kolkata;
    Bengaluru: "bengaluru", "Bengaluru", India, Kolkata;
    Hyderabad: "hyderabad", "Hyderabad", India, Kolkata;
    Chennai: "chennai", "Chennai", India, Kolkata;
    Kolkata: "kolkata", "Kolkata", India, Kolkata;
    Lucknow: "lucknow", "Lucknow", India, Kolkata;
    Ahmedabad: "ahmedabad", "Ahmedabad", India, Kolkata;
    Pune: "pune", "Pune", India, Kolkata;
    Jaipur: "jaipur", "Jaipur", India, Kolkata;
    Varanasi: "varanasi", "Varanasi", India, Kolkata;
    NewYork: "new-york", "New York", UnitedStates, NewYork;
    LosAngeles: "los-angeles", "Los Angeles", UnitedStates, LosAngeles;
    SanFrancisco: "san-francisco", "San Francisco", UnitedStates, LosAngeles;
    Chicago: "chicago", "Chicago", UnitedStates, Chicago;
    Houston: "houston", "Houston", UnitedStates, Chicago;
    Miami: "miami", "Miami", UnitedStates, NewYork;
    Seattle: "seattle", "Seattle", UnitedStates, LosAngeles;
    Boston: "boston", "Boston", UnitedStates, NewYork;
    London: "london", "London", UnitedKingdom, London;
    Manchester: "manchester", "Manchester", UnitedKingdom, London;
    Birmingham: "birmingham", "Birmingham", UnitedKingdom, London;
    Edinburgh: "edinburgh", "Edinburgh", UnitedKingdom, London;
    Glasgow: "glasgow", "Glasgow", UnitedKingdom, London;
    Dubai: "dubai", "Dubai", UnitedArabEmirates, Dubai;
    AbuDhabi: "abu-dhabi", "Abu Dhabi", UnitedArabEmirates, Dubai;
    Sharjah: "sharjah", "Sharjah", UnitedArabEmirates, Dubai;
    Tokyo: "tokyo", "Tokyo", Japan, Tokyo;
    Osaka: "osaka", "Osaka", Japan, Tokyo;
    Kyoto: "kyoto", "Kyoto", Japan, Tokyo;
    Nagoya: "nagoya", "Nagoya", Japan, Tokyo;
    Yokohama: "yokohama", "Yokohama", Japan, Tokyo;
}

/// How an [`AirportMatrixClock`] writes the hours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum AirportMatrixFormat {
    /// `02:05 PM`
    H12,
    /// `14:05`, as an airport board.
    #[default]
    H24,
}

const DEFAULT_CITIES: [AirportMatrixCity; 3] = [
    AirportMatrixCity::LosAngeles,
    AirportMatrixCity::London,
    AirportMatrixCity::Tokyo,
];
const MAX_CITIES: usize = 5;

/// The first five cities of `requested` without repeats, or the default three when it names none.
fn resolve_cities(requested: Option<&[AirportMatrixCity]>) -> Vec<AirportMatrixCity> {
    let candidates = match requested {
        Some(cities) if !cities.is_empty() => cities,
        _ => &DEFAULT_CITIES,
    };
    let mut valid: Vec<AirportMatrixCity> = Vec::new();
    for city in candidates {
        if !valid.contains(city) {
            valid.push(*city);
        }
    }
    valid.truncate(MAX_CITIES);
    valid
}

/// Days from 1970-01-01 to a date of the proleptic Gregorian calendar.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month_from_march = (month + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The year, month and day of a count of days from 1970-01-01.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    (
        if month <= 2 {
            year_of_era + era * 400 + 1
        } else {
            year_of_era + era * 400
        },
        month,
        day,
    )
}

/// 0 for a Sunday.
fn weekday(days: i64) -> i64 {
    (days + 4).rem_euclid(7)
}

/// The day (from 1970-01-01) of the `nth` Sunday of a month.
fn nth_sunday(year: i64, month: i64, nth: i64) -> i64 {
    let first = days_from_civil(year, month, 1);
    first + (7 - weekday(first)) % 7 + 7 * (nth - 1)
}

/// The day (from 1970-01-01) of the last Sunday of a month.
fn last_sunday(year: i64, month: i64) -> i64 {
    let last = days_from_civil(year, month + 1, 1) - 1;
    last - weekday(last)
}

/// How many minutes ahead of UTC a zone is at `utc` (seconds from 1970-01-01 UTC).
fn offset_minutes(zone: Zone, utc: i64) -> i64 {
    const DAY: i64 = 86_400;
    const HOUR: i64 = 3_600;
    let (year, _, _) = civil_from_days(utc.div_euclid(DAY));
    let us = |standard_hours: i64| {
        // From 2:00 standard time on the second Sunday of March to 2:00 daylight time on the first Sunday of
        // November.
        let start = nth_sunday(year, 3, 2) * DAY + (2 - standard_hours) * HOUR;
        let end = nth_sunday(year, 11, 1) * DAY + (2 - standard_hours - 1) * HOUR;
        let hours = if (start..end).contains(&utc) {
            standard_hours + 1
        } else {
            standard_hours
        };
        hours * 60
    };
    match zone {
        Zone::Kolkata => 5 * 60 + 30,
        Zone::Dubai => 4 * 60,
        Zone::Tokyo => 9 * 60,
        Zone::NewYork => us(-5),
        Zone::Chicago => us(-6),
        Zone::LosAngeles => us(-8),
        Zone::London => {
            // From 1:00 UTC on the last Sunday of March to 1:00 UTC on the last Sunday of October.
            let start = last_sunday(year, 3) * DAY + HOUR;
            let end = last_sunday(year, 10) * DAY + HOUR;
            if (start..end).contains(&utc) { 60 } else { 0 }
        }
    }
}

/// The time of `city` at `utc` (seconds from 1970-01-01 UTC), as the board shows it: `14:05`, `14:05:09`, or
/// `02:05 PM`.
pub fn format_city_time(utc: i64, city: AirportMatrixCity, format: AirportMatrixFormat, show_seconds: bool) -> String {
    let local = utc + offset_minutes(city.zone(), utc) * 60;
    let seconds_of_day = local.rem_euclid(86_400);
    let (hour, minute, second) = (seconds_of_day / 3600, seconds_of_day / 60 % 60, seconds_of_day % 60);
    let seconds = if show_seconds {
        format!(":{second:02}")
    } else {
        String::new()
    };
    match format {
        AirportMatrixFormat::H24 => format!("{hour:02}:{minute:02}{seconds}"),
        AirportMatrixFormat::H12 => {
            let period = if hour < 12 { "AM" } else { "PM" };
            let hour = match hour % 12 {
                0 => 12,
                hour => hour,
            };
            format!("{hour:02}:{minute:02}{seconds} {period}")
        }
    }
}

/// Each character's 5 × 7 dots, a row at a time.
fn glyph(char: char) -> Option<[&'static str; 7]> {
    Some(match char {
        'A' => ["01110", "10001", "10001", "11111", "10001", "10001", "10001"],
        'B' => ["11110", "10001", "10001", "11110", "10001", "10001", "11110"],
        'C' => ["01111", "10000", "10000", "10000", "10000", "10000", "01111"],
        'D' => ["11110", "10001", "10001", "10001", "10001", "10001", "11110"],
        'E' => ["11111", "10000", "10000", "11110", "10000", "10000", "11111"],
        'F' => ["11111", "10000", "10000", "11110", "10000", "10000", "10000"],
        'G' => ["01111", "10000", "10000", "10111", "10001", "10001", "01111"],
        'H' => ["10001", "10001", "10001", "11111", "10001", "10001", "10001"],
        'I' => ["11111", "00100", "00100", "00100", "00100", "00100", "11111"],
        'J' => ["00111", "00010", "00010", "00010", "10010", "10010", "01100"],
        'K' => ["10001", "10010", "10100", "11000", "10100", "10010", "10001"],
        'L' => ["10000", "10000", "10000", "10000", "10000", "10000", "11111"],
        'M' => ["10001", "11011", "10101", "10101", "10001", "10001", "10001"],
        'N' => ["10001", "11001", "10101", "10011", "10001", "10001", "10001"],
        'O' => ["01110", "10001", "10001", "10001", "10001", "10001", "01110"],
        'P' => ["11110", "10001", "10001", "11110", "10000", "10000", "10000"],
        'Q' => ["01110", "10001", "10001", "10001", "10101", "10010", "01101"],
        'R' => ["11110", "10001", "10001", "11110", "10100", "10010", "10001"],
        'S' => ["01111", "10000", "10000", "01110", "00001", "00001", "11110"],
        'T' => ["11111", "00100", "00100", "00100", "00100", "00100", "00100"],
        'U' => ["10001", "10001", "10001", "10001", "10001", "10001", "01110"],
        'V' => ["10001", "10001", "10001", "10001", "10001", "01010", "00100"],
        'W' => ["10001", "10001", "10001", "10101", "10101", "10101", "01010"],
        'X' => ["10001", "10001", "01010", "00100", "01010", "10001", "10001"],
        'Y' => ["10001", "10001", "01010", "00100", "00100", "00100", "00100"],
        'Z' => ["11111", "00001", "00010", "00100", "01000", "10000", "11111"],
        '0' => ["01110", "10001", "10011", "10101", "11001", "10001", "01110"],
        '1' => ["00100", "01100", "00100", "00100", "00100", "00100", "01110"],
        '2' => ["01110", "10001", "00001", "00010", "00100", "01000", "11111"],
        '3' => ["11110", "00001", "00001", "01110", "00001", "00001", "11110"],
        '4' => ["00010", "00110", "01010", "10010", "11111", "00010", "00010"],
        '5' => ["11111", "10000", "10000", "11110", "00001", "00001", "11110"],
        '6' => ["01110", "10000", "10000", "11110", "10001", "10001", "01110"],
        '7' => ["11111", "00001", "00010", "00100", "01000", "01000", "01000"],
        '8' => ["01110", "10001", "10001", "01110", "10001", "10001", "01110"],
        '9' => ["01110", "10001", "10001", "01111", "00001", "00001", "01110"],
        ':' => ["00000", "00100", "00100", "00000", "00100", "00100", "00000"],
        '-' => ["00000", "00000", "00000", "11111", "00000", "00000", "00000"],
        '/' => ["00001", "00010", "00010", "00100", "01000", "01000", "10000"],
        ' ' => ["00000"; 7],
        _ => return None,
    })
}

const CELL_WIDTH: f32 = 20.;
const CELL_HEIGHT: f32 = CELL_WIDTH * 7. / 5.;
const CELL_GAP: f32 = 2.;
const DOT_RADIUS: f32 = 0.34;
/// The space under a line of the matrix: the line is an `inline-flex` on a CSS line's baseline, and under the baseline
/// the line keeps the descent of the page's 16px Geist at a line height of 1.5 (6.5px on easyui.site).
const LINE_DESCENT: f32 = 6.5;

/// One drawing of a character in its cell: moved down by `dy` (a fraction of the cell's height), at `opacity`.
#[derive(Clone, Copy)]
struct Layer {
    char: char,
    dy: f32,
    opacity: f32,
}

/// A cell of 5 × 7 dots: the unlit dots at 12% of `color`, the character's dots in `color`.
fn matrix_cell(layers: Vec<Layer>, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window, _| {
            let unit = bounds.size.width / 5.;
            let radius = unit * DOT_RADIUS;
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                for layer in &layers {
                    let rows = glyph(layer.char).unwrap_or(["00000"; 7]);
                    let top = bounds.origin.y + bounds.size.height * layer.dy;
                    for (y, row) in rows.iter().enumerate() {
                        for (x, lit) in row.bytes().enumerate() {
                            let alpha = if lit == b'1' { 1. } else { 0.12 };
                            let center =
                                point(bounds.origin.x + unit * (x as f32 + 0.5), top + unit * (y as f32 + 0.5));
                            let dot = Bounds::new(
                                point(center.x - radius, center.y - radius),
                                size(radius * 2., radius * 2.),
                            );
                            window.paint_quad(fill(dot, color.opacity(alpha * layer.opacity)).corner_radii(radius));
                        }
                    }
                }
            });
        },
    )
    .flex_none()
    .w(px(CELL_WIDTH))
    .h(px(CELL_HEIGHT))
}

/// A line of dot-matrix characters. When `rebuild` counts a new hover, each character slides up into place, a
/// little after the one before it, and from the second hover on, the drawing it replaces slides up and out.
fn matrix_text(window: &mut Window, cx: &mut App, key: &ElementId, text: &str, rebuild: u32, color: Hsla) -> gpui::Div {
    let cells: Vec<AnyElement> = text
        .to_uppercase()
        .chars()
        .enumerate()
        .map(|(index, char)| {
            let char = if glyph(char).is_some() { char } else { ' ' };
            let mut layers = Vec::with_capacity(2);
            if rebuild == 0 {
                layers.push(Layer {
                    char,
                    dy: 0.,
                    opacity: 1.,
                });
            } else {
                let delay = (index as f32 * 0.012).min(0.09);
                let progress = motion::animate_from(
                    window,
                    cx,
                    child_id(key, format!("{index}-{rebuild}")),
                    0.,
                    1.,
                    Transition::from(Spring::SNAPPY).delay(delay),
                );
                // The drawing of the first hover left without a motion: it was drawn before any hover.
                if rebuild >= 2 && progress < 1. {
                    layers.push(Layer {
                        char,
                        dy: -0.72 * progress,
                        opacity: motion::lerp(1., 0.45, progress),
                    });
                }
                layers.push(Layer {
                    char,
                    dy: 0.72 * (1. - progress),
                    opacity: motion::lerp(0.45, 1., progress),
                });
            }
            matrix_cell(layers, color).into_any_element()
        })
        .collect();
    div().flex().min_w_0().items_center().gap(px(CELL_GAP)).children(cells)
}

/// Which selector's list is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Menu {
    Country,
    City,
}

struct ClockState {
    now: i64,
    interval: u64,
    cities: Vec<AirportMatrixCity>,
    signature: Option<Vec<AirportMatrixCity>>,
    country: AirportMatrixCountry,
    city: AirportMatrixCity,
    open: Option<Menu>,
    /// The option the open list marks, which the arrow keys move and Enter picks.
    highlight: usize,
    /// The width of each selector, which its list takes.
    menu_widths: [Pixels; 2],
    _timer: Task<()>,
}

fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs() as i64)
}

impl ClockState {
    fn tick(interval: u64, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(interval)).await;
                let ticked = this.update(cx, |state, cx| {
                    state.now = now_seconds();
                    cx.notify();
                });
                if ticked.is_err() {
                    break;
                }
            }
        })
    }
}

#[derive(Default)]
struct RowState {
    rebuild: u32,
}

type UpdateCities = Rc<dyn Fn(Vec<AirportMatrixCity>, &mut Window, &mut App)>;
type PickOption = Rc<dyn Fn(usize, &mut App)>;
type CitiesHandler = Rc<dyn Fn(&[AirportMatrixCity], &mut Window, &mut App) + 'static>;

/// A world clock drawn as an airport's dot-matrix board: a row for each of up to five cities, which replays its
/// characters when hovered, with selectors to add and remove cities.
///
/// ```no_run
/// use egpui::{AirportMatrixCity, AirportMatrixClock};
/// # fn view() -> impl gpui::IntoElement {
/// AirportMatrixClock::new("clock").cities([AirportMatrixCity::NewYork, AirportMatrixCity::Tokyo])
/// # }
/// ```
#[derive(IntoElement)]
pub struct AirportMatrixClock {
    id: ElementId,
    cities: Option<Vec<AirportMatrixCity>>,
    format: AirportMatrixFormat,
    show_seconds: bool,
    update_interval: u64,
    show_country: bool,
    show_controls: Option<bool>,
    on_cities_change: Option<CitiesHandler>,
}

impl AirportMatrixClock {
    /// Los Angeles, London and Tokyo in 24-hour time, with the selectors. `id` keeps the clock's state between
    /// frames.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            cities: None,
            format: AirportMatrixFormat::default(),
            show_seconds: false,
            update_interval: 1000,
            show_country: false,
            show_controls: None,
            on_cities_change: None,
        }
    }

    /// One to five cities. With [`AirportMatrixClock::on_cities_change`] too, the clock shows these and asks the
    /// handler to change them; without it, the clock starts from these and keeps its own list. Giving cities hides
    /// the selectors unless [`AirportMatrixClock::show_controls`] shows them.
    pub fn cities(mut self, cities: impl IntoIterator<Item = AirportMatrixCity>) -> Self {
        self.cities = Some(cities.into_iter().collect());
        self
    }

    /// 24-hour time (the default) or 12-hour time.
    pub fn format(mut self, format: AirportMatrixFormat) -> Self {
        self.format = format;
        self
    }

    /// Shows the seconds of each time.
    pub fn show_seconds(mut self, show_seconds: bool) -> Self {
        self.show_seconds = show_seconds;
        self
    }

    /// How often the times are read, in milliseconds (1000 by default; 0 means 1000).
    pub fn update_interval(mut self, milliseconds: u64) -> Self {
        self.update_interval = milliseconds;
        self
    }

    /// Shows each city's country under its name.
    pub fn show_country(mut self, show_country: bool) -> Self {
        self.show_country = show_country;
        self
    }

    /// Shows the selectors that add a city and the buttons that remove one. By default they are shown when no
    /// [`AirportMatrixClock::cities`] are given.
    pub fn show_controls(mut self, show_controls: bool) -> Self {
        self.show_controls = Some(show_controls);
        self
    }

    /// Runs `handler` with the new list when a city is added or removed.
    pub fn on_cities_change(mut self, handler: impl Fn(&[AirportMatrixCity], &mut Window, &mut App) + 'static) -> Self {
        self.on_cities_change = Some(Rc::new(handler));
        self
    }
}

/// The colors of the board, light or dark.
struct Palette {
    bg: Hsla,
    border: Hsla,
    header_border: Hsla,
    row_border: Hsla,
    grid: Hsla,
    muted: Hsla,
    field_bg: Hsla,
    field_border: Hsla,
    add_bg: Hsla,
    add_hover_bg: Hsla,
    add_text: Hsla,
    remove_hover_bg: Hsla,
    remove_hover_text: Hsla,
}

impl Palette {
    fn of(theme: &Theme) -> Self {
        let hex = |color: u32| -> Hsla { rgb(color).into() };
        if theme.is_dark() {
            Self {
                bg: hex(0x202020),
                border: hex(0x363636),
                header_border: hex(0x363636),
                row_border: hex(0x363636).opacity(0.7),
                grid: gpui::white().opacity(0.01),
                muted: hex(0x8a8a8a),
                field_bg: hex(0x242424),
                field_border: hex(0x363636),
                add_bg: hex(0xf5f5f5),
                add_hover_bg: gpui::white(),
                add_text: hex(0x151515),
                remove_hover_bg: gpui::white().opacity(0.1),
                remove_hover_text: gpui::white(),
            }
        } else {
            Self {
                bg: hex(0xf5f5f5),
                border: theme.border,
                header_border: theme.border.opacity(0.7),
                row_border: theme.border.opacity(0.5),
                grid: gpui::black().opacity(0.008),
                muted: theme.text_muted,
                field_bg: gpui::white(),
                field_border: theme.border,
                add_bg: hex(0x242424),
                add_hover_bg: hex(0x363636),
                add_text: gpui::white(),
                remove_hover_bg: gpui::black().opacity(0.05),
                remove_hover_text: theme.text_primary,
            }
        }
    }
}

impl RenderOnce for AirportMatrixClock {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let interval = if self.update_interval > 0 {
            self.update_interval
        } else {
            1000
        };
        let initial = resolve_cities(self.cities.as_deref());
        let state = window.use_keyed_state(self.id.clone(), cx, |_, cx| ClockState {
            now: now_seconds(),
            interval,
            cities: initial,
            signature: None,
            country: AirportMatrixCountry::UnitedStates,
            city: AirportMatrixCity::Chicago,
            open: None,
            highlight: 0,
            menu_widths: [px(0.); 2],
            _timer: ClockState::tick(interval, cx),
        });
        let controlled = self.cities.is_some() && self.on_cities_change.is_some();
        state.update(cx, |state, cx| {
            if state.interval != interval {
                state.interval = interval;
                state._timer = ClockState::tick(interval, cx);
            }
            if state.signature != self.cities {
                if let Some(cities) = &self.cities
                    && !controlled
                {
                    state.cities = resolve_cities(Some(cities));
                }
                state.signature = self.cities.clone();
            }
        });

        let theme = cx.theme().clone();
        let palette = Palette::of(&theme);
        let controls_visible = self.show_controls.unwrap_or(self.cities.is_none());
        let snapshot = state.read(cx);
        let selected = if controlled {
            resolve_cities(self.cities.as_deref())
        } else {
            resolve_cities(Some(&snapshot.cities))
        };
        let now = snapshot.now;
        let row_count = selected.len();

        let update_cities: UpdateCities = {
            let state = state.clone();
            let handler = self.on_cities_change.clone();
            Rc::new(move |next, window, cx| {
                if !controlled {
                    state.update(cx, |state, cx| {
                        state.cities = next.clone();
                        cx.notify();
                    });
                }
                if let Some(handler) = &handler {
                    handler(&next, window, cx);
                }
            })
        };

        let rows: Vec<AnyElement> = selected
            .iter()
            .enumerate()
            .map(|(row_index, &city)| {
                let row_key = child_id(&self.id, city.id());
                let row_state = window.use_keyed_state(row_key.clone(), cx, |_, _| RowState::default());
                let rebuild = row_state.read(cx).rebuild;
                let time = format_city_time(now, city, self.format, self.show_seconds);
                let time_text = matrix_text(
                    window,
                    cx,
                    &child_id(&row_key, "time"),
                    &time,
                    rebuild,
                    theme.text_primary,
                );
                let name_text = matrix_text(
                    window,
                    cx,
                    &child_id(&row_key, "name"),
                    city.name(),
                    rebuild,
                    theme.text_primary,
                );
                let country = self
                    .show_country
                    .then(|| country_label(window, cx, &row_key, city.country(), rebuild, palette.muted));

                let (time_min, time_grow, name_grow) = if controls_visible {
                    (112., 0.72, 1.28)
                } else {
                    (140., 0.8, 1.2)
                };
                let mut time_column = div()
                    .min_w(px(time_min))
                    .flex_basis(px(0.))
                    .child(div().pb(px(LINE_DESCENT)).child(time_text));
                time_column.style().flex_grow = Some(time_grow);
                let mut name_column = div()
                    .min_w_0()
                    .flex_basis(px(0.))
                    .child(div().pb(px(LINE_DESCENT)).child(name_text))
                    .children(country);
                name_column.style().flex_grow = Some(name_grow);

                let remove = controls_visible.then(|| {
                    let update_cities = update_cities.clone();
                    let selected = selected.clone();
                    // Out of the tab order while `disabled`.
                    let disabled = row_count <= 1;
                    let focus = keyed_focus(window, cx, child_id(&row_key, "remove-focus"), true);
                    let focus_shown = !disabled && is_focus_visible(&focus, window, cx);
                    let (hover_bg, hover_text) = (palette.remove_hover_bg, palette.remove_hover_text);
                    div()
                        .id(child_id(&row_key, "remove"))
                        .relative()
                        .flex_none()
                        .size_6()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(theme.rounded())
                        .tw_text_sm()
                        .line_height(relative_one())
                        .text_color(palette.muted)
                        .child("×")
                        .map(|button| {
                            if disabled {
                                button.opacity(0.3).cursor_not_allowed()
                            } else {
                                button
                                    .cursor_pointer()
                                    .hover(move |style| style.bg(hover_bg).text_color(hover_text))
                                    .track_focus(&focus)
                                    .on_click(move |_, window, cx| {
                                        if selected.len() <= 1 {
                                            return;
                                        }
                                        let next = selected.iter().copied().filter(|other| *other != city).collect();
                                        update_cities(next, window, cx);
                                    })
                            }
                        })
                        // The page's `:focus-visible` outline.
                        .when(focus_shown, |button| {
                            button.child(focus_visible(theme.rounded(), theme.indicator_active))
                        })
                });

                div()
                    .id(row_key.clone())
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_5()
                    .py_2p5()
                    .when(row_index + 1 < row_count, |row| {
                        row.border_b_1().border_color(palette.row_border)
                    })
                    .on_hover(move |hovered, _, cx| {
                        if *hovered {
                            row_state.update(cx, |row, cx| {
                                row.rebuild += 1;
                                cx.notify();
                            });
                        }
                    })
                    .child(time_column)
                    .child(name_column)
                    .children(remove)
                    .into_any_element()
            })
            .collect();

        let grid = palette.grid;
        let background = canvas(
            |_, _, _| {},
            move |bounds: Bounds<Pixels>, _, window, _| {
                let step = px(22.);
                let mut x = bounds.origin.x;
                while x < bounds.right() {
                    window.paint_quad(fill(
                        Bounds::new(point(x, bounds.origin.y), size(px(1.), bounds.size.height)),
                        grid,
                    ));
                    x += step;
                }
                let mut y = bounds.origin.y;
                while y < bounds.bottom() {
                    window.paint_quad(fill(
                        Bounds::new(point(bounds.origin.x, y), size(bounds.size.width, px(1.))),
                        grid,
                    ));
                    y += step;
                }
            },
        )
        .absolute()
        .inset_0();

        let footer = if controls_visible {
            controls(window, cx, &self.id, &state, &selected, update_cities, &theme, &palette).into_any_element()
        } else {
            div()
                .border_t_1()
                .border_color(rgb(0x363636))
                .px_5()
                .py_2()
                .font_family(theme.font_mono.clone())
                .text_size(px(9.))
                .text_color(rgb(0x8a8a8a))
                .child(
                    text::tracked(&format!("{row_count} CITIES"), 9., 0.12)
                        .child(div().px_1p5().opacity(0.5).child(text::tracked("/", 9., 0.12)))
                        .child(text::tracked("IANA TIME ZONES", 9., 0.12)),
                )
                .into_any_element()
        };

        div()
            .relative()
            .w_full()
            .max_w(px(768.))
            .overflow_hidden()
            .rounded(theme.rounded_xl())
            .border_1()
            .border_color(palette.border)
            .bg(palette.bg)
            .text_color(theme.text_primary)
            .tw_shadow_sm()
            .child(background)
            .child(
                div()
                    .relative()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .border_b_1()
                            .border_color(palette.header_border)
                            .px_6()
                            .py_3()
                            .child(
                                text::tracked("WORLD CLOCK", 10., 0.18)
                                    .font_family(theme.font_mono.clone())
                                    .text_size(px(10.))
                                    .text_color(palette.muted),
                            ),
                    )
                    .child(div().flex().flex_col().children(rows))
                    .child(footer),
            )
    }
}

fn relative_one() -> gpui::DefiniteLength {
    gpui::relative(1.)
}

/// The country under a city's name; on a new hover its letters fade up into place one after another.
fn country_label(
    window: &mut Window,
    cx: &mut App,
    row_key: &ElementId,
    country: AirportMatrixCountry,
    rebuild: u32,
    color: Hsla,
) -> gpui::Div {
    const SIZE: f32 = 8.;
    const TRACKING: f32 = 0.12;
    let font_mono = cx.theme().font_mono.clone();
    let mut index = 0;
    let words: Vec<AnyElement> = country
        .name()
        .to_uppercase()
        .split(' ')
        .map(|word| {
            let letters: Vec<AnyElement> = word
                .chars()
                .map(|char| {
                    let progress = if rebuild == 0 {
                        1.
                    } else {
                        let delay = (index as f32 * 0.008).min(0.08);
                        motion::animate_from(
                            window,
                            cx,
                            child_id(row_key, format!("country-{index}-{char}-{rebuild}")),
                            0.,
                            1.,
                            Transition::from(Tween::EASE_FAST).delay(delay),
                        )
                    };
                    index += 1;
                    div()
                        .relative()
                        .top(px(2. * (1. - progress)))
                        .opacity(progress)
                        .mr(px(SIZE * TRACKING))
                        .child(char.to_string())
                        .into_any_element()
                })
                .collect();
            // The space between words counts as a character, as in EasyUI's indices.
            index += 1;
            div().flex().children(letters).into_any_element()
        })
        .collect();
    div()
        .mt_1()
        .flex()
        .flex_wrap()
        .gap_x(px(SIZE * (0.6 + TRACKING)))
        .font_family(font_mono)
        .text_size(px(SIZE))
        .text_color(color)
        .children(words)
}

/// The selectors and the button that add a city.
#[allow(clippy::too_many_arguments)]
fn controls(
    window: &mut Window,
    cx: &mut App,
    id: &ElementId,
    state: &Entity<ClockState>,
    selected: &[AirportMatrixCity],
    update_cities: UpdateCities,
    theme: &Theme,
    palette: &Palette,
) -> impl IntoElement {
    let snapshot = state.read(cx);
    let (country, city, open, highlight, menu_widths) = (
        snapshot.country,
        snapshot.city,
        snapshot.open,
        snapshot.highlight,
        snapshot.menu_widths,
    );
    let country_cities: Vec<AirportMatrixCity> = AirportMatrixCity::ALL
        .iter()
        .copied()
        .filter(|candidate| candidate.country() == country)
        .collect();
    let can_add = selected.len() < MAX_CITIES && !selected.contains(&city);

    let country_options = AirportMatrixCountry::ALL
        .iter()
        .map(|option| (option.name(), *option == country))
        .collect();
    let pick_country = {
        let state = state.clone();
        let selected = selected.to_vec();
        move |index: usize, cx: &mut App| {
            let country = AirportMatrixCountry::ALL[index];
            let in_country = || {
                AirportMatrixCity::ALL
                    .iter()
                    .copied()
                    .filter(move |city| city.country() == country)
            };
            let city = in_country()
                .find(|city| !selected.contains(city))
                .or_else(|| in_country().next())
                .unwrap_or(AirportMatrixCity::NewYork);
            state.update(cx, |state, cx| {
                state.country = country;
                state.city = city;
                state.open = None;
                cx.notify();
            });
        }
    };
    let city_options = country_cities
        .iter()
        .map(|option| (option.name(), *option == city))
        .collect();
    let pick_city = {
        let state = state.clone();
        let country_cities = country_cities.clone();
        move |index: usize, cx: &mut App| {
            let city = country_cities[index];
            state.update(cx, |state, cx| {
                state.city = city;
                state.open = None;
                cx.notify();
            });
        }
    };

    let add = {
        let state = state.clone();
        let selected = selected.to_vec();
        move |window: &mut Window, cx: &mut App| {
            if selected.len() >= MAX_CITIES || selected.contains(&city) {
                return;
            }
            let mut next = selected.clone();
            next.push(city);
            if let Some(available) = country_cities
                .iter()
                .copied()
                .find(|other| *other != city && !next.contains(other))
            {
                state.update(cx, |state, cx| {
                    state.city = available;
                    cx.notify();
                });
            }
            update_cities(next, window, cx);
        }
    };

    let mut field = |menu: Menu, label: &'static str, options: Vec<(&'static str, bool)>, pick: PickOption| {
        select(
            window,
            cx,
            child_id(id, format!("{menu:?}")),
            state,
            menu,
            label,
            options,
            (open == Some(menu)).then_some(highlight),
            menu_widths[menu as usize],
            pick,
            theme,
            palette,
        )
    };

    let country_select = field(Menu::Country, country.name(), country_options, Rc::new(pick_country));
    let city_select = field(Menu::City, city.name(), city_options, Rc::new(pick_city));
    let mut country_field = div().min_w_0().flex_basis(px(0.)).child(country_select);
    country_field.style().flex_grow = Some(0.9);
    let mut city_field = div().min_w_0().flex_basis(px(0.)).child(city_select);
    city_field.style().flex_grow = Some(1.1);
    // Out of the tab order while `disabled`.
    let add_focus = keyed_focus(window, cx, child_id(id, "add-focus"), true);
    let add_focus_shown = can_add && is_focus_visible(&add_focus, window, cx);

    div()
        .border_t_1()
        .border_color(palette.header_border)
        .px_5()
        .py_3()
        .child(
            div()
                .mb_2()
                .flex()
                .items_center()
                .justify_between()
                .font_family(theme.font_mono.clone())
                .text_size(px(9.))
                .text_color(palette.muted)
                .child(text::tracked("ADD A CITY", 9., 0.12))
                .child(text::tracked(&format!("{} / 5 CITIES", selected.len()), 9., 0.12)),
        )
        .child(
            div().flex().gap_2().child(country_field).child(city_field).child(
                div()
                    .id(child_id(id, "add"))
                    .relative()
                    .flex_none()
                    .rounded(theme.rounded_md())
                    .bg(palette.add_bg)
                    .px_3()
                    .py_2()
                    .font_family(theme.font_sans.clone())
                    .text_size(px(10.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.add_text)
                    .child("Add")
                    .map(|button| {
                        if can_add {
                            let hover = palette.add_hover_bg;
                            button
                                .cursor_pointer()
                                .hover(move |style| style.bg(hover))
                                .track_focus(&add_focus)
                                .on_click(move |_, window, cx| add(window, cx))
                        } else {
                            button.opacity(0.4).cursor_not_allowed()
                        }
                    })
                    // The page's `:focus-visible` outline.
                    .when(add_focus_shown, |button| {
                        button.child(focus_visible(theme.rounded_md(), theme.indicator_active))
                    }),
            ),
        )
}

/// A `<select>`: the chosen option, and while `highlight` is given, the list of options under it with that one marked.
/// With the focus, Enter, Space and Alt+Down open the list, and Up and Down choose the option before or after; in the
/// open list, Up, Down, Home and End move the mark, Enter and Space pick the marked option, and Escape and Tab close
/// the list.
#[allow(clippy::too_many_arguments)]
fn select(
    window: &mut Window,
    cx: &mut App,
    id: ElementId,
    state: &Entity<ClockState>,
    menu: Menu,
    label: &'static str,
    options: Vec<(&'static str, bool)>,
    highlight: Option<usize>,
    menu_width: Pixels,
    pick: PickOption,
    theme: &Theme,
    palette: &Palette,
) -> gpui::Div {
    let focus = keyed_focus(window, cx, child_id(&id, "focus"), true);
    let focus_shown = is_focus_visible(&focus, window, cx);
    let chosen = options.iter().position(|(_, chosen)| *chosen).unwrap_or(0);
    let count = options.len();
    let set_open = {
        let state = state.clone();
        move |open: bool, highlight: usize, cx: &mut App| {
            state.update(cx, |state, cx| {
                state.open = open.then_some(menu);
                state.highlight = highlight;
                cx.notify();
            })
        }
    };
    let measure = state.clone();
    let close = state.clone();
    let list = highlight.map(|marked| {
        let hover = theme.surface_hover;
        deferred(
            anchored().snap_to_window_with_margin(px(8.)).child(
                div()
                    .id(child_id(&id, "options"))
                    .occlude()
                    .mt_1()
                    .w(menu_width)
                    .p_1()
                    .flex()
                    .flex_col()
                    .rounded(theme.rounded_md())
                    .border_1()
                    .border_color(palette.field_border)
                    .bg(palette.field_bg)
                    .tw_shadow_lg()
                    .font_family(theme.font_sans.clone())
                    .text_size(px(10.))
                    .text_color(theme.text_primary)
                    .on_mouse_down_out(move |_, _, cx| {
                        close.update(cx, |state, cx| {
                            state.open = None;
                            cx.notify();
                        });
                    })
                    .children(options.into_iter().enumerate().map(|(index, (option, _))| {
                        let pick = pick.clone();
                        let set_open = set_open.clone();
                        div()
                            .id(index)
                            .px_2()
                            .py_1()
                            .rounded(theme.rounded())
                            .cursor_pointer()
                            .when(index == marked, |option| option.bg(hover))
                            // The pointer moves the mark, as in a browser's list.
                            .on_hover(move |hovered, _, cx| {
                                if *hovered {
                                    set_open(true, index, cx);
                                }
                            })
                            .on_click(move |_, _, cx| pick(index, cx))
                            .child(option)
                    })),
            ),
        )
        .with_priority(1)
    });

    let toggle = set_open.clone();
    let keys = (state.clone(), set_open, pick);
    div()
        .relative()
        .w_full()
        .child(
            div()
                .id(id.clone())
                .relative()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap_1()
                .rounded(theme.rounded_md())
                .border_1()
                .border_color(palette.field_border)
                .bg(palette.field_bg)
                .px_2()
                .py_2()
                .font_family(theme.font_sans.clone())
                .text_size(px(10.))
                .text_color(theme.text_primary)
                .cursor_pointer()
                .track_focus(&focus)
                // The keys open and close the list on their way down, below; GPUI's click on their way up is not
                // taken.
                .on_click(move |event, _, cx| {
                    if !event.is_keyboard() {
                        toggle(highlight.is_none(), chosen, cx);
                    }
                })
                .on_key_down(move |event, _, cx| {
                    let (state, set_open, pick) = &keys;
                    let (open, marked) = {
                        let state = state.read(cx);
                        (state.open == Some(menu), state.highlight)
                    };
                    let last = count.saturating_sub(1);
                    let keystroke = &event.keystroke;
                    // Alt+↓ opens the list, as a `<select>`'s; other moves with a modifier are left to what holds it.
                    if crate::focus::modified_move(keystroke)
                        && !(!open && keystroke.key == "down" && keystroke.modifiers.alt)
                    {
                        return;
                    }
                    match (open, keystroke.key.as_str()) {
                        (false, "down") if keystroke.modifiers.alt => set_open(true, chosen, cx),
                        (false, "enter" | "space") => set_open(true, chosen, cx),
                        (false, "up") if chosen > 0 => pick(chosen - 1, cx),
                        (false, "down") if chosen < last => pick(chosen + 1, cx),
                        (true, "up") => set_open(true, marked.saturating_sub(1), cx),
                        (true, "down") => set_open(true, (marked + 1).min(last), cx),
                        (true, "home") => set_open(true, 0, cx),
                        (true, "end") => set_open(true, last, cx),
                        (true, "enter" | "space") => pick(marked, cx),
                        (true, "escape") => set_open(false, marked, cx),
                        // The list closes, and Tab goes on to move the focus.
                        (true, "tab") => {
                            set_open(false, marked, cx);
                            return;
                        }
                        _ => return,
                    }
                    cx.stop_propagation();
                })
                .child(div().min_w_0().truncate().child(TruncatedText::new(label)))
                .child(Icon::new(IconName::ChevronDown).size(px(10.)).color(palette.muted))
                .child(layout::on_bounds(move |bounds, _, cx| {
                    measure.update(cx, |state, _| state.menu_widths[menu as usize] = bounds.size.width);
                }))
                // `outline-none` gives way to the page's `:focus-visible` outline.
                .when(focus_shown, |field| {
                    field.child(outline_with_border(
                        theme.rounded_md(),
                        1.,
                        2.,
                        2.,
                        theme.indicator_active,
                    ))
                }),
        )
        .child(div().absolute().top_full().left_0().children(list))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates_round_trip() {
        for days in [-1, 0, 59, 365, 10_957, 19_000, 20_800] {
            let (year, month, day) = civil_from_days(days);
            assert_eq!(days_from_civil(year, month, day), days, "{year}-{month}-{day}");
        }
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(days_from_civil(2026, 12, 13), 20_800);
    }

    fn utc(year: i64, month: i64, day: i64, hour: i64, minute: i64) -> i64 {
        days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60
    }

    #[test]
    fn switches_to_daylight_time_as_the_zones_do() {
        // 2026: the US switches on March 8 and November 1, the UK on March 29 and October 25.
        let city = AirportMatrixCity::NewYork;
        let h24 = AirportMatrixFormat::H24;
        assert_eq!(format_city_time(utc(2026, 3, 8, 6, 59), city, h24, false), "01:59");
        assert_eq!(format_city_time(utc(2026, 3, 8, 7, 0), city, h24, false), "03:00");
        assert_eq!(format_city_time(utc(2026, 11, 1, 5, 59), city, h24, false), "01:59");
        assert_eq!(format_city_time(utc(2026, 11, 1, 6, 0), city, h24, false), "01:00");
        let london = AirportMatrixCity::London;
        assert_eq!(format_city_time(utc(2026, 3, 29, 0, 59), london, h24, false), "00:59");
        assert_eq!(format_city_time(utc(2026, 3, 29, 1, 0), london, h24, false), "02:00");
        assert_eq!(format_city_time(utc(2026, 10, 25, 1, 0), london, h24, false), "01:00");
        assert_eq!(
            format_city_time(utc(2026, 12, 13, 12, 5), AirportMatrixCity::Mumbai, h24, true),
            "17:35:00"
        );
    }

    #[test]
    fn writes_twelve_hour_time_with_its_period() {
        let tokyo = AirportMatrixCity::Tokyo;
        let h12 = AirportMatrixFormat::H12;
        assert_eq!(
            format_city_time(utc(2026, 12, 13, 15, 5), tokyo, h12, false),
            "12:05 AM"
        );
        assert_eq!(format_city_time(utc(2026, 12, 13, 5, 5), tokyo, h12, false), "02:05 PM");
    }

    #[test]
    fn keeps_five_cities_without_repeats() {
        use AirportMatrixCity::*;
        assert_eq!(resolve_cities(None), DEFAULT_CITIES.to_vec());
        assert_eq!(resolve_cities(Some(&[])), DEFAULT_CITIES.to_vec());
        assert_eq!(
            resolve_cities(Some(&[Tokyo, Tokyo, Dubai, London, Miami, Pune, Osaka])),
            vec![Tokyo, Dubai, London, Miami, Pune]
        );
    }
}
