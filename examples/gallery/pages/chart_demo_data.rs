//! EasyUI's `chart-demo-data.ts`: the data its chart demos draw, made the same way (the same seeded random numbers).

#![allow(dead_code)]

use egpui::{BarDatum, BarSeries};

/// `rng`: mulberry32, as EasyUI's demos seed it.
pub fn rng(seed: u32) -> impl FnMut() -> f64 {
    let mut seed = seed;
    move || {
        seed = seed.wrapping_add(0x6d2b_79f5);
        let mut t = (seed ^ (seed >> 15)).wrapping_mul(1 | seed);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.
    }
}

/// JavaScript's `Math.round`.
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

pub const DAY_MS: f64 = 86_400_000.;

pub const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `CHART_BARS`
pub fn chart_bars() -> Vec<BarDatum> {
    MONTHS
        .iter()
        .enumerate()
        .map(|(i, label)| {
            let i = i as f64;
            BarDatum::new(*label)
                .value("web", js_round(2400. + i * 140. + (i * 1.3).sin() * 520.))
                .value("mobile", js_round(1700. + i * 190. + (i * 0.9).cos() * 380.))
                .value("api", js_round(900. + i * 120. + (i * 2.1).sin() * 260.))
        })
        .collect()
}

/// `CHART_SERIES`
pub fn chart_series() -> Vec<BarSeries> {
    vec![
        BarSeries::new("web", "Web"),
        BarSeries::new("mobile", "Mobile"),
        BarSeries::new("api", "API"),
    ]
}

/// `CHART_DONUT`
pub fn chart_donut() -> Vec<egpui::DonutDatum> {
    use egpui::DonutDatum;
    vec![
        DonutDatum::new("Compute", 5240.),
        DonutDatum::new("Storage", 3180.),
        DonutDatum::new("Bandwidth", 2260.),
        DonutDatum::new("Databases", 1610.),
    ]
}

