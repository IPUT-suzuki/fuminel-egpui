//! What Money Card takes from the browser's `Intl`: money and dates in a locale, for the locales below; and its
//! keypad's handling of the amount typed.

use web_time::{SystemTime, UNIX_EPOCH};

/// `MAX_INT_DIGITS`: the most digits the amount takes before its decimal point.
const MAX_INT_DIGITS: usize = 8;

/// The language and the region of a locale (`"en-US"` → `("en", "US")`).
fn split_locale(locale: &str) -> (String, String) {
    let mut parts = locale.split(['-', '_']);
    let language = parts.next().unwrap_or_default().to_lowercase();
    let region = parts
        .find(|part| part.len() == 2 || part.chars().all(|c| c.is_ascii_digit()))
        .unwrap_or_default()
        .to_uppercase();
    (language, region)
}

/// `useMoney`: how a locale writes numbers, and the currency's symbol in it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Money {
    pub(crate) symbol: String,
    pub(crate) decimal: &'static str,
    group: &'static str,
    /// Groups of two above the thousands (`12,34,567`).
    indian: bool,
    /// The fewest digits before the decimal point that are grouped at all (`5000` but `52.002` in Spanish).
    min_grouping: usize,
}

impl Money {
    pub(crate) fn new(locale: &str, currency: &str) -> Self {
        let (language, region) = split_locale(locale);
        let (group, decimal, indian, min_grouping) = match language.as_str() {
            "en" if region == "IN" => (",", ".", true, 1),
            "en" if region == "ZA" => ("\u{a0}", ",", false, 1),
            "hi" | "bn" | "mr" | "te" | "ta" | "gu" | "kn" | "ml" => (",", ".", true, 1),
            "de" | "it" if region == "CH" || region == "LI" => ("’", ".", false, 1),
            "de" if region == "AT" => ("\u{a0}", ",", false, 1),
            "es" if matches!(region.as_str(), "MX" | "US" | "419") => (",", ".", false, 1),
            "es" => (".", ",", false, 2),
            "pt" if region == "PT" => ("\u{a0}", ",", false, 2),
            "pl" => ("\u{a0}", ",", false, 2),
            "de" | "it" | "nl" | "pt" | "id" | "tr" | "da" | "el" | "ro" | "hr" | "sl" | "sr" | "vi" => {
                (".", ",", false, 1)
            }
            "fr" => ("\u{202f}", ",", false, 1),
            "ru" | "uk" | "be" | "kk" | "cs" | "sk" | "sv" | "nb" | "nn" | "no" | "fi" | "hu" | "bg" | "lt" | "lv"
            | "et" => ("\u{a0}", ",", false, 1),
            _ => (",", ".", false, 1),
        };
        Self {
            symbol: currency_symbol(&language, &region, currency),
            decimal,
            group,
            indian,
            min_grouping,
        }
    }

    /// `num`: `v` with two decimals.
    pub(crate) fn num(&self, value: f64) -> String {
        let (negative, int, fraction) = round_half_expand(value, 2);
        format!(
            "{}{}{}{fraction}",
            if negative { "-" } else { "" },
            self.grouped(&int),
            self.decimal
        )
    }

    /// `int`: `n` without decimals.
    pub(crate) fn int(&self, value: f64) -> String {
        let (negative, int, _) = round_half_expand(value, 0);
        format!("{}{}", if negative { "-" } else { "" }, self.grouped(&int))
    }

    /// `full`: the symbol and `v` with two decimals.
    pub(crate) fn full(&self, value: f64) -> String {
        format!("{}{}", self.symbol, self.num(value))
    }

    fn grouped(&self, digits: &str) -> String {
        if digits.len() < 4 || digits.len() < self.min_grouping + 3 {
            return digits.to_owned();
        }
        let (head, last) = digits.split_at(digits.len() - 3);
        let size = if self.indian { 2 } else { 3 };
        let mut groups: Vec<&str> = Vec::new();
        let mut rest = head;
        while rest.len() > size {
            let (front, back) = rest.split_at(rest.len() - size);
            groups.push(back);
            rest = front;
        }
        groups.push(rest);
        groups.reverse();
        groups.push(last);
        groups.join(self.group)
    }
}

/// `value` rounded to `places` decimals as `Intl.NumberFormat` rounds (`halfExpand`, on its exact value): its sign,
/// its digits before the point, and the `places` digits after it.
fn round_half_expand(value: f64, places: usize) -> (bool, String, String) {
    if !value.is_finite() {
        return (false, "0".into(), "0".repeat(places));
    }
    let exact = format!("{:.40}", value.abs());
    let (int, fraction) = exact.split_once('.').unwrap_or((&exact, ""));
    let mut digits: Vec<u8> = int
        .bytes()
        .chain(fraction.bytes().take(places))
        .map(|b| b - b'0')
        .collect();
    if fraction.as_bytes().get(places).is_some_and(|&next| next >= b'5') {
        let mut index = digits.len();
        loop {
            if index == 0 {
                digits.insert(0, 1);
                break;
            }
            index -= 1;
            if digits[index] == 9 {
                digits[index] = 0;
            } else {
                digits[index] += 1;
                break;
            }
        }
    }
    let text: String = digits.iter().map(|d| char::from(b'0' + d)).collect();
    let (int, fraction) = text.split_at(text.len() - places);
    let int = int.trim_start_matches('0');
    let int = if int.is_empty() { "0" } else { int };
    let zero = int == "0" && fraction.bytes().all(|b| b == b'0');
    (value < 0. && !zero, int.to_owned(), fraction.to_owned())
}

