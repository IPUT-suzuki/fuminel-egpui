//! The parts EasyUI's charts share: `src/lib/chart-primitives.tsx` (the palette, the number formats, the tooltip, the
//! card and the segmented control) and `src/lib/dashboard-chart-utils.ts` (the monotone curve and the helpers of a
//! streaming line), with what drawing them on GPUI's `canvas` needs (curves made into points, text, circles).
//!
//! # EasyUI との違い
//!
//! - framer-motion's `{ type: "spring", duration, bounce }` is turned into a stiffness and a damping as
//!   framer-motion's `findSpring` does, with a starting velocity of 0.
//! - The tooltip's `backdrop-blur` is left out: its ground is the same translucent color without the blur.
//! - `useDismissOutside` (a tap outside clears the selection) is a mouse press outside the chart.
//! - `sm:` sizes are always used, as on a window wider than 640px.
//! - `ring-1` is a 1px border on a box laid over the element (`ring`): GPUI paints a box shadow under the element
//!   too, so a spread shadow would fill it.
//! - Letter spacing (`tracking-*`) is drawn by [`crate::text::TrackedText`]: GPUI has no letter spacing.
//! - Text of different sizes on one baseline (`items-baseline`) is aligned at the top with the margins
//!   [`crate::text::baseline_margins`] gives: GPUI's text gives taffy no baseline.

use std::rc::Rc;
use std::sync::Arc;
use web_time::Instant;

use gpui::{
    AnyElement, App, BorderStyle, Bounds, BoxShadow, Corners, DispatchPhase, Div, ElementId, Entity, FillOptions,
    FillRule, FocusHandle, Font, FontFeatures, FontStyle, FontWeight, Hitbox, Hsla, IntoElement, KeyDownEvent,
    MouseDownEvent, MouseMoveEvent, ParentElement, PathBuilder, PathStyle, Pixels, Point, RenderOnce, Rgba,
    SharedString, Styled, TextRun, Window, div, point, prelude::*, px, quad, relative, size,
};

use crate::card_canvas;
use crate::focus::{self, keyed_focus};
use crate::layout;
use crate::motion::{self, Easing, Spring, Tween};
use crate::tailwind::{
    self, BLACK, NEUTRAL_100, NEUTRAL_400, NEUTRAL_500, NEUTRAL_700, NEUTRAL_800, NEUTRAL_900, WHITE,
};
use crate::tailwind::{ShadowSize, TailwindShadow};
use crate::theme::{ActiveTheme, Theme, shadow};

/* ---------------------------------- colors --------------------------------- */

/// `CHART_COLORS`: the series colors, in order.
pub const CHART_COLORS: [u32; 6] = [0x6d7cff, 0x34d1bf, 0xffb44c, 0xff6b8b, 0xa78bfa, 0x5ac8fa];

/// The color of the series at `index`, as `CHART_COLORS[index % CHART_COLORS.length]`.
pub fn chart_color(index: usize) -> Hsla {
    hex(CHART_COLORS[index % CHART_COLORS.len()])
}

pub(crate) use crate::canvas_2d::hex;
/// `white/[alpha]` and `black/[alpha]`.
pub(crate) fn white(alpha: f32) -> Hsla {
    hex(WHITE).alpha(alpha)
}

pub(crate) fn black(alpha: f32) -> Hsla {
    hex(BLACK).alpha(alpha)
}

/// The dark ground of EasyUI's chart cards (`dark:bg-[#0b0b0c]`), and white in the light theme.
pub(crate) fn card_ground(theme: &Theme) -> Hsla {
    if theme.is_dark() { hex(0x0b0b0c) } else { hex(WHITE) }
}

/// A color of the light theme or of the dark one.
pub(crate) fn pick(theme: &Theme, light: u32, dark: u32) -> Hsla {
    hex(if theme.is_dark() { dark } else { light })
}

/// CSS's `color-mix(in oklch, a, b t)`: `t` of `b`, mixed in OKLCH along the shorter way round the hue.
pub(crate) fn mix_oklch(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b): (Rgba, Rgba) = (a.into(), b.into());
    let (la, ca, ha) = oklch(a);
    let (lb, cb, hb) = oklch(b);
    let mut dh = hb - ha;
    if dh > 180. {
        dh -= 360.;
    } else if dh < -180. {
        dh += 360.;
    }
    let (l, c, h) = (motion::lerp(la, lb, t), motion::lerp(ca, cb, t), ha + dh * t);
    let (r, g, bl) = from_oklch(l, c, h);
    Rgba {
        r,
        g,
        b: bl,
        a: motion::lerp(a.a, b.a, t),
    }
    .into()
}

fn oklch(color: Rgba) -> (f32, f32, f32) {
    let linear = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (linear(color.r), linear(color.g), linear(color.b));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let ok_l = 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s;
    let ok_a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let ok_b = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    let c = (ok_a * ok_a + ok_b * ok_b).sqrt();
    let h = ok_b.atan2(ok_a).to_degrees();
    (ok_l, c, if h < 0. { h + 360. } else { h })
}

fn from_oklch(l: f32, c: f32, h: f32) -> (f32, f32, f32) {
    let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin());
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let r = 4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_;
    let g = -1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_;
    let bl = -0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_;
    let gamma = |c: f32| {
        let c = c.clamp(0., 1.);
        if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1. / 2.4) - 0.055
        }
    };
    (gamma(r), gamma(g), gamma(bl))
}

/* ---------------------------------- motion --------------------------------- */

/// `EASE_OUT`: `[0.23, 1, 0.32, 1]`.
pub const EASE_OUT: Easing = Easing::CubicBezier(0.23, 1., 0.32, 1.);

/// `SPRING`: `{ type: "spring", duration: 0.5, bounce: 0 }`.
pub fn chart_spring() -> Spring {
    Spring::from_duration(0.5, 0.)
}

/// An id of a part of the element `id`: the key of one of its states or of one of its animated values.
pub(crate) fn key(id: &ElementId, name: impl Into<SharedString>) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), name.into())
}

/// An id of the `index`th of a part of the element `id`.
pub(crate) fn key_at(id: &ElementId, name: &str, index: usize) -> ElementId {
    key(id, format!("{name}-{index}"))
}

/// A value that follows its target on a spring (framer-motion's `useSpring` that is `set`), and jumps there instead
/// when the target comes back after being `None` (`jump`).
struct Follow {
    from: f32,
    to: f32,
    velocity: f32,
    started: Instant,
    seen: bool,
}

impl Follow {
    fn sample(&self, spring: Spring, now: Instant) -> (f32, f32, bool) {
        if self.from == self.to && self.velocity == 0. {
            return (self.to, 0., true);
        }
        let t = now.saturating_duration_since(self.started).as_secs_f32();
        let (value, velocity) = spring.at(self.from, self.to, self.velocity, t);
        let (rest_delta, rest_speed) = if (self.to - self.from).abs() < 5. {
            (0.005, 0.01)
        } else {
            (0.5, 2.)
        };
        if (value - self.to).abs() <= rest_delta && velocity.abs() <= rest_speed {
            (self.to, 0., true)
        } else {
            (value, velocity, false)
        }
    }
}

/// The value to draw now for a spring that follows `target`: it jumps to the first target, and to the first one
/// after a `None`; it moves to the others on `spring`. While `target` is `None`, it keeps moving to the last one.
pub(crate) fn follow(
    window: &mut Window,
    cx: &mut App,
    key: impl Into<ElementId>,
    target: Option<f32>,
    spring: Spring,
) -> f32 {
    let now = Instant::now();
    let state = window.use_keyed_state(key, cx, |_, _| Follow {
        from: target.unwrap_or(0.),
        to: target.unwrap_or(0.),
        velocity: 0.,
        started: now,
        seen: target.is_some(),
    });
    let (value, done) = state.update(cx, |follow, _| {
        match target {
            None => follow.seen = false,
            Some(target) if !follow.seen => {
                *follow = Follow {
                    from: target,
                    to: target,
                    velocity: 0.,
                    started: now,
                    seen: true,
                };
            }
            Some(target) if target != follow.to => {
                let (value, velocity, _) = follow.sample(spring, now);
                *follow = Follow {
                    from: value,
                    to: target,
                    velocity,
                    started: now,
                    seen: true,
                };
            }
            Some(_) => {}
        }
        let (value, _, done) = follow.sample(spring, now);
        (value, done)
    });
    if !done {
        window.request_animation_frame();
    }
    value
}

/// Seconds since `key` was first drawn: the clock of a looping or delayed animation.
pub(crate) fn elapsed(window: &mut Window, cx: &mut App, key: impl Into<ElementId>) -> f32 {
    let now = Instant::now();
    let started = window.use_keyed_state(key, cx, |_, _| now);
    now.saturating_duration_since(*started.read(cx)).as_secs_f32()
}

/* ------------------------------ number formats ----------------------------- */

