//! EasyUI's Candlestick Chart (<https://easyui.site/components/candlestick-chart>).
//!
//! # EasyUI との違い
//!
//! - EasyUI draws the plot with TradingView's lightweight-charts. Here it is drawn on GPUI's `canvas` with the same
//!   look and the same arithmetic (in [`scale`]): a price axis as wide as its labels, a 26px time axis, 10px labels,
//!   the bar spacing and the right offset of 4 bars, the autoscaled price range with EasyUI's margins (0.08 and 0.26,
//!   the volume 0.76 and 0.02), the spacing of the price and time labels, the width of the candles and the volume
//!   columns, the dotted price line, the dashed previous-close and crosshair lines, and the axis labels. The
//!   interactions are the ones EasyUI turns on: the wheel zooms at the pointer, dragging the plot pans it, dragging
//!   the time axis stretches it, and a double click on the time axis restores the first spacing.
//! - Left out of lightweight-charts: kinetic scrolling, touch and pinch, moving overlapping axis labels apart
//!   (`alignLabels`), and the error state for a chart that fails to start (nothing here can fail that way).
//! - `theme: Auto` follows `cx.theme().is_dark()`: GPUI has no `.dark` class to look for.
//! - `locale` is `en-US` or `ja-JP` ([`CandlestickLocale`]), written as `Intl` and lightweight-charts write them.
//! - A time that is a string is read when it is `YYYY-MM-DD` or an ISO 8601 date and time; `Date.parse` reads more.
//! - The sizes are those from the `sm:` breakpoint up (`px-5`, the 28px price, the volume in the readout), or those
//!   under it with [`CandlestickChart::compact`]: GPUI has no breakpoints.
//! - The letter spacing of the price (`-0.03em`), the ticker mark (`0.04em`) and the exchange (`0.08em`): GPUI has no letter spacing, so it is drawn by `text::TrackedText`, which paints each glyph after the spacing of the characters before it.
//!   So is the symbol's `-0.01em`, cut with "…" at its box's width. The price and its change are put on one baseline with
//!   top margins: GPUI's text gives taffy no baseline.
//! - The glyphs (reset, chart, alert, refresh) are drawn on `canvas` with square line ends.
//!   The range buttons' inset ring is a border drawn over the button.
//! - The row of range buttons does not scroll sideways.
//! - `aria-*`, `role`, the help text, the live announcements, the table for screen readers, `ariaLabel` and
//!   `className` are left out: EGPUI fills no accessibility tree.

mod data;
mod scale;

use std::rc::Rc;

use gpui::{
    App, BorderStyle, BoxShadow, ContentMask, Corners, CursorStyle, DispatchPhase, ElementId, FocusHandle, FontWeight,
    Hitbox, HitboxBehavior, Hsla, IntoElement, KeyDownEvent, KeyboardButton, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, PathBuilder, Pixels, Point, RenderOnce, Rgba, ScrollEvent,
    SharedString, Styled, Window, canvas, div, point, prelude::*, px, quad, relative, size,
};

use data::Prepared;
pub use data::{
    CandlestickBar, CandlestickLocale, CandlestickTime, CandlestickTimeframe, default_candlestick_timeframes,
    sample_candlestick_data,
};
use scale::{PriceScale, RIGHT_OFFSET, TIME_LABEL_WIDTH, TimeScale, weight};

use crate::chart::{self, Anchor, Baseline, TextStyle, key, key_at};
use crate::focus::{self, keyed_focus};
use crate::layout::Measured;
use crate::motion::Tween;
use crate::motion::{self, Easing};
use crate::tailwind::TailwindText;
use crate::text;
use crate::theme::{ActiveTheme, shadow};
use crate::truncate::TruncatedText;

const TIME_AXIS_H: f32 = 26.;
/// The letter spacing of easyui.site's page (`--tracking-body`: -0.011em of 16px), which its canvases take.
const PAGE_TRACKING: f32 = 0.176;
const TOOLTIP_W: f32 = 196.;
const TOOLTIP_H: f32 = 172.;
const LOADING_BARS: [f32; 20] = [
    34., 52., 41., 66., 48., 74., 44., 61., 53., 78., 58., 70., 47., 64., 55., 72., 42., 60., 50., 68.,
];

/// Which colors a [`CandlestickChart`] uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum CandlestickChartTheme {
    /// Light, whatever the app's theme.
    Light,
    /// Dark, whatever the app's theme.
    Dark,
    /// The app's theme.
    #[default]
    Auto,
}

/// The words of a [`CandlestickChart`]. See [`CandlestickChart::labels`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct CandlestickChartLabels {
    /// Beside the price when there are no bars.
    pub no_data: SharedString,
    /// Under the price: `{date}` is the last bar's date.
    pub as_of: SharedString,
    /// After [`Self::as_of`] when the last bar has a volume: `{volume}` is its volume.
    pub as_of_volume: SharedString,
    /// Under the price when there are no bars.
    pub waiting: SharedString,
    /// The readout when there is no bar to read.
    pub no_readout: SharedString,
    /// The tooltip's open price.
    pub open: SharedString,
    /// The tooltip's high price.
    pub high: SharedString,
    /// The tooltip's low price.
    pub low: SharedString,
    /// The tooltip's close price.
    pub close: SharedString,
    /// The tooltip's volume.
    pub volume: SharedString,
    /// The loading state.
    pub loading: SharedString,
    /// The error state's title.
    pub error: SharedString,
    /// The error state's button.
    pub retry: SharedString,
    /// The empty state's title.
    pub empty: SharedString,
    /// The empty state's message.
    pub empty_message: SharedString,
    /// The footer's hints: the wheel zooms, dragging pans, a double click resets.
    pub hints: [SharedString; 3],
}

impl Default for CandlestickChartLabels {
    fn default() -> Self {
        Self {
            no_data: "No data".into(),
            as_of: "As of {date}".into(),
            as_of_volume: " · Vol {volume}".into(),
            waiting: "Waiting for market data".into(),
            no_readout: "No OHLCV data".into(),
            open: "Open".into(),
            high: "High".into(),
            low: "Low".into(),
            close: "Close".into(),
            volume: "Volume".into(),
            loading: "Loading market data…".into(),
            error: "Chart unavailable".into(),
            retry: "Try again".into(),
            empty: "No market data".into(),
            empty_message:
                "There are no candles for this symbol and range yet. Add OHLCV rows to the data prop to render the chart."
                    .into(),
            hints: ["Scroll to zoom".into(), "Drag to pan".into(), "Double-click to reset".into()],
        }
    }
}

type Format = Rc<dyn Fn(f64) -> String>;
type CrosshairHandler = Rc<dyn Fn(&Option<CandlestickBar>, &mut Window, &mut App)>;
type RetryHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// A financial chart: candles, volume, a crosshair readout, zoom and pan, range shortcuts, and loading, empty and
/// error states.
///
/// ```no_run
/// use egpui::CandlestickChart;
/// # fn view() -> impl gpui::IntoElement {
/// CandlestickChart::new("nvda").height(360.).on_crosshair_move(|bar, _, _| println!("{bar:?}"))
/// # }
/// ```
#[derive(IntoElement)]
pub struct CandlestickChart {
    id: ElementId,
    data: Vec<CandlestickBar>,
    symbol: SharedString,
    name: SharedString,
    exchange: SharedString,
    currency: SharedString,
    price_precision: u32,
    height: f32,
    theme: CandlestickChartTheme,
    bullish_color: Option<Hsla>,
    bearish_color: Option<Hsla>,
    show_grid: bool,
    show_volume: bool,
    show_previous_close: bool,
    timeframes: Vec<CandlestickTimeframe>,
    default_timeframe: SharedString,
    time_visible: bool,
    loading: bool,
    error: Option<SharedString>,
    on_retry: Option<RetryHandler>,
    on_crosshair_move: Option<CrosshairHandler>,
    format_price: Option<Format>,
    format_volume: Option<Format>,
    locale: CandlestickLocale,
    labels: CandlestickChartLabels,
    compact: bool,
    background: Option<Hsla>,
}