/// The currency's symbol as `Intl.NumberFormat`'s `style: "currency"` writes it: the region's own currency in its own
/// way, the others as American English writes them, and the code for the rest.
fn currency_symbol(language: &str, region: &str, currency: &str) -> String {
    let currency = currency.to_uppercase();
    let own = match (language, region, currency.as_str()) {
        ("ja", _, "JPY") => Some("￥"),
        ("zh", "TW", "TWD") => Some("$"),
        ("zh", _, "CNY") => Some("¥"),
        ("ko", _, "KRW") => Some("₩"),
        (_, "CA", "CAD") | (_, "AU", "AUD") | (_, "NZ", "NZD") | (_, "MX", "MXN") | (_, "SG", "SGD") => Some("$"),
        (_, "HK", "HKD") => Some("HK$"),
        _ => None,
    };
    if let Some(symbol) = own {
        return symbol.into();
    }
    match currency.as_str() {
        "USD" => "$",
        "EUR" => "€",
        "GBP" => "£",
        "JPY" => "¥",
        "CNY" => "CN¥",
        "INR" => "₹",
        "KRW" => "₩",
        "CAD" => "CA$",
        "AUD" => "A$",
        "NZD" => "NZ$",
        "HKD" => "HK$",
        "MXN" => "MX$",
        "BRL" => "R$",
        "TWD" => "NT$",
        "ILS" => "₪",
        "VND" => "₫",
        "PHP" => "₱",
        "XAF" => "FCFA",
        "XCD" => "EC$",
        _ => return currency,
    }
    .into()
}

/// `press`: the amount typed (`"12.5"`) after the key `key` (a digit, `.` or `⌫`), on its digits without numbers.
pub(crate) fn press(raw: &str, key: &str) -> String {
    if key == "⌫" {
        let mut raw = raw.to_owned();
        raw.pop();
        return raw;
    }
    if key == "." {
        return if raw.contains('.') {
            raw.to_owned()
        } else if raw.is_empty() {
            "0.".into()
        } else {
            format!("{raw}.")
        };
    }
    if let Some((_, decimals)) = raw.split_once('.') {
        return if decimals.len() >= 2 {
            raw.to_owned()
        } else {
            format!("{raw}{key}")
        };
    }
    if raw.len() >= MAX_INT_DIGITS {
        return raw.to_owned();
    }
    if raw == "0" {
        return if key == "0" { raw.to_owned() } else { key.to_owned() };
    }
    format!("{raw}{key}")
}

/// `showRaw`: the amount typed as the locale writes it, its decimals as typed.
pub(crate) fn show_raw(raw: &str, money: &Money) -> String {
    let (int, decimals) = raw.split_once('.').unwrap_or((raw, ""));
    let int = money.int(int.parse::<f64>().unwrap_or(0.));
    if raw.contains('.') {
        format!("{int}{}{decimals}", money.decimal)
    } else {
        int
    }
}

/// `Math.round(parseFloat(raw || "0") * 100)`: the amount typed in cents.
pub(crate) fn cents(raw: &str) -> i64 {
    let value = if raw.is_empty() {
        0.
    } else {
        raw.parse::<f64>().unwrap_or(0.)
    };
    (value * 100. + 0.5).floor() as i64
}

/// The local date and time of `time`: the month (0 to 11), the day, the hour and the minute.
fn local_parts(time: SystemTime) -> (usize, u32, u32, u32) {
    let seconds = match time.duration_since(UNIX_EPOCH) {
        Ok(since) => since.as_secs() as i64,
        Err(before) => -(before.duration().as_secs_f64().ceil() as i64),
    };
    local_time(seconds).unwrap_or_else(|| utc_parts(seconds))
}

/// The date and time in UTC.
fn utc_parts(seconds: i64) -> (usize, u32, u32, u32) {
    let days = seconds.div_euclid(86_400);
    let of_day = seconds.rem_euclid(86_400);
    // Howard Hinnant's `civil_from_days`.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as usize;
    (month - 1, day, (of_day / 3600) as u32, (of_day % 3600 / 60) as u32)
}