/// A number as `Intl.NumberFormat("en-US", { minimumFractionDigits, maximumFractionDigits })` writes it: grouped
/// by thousands, rounded half away from zero on its shortest decimal form.
pub fn format_number(n: f64, min_fraction: usize, max_fraction: usize) -> String {
    let (negative, int, frac) = round_decimal(n, max_fraction);
    let mut frac = frac.trim_end_matches('0').to_string();
    while frac.len() < min_fraction {
        frac.push('0');
    }
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    out.push_str(&group(&int));
    if !frac.is_empty() {
        out.push('.');
        out.push_str(&frac);
    }
    out
}

/// The integer part and `digits` decimals of `n`, rounded half away from zero on the shortest decimal form that
/// reads back as `n` (as ICU rounds), and whether it is below zero once rounded.
fn round_decimal(n: f64, digits: usize) -> (bool, String, String) {
    if !n.is_finite() {
        return (false, "0".into(), String::new());
    }
    let text = format!("{}", n.abs());
    let (int, frac) = text.split_once('.').unwrap_or((&text, ""));
    let mut int: Vec<u8> = int.bytes().collect();
    let mut frac: Vec<u8> = frac.bytes().collect();
    let round_up = frac.len() > digits && frac[digits] >= b'5';
    frac.truncate(digits);
    while frac.len() < digits {
        frac.push(b'0');
    }
    if round_up {
        let mut carry = true;
        for digit in frac.iter_mut().rev().chain(int.iter_mut().rev()) {
            if !carry {
                break;
            }
            if *digit == b'9' {
                *digit = b'0';
            } else {
                *digit += 1;
                carry = false;
            }
        }
        if carry {
            int.insert(0, b'1');
        }
    }
    let int = String::from_utf8(int).unwrap_or_default();
    let frac = String::from_utf8(frac).unwrap_or_default();
    let zero = int.bytes().all(|b| b == b'0') && frac.bytes().all(|b| b == b'0');
    (n < 0. && !zero, int, frac)
}

fn group(int: &str) -> String {
    let int = int.trim_start_matches('0');
    let int = if int.is_empty() { "0" } else { int };
    let mut out = String::new();
    for (i, digit) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// `fullFmt`: up to one decimal, grouped by thousands (`1,234.5`).
pub fn full_format(n: f64) -> String {
    format_number(n, 0, 1)
}

/// `compactFmt`: `notation: "compact"` with up to one decimal (`1.2K`, `12.3M`).
pub fn compact_format(n: f64) -> String {
    compact(n, 1)
}

/// `Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits })`.
pub(crate) fn compact(n: f64, max_fraction: usize) -> String {
    const UNITS: [(f64, &str); 4] = [(1e3, "K"), (1e6, "M"), (1e9, "B"), (1e12, "T")];
    let mut unit = None;
    for (index, (scale, _)) in UNITS.iter().enumerate() {
        if n.abs() >= *scale {
            unit = Some(index);
        }
    }
    loop {
        let (scale, suffix) = unit.map_or((1., ""), |index| UNITS[index]);
        let text = format_number(n / scale, 0, max_fraction);
        let rounded: f64 = text.replace(',', "").parse().unwrap_or(0.);
        let next = unit.map_or(0, |index| index + 1);
        if rounded.abs() >= 1000. && next < UNITS.len() {
            unit = Some(next);
            continue;
        }
        return format!("{text}{suffix}");
    }
}

/// `Intl.NumberFormat("en-US", { style: "currency", currency: "USD", … })`: `$1,234.56`, `-$1,234.56`.
pub fn usd(n: f64, min_fraction: usize, max_fraction: usize) -> String {
    currency(n, "USD", min_fraction, max_fraction)
}

/// `Intl.NumberFormat("en-US", { style: "currency", currency, … })`: the symbol en-US gives the currency (`€1,234.56`,
/// `CA$1,234.56`), or its code and a no-break space (`CHF 1,234.56`).
pub fn currency(n: f64, code: &str, min_fraction: usize, max_fraction: usize) -> String {
    let symbol = match code {
        "USD" => "$",
        "EUR" => "€",
        "GBP" => "£",
        "JPY" => "¥",
        "CNY" => "CN¥",
        "INR" => "₹",
        "KRW" => "₩",
        "CAD" => "CA$",
        "AUD" => "A$",
        "HKD" => "HK$",
        "NZD" => "NZ$",
        "MXN" => "MX$",
        "BRL" => "R$",
        "TWD" => "NT$",
        "ILS" => "₪",
        "VND" => "₫",
        "PHP" => "₱",
        _ => "",
    };
    let prefix = if symbol.is_empty() {
        format!("{code}\u{a0}")
    } else {
        symbol.to_string()
    };
    let text = format_number(n, min_fraction, max_fraction);
    match text.strip_prefix('-') {
        Some(rest) => format!("-{prefix}{rest}"),
        None => format!("{prefix}{text}"),
    }
}

/// `pctText`: a percentage with one decimal below 10 and none above (`4.2%`, `37%`).
pub fn pct_text(x: f64) -> String {
    if x.abs() >= 10. {
        format!("{}%", js_round(x))
    } else {
        format!("{}%", to_fixed(x, 1))
    }
}

/// JavaScript's `Math.round`: halves go up.
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// JavaScript's `Number.prototype.toFixed`.
pub fn to_fixed(x: f64, digits: usize) -> String {
    let (negative, int, frac) = round_decimal(x, digits);
    let sign = if negative { "-" } else { "" };
    let int = int.trim_start_matches('0');
    let int = if int.is_empty() { "0" } else { int };
    if digits == 0 {
        format!("{sign}{int}")
    } else {
        format!("{sign}{int}.{frac}")
    }
}

/// `niceStep`: a round step (1, 2, 2.5 or 5 times a power of ten) at least `raw`.
pub fn nice_step(raw: f64) -> f64 {
    if raw.is_nan() || raw <= 0. || !raw.is_finite() {
        return 1.;
    }
    let exp = raw.log10().floor();
    let base = raw / 10f64.powf(exp);
    let nice = if base <= 1. {
        1.
    } else if base <= 2. {
        2.
    } else if base <= 2.5 {
        2.5
    } else if base <= 5. {
        5.
    } else {
        10.
    };
    nice * 10f64.powf(exp)
}

/* ----------------------------------- dates --------------------------------- */

pub(crate) const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
pub(crate) const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/// The days since 1970-01-01 of a date of the proleptic Gregorian calendar (`month` 1 to 12).
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let month = month as i64;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The year, the month (1 to 12) and the day of the date `days` days after 1970-01-01.
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

/// 0 for Sunday to 6 for Saturday.
pub(crate) fn weekday(days: i64) -> usize {
    (days + 4).rem_euclid(7) as usize
}

/// Parses `YYYY-MM-DD` (and anything after it) into days since 1970-01-01.
pub(crate) fn parse_day(date: &str) -> Option<i64> {
    let bytes = date.as_bytes();
    if bytes.len() < 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year: i64 = date.get(0..4)?.parse().ok()?;
    let month: u32 = date.get(5..7)?.parse().ok()?;
    let day: u32 = date.get(8..10)?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(days_from_civil(year, month, day))
}

/* ---------------------------------- curves --------------------------------- */

/// A point of a chart, in pixels from its top left.
pub(crate) type P = (f32, f32);

/// A cubic Bézier piece of a path: its two control points and its end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Cubic {
    pub c1: P,
    pub c2: P,
    pub to: P,
}

/// `monotonePath`: a smooth monotone cubic through `points` that never overshoots them.
pub(crate) fn monotone(points: &[P]) -> Vec<Cubic> {
    let n = points.len();
    if n < 2 {
        return Vec::new();
    }
    let mut dx = vec![0.; n - 1];
    let mut m = vec![0.; n - 1];
    for i in 0..n - 1 {
        dx[i] = points[i + 1].0 - points[i].0;
        let d = if dx[i] == 0. { 1e-9 } else { dx[i] };
        m[i] = (points[i + 1].1 - points[i].1) / d;
    }
    let mut t = vec![0.; n];
    t[0] = m[0];
    t[n - 1] = m[n - 2];
    for i in 1..n - 1 {
        t[i] = if m[i - 1] * m[i] <= 0. {
            0.
        } else {
            (m[i - 1] + m[i]) / 2.
        };
    }
    for i in 0..n - 1 {
        if m[i] == 0. {
            t[i] = 0.;
            t[i + 1] = 0.;
        } else {
            let a = t[i] / m[i];
            let b = t[i + 1] / m[i];
            let s = a * a + b * b;
            if s > 9. {
                let k = 3. / s.sqrt();
                t[i] = k * a * m[i];
                t[i + 1] = k * b * m[i];
            }
        }
    }
    (0..n - 1)
        .map(|i| {
            let h = dx[i] / 3.;
            Cubic {
                c1: (points[i].0 + h, points[i].1 + t[i] * h),
                c2: (points[i + 1].0 - h, points[i + 1].1 - t[i + 1] * h),
                to: points[i + 1],
            }
        })
        .collect()
}