impl CandlestickChart {
    /// A chart of [`sample_candlestick_data`] for NVDA, on the 3M range.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            data: sample_candlestick_data(),
            symbol: "NVDA".into(),
            name: "NVIDIA Corporation".into(),
            exchange: "NASDAQ".into(),
            currency: "USD".into(),
            price_precision: 2,
            height: 340.,
            theme: CandlestickChartTheme::default(),
            bullish_color: None,
            bearish_color: None,
            show_grid: true,
            show_volume: true,
            show_previous_close: true,
            timeframes: default_candlestick_timeframes(),
            default_timeframe: "3M".into(),
            time_visible: false,
            loading: false,
            error: None,
            on_retry: None,
            on_crosshair_move: None,
            format_price: None,
            format_volume: None,
            locale: CandlestickLocale::default(),
            labels: CandlestickChartLabels::default(),
            compact: false,
            background: None,
        }
    }

    /// The bars, in any order: bars with a bad time or price are dropped, and of two at the same time the later one
    /// is kept.
    pub fn data(mut self, data: Vec<CandlestickBar>) -> Self {
        self.data = data;
        self
    }

    /// The ticker in the header (`NVDA`).
    pub fn symbol(mut self, symbol: impl Into<SharedString>) -> Self {
        self.symbol = symbol.into();
        self
    }

    /// The company or instrument name.
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = name.into();
        self
    }

    /// The exchange next to the symbol (`NASDAQ`); empty hides it.
    pub fn exchange(mut self, exchange: impl Into<SharedString>) -> Self {
        self.exchange = exchange.into();
        self
    }

    /// The ISO code of the currency the prices are written in.
    pub fn currency(mut self, currency: impl Into<SharedString>) -> Self {
        self.currency = currency.into();
        self
    }

    /// The decimal places of the prices (0 to 8).
    pub fn price_precision(mut self, precision: u32) -> Self {
        self.price_precision = precision;
        self
    }

    /// The height of the plot, without the header and the footer.
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// Light, dark, or the app's theme.
    pub fn theme(mut self, theme: CandlestickChartTheme) -> Self {
        self.theme = theme;
        self
    }

    /// The color of rising candles.
    pub fn bullish_color(mut self, color: impl Into<Hsla>) -> Self {
        self.bullish_color = Some(color.into());
        self
    }

    /// The color of falling candles.
    pub fn bearish_color(mut self, color: impl Into<Hsla>) -> Self {
        self.bearish_color = Some(color.into());
        self
    }

    /// Whether the grid is drawn.
    pub fn show_grid(mut self, show: bool) -> Self {
        self.show_grid = show;
        self
    }

    /// Whether the volume is drawn under the candles.
    pub fn show_volume(mut self, show: bool) -> Self {
        self.show_volume = show;
        self
    }

    /// Whether a dashed line marks the previous close.
    pub fn show_previous_close(mut self, show: bool) -> Self {
        self.show_previous_close = show;
        self
    }

    /// The range shortcuts; none hides the buttons.
    pub fn timeframes(mut self, timeframes: Vec<CandlestickTimeframe>) -> Self {
        self.timeframes = timeframes;
        self
    }

    /// The label of the range shown first (`3M`).
    pub fn default_timeframe(mut self, label: impl Into<SharedString>) -> Self {
        self.default_timeframe = label.into();
        self
    }

    /// Whether the time axis and the tooltip show times of day, for intraday bars.
    pub fn time_visible(mut self, visible: bool) -> Self {
        self.time_visible = visible;
        self
    }

    /// Covers the plot with a loading state.
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    /// Covers the plot with an error state showing `message`.
    pub fn error(mut self, message: impl Into<SharedString>) -> Self {
        self.error = Some(message.into());
        self
    }

    /// Adds a "Try again" button to the error state, running `handler`.
    pub fn on_retry(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_retry = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` with the bar under the crosshair, or `None` when it leaves the data.
    pub fn on_crosshair_move(
        mut self,
        handler: impl Fn(&Option<CandlestickBar>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_crosshair_move = Some(Rc::new(handler));
        self
    }

    /// Writes the prices of the header, the axis, the readout and the tooltip.
    pub fn format_price(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format_price = Some(Rc::new(format));
        self
    }

    /// Writes the volumes.
    pub fn format_volume(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format_volume = Some(Rc::new(format));
        self
    }

    /// How the dates are written, and the prices and volumes without [`Self::format_price`] and
    /// [`Self::format_volume`] (`en-US` by default).
    pub fn locale(mut self, locale: CandlestickLocale) -> Self {
        self.locale = locale;
        self
    }

    /// Changes the words of the summary, readout, tooltip, states and footer.
    pub fn labels(mut self, edit: impl FnOnce(&mut CandlestickChartLabels)) -> Self {
        edit(&mut self.labels);
        self
    }

    /// The sizes under EasyUI's `sm:` breakpoint, for a narrow window: `px-4 pt-4`, the 26px price, the readout
    /// without the volume and the footer without its last hint.
    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    /// The surface of the card, of the states over the plot and of the plot itself (by default the theme's: `#0b0b0c`
    /// dark, white light).
    pub fn background(mut self, color: impl Into<Hsla>) -> Self {
        self.background = Some(color.into());
        self
    }
}

/* --------------------------------- palette --------------------------------- */

struct Palette {
    surface: Hsla,
    raised: Hsla,
    hover: Hsla,
    text: Hsla,
    muted: Hsla,
    border: Hsla,
    border_strong: Hsla,
    grid: Hsla,
    crosshair: Hsla,
    label: Hsla,
    tooltip: Hsla,
    shadow: Vec<BoxShadow>,
    up: Hsla,
    down: Hsla,
    up_volume: Hsla,
    down_volume: Hsla,
}

fn with_alpha(color: Hsla, a: f32) -> Hsla {
    Hsla { a, ..color }
}

fn palette(dark: bool, bullish: Option<Hsla>, bearish: Option<Hsla>) -> Palette {
    let hex = chart::hex;
    let up = bullish.unwrap_or(hex(if dark { 0x22c55e } else { 0x16a34a }));
    let down = bearish.unwrap_or(hex(if dark { 0xef4444 } else { 0xdc2626 }));
    if dark {
        Palette {
            surface: hex(0x0b0b0c),
            raised: hex(0x18181a),
            hover: chart::white(0.06),
            text: hex(0xf2f2f3),
            muted: hex(0x8a8a92),
            border: chart::white(0.08),
            border_strong: chart::white(0.28),
            grid: chart::white(0.055),
            crosshair: hex(0xf2f2f3).opacity(0.32),
            label: hex(0x3f3f46),
            tooltip: hex(0x141416),
            shadow: vec![
                shadow(0., 1., 2., 0., chart::black(0.28)),
                shadow(0., 24., 48., -32., chart::black(0.72)),
            ],
            up,
            down,
            up_volume: with_alpha(up, 0.34),
            down_volume: with_alpha(down, 0.3),
        }
    } else {
        let ink = hex(0x0a0a0a);
        Palette {
            surface: hex(0xffffff),
            raised: hex(0xf4f4f5),
            hover: ink.opacity(0.045),
            text: ink,
            muted: hex(0x71717a),
            border: ink.opacity(0.08),
            border_strong: ink.opacity(0.24),
            grid: ink.opacity(0.055),
            crosshair: ink.opacity(0.3),
            label: hex(0x3f3f46),
            tooltip: hex(0xffffff),
            shadow: vec![
                shadow(0., 1., 2., 0., hex(0x0f0f14).opacity(0.04)),
                shadow(0., 24., 48., -32., hex(0x0f0f14).opacity(0.18)),
            ],
            up,
            down,
            up_volume: with_alpha(up, 0.28),
            down_volume: with_alpha(down, 0.24),
        }
    }
}