/// `YYYY-MM-DD` of the day `days` after 1970-01-01.
pub fn iso_day(days: i64) -> String {
    let (year, month, day) = egpui::chart::civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// `CHART_DAYS`: 371 days of contributions up to 2026-10-21.
pub fn chart_days() -> Vec<egpui::HeatDay> {
    let mut r = rng(7);
    let end = egpui::chart::days_from_civil(2026, 10, 21);
    (0..371)
        .map(|i| {
            let day = end - i;
            let weekday = (day + 4).rem_euclid(7);
            let streak = if (i as f64 / 11.).sin() > 0.1 { 1.6 } else { 0.5 };
            let base = if weekday == 0 || weekday == 6 { 0.25 } else { 1. };
            let v = if r() < 0.18 * (2. - base) {
                0.
            } else {
                js_round(r() * 11. * base * streak)
            };
            egpui::HeatDay::new(iso_day(day), v)
        })
        .collect()
}

/// `CHART_MATRIX`: a week of events by hour.
pub fn chart_matrix() -> Vec<Vec<f64>> {
    let mut r = rng(21);
    (0..7)
        .map(|d| {
            (0..24)
                .map(|h| {
                    let work = if d < 5 { 1. } else { 0.35 };
                    let h = h as f64;
                    let peak = (-(h - 11.).powi(2) / 22.).exp() + 0.7 * (-(h - 16.).powi(2) / 14.).exp();
                    js_round(r() * 8. + work * peak * 38.)
                })
                .collect()
        })
        .collect()
}

/// `DASHBOARD_FUNNEL`
pub fn dashboard_funnel() -> Vec<egpui::FunnelStage> {
    use egpui::FunnelStage;
    vec![
        FunnelStage::new("Visited site", 48200.),
        FunnelStage::new("Signed up", 15840.),
        FunnelStage::new("Created project", 9120.),
        FunnelStage::new("Invited a teammate", 4210.),
        FunnelStage::new("Started paid plan", 1380.),
    ]
}

/// `DASHBOARD_LIVE_SOURCE`: a random walk with a slow wobble, one reading a second.
pub fn dashboard_live_source(
    push: egpui::LivePush,
    _: &mut gpui::Window,
    cx: &mut gpui::App,
) -> Option<gpui::Task<()>> {
    Some(cx.spawn(async move |cx| {
        let mut r = rng(99);
        let mut v: f64 = 1240.;
        loop {
            cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
            let now = web_time::SystemTime::now()
                .duration_since(web_time::UNIX_EPOCH)
                .map_or(0., |d| d.as_secs_f64() * 1000.);
            v = (v + (r() - 0.5) * 110. + (now / 6000.).sin() * 22.).clamp(700., 1900.);
            cx.update(|cx| push.push(js_round(v), None, cx));
        }
    }))
}

/// `DASHBOARD_LIVE_INITIAL`: the last 60 readings.
pub fn dashboard_live_initial() -> Vec<f64> {
    let mut r = rng(77);
    let mut v: f64 = 1200.;
    (0..60)
        .map(|i| {
            v = (v + (r() - 0.5) * 90. + (i as f64 / 7.).sin() * 18.).clamp(700., 1900.);
            js_round(v)
        })
        .collect()
}

/// `walk`: a random walk of `n` steps from `start`, never below 1.
pub fn walk(seed: u32, n: usize, start: f64, drift: f64, vol: f64) -> Vec<f64> {
    let mut r = rng(seed);
    let mut v = start;
    (0..n)
        .map(|_| {
            v = (v + drift + (r() - 0.5) * vol).max(1.);
            v
        })
        .collect()
}

/// `DASHBOARD_DAYS`: `Oct 8` to `Oct 21`.
pub fn dashboard_days() -> Vec<gpui::SharedString> {
    (0..14).map(|i| format!("Oct {}", i + 8).into()).collect()
}

pub fn dashboard_revenue() -> Vec<f64> {
    walk(3, 14, 41000., 700., 3200.)
}

pub fn dashboard_users() -> Vec<f64> {
    walk(5, 14, 8200., 120., 380.)
}

pub fn dashboard_conversion() -> Vec<f64> {
    walk(8, 14, 3.1, 0.03, 0.22)
}

pub fn dashboard_churn() -> Vec<f64> {
    walk(13, 14, 2.6, -0.02, 0.18)
}

/// `TRAFFIC_CHANNELS`
pub fn traffic_channels() -> Vec<egpui::TrafficChannel> {
    use egpui::TrafficChannel;
    vec![
        TrafficChannel::new("direct", "Direct"),
        TrafficChannel::new("referral", "Referral"),
        TrafficChannel::new("social", "Social"),
        TrafficChannel::new("search", "Search"),
        TrafficChannel::new("paid", "Paid"),
    ]
}

/// `createTrafficRange`
fn traffic_range(
    id: &str,
    label: &str,
    caption: &str,
    seed: u32,
    count: usize,
    base: f64,
    labels: impl Fn(usize) -> String,
) -> egpui::TrafficRange {
    let mut r = rng(seed);
    let points = (0..count)
        .map(|i| {
            let x = i as f64;
            let wave = 0.86 + 0.24 * (x / 2.7).sin() + 0.1 * (x / 1.2).cos();
            let visits = js_round(base * wave * (0.88 + r() * 0.28));
            let mut split = |share: f64| js_round(visits * share * (0.86 + r() * 0.34)).max(1.);
            egpui::TrafficPoint::new(labels(i))
                .value("direct", split(0.14))
                .value("referral", split(0.22))
                .value("social", split(0.26))
                .value("search", split(0.18))
                .value("paid", split(0.17))
        })
        .collect();
    egpui::TrafficRange::new(id.to_string(), label.to_string(), points).caption(caption.to_string())
}

/// `fmtTrafficDate`: `Nov 07`.
fn traffic_date(days: i64) -> String {
    let (_, month, day) = egpui::chart::civil_from_days(days);
    format!("{} {day:02}", MONTHS[month as usize - 1])
}

/// `TRAFFIC_RANGES`
pub fn traffic_ranges() -> Vec<egpui::TrafficRange> {
    let day_end = egpui::chart::days_from_civil(2026, 11, 17);
    let week_end = egpui::chart::days_from_civil(2026, 11, 16);
    vec![
        traffic_range("day", "Day", "Last 22 days", 41, 22, 1560., |i| {
            traffic_date(day_end - (21 - i as i64))
        }),
        traffic_range("week", "Week", "Last 22 weeks", 53, 22, 5900., |i| {
            traffic_date(week_end - (21 - i as i64) * 7)
        }),
    ]
}

/* ------------------------------ Earnings data ------------------------------ */

#[allow(clippy::too_many_arguments)]
fn earnings_period(
    id: &str,
    label: &str,
    comparison: &str,
    seed: u32,
    n: usize,
    base: f64,
    labels: impl Fn(usize) -> String,
    prev_factor: f64,
) -> egpui::EarningsPeriod {
    let mut r = rng(seed);
    let trend: Vec<f64> = (0..n)
        .map(|i| js_round((base * (0.8 + (i as f64 / n as f64) * 0.5) + (r() - 0.5) * base * 0.7) * 100.) / 100.)
        .collect();
    let total = js_round(trend.iter().fold(0., |a, b| a + b) * 100.) / 100.;
    let shares = [
        ("sponsors", "Sponsors", 0.38, 8.2),
        ("pro", "Pro licenses", 0.34, 14.6),
        ("affiliate", "Affiliate", 0.14, -3.1),
        ("donations", "Donations", 0.09, 5.4),
        ("courses", "Courses", 0.05, 0.),
    ];
    let mut left = total;
    let sources = shares
        .iter()
        .enumerate()
        .map(|(i, (sid, name, share, change))| {
            let amount = if i == shares.len() - 1 {
                js_round(left * 100.) / 100.
            } else {
                js_round(total * share * 100.) / 100.
            };
            left -= amount;
            egpui::EarningsSource::new(*sid, *name, amount).change(*change)
        })
        .collect();
    egpui::EarningsPeriod::new(id.to_string(), label.to_string())
        .comparison(comparison.to_string())
        .total(total)
        .previous(total * prev_factor)
        .trend_labels((0..n).map(|i| labels(i).into()).collect())
        .trend(trend)
        .sources(sources)
}

pub fn earnings_periods() -> Vec<egpui::EarningsPeriod> {
    vec![
        earnings_period(
            "7d",
            "7D",
            "vs previous 7 days",
            11,
            7,
            190.,
            |i| format!("Oct {}", 15 + i),
            0.93,
        ),
        earnings_period(
            "30d",
            "30D",
            "vs previous 30 days",
            23,
            30,
            210.,
            |i| format!("Oct {}", i + 1),
            0.88,
        ),
        earnings_period(
            "12m",
            "12M",
            "vs previous 12 months",
            37,
            12,
            6100.,
            |i| MONTHS[i].to_string(),
            0.71,
        ),
    ]
}