/// `smoothPath` of the Interactive Area Chart and the Metric HUD: a Catmull-Rom spline through `points`, as cubics.
pub(crate) fn catmull_rom(points: &[P]) -> Vec<Cubic> {
    let n = points.len();
    (0..n.saturating_sub(1))
        .map(|i| {
            let p0 = if i == 0 { points[i] } else { points[i - 1] };
            let p1 = points[i];
            let p2 = points[i + 1];
            let p3 = points.get(i + 2).copied().unwrap_or(p2);
            Cubic {
                c1: (p1.0 + (p2.0 - p0.0) / 6., p1.1 + (p2.1 - p0.1) / 6.),
                c2: (p2.0 - (p3.0 - p1.0) / 6., p2.1 - (p3.1 - p1.1) / 6.),
                to: p2,
            }
        })
        .collect()
}

/// The points of a path that starts at `start` and goes through `segments`, close enough together to draw it as
/// straight lines.
pub(crate) fn flatten(start: P, segments: &[Cubic]) -> Vec<P> {
    let mut out = vec![start];
    let mut from = start;
    for segment in segments {
        let length = dist(from, segment.c1) + dist(segment.c1, segment.c2) + dist(segment.c2, segment.to);
        let steps = (length / 2.).ceil().clamp(1., 48.) as usize;
        for step in 1..=steps {
            let t = step as f32 / steps as f32;
            let u = 1. - t;
            let (a, b, c, d) = (u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t);
            out.push((
                a * from.0 + b * segment.c1.0 + c * segment.c2.0 + d * segment.to.0,
                a * from.1 + b * segment.c1.1 + c * segment.c2.1 + d * segment.to.1,
            ));
        }
        from = segment.to;
    }
    out
}

pub(crate) fn dist(a: P, b: P) -> f32 {
    ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
}

/// The lowest `y` that a box `width` × `height` with bottom corners of `radius` shows at `x`. CSS clips a box's
/// content to its rounded corners (`overflow-hidden rounded-*`); GPUI clips to the square box, so a chart
/// drawn into those corners clips itself with this.
pub(crate) fn rounded_bottom(x: f32, width: f32, height: f32, radius: f32) -> f32 {
    let into = if x < radius {
        radius - x
    } else if x > width - radius {
        x - (width - radius)
    } else {
        return height;
    };
    let into = into.min(radius);
    height - radius + (radius * radius - into * into).max(0.).sqrt()
}

/// The area under `line` (from left to right) down to the bottom of a box `width` × `height` with bottom corners of
/// `radius`, as a polygon that stays inside the corners. It starts and ends where the line crosses the corners'
/// curves, so its box runs from the line's top to the bottom, as the box of the whole area does before
/// `overflow-hidden` clips it: GPUI stretches a path's gradient over its own box, SVG over the area's.
pub(crate) fn area_in_rounded_bottom(line: &[P], width: f32, height: f32, radius: f32) -> Vec<P> {
    let bottom = |x: f32| rounded_bottom(x, width, height, radius);
    let inside = |p: P| p.1 <= bottom(p.0);
    let (Some(start), Some(end)) = (
        line.iter().position(|&p| inside(p)),
        line.iter().rposition(|&p| inside(p)),
    ) else {
        return Vec::new();
    };
    // The ends under the curves are left out rather than lifted onto them: lifted, they make a strip of no height
    // along the curve, which antialiasing shows and which lifts the polygon's box.
    let mut area: Vec<P> = Vec::new();
    if start > 0 {
        area.push(crossing(inside, line[start], line[start - 1]));
    }
    area.extend(line[start..=end].iter().map(|&(x, y)| (x, y.min(bottom(x)))));
    if end + 1 < line.len() {
        area.push(crossing(inside, line[end], line[end + 1]));
    }
    let (first, last) = (area[0].0, area[area.len() - 1].0);
    // The bottom edge, right to left, a point every pixel so the corners stay round.
    let mut x = last;
    while x > first {
        area.push((x, bottom(x)));
        x -= 1.;
    }
    area.push((first, bottom(first)));
    area
}

/// Where the segment from `a`, which is `inside`, to `b`, which is not, crosses the edge: its last point on `a`'s side.
fn crossing(inside: impl Fn(P) -> bool, a: P, b: P) -> P {
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..16 {
        let mid = (lo + hi) / 2.;
        let p = (motion::lerp(a.0, b.0, mid), motion::lerp(a.1, b.1, mid));
        if inside(p) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (motion::lerp(a.0, b.0, lo), motion::lerp(a.1, b.1, lo))
}

/// The parts of `line` inside a box `width` × `height` with bottom corners of `radius`.
pub(crate) fn line_in_rounded_bottom(line: &[P], width: f32, height: f32, radius: f32) -> Vec<Vec<P>> {
    let inside = |p: P| p.1 <= rounded_bottom(p.0, width, height, radius);
    let cross = |a: P, b: P| crossing(inside, a, b);
    let mut parts: Vec<Vec<P>> = Vec::new();
    let mut part: Vec<P> = Vec::new();
    if line.first().is_some_and(|&p| inside(p)) {
        part.push(line[0]);
    }
    for pair in line.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        match (inside(a), inside(b)) {
            (true, true) => part.push(b),
            (false, true) => part.extend([cross(b, a), b]),
            (true, false) => {
                part.push(cross(a, b));
                parts.push(std::mem::take(&mut part));
            }
            (false, false) => {}
        }
    }
    parts.push(part);
    parts.retain(|part| part.len() > 1);
    parts
}

/// A circle of radius `r` at `center` as a polygon, cut to a box `width` × `height` with bottom corners of
/// `radius`: each point outside is moved up (or in, past the sides) to the box's edge, which keeps a convex shape
/// to the part inside. `None` when the whole circle is inside.
pub(crate) fn circle_in_rounded_bottom(center: P, r: f32, width: f32, height: f32, radius: f32) -> Option<Vec<P>> {
    const STEPS: usize = 64;
    let points: Vec<P> = (0..STEPS)
        .map(|i| {
            let a = i as f32 / STEPS as f32 * std::f32::consts::TAU;
            (center.0 + r * a.cos(), center.1 + r * a.sin())
        })
        .collect();
    let inside = |&(x, y): &P| (0. ..=width).contains(&x) && y <= rounded_bottom(x, width, height, radius);
    if points.iter().all(inside) {
        return None;
    }
    Some(
        points
            .into_iter()
            .map(|(x, y)| {
                let x = x.clamp(0., width);
                (x, y.min(rounded_bottom(x, width, height, radius)))
            })
            .collect(),
    )
}

/* ---------------------------------- painting ------------------------------- */

fn at(origin: Point<Pixels>, p: P) -> Point<Pixels> {
    point(origin.x + px(p.0), origin.y + px(p.1))
}

/// Strokes a line through `points` (relative to `origin`), with round ends.
pub(crate) fn stroke_line(window: &mut Window, origin: Point<Pixels>, points: &[P], width: f32, color: Hsla) {
    if points.len() < 2 {
        return;
    }
    let mut builder = PathBuilder::stroke(px(width));
    builder.move_to(at(origin, points[0]));
    for p in &points[1..] {
        builder.line_to(at(origin, *p));
    }
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
    // A half disc past each end makes the ends round.
    let n = points.len();
    round_cap(window, origin, points[0], points[1], width / 2., color);
    round_cap(window, origin, points[n - 1], points[n - 2], width / 2., color);
}