/// lightweight-charts' text color on a label of `background`: black on light grounds, white on dark ones.
fn contrast(background: Hsla) -> Hsla {
    let rgb = Rgba::from(background);
    let gray = 0.199 * rgb.r * 255. + 0.687 * rgb.g * 255. + 0.114 * rgb.b * 255.;
    if gray > 160. {
        chart::hex(0x000000)
    } else {
        chart::hex(0xffffff)
    }
}

/* ---------------------------------- state ---------------------------------- */

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    Pan { x: f32, offset: f32 },
    Stretch { x: f32, spacing: f32 },
}

/// Where the crosshair is: under the pointer, or (from the keys) on a bar's close.
#[derive(Clone, Copy, Debug, PartialEq)]
enum CrossAt {
    Pointer(f32, f32),
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Cross {
    index: i64,
    at: CrossAt,
}

struct ChartState {
    timeframe: SharedString,
    scale: Option<TimeScale>,
    default_spacing: f32,
    signature: Option<(usize, u64, u64, u64)>,
    axis_w: f32,
    cross: Option<Cross>,
    drag: Option<Drag>,
    reset_hover: bool,
    focus: FocusHandle,
    had_focus: bool,
}

fn apply_timeframe(scale: &mut TimeScale, timeframes: &[CandlestickTimeframe], label: &str) {
    match timeframes.iter().find(|frame| frame.label == label) {
        Some(CandlestickTimeframe { bars: Some(bars), .. }) if *bars < scale.n => {
            scale.set_range((scale.n - bars) as f32, scale.n as f32 - 1.)
        }
        _ => scale.fit(),
    }
}

/* ---------------------------------- scene ---------------------------------- */

struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: Hsla,
}

struct CrossScene {
    x: f32,
    y: f32,
    time: Option<String>,
    price: String,
}

/// Everything the plot paints, in pane coordinates.
struct Scene {
    pw: f32,
    ph: f32,
    axis_w: f32,
    grid_x: Vec<f32>,
    grid_y: Vec<f32>,
    volumes: Vec<Rect>,
    candles: Vec<Rect>,
    previous_close: Option<f32>,
    price_line: Option<(f32, Hsla)>,
    price_labels: Vec<(f32, String)>,
    last_label: Option<(f32, String, Hsla)>,
    time_labels: Vec<(f32, String, bool)>,
    cross: Option<CrossScene>,
}

/// The label of a time mark of `weight` on the bar at `ms`, as lightweight-charts' `defaultTickMarkFormatter` writes
/// it in `locale`.
fn time_label(ms: f64, weight: u8, time_visible: bool, locale: CandlestickLocale) -> String {
    let (y, m, d, _, h, min) = data::civil(ms);
    let ja = locale == CandlestickLocale::JaJp;
    match weight {
        weight::YEAR if ja => format!("{y}年"),
        weight::YEAR => y.to_string(),
        weight::MONTH => data::month(m, locale),
        w if w < weight::DAY && time_visible => format!("{h:02}:{min:02}"),
        _ if ja => format!("{d}日"),
        _ => d.to_string(),
    }
}

fn paint_right_label(window: &mut Window, origin: Point<Pixels>, (x, y, w, h): (f32, f32, f32, f32), color: Hsla) {
    let bounds = gpui::Bounds::new(point(origin.x + px(x), origin.y + px(y)), size(px(w), px(h)));
    let corners = Corners {
        top_left: px(0.),
        top_right: px(2.),
        bottom_right: px(2.),
        bottom_left: px(0.),
    };
    window.paint_quad(quad(
        bounds,
        corners,
        color,
        px(0.),
        gpui::transparent_black(),
        BorderStyle::Solid,
    ));
}

/* --------------------------------- glyphs ---------------------------------- */

#[derive(Clone, Copy)]
enum Glyph {
    Reset,
    Chart,
    Alert,
    Refresh,
}