/// The date and time in the system's time zone, which the C library knows.
#[cfg(all(unix, target_pointer_width = "64"))]
fn local_time(seconds: i64) -> Option<(usize, u32, u32, u32)> {
    use std::ffi::{c_char, c_int, c_long};

    #[repr(C)]
    struct Tm {
        sec: c_int,
        min: c_int,
        hour: c_int,
        mday: c_int,
        mon: c_int,
        year: c_int,
        wday: c_int,
        yday: c_int,
        isdst: c_int,
        gmtoff: c_long,
        zone: *const c_char,
    }

    unsafe extern "C" {
        fn localtime_r(time: *const i64, result: *mut Tm) -> *mut Tm;
    }

    let mut tm = Tm {
        sec: 0,
        min: 0,
        hour: 0,
        mday: 0,
        mon: 0,
        year: 0,
        wday: 0,
        yday: 0,
        isdst: 0,
        gmtoff: 0,
        zone: std::ptr::null(),
    };
    // SAFETY: `localtime_r` reads the `time_t` (64 bits on 64-bit Unix) and writes the `struct tm`, whose fields on
    // macOS and Linux are these, in this order; both outlive the call.
    let result = unsafe { localtime_r(&seconds, &mut tm) };
    (!result.is_null() && (0..12).contains(&tm.mon)).then(|| {
        (
            tm.mon as usize,
            tm.mday.max(1) as u32,
            tm.hour.max(0) as u32,
            tm.min.max(0) as u32,
        )
    })
}

#[cfg(not(all(unix, target_pointer_width = "64")))]
fn local_time(_: i64) -> Option<(usize, u32, u32, u32)> {
    None
}

const MONTHS_EN: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const MONTHS_DE: [&str; 12] = [
    "Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez.",
];
const MONTHS_FR: [&str; 12] = [
    "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc.",
];
const MONTHS_ES: [&str; 12] = [
    "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic",
];

/// `fmtDate`: the day (`month: "short", day: "numeric"`) and the time (`hour` and `minute` of two digits, 24 hours)
/// in the locale.
pub(crate) fn format_date(time: SystemTime, locale: &str) -> String {
    let (month, day, hour, minute) = local_parts(time);
    let (language, region) = split_locale(locale);
    let date = match language.as_str() {
        "ja" | "zh" => format!("{}月{day}日", month + 1),
        "ko" => format!("{}월 {day}일", month + 1),
        "de" => format!("{day}. {}", MONTHS_DE[month]),
        "fr" => format!("{day} {}", MONTHS_FR[month]),
        "es" => format!("{day} {}", MONTHS_ES[month]),
        "en" if matches!(region.as_str(), "GB" | "AU" | "NZ" | "IE" | "IN" | "ZA") => {
            format!("{day} {}", MONTHS_EN[month])
        }
        _ => format!("{} {day}", MONTHS_EN[month]),
    };
    format!("{date} · {hour:02}:{minute:02}")
}

/// The UTF-16 length of `text`, as JavaScript's `length` counts.
pub(crate) fn js_length(text: &str) -> usize {
    text.encode_utf16().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_writes_numbers_as_intl_does() {
        let us = Money::new("en-US", "USD");
        assert_eq!(us.full(52002.5), "$52,002.50");
        assert_eq!(us.num(0.125), "0.13");
        assert_eq!(us.num(1.005), "1.00");
        assert_eq!(us.num(999.995), "1,000.00");
        assert_eq!(us.num(-14.5), "-14.50");
        assert_eq!(us.int(12_345_678.), "12,345,678");
        assert_eq!(Money::new("de-DE", "EUR").full(52002.5), "€52.002,50");
        assert_eq!(Money::new("es-ES", "EUR").num(5000.), "5000,00");
        assert_eq!(Money::new("es-ES", "EUR").num(52002.), "52.002,00");
        assert_eq!(Money::new("en-IN", "INR").full(1234567.), "₹12,34,567.00");
        assert_eq!(Money::new("ja-JP", "JPY").symbol, "￥");
        assert_eq!(Money::new("en-US", "XYZ").symbol, "XYZ");
    }

    #[test]
    fn press_follows_the_keypad() {
        let typed = |keys: &[&str]| keys.iter().fold(String::new(), |raw, key| press(&raw, key));
        assert_eq!(typed(&["."]), "0.");
        assert_eq!(typed(&["0", "0", "5"]), "5");
        assert_eq!(typed(&["1", ".", "2", "3", "4"]), "1.23");
        assert_eq!(typed(&["1", ".", "."]), "1.");
        assert_eq!(typed(&["9"; 10]), "99999999");
        assert_eq!(typed(&["1", "2", "⌫"]), "1");
        assert_eq!(typed(&["⌫"]), "");
        let us = Money::new("en-US", "USD");
        assert_eq!(show_raw("", &us), "0");
        assert_eq!(show_raw("12345.5", &us), "12,345.5");
        assert_eq!(show_raw("0.", &us), "0.");
        assert_eq!(cents("12."), 1200);
        assert_eq!(cents("0.29"), 29);
        assert_eq!(cents(""), 0);
    }

    #[test]
    fn utc_parts_finds_the_civil_date() {
        // 2026-12-13 20:30 UTC.
        assert_eq!(utc_parts(1_797_193_800), (11, 13, 20, 30));
        // 2024-02-29 00:00 UTC.
        assert_eq!(utc_parts(1_709_164_800), (1, 29, 0, 0));
    }
}