/// The half disc that rounds the end `end` of a line coming from `from`.
fn round_cap(window: &mut Window, origin: Point<Pixels>, end: P, from: P, r: f32, color: Hsla) {
    let length = dist(from, end);
    if r <= 0. || length == 0. {
        return;
    }
    let (dx, dy) = ((end.0 - from.0) / length, (end.1 - from.1) / length);
    let mut builder = PathBuilder::fill();
    builder.move_to(at(origin, (end.0 - dy * r, end.1 + dx * r)));
    builder.arc_to(
        point(px(r), px(r)),
        px(0.),
        false,
        false,
        at(origin, (end.0 + dy * r, end.1 - dx * r)),
    );
    builder.close();
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

/// The point at angle `a` (clockwise from the top, in radians, as EasyUI's charts measure it) on the circle of
/// radius `r` around `c`.
pub(crate) fn polar(c: P, r: f32, a: f32) -> P {
    (c.0 + r * a.sin(), c.1 - r * a.cos())
}

/// An SVG arc of the circle of radius `r` around `c` from angle `a0` to `a1` (`a0 < a1`, less than a full turn),
/// stroked `width` wide with round ends.
#[allow(clippy::too_many_arguments)]
pub(crate) fn round_arc(
    window: &mut Window,
    origin: Point<Pixels>,
    c: P,
    r: f32,
    a0: f32,
    a1: f32,
    width: f32,
    color: Hsla,
) {
    let h = width / 2.;
    if h <= 0.01 || a1 <= a0 {
        return;
    }
    let (outer, inner) = (r + h, (r - h).max(0.));
    let large = a1 - a0 > std::f32::consts::PI;
    let radii = |r: f32| point(px(r), px(r));
    let mut builder = PathBuilder::fill().with_style(PathStyle::Fill(FillOptions {
        fill_rule: FillRule::NonZero,
    }));
    builder.move_to(at(origin, polar(c, outer, a0)));
    builder.arc_to(radii(outer), px(0.), large, true, at(origin, polar(c, outer, a1)));
    builder.arc_to(radii(h), px(0.), false, true, at(origin, polar(c, inner, a1)));
    builder.arc_to(radii(inner), px(0.), large, false, at(origin, polar(c, inner, a0)));
    builder.arc_to(radii(h), px(0.), false, true, at(origin, polar(c, outer, a0)));
    builder.close();
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

/// Strokes a dashed straight line from `a` to `b`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dashed_line(
    window: &mut Window,
    origin: Point<Pixels>,
    a: P,
    b: P,
    width: f32,
    dash: &[f32],
    color: Hsla,
) {
    let dashes: Vec<Pixels> = dash.iter().map(|d| px(*d)).collect();
    let mut builder = PathBuilder::stroke(px(width)).dash_array(&dashes);
    builder.move_to(at(origin, a));
    builder.line_to(at(origin, b));
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

/// Fills the polygon through `points`.
pub(crate) fn fill_polygon(
    window: &mut Window,
    origin: Point<Pixels>,
    points: &[P],
    background: impl Into<gpui::Background>,
) {
    if points.len() < 3 {
        return;
    }
    let mut builder = PathBuilder::fill();
    builder.move_to(at(origin, points[0]));
    for p in &points[1..] {
        builder.line_to(at(origin, *p));
    }
    builder.close();
    if let Ok(path) = builder.build() {
        window.paint_path(path, background);
    }
}

/// [`circle`], cut to a box `width` × `height` with bottom corners of `radius` (`overflow-hidden rounded-*`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn circle_in_rounded_box(
    window: &mut Window,
    origin: Point<Pixels>,
    center: P,
    r: f32,
    fill: Hsla,
    stroke: Option<(f32, Hsla)>,
    (width, height, radius): (f32, f32, f32),
) {
    let outer = r + stroke.map_or(0., |(w, _)| w / 2.);
    let Some(edge) = circle_in_rounded_bottom(center, outer, width, height, radius) else {
        circle(window, origin, center, r, fill, stroke);
        return;
    };
    match stroke {
        Some((w, color)) => {
            fill_polygon(window, origin, &edge, color);
            if let Some(inner) = circle_in_rounded_bottom(center, r - w / 2., width, height, radius) {
                fill_polygon(window, origin, &inner, fill);
            } else {
                circle(window, origin, center, r - w / 2., fill, None);
            }
        }
        None => fill_polygon(window, origin, &edge, fill),
    }
}

/// A disc of radius `r` at `center`, with an optional stroke of `(width, color)` centered on its edge (as SVG
/// strokes a `<circle>`).
pub(crate) fn circle(
    window: &mut Window,
    origin: Point<Pixels>,
    center: P,
    r: f32,
    fill: Hsla,
    stroke: Option<(f32, Hsla)>,
) {
    let (outer, border, border_color) = match stroke {
        Some((width, color)) => (r + width / 2., width, color),
        None => (r, 0., gpui::transparent_black()),
    };
    if outer <= 0. {
        return;
    }
    let bounds = Bounds::new(
        at(origin, (center.0 - outer, center.1 - outer)),
        size(px(outer * 2.), px(outer * 2.)),
    );
    window.paint_quad(quad(
        bounds,
        px(outer),
        fill,
        px(border),
        border_color,
        BorderStyle::Solid,
    ));
}

/// A rectangle with rounded corners.
#[allow(clippy::too_many_arguments)]
pub(crate) fn rect(
    window: &mut Window,
    origin: Point<Pixels>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    background: impl Into<gpui::Background>,
) {
    if w <= 0. || h <= 0. {
        return;
    }
    let bounds = Bounds::new(at(origin, (x, y)), size(px(w), px(h)));
    window.paint_quad(quad(
        bounds,
        Corners::all(px(radius.min(w / 2.).min(h / 2.).max(0.))),
        background,
        px(0.),
        gpui::transparent_black(),
        BorderStyle::Solid,
    ));
}

/// The outline of a rectangle, `width` wide, drawn inside it.
pub(crate) fn rect_outline(
    window: &mut Window,
    origin: Point<Pixels>,
    (x, y, w, h): (f32, f32, f32, f32),
    radius: f32,
    width: f32,
    color: Hsla,
) {
    if w <= 0. || h <= 0. {
        return;
    }
    let bounds = Bounds::new(at(origin, (x, y)), size(px(w), px(h)));
    window.paint_quad(quad(
        bounds,
        Corners::all(px(radius.min(w / 2.).min(h / 2.))),
        gpui::transparent_black(),
        px(width),
        color,
        BorderStyle::Solid,
    ));
}

/// Where SVG's `text-anchor` puts a text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Anchor {
    Start,
    Middle,
    End,
}

/// The line SVG's `dominant-baseline` puts at a text's `y`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Baseline {
    /// The bottom of the letters (SVG's default).
    Alphabetic,
    /// Half the height of an `x` above the baseline (`middle`).
    Middle,
    /// The middle of the em box (`central`).
    Central,
}

/// The look of a text painted on a canvas.
#[derive(Clone)]
pub(crate) struct TextStyle {
    pub size: f32,
    pub color: Hsla,
    pub weight: FontWeight,
    pub family: SharedString,
    pub tabular: bool,
}

impl TextStyle {
    pub fn new(cx: &App, size: f32, color: Hsla) -> Self {
        Self {
            size,
            color,
            weight: FontWeight::NORMAL,
            family: cx.theme().font_sans.clone(),
            tabular: false,
        }
    }

    pub fn weight(mut self, weight: FontWeight) -> Self {
        self.weight = weight;
        self
    }

    pub fn tabular(mut self) -> Self {
        self.tabular = true;
        self
    }

    pub fn color(mut self, color: Hsla) -> Self {
        self.color = color;
        self
    }

    fn font(&self) -> Font {
        Font {
            family: self.family.clone(),
            features: if self.tabular {
                tailwind::tabular_nums()
            } else {
                FontFeatures::default()
            },
            fallbacks: None,
            weight: self.weight,
            style: FontStyle::Normal,
        }
    }
}

/// The width `text` takes in `style`.
pub(crate) fn text_width(window: &mut Window, text: &str, style: &TextStyle) -> f32 {
    let line = shape(window, text, style);
    f32::from(line.width)
}

fn shape(window: &mut Window, text: &str, style: &TextStyle) -> gpui::ShapedLine {
    let text: SharedString = text.to_string().into();
    let run = TextRun {
        len: text.len(),
        font: style.font(),
        color: style.color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window.text_system().shape_line(text, px(style.size), &[run], None)
}

/// Paints `text` at `(x, y)` of `origin`, placed as SVG places a `<text>` with `anchor` and `baseline`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn text(
    window: &mut Window,
    cx: &mut App,
    origin: Point<Pixels>,
    (x, y): P,
    text: &str,
    anchor: Anchor,
    baseline: Baseline,
    style: &TextStyle,
) {
    if text.is_empty() {
        return;
    }
    let line = shape(window, text, style);
    let width = f32::from(line.width);
    let ascent = f32::from(line.ascent);
    let descent = f32::from(line.descent);
    let left = match anchor {
        Anchor::Start => x,
        Anchor::Middle => x - width / 2.,
        Anchor::End => x - width,
    };
    let base = match baseline {
        Baseline::Alphabetic => y,
        Baseline::Middle => {
            let font_id = window.text_system().resolve_font(&style.font());
            y + f32::from(window.text_system().x_height(font_id, px(style.size))) / 2.
        }
        Baseline::Central => y + (ascent - descent) / 2.,
    };
    let _ = line.paint(
        at(origin, (left, base - ascent)),
        px(ascent + descent),
        gpui::TextAlign::Left,
        None,
        window,
        cx,
    );
}