fn paint_glyph(window: &mut Window, origin: Point<Pixels>, kind: Glyph, side: f32, color: Hsla) {
    let (view, stroke) = match kind {
        Glyph::Reset | Glyph::Refresh => (16., 1.4),
        Glyph::Chart | Glyph::Alert => (24., 1.5),
    };
    let k = side / view;
    let at = |x: f32, y: f32| point(origin.x + px(x * k), origin.y + px(y * k));
    let r = |radius: f32| point(px(radius * k), px(radius * k));
    let mut path = PathBuilder::stroke(px(stroke * k));
    let mut faint = PathBuilder::stroke(px(stroke * k));
    match kind {
        Glyph::Reset => {
            path.move_to(at(3.2, 6.1));
            path.arc_to(r(5.), px(0.), true, true, at(3., 9.4));
            path.move_to(at(3., 3.2));
            path.line_to(at(3., 6.3));
            path.line_to(at(6.1, 6.3));
        }
        Glyph::Refresh => {
            path.move_to(at(13.3, 7.1));
            path.arc_to(r(5.4), px(0.), true, false, at(8., 13.4));
            path.move_to(at(13.4, 3.2));
            path.line_to(at(13.4, 7.1));
            path.line_to(at(9.5, 7.1));
        }
        Glyph::Alert => {
            path.move_to(at(10.3, 4.4));
            path.line_to(at(2.6, 17.7));
            path.arc_to(r(2.), px(0.), false, false, at(4.3, 20.7));
            path.line_to(at(19.7, 20.7));
            path.arc_to(r(2.), px(0.), false, false, at(21.4, 17.7));
            path.line_to(at(13.7, 4.4));
            path.arc_to(r(2.), px(0.), false, false, at(10.3, 4.4));
            path.close();
            path.move_to(at(12., 9.));
            path.line_to(at(12., 13.));
            // `m0 3h.01`: a round end of the stroke's width.
            chart::circle(window, origin, (12. * k, 16. * k), stroke * k / 2., color, None);
        }
        Glyph::Chart => {
            for (x, top, mid) in [(4., 4., 10.), (11., 8., 14.), (18., 5., 12.)] {
                faint.move_to(at(x, 20.));
                faint.line_to(at(x, top));
                faint.move_to(at(x, mid));
                faint.line_to(at(x + 3., mid));
            }
            path.move_to(at(3., 20.));
            path.line_to(at(21., 20.));
        }
    }
    if let Ok(faint) = faint.build() {
        window.paint_path(faint, color.opacity(0.55));
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn glyph(kind: Glyph, side: f32, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| paint_glyph(window, bounds.origin, kind, side, color),
    )
    .flex_none()
    .size(px(side))
}

/* -------------------------------- component -------------------------------- */

struct Hitboxes {
    pane: Hitbox,
    price: Hitbox,
    time: Hitbox,
}

impl RenderOnce for CandlestickChart {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let dark = match self.theme {
            CandlestickChartTheme::Light => false,
            CandlestickChartTheme::Dark => true,
            _ => theme.is_dark(),
        };
        let mut pal = palette(dark, self.bullish_color, self.bearish_color);
        if let Some(ground) = self.background {
            pal.surface = ground;
        }
        let locale = self.locale;
        let labels = self.labels.clone();
        // `px-4 pt-4 sm:px-5 sm:pt-5`, `text-[26px] sm:text-[28px]`.
        let (pad, price_size) = if self.compact { (px(16.), 26.) } else { (px(20.), 28.) };
        let id = self.id.clone();
        let precision = self.price_precision.min(8) as usize;
        let price: Format = self.format_price.clone().unwrap_or_else(|| {
            let code = self.currency.clone();
            Rc::new(move |v| data::price(v, &code, precision, locale))
        });
        let volume: Format = self
            .format_volume
            .clone()
            .unwrap_or_else(|| Rc::new(move |v| data::volume(v, locale)));
        let bars: Rc<Vec<Prepared>> = Rc::new(data::prepare(&self.data));
        let n = bars.len();
        let timeframes: Rc<Vec<CandlestickTimeframe>> = Rc::new(self.timeframes.clone());
        let first_timeframe = if timeframes.iter().any(|f| f.label == self.default_timeframe) {
            self.default_timeframe.clone()
        } else {
            timeframes.first().map(|f| f.label.clone()).unwrap_or_default()
        };
        let state = window.use_keyed_state(key(&id, "state"), cx, |_, cx| ChartState {
            timeframe: first_timeframe,
            scale: None,
            default_spacing: 8.,
            signature: None,
            axis_w: 56.,
            cross: None,
            drag: None,
            reset_hover: false,
            focus: cx.focus_handle(),
            had_focus: false,
        });
        let size_state = Measured::new(window, cx, key(&id, "size"));
        let measured = size_state.is_measured(cx);
        let width = size_state.width(cx, 640.);
        let height = self.height;
        let ph = (height - TIME_AXIS_H).max(0.);
        let can_show = !self.loading && self.error.is_none() && n > 0;
        let on_cross = self.on_crosshair_move.clone();

        // `onBlur={clearKeyboardCrosshair}`
        let lost_focus = state.update(cx, |s, cx| {
            let lost = chart::blurred(&mut s.had_focus, &s.focus, window);
            if lost && s.cross.take().is_some() {
                cx.notify();
            }
            lost
        });
        if let (true, Some(handler)) = (lost_focus, on_cross.clone()) {
            window.defer(cx, move |window, cx| handler(&None, window, cx));
        }
        // `canShowPlot` turning false clears the readout.
        if !can_show && state.read(cx).cross.is_some() {
            state.update(cx, |s, _| s.cross = None);
            if let Some(handler) = on_cross.clone() {
                window.defer(cx, move |window, cx| handler(&None, window, cx));
            }
        }

        let scene = (measured && n > 0).then(|| {
            let last = &bars[n - 1];
            let signature = Some((
                n,
                bars[0].time_ms.to_bits(),
                last.time_ms.to_bits(),
                last.close.to_bits(),
            ));
            let (timeframe, stored, mut axis_w, mut default_spacing, old_signature, cross) = {
                let s = state.read(cx);
                (
                    s.timeframe.clone(),
                    s.scale,
                    s.axis_w,
                    s.default_spacing,
                    s.signature,
                    s.cross,
                )
            };
            let mut scale = stored.unwrap_or_else(|| {
                default_spacing = if width.max(280.) < 480. { 6. } else { 8. };
                TimeScale {
                    spacing: default_spacing,
                    right_offset: RIGHT_OFFSET,
                    width: (width - axis_w).max(1.),
                    n,
                }
            });
            if old_signature != signature {
                scale.n = n;
                scale.resize((width - axis_w).max(1.));
                apply_timeframe(&mut scale, &timeframes, &timeframe);
            }
            let min_move = 1. / 10f64.powi(precision as i32);
            let axis_style = TextStyle::new(cx, 10., pal.muted);
            let margins = (0.08, if self.show_volume { 0.26 } else { 0.08 });
            let mut layout = None;
            for _ in 0..3 {
                scale.resize((width - axis_w).max(1.));
                let (first, last_i) = scale.strict().unwrap_or((0, n - 1));
                let visible = &bars[first..=last_i];
                let lo = visible.iter().map(|b| b.low).fold(f64::INFINITY, f64::min);
                let hi = visible.iter().map(|b| b.high).fold(f64::NEG_INFINITY, f64::max);
                let prices = PriceScale::new(lo, hi, ph, margins, min_move);
                let marks = scale::price_marks(&prices, 10f64.powi(precision as i32));
                let labels: Vec<String> = marks.iter().map(|m| price(*m)).collect();
                let last_text = price(last.close);
                // `optimalWidth` measures the first and the last mark, the last value's label and the crosshair's
                // labels at the top and the bottom of the pane. easyui.site's canvas takes the page's letter spacing
                // (`--tracking-body`, -0.011em of 16px), which Chrome takes off twice for each character it measures.
                let edges = [prices.price(1.), prices.price(ph - 2.)].map(|p| price(p));
                let widest = [labels.first(), labels.last(), Some(&last_text)]
                    .into_iter()
                    .flatten()
                    .chain(edges.iter())
                    .map(|text| {
                        let key = scale::width_key(text);
                        chart::text_width(window, &key, &axis_style) - 2. * PAGE_TRACKING * key.chars().count() as f32
                    })
                    .fold(0., f32::max);
                let needed = scale::price_axis_width(widest, 10.);
                layout = Some((first, last_i, prices, marks, labels, last_text));
                if needed == axis_w {
                    break;
                }
                axis_w = needed;
            }
            let (first, last_i, prices, marks, labels, last_text) = layout.expect("laid out at least once");
            state.update(cx, |s, _| {
                s.scale = Some(scale);
                s.axis_w = axis_w;
                s.default_spacing = default_spacing;
                s.signature = signature;
            });

            let pw = scale.width;
            let dpr = window.scale_factor();
            let snap = |v: f32| (v * dpr).round() / dpr;
            let half = |w: f32| (w * dpr / 2.).floor() / dpr;

            let mut volumes = Vec::new();
            if self.show_volume {
                let max_volume = bars[first..=last_i].iter().map(|b| b.volume).fold(0., f64::max);
                if max_volume > 0. {
                    let vs = PriceScale::new(0., max_volume, ph, (0.76, 0.02), 1.);
                    let column = scale::column_width(scale.spacing, dpr) / dpr;
                    let base = snap(vs.y(0.));
                    for (i, bar) in bars.iter().enumerate().take(last_i + 1).skip(first) {
                        let x = snap(scale.x(i as f32)) - half(column);
                        let top = snap(vs.y(bar.volume));
                        volumes.push(Rect {
                            x,
                            y: top,
                            w: column,
                            h: (base - top).max(1. / dpr),
                            color: if bar.close >= bar.open {
                                pal.up_volume
                            } else {
                                pal.down_volume
                            },
                        });
                    }
                }
            }

            let body = scale::candle_width(scale.spacing, dpr) / dpr;
            let wick = dpr.floor().max(1.) / dpr;
            let mut candles = Vec::new();
            for (i, bar) in bars.iter().enumerate().take(last_i + 1).skip(first) {
                let center = snap(scale.x(i as f32));
                let color = if bar.close >= bar.open { pal.up } else { pal.down };
                let (high, low) = (snap(prices.y(bar.high)), snap(prices.y(bar.low)));
                candles.push(Rect {
                    x: center - half(wick),
                    y: high,
                    w: wick,
                    h: (low - high).max(1. / dpr),
                    color,
                });
                let top = snap(prices.y(bar.open.max(bar.close)));
                let bottom = snap(prices.y(bar.open.min(bar.close)));
                candles.push(Rect {
                    x: center - half(body),
                    y: top,
                    w: body,
                    h: (bottom - top).max(1. / dpr),
                    color,
                });
            }

            let line_color = if last.close < last.open { pal.down } else { pal.up };
            let last_y = prices.y(last.close);
            let in_pane = |y: f32| (0. ..=ph).contains(&y);

            let weights = scale::weights(&bars);
            let per_mark = (TIME_LABEL_WIDTH / scale.spacing).ceil().max(1.) as usize;
            let visible_marks: Vec<(usize, u8)> = scale::time_marks(&weights, per_mark)
                .into_iter()
                .filter(|(index, _)| (first..=last_i).contains(index))
                .collect();
            let max_weight = visible_marks.iter().map(|m| m.1).max().unwrap_or(0);
            let time_labels = visible_marks
                .iter()
                .map(|&(index, w)| {
                    (
                        scale.x(index as f32),
                        time_label(bars[index].time_ms, w, self.time_visible, locale),
                        w == max_weight,
                    )
                })
                .collect();

            let cross = cross.filter(|_| can_show).map(|c| {
                let in_data = (0..n as i64).contains(&c.index);
                let (x, y) = match c.at {
                    CrossAt::Pointer(_, y) => (scale.x(c.index as f32), y),
                    CrossAt::Close if in_data => (scale.x(c.index as f32), prices.y(bars[c.index as usize].close)),
                    CrossAt::Close => (scale.x(c.index as f32), last_y),
                };
                CrossScene {
                    x: snap(x),
                    y: snap(y),
                    time: in_data
                        .then(|| data::crosshair_date(bars[c.index as usize].time_ms, self.time_visible, locale)),
                    price: price(prices.price(y)),
                }
            });

            let grid = self.show_grid;
            Scene {
                pw,
                ph,
                axis_w,
                grid_x: if grid {
                    visible_marks.iter().map(|(i, _)| snap(scale.x(*i as f32))).collect()
                } else {
                    Vec::new()
                },
                grid_y: if grid {
                    marks.iter().map(|m| snap(prices.y(*m))).collect()
                } else {
                    Vec::new()
                },
                volumes,
                candles,
                previous_close: (self.show_previous_close && n > 1).then(|| snap(prices.y(bars[n - 2].close))),
                price_line: Some((snap(last_y), line_color)),
                price_labels: marks.iter().map(|m| prices.y(*m)).zip(labels).collect(),
                last_label: in_pane(last_y).then_some((last_y, last_text, line_color)),
                time_labels,
                cross,
            }
        });

        /* hover readout: under the pointer, or on the close the keys moved to */
        let hover: Option<(usize, f32, f32)> = state.read(cx).cross.filter(|_| can_show).and_then(|c| {
            let index = usize::try_from(c.index).ok().filter(|i| *i < n)?;
            match c.at {
                CrossAt::Pointer(x, y) => Some((index, x, y)),
                CrossAt::Close => {
                    let cross = scene.as_ref()?.cross.as_ref()?;
                    Some((index, cross.x, cross.y))
                }
            }
        });

        let last_bar = bars.last();
        let previous_bar = (n > 1).then(|| &bars[n - 2]);
        let change = match (last_bar, previous_bar) {
            (Some(last), Some(previous)) => last.close - previous.close,
            _ => 0.,
        };
        let change_pct = match (last_bar, previous_bar) {
            (Some(_), Some(previous)) if previous.close != 0. => change / previous.close * 100.,
            _ => 0.,
        };
        let readout = hover.map(|(i, ..)| &bars[i]).or(last_bar);
        let direction = |bar: Option<&Prepared>| match bar {
            Some(bar) if bar.close > bar.open => pal.up,
            Some(bar) if bar.close < bar.open => pal.down,
            _ => pal.muted,
        };

        /* header */
        let ticker: String = self
            .symbol
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        let ticker = if ticker.is_empty() { "—".to_string() } else { ticker };
        let price_margins =
            text::baseline_margins([text::baseline(price_size, price_size), text::baseline(11.5, 17.25)]);
        // `ring-1` as a line around the box: a GPUI box shadow would also paint under it.
        let ring = |radius: Pixels, color: Hsla| focus::outline(radius, 1., 0., color);
        let timeframe = state.read(cx).timeframe.clone();
        let reset_hover = state.read(cx).reset_hover;
        // `focus-visible:ring-2 focus-visible:ring-[var(--cc-border-strong)]`
        let button_ring = chart::Ring::Outside(2., pal.border_strong);
        let reset_focus = keyed_focus(window, cx, key(&id, "reset-focus"), true);
        let reset_visible = focus::is_focus_visible(&reset_focus, window, cx);
        let frame_buttons = self.timeframes.iter().enumerate().map(|(i, frame)| {
            let active = frame.label == timeframe;
            let t = motion::animate(
                window,
                cx,
                key_at(&id, "frame", i),
                if active { 1. } else { 0. },
                Tween::tailwind(0.15),
            );
            let (click_state, label, frames) = (state.clone(), frame.label.clone(), timeframes.clone());
            let hover_ground = pal.hover;
            let frame_focus = window
                .use_keyed_state(key_at(&id, "frame-focus", i), cx, |_, cx| {
                    cx.focus_handle().tab_stop(true)
                })
                .read(cx)
                .clone();
            let frame_visible = focus::is_focus_visible(&frame_focus, window, cx);
            div()
                .tw_tabular_nums()
                .id(key_at(&id, "frame-button", i))
                .track_focus(&frame_focus)
                .relative()
                .flex()
                .flex_none()
                .h_7()
                .items_center()
                .rounded(theme.rounded_md())
                .px_2()
                .text_size(px(10.5))
                .font_weight(FontWeight::MEDIUM)
                .bg(pal.raised.opacity(t))
                .text_color(motion::mix_css(pal.muted, pal.text, t))
                .hover(move |style| style.bg(hover_ground))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(theme.rounded_md())
                        .border_1()
                        .border_color(pal.border.opacity(t)),
                )
                .child(frame.label.clone())
                .children(chart::focus_outlines(
                    frame_visible,
                    theme.rounded_md(),
                    Some(button_ring),
                    1.,
                    &theme,
                ))
                .on_click(move |_, _, cx| {
                    click_state.update(cx, |s, cx| {
                        s.timeframe = label.clone();
                        if let Some(scale) = s.scale.as_mut() {
                            apply_timeframe(scale, &frames, &label);
                        }
                        cx.notify();
                    })
                })
        });
        let (reset_state, reset_hover_state, reset_frames) = (state.clone(), state.clone(), timeframes.clone());
        let reset = div()
            .id(key(&id, "reset"))
            .track_focus(&reset_focus)
            .relative()
            .flex()
            .size_7()
            .items_center()
            .justify_center()
            .rounded(theme.rounded_md())
            .bg(if reset_hover {
                pal.hover
            } else {
                gpui::transparent_black()
            })
            .child(glyph(Glyph::Reset, 14., if reset_hover { pal.text } else { pal.muted }))
            .children(chart::focus_outlines(
                reset_visible,
                theme.rounded_md(),
                Some(button_ring),
                1.,
                &theme,
            ))
            .on_hover(move |hovered, _, cx| {
                reset_hover_state.update(cx, |s, cx| {
                    s.reset_hover = *hovered;
                    cx.notify();
                })
            })
            .on_click(move |_, _, cx| {
                reset_state.update(cx, |s, cx| {
                    let Some(scale) = s.scale.as_mut() else {
                        return;
                    };
                    scale.fit();
                    let n = scale.n;
                    s.timeframe = reset_frames
                        .iter()
                        .find(|f| f.bars.is_none_or(|bars| bars >= n))
                        .map(|f| f.label.clone())
                        .unwrap_or_default();
                    cx.notify();
                })
            });
        let header = div()
            .flex()
            .flex_wrap()
            .items_start()
            .justify_between()
            .gap_x_4()
            .gap_y_3()
            .px(pad)
            .pt(pad)
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap_2p5()
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .size_8()
                            .items_center()
                            .justify_center()
                            .rounded(px(10.))
                            .bg(pal.raised)
                            .text_size(px(10.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.text)
                            .relative()
                            // `tracking-[0.04em]`
                            .child(text::tracked(&ticker, 10., 0.04))
                            .child(ring(px(10.), pal.border)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(13.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .line_height(relative(1.25))
                                            .child(text::TrackedText::new(self.symbol.clone(), -0.01).truncate()),
                                    )
                                    .children((!self.exchange.is_empty()).then(|| {
                                        div()
                                            .flex_none()
                                            .rounded(px(4.))
                                            .px_1()
                                            .py(px(1.))
                                            .text_size(px(8.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(pal.muted)
                                            .relative()
                                            // `tracking-[0.08em]`
                                            .child(text::tracked(&self.exchange.to_uppercase(), 8.5, 0.08))
                                            .child(ring(px(4.), pal.border))
                                    })),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(11.))
                                    .line_height(relative(1.25))
                                    .text_color(pal.muted)
                                    .child(TruncatedText::new(self.name.clone())),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .min_w_0()
                    .items_center()
                    .gap_1()
                    .children(
                        (!self.timeframes.is_empty())
                            .then(|| div().flex().items_center().gap_0p5().children(frame_buttons)),
                    )
                    .child(div().mx_0p5().h_4().w(px(1.)).bg(pal.border))
                    .child(reset),
            );

        /* price summary */
        let change_label = if last_bar.is_some() {
            format!(
                "{}{} ({}%)",
                if change >= 0. { "+" } else { "−" },
                price(change.abs()),
                chart::to_fixed(change_pct.abs(), 2)
            )
        } else {
            labels.no_data.to_string()
        };
        let as_of = match last_bar {
            Some(bar) => {
                let mut text = labels.as_of.replace("{date}", &data::short_date(bar.time_ms, locale));
                if bar.volume > 0. {
                    text.push_str(&labels.as_of_volume.replace("{volume}", &volume(bar.volume)));
                }
                text
            }
            None => labels.waiting.to_string(),
        };
        let item = |letter: &'static str, value: String, color: Hsla| {
            div()
                .flex()
                .child(letter)
                .child(div().ml(px(4.6)).text_color(color).child(value))
        };
        let summary = div()
            .flex()
            .flex_wrap()
            .items_end()
            .justify_between()
            .gap_x_5()
            .gap_y_2()
            // `px-4 sm:px-5`
            .px(pad)
            .pb_3()
            .pt_3()
            .child(
                div()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_start()
                            .gap_x_2()
                            .gap_y_1()
                            .child(
                                div()
                                    .tw_tabular_nums()
                                    .mt(price_margins[0])
                                    .text_size(px(price_size))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .line_height(relative(1.))
                                    // `tracking-[-0.03em]`
                                    .child(text::tracked(
                                        &last_bar.map_or("—".to_string(), |bar| price(bar.close)),
                                        price_size,
                                        -0.03,
                                    )),
                            )
                            .child(
                                div()
                                    .tw_tabular_nums()
                                    .mt(price_margins[1])
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if change > 0. {
                                        pal.up
                                    } else if change < 0. {
                                        pal.down
                                    } else {
                                        pal.muted
                                    })
                                    .child(change_label),
                            ),
                    )
                    .child(div().mt_1p5().text_size(px(10.5)).text_color(pal.muted).child(as_of)),
            )
            .child(
                div()
                    .tw_tabular_nums()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x_3()
                    .gap_y_1()
                    .pb_0p5()
                    .text_size(px(10.))
                    .text_color(pal.muted)
                    .children(match readout {
                        Some(bar) => {
                            let mut items = vec![
                                item("O", price(bar.open), pal.text),
                                item("H", price(bar.high), pal.text),
                                item("L", price(bar.low), pal.text),
                                item("C", price(bar.close), direction(Some(bar))),
                            ];
                            // `hidden sm:block`
                            if !self.compact {
                                items.push(item("V", volume(bar.volume), pal.text));
                            }
                            items
                        }
                        None => vec![div().child(labels.no_readout.clone())],
                    }),
            );

        /* plot */
        let tooltip_opacity = motion::animate(
            window,
            cx,
            key(&id, "tooltip"),
            if hover.is_some() && can_show { 1. } else { 0. },
            Tween::tailwind(0.1),
        );
        let tooltip = {
            let (left, top) = match hover {
                Some((_, x, y)) => (
                    (x + 16.).clamp(8., (width - TOOLTIP_W - 8.).max(8.)),
                    (if y + TOOLTIP_H + 20. > height {
                        y - TOOLTIP_H - 14.
                    } else {
                        y + 14.
                    })
                    .clamp(8., (height - TOOLTIP_H - 8.).max(8.)),
                ),
                None => (0., 0.),
            };
            let content = hover.map(|(index, ..)| {
                let bar = &bars[index];
                let change = (index > 0 && bars[index - 1].close != 0.)
                    .then(|| (bar.close - bars[index - 1].close) / bars[index - 1].close * 100.);
                let row = |label: SharedString, value: String| {
                    div()
                        .flex()
                        .items_baseline()
                        .justify_between()
                        .gap_2()
                        .child(div().text_color(pal.muted).child(label))
                        .child(div().font_weight(FontWeight::MEDIUM).text_color(pal.text).child(value))
                };
                div()
                    .child(
                        div()
                            .mb_1p5()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(pal.muted)
                                    .child(data::tooltip_date(bar.time_ms, self.time_visible, locale)),
                            )
                            .children(change.map(|change| {
                                let color = if change >= 0. { pal.up } else { pal.down };
                                div()
                                    .tw_tabular_nums()
                                    .rounded(px(4.))
                                    .px_1()
                                    .py(px(1.))
                                    .text_size(px(9.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(color)
                                    .bg(with_alpha(color, 0.12))
                                    .child(format!(
                                        "{}{}%",
                                        if change >= 0. { "+" } else { "" },
                                        chart::to_fixed(change, 2)
                                    ))
                            })),
                    )
                    .child(
                        div()
                            .tw_tabular_nums()
                            .grid()
                            .grid_cols(2)
                            .gap_x_3()
                            .gap_y_1()
                            .text_size(px(10.5))
                            .child(row(labels.open.clone(), price(bar.open)))
                            .child(row(labels.high.clone(), price(bar.high)))
                            .child(row(labels.low.clone(), price(bar.low)))
                            .child(row(labels.close.clone(), price(bar.close))),
                    )
                    .child(
                        div()
                            .tw_tabular_nums()
                            .mt_1p5()
                            .flex()
                            .items_baseline()
                            .justify_between()
                            .gap_2()
                            .border_t_1()
                            .border_color(pal.border)
                            .pt_1p5()
                            .text_size(px(10.5))
                            .child(div().text_color(pal.muted).child(labels.volume.clone()))
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(pal.text)
                                    .child(volume(bar.volume)),
                            ),
                    )
            });
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(TOOLTIP_W))
                .rounded(theme.rounded_xl())
                .border_1()
                .border_color(pal.border)
                .bg(pal.tooltip)
                .px_3()
                .py_2p5()
                .shadow(vec![shadow(0., 12., 32., -12., chart::black(0.28))])
                .opacity(tooltip_opacity)
                .children(content)
        };

        let plot_canvas = scene.map(|scene| {
            let (move_state, down_state, up_state, wheel_state) =
                (state.clone(), state.clone(), state.clone(), state.clone());
            let paint_state = state.clone();
            let bars = bars.clone();
            let on_cross = on_cross.clone();
            let axis_text = TextStyle::new(cx, 10., pal.muted);
            let label_text = TextStyle::new(cx, 10., chart::hex(0xffffff));
            let (grid_color, crosshair_color, label_bg, muted) = (pal.grid, pal.crosshair, pal.label, pal.muted);
            canvas(
                move |bounds, window, _| {
                    let o = bounds.origin;
                    let rect = |x: f32, y: f32, w: f32, h: f32| {
                        gpui::Bounds::new(point(o.x + px(x), o.y + px(y)), size(px(w.max(0.)), px(h.max(0.))))
                    };
                    Rc::new(Hitboxes {
                        pane: window.insert_hitbox(rect(0., 0., scene.pw, scene.ph), HitboxBehavior::Normal),
                        price: window.insert_hitbox(rect(scene.pw, 0., scene.axis_w, scene.ph), HitboxBehavior::Normal),
                        time: window.insert_hitbox(rect(0., scene.ph, scene.pw, TIME_AXIS_H), HitboxBehavior::Normal),
                    })
                },
                move |bounds, hit: Rc<Hitboxes>, window, cx| {
                    let o = bounds.origin;
                    let (pw, ph) = (scene.pw, scene.ph);
                    let pane = gpui::Bounds::new(o, size(px(pw), px(ph)));
                    window.with_content_mask(Some(ContentMask { bounds: pane }), |window| {
                        for x in &scene.grid_x {
                            chart::rect(window, o, *x - 0.5, 0., 1., ph, 0., grid_color);
                        }
                        for y in &scene.grid_y {
                            chart::rect(window, o, 0., *y - 0.5, pw, 1., 0., grid_color);
                        }
                        for r in scene.volumes.iter().chain(&scene.candles) {
                            chart::rect(window, o, r.x, r.y, r.w, r.h, 0., r.color);
                        }
                        if let Some(y) = scene.previous_close {
                            chart::dashed_line(window, o, (0., y), (pw, y), 1., &[2., 2.], muted);
                        }
                        if let Some((y, color)) = scene.price_line {
                            chart::dashed_line(window, o, (0., y), (pw, y), 1., &[1., 1.], color);
                        }
                        if let Some(c) = &scene.cross {
                            chart::dashed_line(window, o, (c.x, 0.), (c.x, ph), 1., &[2., 2.], crosshair_color);
                            chart::dashed_line(window, o, (0., c.y), (pw, c.y), 1., &[2., 2.], crosshair_color);
                        }
                    });
                    // The price axis.
                    let label_w = scene.axis_w - 4.5;
                    for (y, label) in &scene.price_labels {
                        chart::text(
                            window,
                            cx,
                            o,
                            (pw + 10., y + 3.6),
                            label,
                            Anchor::Start,
                            Baseline::Alphabetic,
                            &axis_text,
                        );
                    }
                    if let Some((y, text, color)) = &scene.last_label {
                        paint_right_label(window, o, (pw, y - 7., label_w, 14.), *color);
                        let style = label_text.clone().color(contrast(*color));
                        chart::text(
                            window,
                            cx,
                            o,
                            (pw + 10., y + 3.6),
                            text,
                            Anchor::Start,
                            Baseline::Alphabetic,
                            &style,
                        );
                    }
                    // The time axis.
                    let axis = gpui::Bounds::new(point(o.x, o.y + px(ph)), size(px(pw), px(TIME_AXIS_H)));
                    window.with_content_mask(Some(ContentMask { bounds: axis }), |window| {
                        for (x, label, bold) in &scene.time_labels {
                            let style = if *bold {
                                axis_text.clone().weight(FontWeight::BOLD)
                            } else {
                                axis_text.clone()
                            };
                            chart::text(
                                window,
                                cx,
                                o,
                                (*x, ph + 17.),
                                label,
                                Anchor::Middle,
                                Baseline::Alphabetic,
                                &style,
                            );
                        }
                        if let Some(CrossScene {
                            x, time: Some(time), ..
                        }) = &scene.cross
                        {
                            let w = chart::text_width(window, time, &label_text) + 18.;
                            let left = (x - w / 2.).clamp(0., (pw - w).max(0.));
                            chart::rect(window, o, left, ph, w, 21., 0., label_bg);
                            let style = label_text.clone().color(contrast(label_bg));
                            chart::text(
                                window,
                                cx,
                                o,
                                (left + w / 2., ph + 17.5),
                                time,
                                Anchor::Middle,
                                Baseline::Alphabetic,
                                &style,
                            );
                        }
                    });
                    if let Some(c) = &scene.cross {
                        let y = c.y.clamp(9., (ph - 9.).max(9.));
                        paint_right_label(window, o, (pw, y - 9., label_w, 18.), label_bg);
                        let style = label_text.clone().color(contrast(label_bg));
                        chart::text(
                            window,
                            cx,
                            o,
                            (pw + 10., y + 3.6),
                            &c.price,
                            Anchor::Start,
                            Baseline::Alphabetic,
                            &style,
                        );
                    }

                    window.set_cursor_style(CursorStyle::ResizeLeftRight, &hit.time);
                    if matches!(paint_state.read(cx).drag, Some(Drag::Pan { .. })) {
                        window.set_cursor_style(CursorStyle::ClosedHand, &hit.pane);
                    }

                    let local = move |p: Point<Pixels>| (f32::from(p.x - o.x), f32::from(p.y - o.y));
                    let move_hit = hit.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble {
                            return;
                        }
                        let (x, y) = local(event.position);
                        let over_pane = move_hit.pane.is_hovered(window);
                        let mut report: Option<Option<CandlestickBar>> = None;
                        move_state.update(cx, |s, cx| {
                            let mut changed = false;
                            if let (Some(drag), Some(scale)) = (s.drag, s.scale.as_mut()) {
                                if event.pressed_button == Some(MouseButton::Left) {
                                    match drag {
                                        Drag::Pan { x: start, offset } => scale.pan(start, offset, x),
                                        Drag::Stretch { x: start, spacing } => scale.stretch(start, spacing, x),
                                    }
                                    changed = true;
                                } else {
                                    s.drag = None;
                                }
                            }
                            if over_pane && can_show {
                                if let Some(scale) = s.scale {
                                    let index = scale.index(x);
                                    s.cross = Some(Cross {
                                        index,
                                        at: CrossAt::Pointer(x, y),
                                    });
                                    changed = true;
                                    report = Some(
                                        usize::try_from(index)
                                            .ok()
                                            .and_then(|i| bars.get(i))
                                            .map(|bar| bar.source.clone()),
                                    );
                                }
                            } else if matches!(
                                s.cross,
                                Some(Cross {
                                    at: CrossAt::Pointer(..),
                                    ..
                                })
                            ) {
                                s.cross = None;
                                changed = true;
                                report = Some(None);
                            }
                            if changed {
                                cx.notify();
                            }
                        });
                        if let (Some(bar), Some(handler)) = (report, &on_cross) {
                            handler(&bar, window, cx);
                        }
                    });
                    let down_hit = hit.clone();
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                            return;
                        }
                        let (in_pane, in_time) = (down_hit.pane.is_hovered(window), down_hit.time.is_hovered(window));
                        if !in_pane && !in_time && !down_hit.price.is_hovered(window) {
                            return;
                        }
                        let (x, _) = local(event.position);
                        down_state.update(cx, |s, cx| {
                            let restore = s.default_spacing;
                            let Some(scale) = s.scale.as_mut() else {
                                return;
                            };
                            if event.click_count == 2 && in_time {
                                scale.restore(restore);
                                cx.notify();
                                return;
                            }
                            s.drag = if in_pane {
                                Some(Drag::Pan {
                                    x,
                                    offset: scale.right_offset,
                                })
                            } else if in_time {
                                Some(Drag::Stretch {
                                    x,
                                    spacing: scale.spacing,
                                })
                            } else {
                                None
                            };
                            cx.notify();
                        });
                    });
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                            up_state.update(cx, |s, cx| {
                                if s.drag.take().is_some() {
                                    cx.notify();
                                }
                            });
                        }
                    });
                    let wheel_hit = hit.clone();
                    window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble
                            || !(wheel_hit.pane.is_hovered(window)
                                || wheel_hit.price.is_hovered(window)
                                || wheel_hit.time.is_hovered(window))
                        {
                            return;
                        }
                        // The browser's `deltaY` is the other way round from GPUI's.
                        let delta = f32::from(event.delta.pixel_delta(px(32.), window.viewport_size()).y) / 100.;
                        if delta == 0. {
                            return;
                        }
                        let zoom = delta.signum() * delta.abs().min(1.);
                        let (x, _) = local(event.position);
                        wheel_state.update(cx, |s, cx| {
                            if let Some(scale) = s.scale.as_mut() {
                                scale.zoom(x, zoom);
                                cx.notify();
                            }
                        });
                        cx.stop_propagation();
                    });
                },
            )
            .absolute()
            .inset_0()
        });

        let overlay = || {
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .bg(pal.surface)
                .occlude()
        };
        let notice = |glyph_kind: Glyph, title: SharedString, message: SharedString| {
            overlay()
                .gap_2()
                .px_6()
                .text_center()
                .child(
                    div()
                        .flex()
                        .size_9()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(pal.raised)
                        .relative()
                        .child(glyph(glyph_kind, 20., pal.muted))
                        .child(ring(px(18.), pal.border)),
                )
                .child(
                    div()
                        .mt_1()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(pal.text)
                        .child(title),
                )
                .child(
                    div()
                        .max_w(px(280.))
                        .text_size(px(10.5))
                        .line_height(relative(1.625))
                        .text_color(pal.muted)
                        .child(message),
                )
        };
        let loading = self.loading.then(|| {
            let t = chart::elapsed(window, cx, key(&id, "pulse"));
            window.request_animation_frame();
            // `animate-pulse`: 1 → 0.5 → 1 over 2s, each half on cubic-bezier(0.4, 0, 0.6, 1).
            let phase = (t % 2.) / 2.;
            let ease = Easing::CubicBezier(0.4, 0., 0.6, 1.);
            let pulse = if phase < 0.5 {
                1. - 0.5 * ease.apply(phase / 0.5)
            } else {
                0.5 + 0.5 * ease.apply((phase - 0.5) / 0.5)
            };
            overlay()
                .gap_4()
                .child(
                    div().flex().h_24().items_end().gap_1().opacity(0.3 * pulse).children(
                        LOADING_BARS
                            .iter()
                            .map(|bar| div().w_1p5().h(px(96. * bar / 100.)).rounded(px(2.)).bg(pal.muted)),
                    ),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(pal.muted)
                        .child(labels.loading.clone()),
                )
        });
        let error = (!self.loading).then(|| self.error.clone()).flatten().map(|message| {
            let retry = self.on_retry.clone().map(|handler| {
                let hover_ground = pal.hover;
                let retry_focus = keyed_focus(window, cx, key(&id, "retry-focus"), true);
                let retry_visible = focus::is_focus_visible(&retry_focus, window, cx);
                div()
                    .id(key(&id, "retry"))
                    .track_focus(&retry_focus)
                    .relative()
                    .mt_1p5()
                    .flex()
                    .h_7()
                    .items_center()
                    .gap_1p5()
                    .rounded(theme.rounded_md())
                    .bg(pal.raised)
                    .px_2p5()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(pal.text)
                    .hover(move |style| style.bg(hover_ground))
                    .child(glyph(Glyph::Refresh, 14., pal.text))
                    .child(labels.retry.clone())
                    // `ring-1`, which `focus-visible:ring-2` takes the place of.
                    .children((!retry_visible).then(|| ring(theme.rounded_md(), pal.border)))
                    .children(chart::focus_outlines(
                        retry_visible,
                        theme.rounded_md(),
                        Some(button_ring),
                        1.,
                        &theme,
                    ))
                    .on_click(move |_, window, cx| handler(window, cx))
            });
            notice(Glyph::Alert, labels.error.clone(), message).children(retry)
        });
        let empty = (!self.loading && self.error.is_none() && n == 0)
            .then(|| notice(Glyph::Chart, labels.empty.clone(), labels.empty_message.clone()));

        let key_state = state.clone();
        let (key_bars, key_cross) = (bars.clone(), on_cross.clone());
        let focus = state.read(cx).focus.clone();
        let key_focus = focus.clone();
        let plot_visible = focus::is_focus_visible(&focus, window, cx);
        let plot = div()
            .id(key(&id, "plot"))
            .relative()
            .h(px(height))
            .border_t_1()
            .border_color(pal.border)
            // `tabIndex={canShowPlot ? 0 : -1}`: a click focuses it either way.
            .track_focus(&focus.clone().tab_stop(can_show))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(size_state.probe())
                    .children(plot_canvas),
            )
            .child(tooltip)
            .children(loading)
            .children(error)
            .children(empty)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                chart::key_pressed(event, &key_focus, window, cx);
                if focus::modified_move(&event.keystroke) {
                    return;
                }
                if !can_show {
                    return;
                }
                let mut report: Option<Option<CandlestickBar>> = None;
                key_state.update(cx, |s, cx| {
                    let Some(scale) = s.scale else {
                        return;
                    };
                    let last = n as i64 - 1;
                    let (from, to) = scale.range();
                    let (mut first, mut last_visible) =
                        ((from.ceil() as i64).clamp(0, last), (to.floor() as i64).clamp(0, last));
                    if first > last_visible {
                        first = 0;
                        last_visible = last;
                    }
                    let current = s.cross.map(|c| c.index).filter(|i| (0..n as i64).contains(i));
                    let next = current.unwrap_or(last_visible);
                    let next = match event.keystroke.key.as_str() {
                        "right" => (next + 1).clamp(first, last_visible),
                        "left" => (next - 1).clamp(first, last_visible),
                        "home" => first,
                        "end" => last_visible,
                        "escape" => {
                            s.cross = None;
                            report = Some(None);
                            cx.notify();
                            return;
                        }
                        _ => return,
                    };
                    s.cross = Some(Cross {
                        index: next,
                        at: CrossAt::Close,
                    });
                    report = Some(Some(key_bars[next as usize].source.clone()));
                    cx.notify();
                });
                if let (Some(bar), Some(handler)) = (report, &key_cross) {
                    cx.stop_propagation();
                    handler(&bar, window, cx);
                }
            })
            // `focus-visible:ring-inset` is painted under lightweight-charts' canvas, whose ground is the surface, so
            // only the page's outline shows (on easyui.site too). The section clips its sides.
            .children(chart::focus_outlines(plot_visible, px(0.), None, 1., &theme));

        let text_color = pal.text;
        let link_focus = keyed_focus(window, cx, key(&id, "link-focus"), true);
        let link_visible = focus::is_focus_visible(&link_focus, window, cx);
        let footer = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_x_4()
            .gap_y_1()
            .border_t_1()
            .border_color(pal.border)
            .px(pad)
            .py_2()
            .text_size(px(9.5))
            .text_color(pal.muted)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x_1p5()
                    .child(labels.hints[0].clone())
                    .child("·")
                    .child(labels.hints[1].clone())
                    .child("·")
                    // `hidden sm:inline`, after a dot that stays.
                    .children((!self.compact).then(|| labels.hints[2].clone())),
            )
            .child(
                // An `<a href>`: a tab stop, opened by Enter (Space does not follow a link).
                div()
                    .tw_tabular_nums()
                    .id(key(&id, "attribution"))
                    .track_focus(&link_focus)
                    .relative()
                    .cursor_pointer()
                    .hover(move |style| style.text_color(text_color))
                    .child("Charts by TradingView")
                    .children(chart::focus_outlines(link_visible, px(0.), None, 1., &theme))
                    // A link follows Enter, and not Space.
                    .on_click(|event, _, cx| {
                        if crate::focus::clicked_by(event, KeyboardButton::Enter) {
                            cx.open_url("https://www.tradingview.com/");
                        }
                    }),
            );

        div()
            .relative()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .rounded(px(20.))
            .bg(pal.surface)
            .font_family(theme.font_sans.clone())
            .text_color(pal.text)
            .line_height(relative(1.5))
            .shadow(pal.shadow.clone())
            .child(header)
            .child(summary)
            .child(plot)
            .child(footer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_labels_name_the_step() {
        let ms = chart::days_from_civil(2026, 9, 1) as f64 * 86_400_000.;
        let (en, ja) = (CandlestickLocale::EnUs, CandlestickLocale::JaJp);
        assert_eq!(time_label(ms, weight::YEAR, false, en), "2026");
        assert_eq!(time_label(ms, weight::MONTH, false, en), "Sep");
        assert_eq!(time_label(ms, weight::DAY, false, en), "1");
        assert_eq!(time_label(ms, weight::YEAR, false, ja), "2026年");
        assert_eq!(time_label(ms, weight::MONTH, false, ja), "9月");
        assert_eq!(time_label(ms, weight::DAY, false, ja), "1日");
        assert_eq!(time_label(ms + 9.5 * 3_600_000., 0, true, ja), "09:30");
    }

    #[test]
    fn labels_on_light_grounds_are_black() {
        assert_eq!(contrast(chart::hex(0xf4f4f5)), chart::hex(0x000000));
        assert_eq!(contrast(chart::hex(0x3f3f46)), chart::hex(0xffffff));
        assert_eq!(contrast(chart::hex(0x22c55e)), chart::hex(0xffffff));
    }

    #[test]
    fn shortcuts_show_their_bars() {
        let mut scale = TimeScale {
            spacing: 8.,
            right_offset: RIGHT_OFFSET,
            width: 728.,
            n: 420,
        };
        let frames = default_candlestick_timeframes();
        apply_timeframe(&mut scale, &frames, "1M");
        assert!((scale.spacing - 728. / 22.).abs() < 1e-3);
        apply_timeframe(&mut scale, &frames, "All");
        assert_eq!(scale.right_offset, RIGHT_OFFSET);
    }
}