/// Paints `text` as SVG's `<text>` at `(x, y)` with `anchor` and `baseline` does under
/// `transform="rotate(angle pivot)"`: turned `angle` degrees clockwise about `pivot`. GPUI turns no glyphs, so the text
/// is a picture resvg draws ([`card_canvas::paint_turned`]), in a system font when the style's is one the app brought.
#[allow(clippy::too_many_arguments)]
pub(crate) fn turned_text(
    window: &mut Window,
    cx: &mut App,
    origin: Point<Pixels>,
    (x, y): P,
    anchor: Anchor,
    baseline: Baseline,
    angle: f32,
    pivot: P,
    text: &str,
    style: &TextStyle,
) {
    if text.is_empty() {
        return;
    }
    let line = shape(window, text, style);
    let width = f32::from(line.width);
    let central = (f32::from(line.ascent) - f32::from(line.descent)) / 2.;
    let left = match anchor {
        Anchor::Start => x,
        Anchor::Middle => x - width / 2.,
        Anchor::End => x - width,
    };
    // How far the middle of the em box, where the picture is centred, is above `y`.
    let lift = match baseline {
        Baseline::Alphabetic => central,
        Baseline::Middle => {
            let font_id = window.text_system().resolve_font(&style.font());
            central - f32::from(window.text_system().x_height(font_id, px(style.size))) / 2.
        }
        Baseline::Central => 0.,
    };
    let (sin, cos) = angle.to_radians().sin_cos();
    let (dx, dy) = (left + width / 2. - pivot.0, y - lift - pivot.1);
    let centre = (
        f32::from(origin.x) + pivot.0 + dx * cos - dy * sin,
        f32::from(origin.y) + pivot.1 + dx * sin + dy * cos,
    );
    let text = card_canvas::Text {
        text: text.to_string().into(),
        family: style.family.clone(),
        weight: style.weight,
        size: style.size,
        color: style.color,
        align: card_canvas::Align::Center,
    };
    card_canvas::paint_turned(window, cx, &text, card_canvas::Lettering::PLAIN, centre, angle);
}

/// Calls `handler` on every mouse move over `hitbox` with the pointer's place in `bounds` (`onPointerMove`), and
/// with `None` on the move that takes it out (`onPointerLeave`).
pub(crate) fn on_pointer_move(
    window: &mut Window,
    hitbox: &Hitbox,
    bounds: Bounds<Pixels>,
    handler: impl Fn(Option<P>, &MouseMoveEvent, &mut Window, &mut App) + 'static,
) {
    let hitbox = hitbox.clone();
    // Whether the pointer was over the chart when it was drawn: a move outside after that is the one that leaves.
    let was_over = hitbox.is_hovered(window);
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble {
            return;
        }
        if hitbox.is_hovered(window) {
            let local = (
                f32::from(event.position.x - bounds.origin.x),
                f32::from(event.position.y - bounds.origin.y),
            );
            handler(Some(local), event, window, cx);
        } else if was_over {
            handler(None, event, window, cx);
        }
    });
}

/// Calls `handler` with the pointer's place in `bounds` when a mouse button is pressed over `hitbox`, or with
/// `None` when it is pressed anywhere else (`useDismissOutside`).
pub(crate) fn on_pointer_down(
    window: &mut Window,
    hitbox: &Hitbox,
    bounds: Bounds<Pixels>,
    handler: impl Fn(Option<P>, &MouseDownEvent, &mut Window, &mut App) + 'static,
) {
    let hitbox = hitbox.clone();
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble {
            return;
        }
        let local = hitbox.is_hovered(window).then(|| {
            (
                f32::from(event.position.x - bounds.origin.x),
                f32::from(event.position.y - bounds.origin.y),
            )
        });
        handler(local, event, window, cx);
    });
}

/* ---------------------------------- styling -------------------------------- */

/// `ring-1 ring-black/[0.07] dark:ring-white/[0.07]` around a box with corners of `radius`: a line, which leaves the
/// box uncovered (a GPUI box shadow would also paint under it). Put it last in the box, which must be positioned.
pub(crate) fn ring(theme: &Theme, radius: Pixels) -> Div {
    focus::outline(radius, 1., 0., ring_color(theme))
}

pub(crate) fn ring_color(theme: &Theme) -> Hsla {
    if theme.is_dark() { white(0.07) } else { black(0.07) }
}

/// `text-neutral-900 dark:text-neutral-100`: the strong text of a chart.
pub(crate) fn strong(theme: &Theme) -> Hsla {
    pick(theme, NEUTRAL_900, NEUTRAL_100)
}

/// `text-neutral-500`: `muted` of `chart-primitives`.
pub(crate) fn muted() -> Hsla {
    hex(NEUTRAL_500)
}

/// `text-neutral-700 dark:text-neutral-300`: the body text of a chart card.
pub(crate) fn body(theme: &Theme) -> Hsla {
    pick(theme, NEUTRAL_700, crate::tailwind::NEUTRAL_300)
}

/// `hover:bg-black/[0.04] dark:hover:bg-white/[0.05]`.
pub(crate) fn hover_ground(theme: &Theme) -> Hsla {
    if theme.is_dark() { white(0.05) } else { black(0.04) }
}

/// `No data`: what a chart shows with nothing to draw.
pub(crate) fn no_data() -> AnyElement {
    no_data_saying("No data".into())
}

/// [`no_data`] saying `text`.
pub(crate) fn no_data_saying(text: SharedString) -> AnyElement {
    div()
        .py_10()
        .text_center()
        .text_size(px(13.))
        .text_color(muted())
        .child(text)
        .into_any_element()
}

/* ---------------------------------- focus ---------------------------------- */

/// Turns `:focus-visible` on for `handle` when a key is pressed in it: Chrome does so even if a click had given it the
/// focus (on easyui.site, a click on the bar chart shows no outline and a press of → after it does). Call it from a
/// chart's key handler. Tab moves the focus itself ([`focus::tab`]), and shortcuts (Ctrl, Alt, Cmd) do not count.
pub(crate) fn key_pressed(event: &KeyDownEvent, handle: &FocusHandle, window: &mut Window, cx: &mut App) {
    let keystroke = &event.keystroke;
    let modifiers = &keystroke.modifiers;
    if keystroke.key == "tab" || modifiers.control || modifiers.alt || modifiers.platform {
        return;
    }
    if handle.is_focused(window) && !focus::is_focus_visible(handle, window, cx) {
        focus::focus_from_key(handle, window, cx);
    }
}

/// Whether `handle` lost the focus since the last time this was asked (React's `onBlur`); `had` keeps the answer of
/// the last time.
pub(crate) fn blurred(had: &mut bool, handle: &FocusHandle, window: &Window) -> bool {
    let has = handle.is_focused(window);
    let lost = *had && !has;
    *had = has;
    lost
}

/// An element's own `focus-visible:ring-*`: a band of a width and a color, outside the box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ring {
    Outside(f32, Hsla),
}

/// `focus` of `chart-primitives` (and Earnings): `focus-visible:ring-2 focus-visible:ring-neutral-400/70
/// dark:focus-visible:ring-white/40`.
pub(crate) fn button_ring(theme: &Theme) -> Ring {
    let color = if theme.is_dark() {
        white(0.4)
    } else {
        hex(NEUTRAL_400).opacity(0.7)
    };
    Ring::Outside(2., color)
}

/// The charts' plots: `focus-visible:ring-2 focus-visible:ring-neutral-400/60 dark:focus-visible:ring-white/30`.
pub(crate) fn plot_ring(theme: &Theme) -> Ring {
    let color = if theme.is_dark() {
        white(0.3)
    } else {
        hex(NEUTRAL_400).opacity(0.6)
    };
    Ring::Outside(2., color)
}

/// What an element with corners of `radius` shows while it matches `:focus-visible`: its `ring` and the page's outline
/// (`index.css`: 2px of `indicator_active`, 2px out; a component's `outline-none` does not take it away). Put them
/// last in the element, which must be `relative`; `scale` multiplies every length, for a stage scaled to its width.
pub(crate) fn focus_outlines(
    visible: bool,
    radius: Pixels,
    ring: Option<Ring>,
    scale: f32,
    theme: &Theme,
) -> Vec<gpui::Div> {
    if !visible {
        return Vec::new();
    }
    let mut outlines = Vec::new();
    match ring {
        Some(Ring::Outside(width, color)) => outlines.push(focus::outline(radius, width * scale, 0., color)),
        None => {}
    }
    outlines.push(focus::outline(radius, 2. * scale, 2. * scale, theme.indicator_active));
    outlines
}

/* ----------------------------------- parts --------------------------------- */

/// `Dot`: the round swatch of a series' color, 8px.
#[derive(IntoElement)]
pub struct Dot {
    color: Hsla,
}

impl Dot {
    /// A swatch of `color`.
    pub fn new(color: impl Into<Hsla>) -> Self {
        Self { color: color.into() }
    }
}

impl RenderOnce for Dot {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div().flex_none().size_2().rounded_full().bg(self.color)
    }
}

/// `Tooltip`: the floating box over a chart. Put it in the chart's `relative` box, after the chart; it stays inside
/// `bounds_width` and the window, prefers to sit above `anchor`, and glides between anchors on a spring.
#[derive(IntoElement)]
pub(crate) struct Tooltip {
    id: ElementId,
    anchor: Option<P>,
    bounds_width: f32,
    children: Vec<AnyElement>,
    ring: Option<Hsla>,
    in_window: bool,
}

struct TooltipState {
    size: Option<(f32, f32)>,
    // Where the box was put on the last frame, to find its parent's place in the window from its own.
    offset: (f32, f32),
    host: Option<Point<Pixels>>,
    shown: bool,
    // Shown on the last frame with a size measured before its content came: put it again, without the spring, once
    // its size is known (EasyUI measures the box before it paints it, so it shows up in its place).
    fresh: bool,
    measured: bool,
}

impl Tooltip {
    pub fn new(id: impl Into<ElementId>, anchor: Option<P>, bounds_width: f32) -> Self {
        Self {
            id: id.into(),
            anchor,
            bounds_width,
            children: Vec::new(),
            ring: None,
            in_window: true,
        }
    }

    /// Whether the box is kept in the window (`true` by default), or only over its `bounds_width`.
    pub fn in_window(mut self, in_window: bool) -> Self {
        self.in_window = in_window;
        self
    }

    /// A 1px ring around the box, outside it. Transparent is none.
    pub fn ring(mut self, color: Hsla) -> Self {
        self.ring = (color.a > 0.).then_some(color);
        self
    }
}

impl ParentElement for Tooltip {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// The top left of a tooltip `size` large over the point `pos` of a box `width` wide, under the point where there is no
/// room over it. With `window`, the box's place in the window and the window's size, it is kept in the window.
fn tooltip_place(
    pos: (f32, f32),
    (w, h): (f32, f32),
    width: f32,
    window: Option<((f32, f32), (f32, f32))>,
) -> (f32, f32) {
    let mut tx = (pos.0 - w / 2.).clamp(0., (width - w).max(0.));
    let mut ty = pos.1 - h - 12.;
    if let Some(((left, top), (vw, vh))) = window {
        let pad = 8.;
        tx = tx.clamp(pad - left, (pad - left).max(vw - pad - w - left));
        let anchor_y = top + pos.1;
        let above = anchor_y - pad;
        let below = vh - pad - anchor_y;
        if above < h + 12. && below > above {
            ty = pos.1 + 18.;
        }
        ty = ty.clamp(pad - top, (pad - top).max(vh - pad - h - top));
    } else if ty < 0. {
        ty = pos.1 + 18.;
    }
    (tx, ty)
}

const TOOLTIP_SPRING: Spring = Spring::new(520., 42., 0.6);

impl RenderOnce for Tooltip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let state = window.use_keyed_state(key(&self.id, "state"), cx, |_, _| TooltipState {
            size: None,
            offset: (0., 0.),
            host: None,
            shown: false,
            fresh: false,
            measured: false,
        });
        let shown = self.anchor.is_some();
        let jump = state.update(cx, |state, _| {
            if shown && !state.shown {
                state.fresh = true;
                state.measured = false;
            }
            state.shown = shown;
            let jump = state.fresh && state.measured;
            if jump || !shown {
                state.fresh = false;
            }
            jump
        });
        let (w, h) = state.read(cx).size.unwrap_or((130., 60.));
        let host = state.read(cx).host;
        let window_box = host.filter(|_| self.in_window).map(|host| {
            let viewport = window.viewport_size();
            (
                (f32::from(host.x), f32::from(host.y)),
                (f32::from(viewport.width), f32::from(viewport.height)),
            )
        });
        let target = self
            .anchor
            .map(|pos| tooltip_place(pos, (w, h), self.bounds_width, window_box));
        if jump {
            follow(window, cx, key(&self.id, "x"), None, TOOLTIP_SPRING);
            follow(window, cx, key(&self.id, "y"), None, TOOLTIP_SPRING);
        }
        let x = follow(window, cx, key(&self.id, "x"), target.map(|t| t.0), TOOLTIP_SPRING);
        let y = follow(window, cx, key(&self.id, "y"), target.map(|t| t.1), TOOLTIP_SPRING);
        let opacity = motion::animate(
            window,
            cx,
            key(&self.id, "opacity"),
            if self.anchor.is_some() { 1. } else { 0. },
            Tween::new(0.14, EASE_OUT),
        );
        state.update(cx, |state, _| state.offset = (x, y));

        let ground = if theme.is_dark() {
            hex(NEUTRAL_900).alpha(0.95)
        } else {
            white(0.95)
        };
        let probe_state = state.clone();
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .debug_selector(|| "chart-tooltip".into())
            .min_w(px(112.))
            .rounded(theme.rounded_xl())
            .bg(ground)
            .px_3()
            .py_2()
            .text_size(px(12.))
            .line_height(relative(1.5))
            // CSS moves the box with a transform, so that its width does not depend on where it is; `left` here
            // would leave a box by the right edge less room, wrapping its lines, and its size is what it is placed
            // by from then on.
            .whitespace_nowrap()
            .map(|tip| match self.ring {
                Some(color) => {
                    let mut shadows = ShadowSize::Lg.shadows();
                    shadows.push(shadow(0., 0., 0., 1., color));
                    tip.shadow(shadows)
                }
                None => tip.tw_shadow_lg(),
            })
            .opacity(opacity)
            .child(layout::write_bounds(&probe_state, |state, bounds| {
                let size = (
                    f32::from(bounds.size.width).round(),
                    f32::from(bounds.size.height).round(),
                );
                let host = point(
                    bounds.origin.x - px(state.offset.0),
                    bounds.origin.y - px(state.offset.1),
                );
                let changed = state.size != Some(size) || state.host.is_none_or(|old| (old - host).magnitude() > 0.5);
                state.size = Some(size);
                state.host = Some(host);
                if state.fresh {
                    state.measured = true;
                }
                changed || state.fresh
            }))
            .children(self.children)
            .child(ring(&theme, theme.rounded_xl()))
    }
}

/// `ChartCard`: the card EasyUI's chart demos sit in, with a title, an optional description and actions on the right.
#[derive(IntoElement)]
pub struct ChartCard {
    title: SharedString,
    description: Option<SharedString>,
    actions: Option<AnyElement>,
    children: Vec<AnyElement>,
}

impl ChartCard {
    /// A card titled `title`.
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            description: None,
            actions: None,
            children: Vec::new(),
        }
    }

    /// The line under the title.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// What goes on the right of the title (a [`SegmentedControl`]).
    pub fn actions(mut self, actions: impl IntoElement) -> Self {
        self.actions = Some(actions.into_any_element());
        self
    }
}

impl ParentElement for ChartCard {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// The shadow of EasyUI's chart cards. The card's `ring-1` is a box shadow too, and the inline `boxShadow` replaces
/// it, so the cards show no ring on easyui.site.
pub(crate) fn card_shadow(y: f32, blur: f32, spread: f32, alpha: f32) -> Vec<BoxShadow> {
    vec![
        shadow(0., 1., 2., 0., black(0.04)),
        shadow(0., y, blur, spread, black(alpha)),
    ]
}

impl RenderOnce for ChartCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .min_w_0()
            .rounded(px(20.))
            .bg(card_ground(theme))
            .p_5()
            .text_color(body(theme))
            .line_height(relative(1.5))
            .shadow(card_shadow(24., 48., -32., 0.18))
            .child(
                div()
                    .mb_4()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(strong(theme))
                                    .child(self.title),
                            )
                            .children(self.description.map(|description| {
                                div()
                                    .mt_0p5()
                                    .text_size(px(12.5))
                                    .text_color(muted())
                                    .child(description)
                            })),
                    )
                    .children(self.actions),
            )
            .children(self.children)
    }
}

type ChangeHandler<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;

/// The look of a row of options with a sliding pill under the chosen one: EasyUI's charts each draw their own.
#[derive(Clone)]
pub(crate) struct PillStyle {
    pub track: Hsla,
    pub padding: Pixels,
    pub gap: Pixels,
    pub radius: Pixels,
    /// The pill's and the buttons' corners, when they differ from the track's.
    pub pill_radius: Option<Pixels>,
    pub height: Pixels,
    pub padding_x: Pixels,
    pub text_size: Pixels,
    pub mono: bool,
    pub on_text: Hsla,
    pub off_text: Hsla,
    pub off_hover_text: Option<Hsla>,
    pub pill: Hsla,
    pub pill_border: Option<Hsla>,
    pub pill_shadow: Vec<BoxShadow>,
    pub track_border: Option<Hsla>,
    pub spring: Spring,
    pub color_transition: Tween,
    /// The buttons' `focus-visible:ring-*`, drawn with the page's outline while a key gave them the focus.
    pub ring: Option<Ring>,
    /// A `radiogroup` that only its chosen button puts in the tab order (`tabIndex={on ? 0 : -1}`), whose arrow keys
    /// choose the next or the previous option and move the focus to it, round at the ends.
    pub roving: bool,
}

impl PillStyle {
    /// `SegmentedControl` of `chart-primitives`.
    pub fn segmented(theme: &Theme) -> Self {
        let dark = theme.is_dark();
        Self {
            track: if dark { white(0.05) } else { black(0.04) },
            padding: px(2.),
            gap: px(0.),
            radius: px(9999.),
            pill_radius: None,
            height: px(28.),
            padding_x: px(12.),
            text_size: px(12.),
            mono: false,
            on_text: hex(if dark { WHITE } else { NEUTRAL_900 }),
            off_text: muted(),
            off_hover_text: None,
            pill: hex(if dark { NEUTRAL_800 } else { WHITE }),
            pill_border: None,
            pill_shadow: ShadowSize::Sm.shadows(),
            track_border: None,
            spring: Spring::from_duration(0.3, 0.15),
            color_transition: Tween::tailwind(0.15),
            ring: Some(button_ring(theme)),
            roving: false,
        }
    }
}

#[derive(IntoElement)]
pub(crate) struct PillSwitch<T: Clone + PartialEq + 'static> {
    id: ElementId,
    value: T,
    options: Vec<(T, SharedString)>,
    style: PillStyle,
    on_change: Option<ChangeHandler<T>>,
}

#[derive(Default)]
struct PillState {
    container: Option<Bounds<Pixels>>,
    buttons: Vec<Option<Bounds<Pixels>>>,
}

impl<T: Clone + PartialEq + 'static> PillSwitch<T> {
    pub fn new(id: impl Into<ElementId>, value: T, options: Vec<(T, SharedString)>, style: PillStyle) -> Self {
        Self {
            id: id.into(),
            value,
            options,
            style,
            on_change: None,
        }
    }

    pub fn on_change(mut self, handler: impl Fn(&T, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl<T: Clone + PartialEq + 'static> RenderOnce for PillSwitch<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = self.style;
        let state = window.use_keyed_state(key(&self.id, "pill"), cx, |_, _| PillState::default());
        let selected = self.options.iter().position(|(value, _)| *value == self.value);
        let (container, buttons) = {
            let state = state.read(cx);
            (state.container, state.buttons.clone())
        };
        let measured = selected.and_then(|index| Some((container?, (*buttons.get(index)?)?)));
        let pill_radius = style.pill_radius.unwrap_or(style.radius);
        let pill = |el: gpui::Div| {
            let mut el = el.rounded(pill_radius).bg(style.pill).shadow(style.pill_shadow.clone());
            if let Some(border) = style.pill_border {
                el = el.border_1().border_color(border);
            }
            el
        };

        let mut root = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(style.gap)
            .p(style.padding)
            .rounded(style.radius)
            .bg(style.track);
        if let Some(border) = style.track_border {
            root = root.border_1().border_color(border);
        }
        root = root.child(measure_container(state.clone()));
        if let Some((container, button)) = measured {
            let target = Bounds {
                origin: button.origin - container.origin,
                size: button.size,
            };
            let bounds = layout::animate_bounds(window, cx, &key(&self.id, "pill"), target, style.spring);
            root = root.child(
                pill(div())
                    .absolute()
                    .left(bounds.left())
                    .top(bounds.top())
                    .w(bounds.size.width)
                    .h(bounds.size.height),
            );
        }
        let count = self.options.len();
        let on_change = self.on_change;
        // `<button>`s: a tab stop each (or only the chosen one), clicked by Enter and Space.
        let focuses: Rc<Vec<FocusHandle>> = Rc::new(
            (0..count)
                .map(|index| keyed_focus(window, cx, key_at(&self.id, "focus", index), false))
                .collect(),
        );
        let values: Rc<Vec<T>> = Rc::new(self.options.iter().map(|(value, _)| value.clone()).collect());
        let theme = cx.theme().clone();
        root.children(self.options.into_iter().enumerate().map(|(index, (value, label))| {
            let on = selected == Some(index);
            let t = motion::animate(
                window,
                cx,
                key_at(&self.id, "on", index),
                if on { 1. } else { 0. },
                style.color_transition,
            );
            let color = motion::mix_css(style.off_text, style.on_text, t);
            let focus = focuses[index].clone();
            let focus_visible = focus::is_focus_visible(&focus, window, cx);
            let tab_stop = !style.roving || on;
            let key_change = on_change.clone();
            let (key_focuses, key_values, roving) = (focuses.clone(), values.clone(), style.roving);
            let on_change = on_change.clone();
            let state = state.clone();
            let mut button = div()
                .id(key_at(&self.id, "option", index))
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .h(style.height)
                .px(style.padding_x)
                .rounded(pill_radius)
                .text_size(style.text_size)
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .cursor_pointer()
                .whitespace_nowrap();
            if style.mono {
                button = button.font_family(cx.theme().font_mono.clone());
            }
            if let (false, Some(hover)) = (on, style.off_hover_text) {
                button = button.hover(move |s| s.text_color(hover));
            }
            if on && measured.is_none() {
                button = button.child(pill(div()).absolute().top_0().left_0().size_full());
            }
            button
                .child(layout::write_bounds(&state, move |state, bounds| {
                    if state.buttons.len() != count {
                        state.buttons = vec![None; count];
                    }
                    layout::set(&mut state.buttons[index], Some(bounds))
                }))
                .child(div().relative().child(label))
                .children(focus_outlines(focus_visible, pill_radius, style.ring, 1., &theme))
                .track_focus(&focus.tab_stop(tab_stop))
                .on_click(move |_, window, cx| {
                    if let Some(on_change) = &on_change {
                        on_change(&value, window, cx);
                    }
                })
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    if focus::modified_move(&event.keystroke) {
                        return;
                    }
                    let step = match event.keystroke.key.as_str() {
                        "right" | "down" if roving => 1,
                        "left" | "up" if roving => -1,
                        _ => return,
                    };
                    cx.stop_propagation();
                    let n = key_values.len() as i64;
                    let current = selected.map_or(-1, |i| i as i64);
                    let next = ((current + step + n) % n) as usize;
                    if let Some(on_change) = &key_change {
                        on_change(&key_values[next], window, cx);
                    }
                    focus::focus_from_key(&key_focuses[next], window, cx);
                })
        }))
    }
}

fn measure_container(state: Entity<PillState>) -> impl IntoElement + use<> {
    layout::write_bounds(&state, |state, bounds| layout::set(&mut state.container, Some(bounds)))
}

/// `SegmentedControl`: a row of options, the chosen one on a pill that slides to it.
///
/// ```no_run
/// use egpui::chart::SegmentedControl;
/// # fn view() -> impl gpui::IntoElement {
/// SegmentedControl::new("layout", "grouped")
///     .option("grouped", "Grouped")
///     .option("stacked", "Stacked")
///     .on_change(|value, _, _| println!("{value}"))
/// # }
/// ```
#[derive(IntoElement)]
pub struct SegmentedControl<T: Clone + PartialEq + 'static> {
    id: ElementId,
    value: T,
    options: Vec<(T, SharedString)>,
    on_change: Option<ChangeHandler<T>>,
}

impl<T: Clone + PartialEq + 'static> SegmentedControl<T> {
    /// A control with `value` chosen and no options yet.
    pub fn new(id: impl Into<ElementId>, value: T) -> Self {
        Self {
            id: id.into(),
            value,
            options: Vec::new(),
            on_change: None,
        }
    }

    /// Adds an option.
    pub fn option(mut self, value: T, label: impl Into<SharedString>) -> Self {
        self.options.push((value, label.into()));
        self
    }

    /// Runs `handler` with the value of the option clicked.
    pub fn on_change(mut self, handler: impl Fn(&T, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl<T: Clone + PartialEq + 'static> RenderOnce for SegmentedControl<T> {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut switch = PillSwitch::new(self.id, self.value, self.options, PillStyle::segmented(cx.theme()));
        if let Some(on_change) = self.on_change {
            switch = switch.on_change(move |value, window, cx| on_change(value, window, cx));
        }
        switch
    }
}

/* ------------------------------ streaming lines ---------------------------- */

/// `TimestampedPoint`: a value read at a time (milliseconds since the epoch).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimestampedPoint {
    /// When it was read, in milliseconds.
    pub t: f64,
    /// The value.
    pub v: f64,
}

/// `valueAt`: the stream at time `t`, on a straight line between its readings (and held at its ends).
pub fn value_at(buf: &[TimestampedPoint], t: f64) -> Option<f64> {
    let n = buf.len();
    if n == 0 {
        return None;
    }
    if t <= buf[0].t {
        return Some(buf[0].v);
    }
    if t >= buf[n - 1].t {
        return Some(buf[n - 1].v);
    }
    let (mut lo, mut hi) = (0, n - 1);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if buf[mid].t <= t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let (a, b) = (buf[lo], buf[hi]);
    let span = if b.t - a.t == 0. { 1. } else { b.t - a.t };
    Some(a.v + (t - a.t) / span * (b.v - a.v))
}

/// `visibleExtent`: the lowest and the highest value of the stream between `t_end - window` and `t_end`.
pub fn visible_extent(buf: &[TimestampedPoint], t_end: f64, window: f64) -> (f64, f64) {
    let t_start = t_end - window;
    let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
    for v in [value_at(buf, t_start), value_at(buf, t_end)].into_iter().flatten() {
        min = min.min(v);
        max = max.max(v);
    }
    for p in buf {
        if p.t > t_start && p.t <= t_end {
            min = min.min(p.v);
            max = max.max(p.v);
        }
    }
    (min, max)
}

/// What `buildFrame` returns: the points of the line on screen, its head (the newest point) and the time at the left
/// edge.
pub(crate) struct Frame {
    pub points: Vec<P>,
    pub head: Option<P>,
    pub t_start: f64,
}

/// `buildFrame`: the line of the stream from `t_end - window` to `t_end`, in a plot at `(left, top)` of `width` by
/// `height` whose bottom is `lo` and top `hi`.
pub(crate) fn build_frame(
    buf: &[TimestampedPoint],
    t_end: f64,
    window: f64,
    (lo, hi): (f64, f64),
    (left, top, width, height): (f32, f32, f32, f32),
) -> Frame {
    let t_start = t_end - window;
    let span = if hi - lo == 0. { 1. } else { hi - lo };
    let x = |t: f64| left + ((t - t_start) / window) as f32 * width;
    let y = |v: f64| top + height - ((v - lo) / span) as f32 * height;
    let mut points = Vec::new();
    if let Some(v0) = value_at(buf, t_start)
        && buf.first().is_some_and(|p| p.t <= t_start)
    {
        points.push((left, y(v0)));
    }
    for p in buf {
        if p.t > t_start && p.t < t_end {
            points.push((x(p.t), y(p.v)));
        }
    }
    let head = value_at(buf, t_end).map(|v| (left + width, y(v)));
    if let Some(head) = head {
        points.push(head);
    }
    Frame { points, head, t_start }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn a_tooltip_at_the_right_edge_keeps_its_line(cx: &mut gpui::TestAppContext) {
        use gpui::{IntoElement, ParentElement, Styled, div, px};

        let (_, mut cx) = cx.add_window_view(|_, _| crate::focus::Holder {
            draw: std::rc::Rc::new(|| {
                div()
                    .relative()
                    .w(px(300.))
                    .h(px(200.))
                    .child(super::Tooltip::new("t", Some((299., 150.)), 300.).child("2026 年 12 月 16 日 (水)"))
                    .into_any_element()
            }),
            keys: Default::default(),
        });
        let cx = &mut cx;
        // Placed by a guess of its size first, then by what it measured.
        for _ in 0..4 {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked_with_frame();
        }
        let tip = cx.debug_bounds("chart-tooltip").expect("drawn");
        // One line of 18px and 8px over and under it.
        assert_eq!(tip.size.height, px(34.), "{tip:?}");
    }

    #[test]
    fn a_tooltip_leaves_the_window_only_when_it_may() {
        // A box at the window's bottom right corner, the point at its top right.
        let place = |window| super::tooltip_place((300., 0.), (130., 60.), 300., window);
        let (x, y) = place(Some(((700., 560.), (900., 600.))));
        assert_eq!((x, y), (62., -72.));
        assert_eq!(place(None), (170., 18.));
    }

    #[test]
    fn rounded_bottom_follows_the_corners() {
        // A box 200 × 52 with corners of 25.2: square above the corners, round inside them.
        assert_eq!(rounded_bottom(100., 200., 52., 25.2), 52.);
        assert!((rounded_bottom(0., 200., 52., 25.2) - (52. - 25.2)).abs() < 0.05);
        assert!((rounded_bottom(200., 200., 52., 25.2) - (52. - 25.2)).abs() < 0.05);
        // 2.9px in from the edge the corner is 25.2 − √(25.2² − 22.3²) = 13.5 above the bottom.
        assert!((rounded_bottom(2.9, 200., 52., 25.2) - (52. - 13.46)).abs() < 0.01);
    }

    #[test]
    fn a_line_is_cut_where_it_leaves_the_corners() {
        // A level line 5px above the bottom: inside only between the corners' ends at that height.
        let line = [(0., 47.), (100., 47.), (200., 47.)];
        let parts = line_in_rounded_bottom(&line, 200., 52., 25.2);
        assert_eq!(parts.len(), 1);
        let (start, end) = (parts[0][0], *parts[0].last().unwrap());
        // 25.2 − √(25.2² − 20.2²) = 10.13 in from each edge.
        assert!((start.0 - 10.13).abs() < 0.05, "{start:?}");
        assert!((end.0 - 189.87).abs() < 0.05, "{end:?}");
        // A line above the corners is left whole.
        assert_eq!(
            line_in_rounded_bottom(&[(0., 10.), (200., 10.)], 200., 52., 25.2),
            vec![vec![(0., 10.), (200., 10.)]]
        );
    }

    #[test]
    fn an_area_starts_where_its_line_crosses_the_corners() {
        let rows = |points: &[P]| {
            points
                .iter()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(top, bottom), p| {
                    (top.min(p.1), bottom.max(p.1))
                })
        };
        // The level line above: the area runs from its row to the bottom, and only between where the line is cut, with
        // nothing lifted onto the corners' curves outside.
        let line = [(0., 47.), (100., 47.), (200., 47.)];
        let area = area_in_rounded_bottom(&line, 200., 52., 25.2);
        assert_eq!(rows(&area), (47., 52.));
        let parts = line_in_rounded_bottom(&line, 200., 52., 25.2);
        let (start, end) = (parts[0][0], *parts[0].last().unwrap());
        assert_eq!(area[0], start);
        assert!(area.iter().all(|p| (start.0..=end.0).contains(&p.0)), "{area:?}");
        // A line above the corners keeps its ends.
        let area = area_in_rounded_bottom(&[(0., 10.), (200., 10.)], 200., 52., 25.2);
        assert_eq!(area[..2], [(0., 10.), (200., 10.)]);
        assert_eq!(rows(&area), (10., 52.));
    }

    #[test]
    fn numbers_read_as_intl_writes_them() {
        assert_eq!(full_format(1234.56), "1,234.6");
        assert_eq!(full_format(1234.0), "1,234");
        assert_eq!(full_format(999.95), "1,000");
        assert_eq!(full_format(0.04), "0");
        assert_eq!(full_format(-1234.5), "-1,234.5");
        assert_eq!(format_number(5.0, 2, 2), "5.00");
        assert_eq!(compact_format(1234.), "1.2K");
        assert_eq!(compact_format(999_950.), "1M");
        assert_eq!(compact_format(2500.), "2.5K");
        assert_eq!(compact_format(500.), "500");
        assert_eq!(compact_format(42_300_000.), "42.3M");
        assert_eq!(usd(-12.5, 2, 2), "-$12.50");
        assert_eq!(currency(1240., "EUR", 2, 2), "€1,240.00");
        assert_eq!(currency(-3., "CHF", 0, 0), "-CHF\u{a0}3");
        assert_eq!(pct_text(4.25), "4.3%");
        assert_eq!(pct_text(37.5), "38%");
        assert_eq!(to_fixed(0.25, 1), "0.3");
    }

    #[test]
    fn nice_steps_are_round() {
        assert_eq!(nice_step(0.9), 1.);
        assert_eq!(nice_step(1300.), 2000.);
        assert_eq!(nice_step(2100.), 2500.);
        assert_eq!(nice_step(4100.), 5000.);
    }

    #[test]
    fn days_round_trip_through_dates() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(days_from_civil(2026, 10, 21)), (2026, 10, 21));
        assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
        // 2026-10-21 is a Wednesday.
        assert_eq!(weekday(days_from_civil(2026, 10, 21)), 3);
    }

    #[test]
    fn duration_springs_settle_in_their_duration() {
        // framer-motion solves `{ duration: 0.5, bounce: 0 }` to a critically damped spring of about 340 stiffness.
        let s = Spring::from_duration(0.5, 0.);
        assert!((s.stiffness - 340.).abs() < 15., "{s:?}");
        assert!((s.damping - 2. * s.stiffness.sqrt()).abs() < 0.01);
        let bouncy = Spring::from_duration(0.3, 0.15);
        assert!(bouncy.damping < 2. * bouncy.stiffness.sqrt());
    }

    #[test]
    fn monotone_curves_go_through_their_points() {
        let points = [(0., 10.), (10., 0.), (20., 5.), (30., 5.)];
        let curve = monotone(&points);
        assert_eq!(curve.len(), 3);
        assert_eq!(curve[2].to, (30., 5.));
        // A flat piece stays flat: no overshoot between equal values.
        assert_eq!(curve[2].c1.1, 5.);
        assert_eq!(curve[2].c2.1, 5.);
    }

    #[test]
    fn oklch_mixes_end_at_their_colors() {
        let (a, b) = (hex(0x6d7cff), hex(0x34d1bf));
        let start: Rgba = mix_oklch(a, b, 0.).into();
        let end: Rgba = mix_oklch(a, b, 1.).into();
        let (sa, eb): (Rgba, Rgba) = (a.into(), b.into());
        assert!((start.r - sa.r).abs() < 0.01 && (start.b - sa.b).abs() < 0.01);
        assert!((end.g - eb.g).abs() < 0.01);
    }

    #[test]
    fn streams_are_read_between_their_points() {
        let buf = [TimestampedPoint { t: 0., v: 0. }, TimestampedPoint { t: 10., v: 10. }];
        assert_eq!(value_at(&buf, 5.), Some(5.));
        assert_eq!(value_at(&buf, -5.), Some(0.));
        assert_eq!(visible_extent(&buf, 10., 5.), (5., 10.));
    }
}
