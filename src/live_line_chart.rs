//! EasyUI's Live Line Chart (<https://easyui.site/components/live-line-chart>).
//!
//! # EasyUI との違い
//!
//! - `source(push)` returns a cleanup function in EasyUI; here it gets a [`LivePush`] and returns the [`Task`] that
//!   feeds it, which is dropped (and so stopped) when the chart goes away.
//! - The line is drawn on GPUI's `canvas` each frame, as EasyUI draws it with `requestAnimationFrame` straight into
//!   the SVG. It keeps drawing while the window is open: there is no `IntersectionObserver` or page visibility to
//!   stop it.
//! - Nothing is drawn where the line's head would be until two readings have arrived (EasyUI leaves the dot at the
//!   top left corner).
//! - The readout's `tracking-[-0.035em]`: GPUI has no letter spacing, so it is drawn by `text::TrackedText`, which paints each glyph after the spacing of the characters before it. The unit is put on the value's
//!   baseline with a top margin: GPUI's text gives taffy no baseline.
//! - The pause button's `active:scale-[0.97]` is left out: GPUI has no transform.
//! - `role="img"`, `ariaLabel`, `aria-pressed`, the live region and `className` are left out: EGPUI fills no
//!   accessibility tree.
//! - `prefers-reduced-motion` is not read.

use std::rc::Rc;
use web_time::{Instant, SystemTime, UNIX_EPOCH};

use gpui::{
    App, ContentMask, ElementId, FontWeight, Hsla, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Task,
    WeakEntity, Window, canvas, div, linear_color_stop, linear_gradient, point, prelude::*, px, relative,
};

use crate::chart::{
    self, Anchor, Baseline, Frame, TextStyle, TimestampedPoint, Tooltip, card_ground, chart_color, key, muted, pct_text,
};
use crate::focus::{self, keyed_focus};
use crate::layout::Measured;
use crate::motion::Tween;
use crate::motion::{self, Easing};
use crate::tailwind::TailwindText;
use crate::tailwind::{
    AMBER_400, EMERALD_400, EMERALD_500, NEUTRAL_50, NEUTRAL_300, NEUTRAL_600, NEUTRAL_900, ROSE_500,
};
use crate::text;
use crate::theme::ActiveTheme;

type Format = Rc<dyn Fn(f64) -> String>;
type Source = Box<dyn FnOnce(LivePush, &mut Window, &mut App) -> Option<Task<()>>>;

/// Hands readings to a [`LiveLineChart`]: what its `source` gets.
#[derive(Clone)]
pub struct LivePush {
    state: WeakEntity<LiveState>,
}

impl LivePush {
    /// Adds a reading of `value`, taken at `time` (milliseconds since the epoch; now by default).
    pub fn push(&self, value: f64, time: Option<f64>, cx: &mut App) {
        let _ = self.state.update(cx, |state, cx| {
            state.push(value, time);
            cx.notify();
        });
    }
}

/// A real-time line that scrolls from right to left. Hovering pauses it, and shows the value under the pointer.
///
/// ```no_run
/// use egpui::LiveLineChart;
/// use std::time::Duration;
/// # fn view() -> impl gpui::IntoElement {
/// LiveLineChart::new("rps").unit("req/s").source(|push, _, cx| {
///     Some(cx.spawn(async move |cx| loop {
///         cx.background_executor().timer(Duration::from_secs(1)).await;
///         let _ = cx.update(|cx| push.push(1200., None, cx));
///     }))
/// })
/// # }
/// ```
#[derive(IntoElement)]
pub struct LiveLineChart {
    id: ElementId,
    source: Option<Source>,
    initial: Vec<f64>,
    interval_ms: f64,
    window_seconds: f64,
    height: f32,
    color: Hsla,
    unit: SharedString,
    format_value: Format,
    domain: Option<(f64, f64)>,
    show_readout: bool,
}

impl LiveLineChart {
    /// A chart of the last 60 seconds, 220px high, with no feed yet.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            source: None,
            initial: Vec::new(),
            interval_ms: 1000.,
            window_seconds: 60.,
            height: 220.,
            color: chart_color(0),
            unit: SharedString::default(),
            format_value: Rc::new(chart::full_format),
            domain: None,
            show_readout: true,
        }
    }

    /// The feed: called once, when the chart is first drawn, with the [`LivePush`] to hand readings to. The task it
    /// returns is kept until the chart goes away.
    pub fn source(
        mut self,
        source: impl FnOnce(LivePush, &mut Window, &mut App) -> Option<Task<()>> + 'static,
    ) -> Self {
        self.source = Some(Box::new(source));
        self
    }

    /// Readings already known, oldest first, `interval_ms` apart and ending now.
    pub fn initial(mut self, values: Vec<f64>) -> Self {
        self.initial = values;
        self
    }

    /// How often readings arrive, roughly; the line also runs this far behind, so it moves smoothly (1000 by
    /// default).
    pub fn interval_ms(mut self, interval: f64) -> Self {
        self.interval_ms = interval;
        self
    }

    /// The seconds on screen (60 by default).
    pub fn window_seconds(mut self, seconds: f64) -> Self {
        self.window_seconds = seconds.max(1.);
        self
    }

    /// The height of the chart, without the readout.
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// The line's color.
    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = color.into();
        self
    }

    /// The unit after the values (`req/s`).
    pub fn unit(mut self, unit: impl Into<SharedString>) -> Self {
        self.unit = unit.into();
        self
    }

    /// How the values are written (`1,234.5` by default).
    pub fn format_value(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format_value = Rc::new(format);
        self
    }

    /// A fixed y range instead of one that follows the line.
    pub fn domain(mut self, lo: f64, hi: f64) -> Self {
        self.domain = Some((lo, hi));
        self
    }

    /// Whether to show the big current value and the pause button above the chart (by default they are shown).
    pub fn show_readout(mut self, show: bool) -> Self {
        self.show_readout = show;
        self
    }
}

struct LiveState {
    buf: Vec<TimestampedPoint>,
    latest: Option<f64>,
    first: Option<f64>,
    manual_pause: bool,
    hover_x: Option<f32>,
    dirty: bool,
    /// The moment on screen, in milliseconds since the epoch.
    dc: f64,
    last_frame: Instant,
    domain: Option<(f64, f64)>,
    last_labels: Option<Instant>,
    labels: [String; 3],
    _feed: Option<Task<()>>,
}

impl LiveState {
    fn push(&mut self, value: f64, time: Option<f64>) {
        if !value.is_finite() {
            return;
        }
        let mut t = time.unwrap_or_else(now_ms);
        if let Some(last) = self.buf.last()
            && t <= last.t
        {
            t = last.t + 1.;
        }
        self.buf.push(TimestampedPoint { t, v: value });
        if self.buf.len() > 6000 {
            let extra = self.buf.len() - 6000;
            self.buf.drain(..extra);
        }
        self.dirty = true;
        self.latest = Some(value);
        self.first.get_or_insert(value);
    }

    /// Moves the clock on by `dt` milliseconds, catching up with live a little faster after a pause.
    fn advance(&mut self, dt: f64, delay: f64, win: f64, paused: bool) {
        if !paused {
            let target = now_ms() - delay;
            self.dc += dt * (1. + ((target - self.dc) / 2000.).clamp(0., 1.5));
            if self.dc > target || target - self.dc > win {
                self.dc = target;
            }
        }
        let keep = self.dc - win - 5000.;
        let stale = self.buf.iter().skip(1).take_while(|p| p.t < keep).count();
        let stale = stale.min(self.buf.len().saturating_sub(2));
        self.buf.drain(..stale);
    }

    /// Eases the y range toward the extent on screen (or sets the fixed one).
    fn ease_domain(&mut self, dt: f64, win: f64, fixed: Option<(f64, f64)>) -> (f64, f64) {
        if let Some(fixed) = fixed {
            self.domain = Some(fixed);
            return fixed;
        }
        let (min, max) = chart::visible_extent(&self.buf, self.dc, win);
        let spread = (max - min) * 0.16;
        let pad = if spread != 0. && spread.is_finite() {
            spread
        } else {
            1f64.max(max.abs() * 0.05)
        };
        let (lo, hi) = (min - pad, max + pad);
        let domain = match self.domain {
            None => (lo, hi),
            Some((dlo, dhi)) => {
                let k = 1. - (-dt / 1000. * 5.).exp();
                (dlo + (lo - dlo) * k, dhi + (hi - dhi) * k)
            }
        };
        self.domain = Some(domain);
        domain
    }
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0., |d| d.as_secs_f64() * 1000.)
}

const ML: f32 = 46.;
const MT: f32 = 8.;
const MR: f32 = 12.;
const MB: f32 = 22.;

/// What the pointer is over: where, the value there and how long ago it was.
#[derive(Clone, Copy)]
struct Scrub {
    x: f32,
    y: f32,
    v: f64,
    ago: f64,
}

impl RenderOnce for LiveLineChart {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let delay = self.interval_ms;
        let win = self.window_seconds * 1000.;
        let source = self.source.take();
        let initial = std::mem::take(&mut self.initial);
        let interval = self.interval_ms;
        let state = window.use_keyed_state(key(&id, "state"), cx, move |window, cx| {
            let end = now_ms();
            let n = initial.len();
            let buf = initial
                .iter()
                .enumerate()
                .map(|(i, v)| TimestampedPoint {
                    t: end - (n - 1 - i) as f64 * interval,
                    v: *v,
                })
                .collect();
            let push = LivePush {
                state: cx.weak_entity(),
            };
            let feed = source.and_then(|source| source(push, window, cx));
            LiveState {
                buf,
                latest: initial.last().copied(),
                first: initial.first().copied(),
                manual_pause: false,
                hover_x: None,
                dirty: true,
                dc: end - delay,
                last_frame: Instant::now(),
                domain: None,
                last_labels: None,
                labels: Default::default(),
                _feed: feed,
            }
        });
        let size_state = Measured::new(window, cx, key(&id, "size"));
        let measured = size_state.is_measured(cx);
        let width = size_state.width(cx, 640.);
        let height = self.height;
        let iw = (width - ML - MR).max(10.);
        let ih = (height - MT - MB).max(10.);

        // One frame of EasyUI's animation loop.
        let hovering = state.read(cx).hover_x.is_some();
        let paused = state.read(cx).manual_pause || hovering;
        let fixed = self.domain;
        let (frame, labels, scrub) = state.update(cx, |s, _| {
            let now = Instant::now();
            let dt = (now.saturating_duration_since(s.last_frame).as_secs_f64() * 1000.).min(100.);
            s.last_frame = now;
            s.advance(dt, delay, win, paused);
            if s.buf.len() < 2 {
                return (None, s.labels.clone(), None);
            }
            let domain = s.ease_domain(dt, win, fixed);
            let frame = chart::build_frame(&s.buf, s.dc, win, domain, (ML, MT, iw, ih));
            let refresh = s
                .last_labels
                .is_none_or(|t| now.saturating_duration_since(t).as_millis() > 200);
            if refresh || s.dirty {
                s.last_labels = Some(now);
                for (i, label) in s.labels.iter_mut().enumerate() {
                    *label = chart::compact_format(domain.1 - (domain.1 - domain.0) * i as f64 / 2.);
                }
            }
            s.dirty = false;
            let scrub = s.hover_x.and_then(|hx| {
                let x = hx.clamp(ML, ML + iw);
                let t = frame.t_start + ((x - ML) / iw) as f64 * win;
                let v = chart::value_at(&s.buf, t)?;
                let span = if domain.1 - domain.0 == 0. {
                    1.
                } else {
                    domain.1 - domain.0
                };
                let y = MT + ih - ((v - domain.0) / span) as f32 * ih;
                Some(Scrub {
                    x,
                    y,
                    v,
                    ago: ((s.dc - t) / 1000.).max(0.),
                })
            });
            (Some(frame), s.labels.clone(), scrub)
        });
        window.request_animation_frame();

        // The halo around the head: it swells to 3× and fades every 1.6s while live.
        let clock = chart::elapsed(window, cx, key(&id, "clock"));
        let halo = (!paused).then(|| {
            let p = Easing::EASE_OUT.apply((clock % 1.6) / 1.6);
            (motion::lerp(4., 12., p), motion::lerp(0.4, 0., p))
        });
        let scrub_opacity = motion::animate(
            window,
            cx,
            key(&id, "scrub-o"),
            if hovering { 1. } else { 0. },
            Tween::css(0.12),
        );

        let readout = self.show_readout.then(|| {
            let s = state.read(cx);
            let (latest, first) = (s.latest, s.first);
            let manual = s.manual_pause;
            let delta = match (latest, first) {
                (Some(l), Some(f)) if f != 0. => Some((l - f) / f.abs() * 100.),
                _ => None,
            };
            let span = if self.window_seconds >= 120. {
                format!("{} min", chart::js_round(self.window_seconds / 60.))
            } else {
                format!("{}s", self.window_seconds)
            };
            let value_color = chart::pick(&theme, NEUTRAL_900, NEUTRAL_50);
            let readout_margins = text::baseline_margins([text::baseline(32., 32.), text::baseline(13., 13.)]);
            let toggle = state.clone();
            // A `<button>` with `focus` of `chart-primitives`.
            let pause_focus = keyed_focus(window, cx, key(&id, "pause-focus"), true);
            let pause_visible = focus::is_focus_visible(&pause_focus, window, cx);
            // animate-ping: the ring grows to twice its size and fades over the first 3/4 of each second.
            let ping = (!paused).then(|| {
                let p = (clock % 1.).min(0.75) / 0.75;
                let e = Easing::CubicBezier(0., 0., 0.2, 1.).apply(p);
                let size = motion::lerp(8., 16., e);
                div()
                    .absolute()
                    .left(px(4. - size / 2.))
                    .top(px(4. - size / 2.))
                    .size(px(size))
                    .rounded_full()
                    .bg(chart::hex(EMERALD_400).opacity(0.7 * (1. - e)))
            });
            div()
                .mb_3()
                .flex()
                .flex_wrap()
                .items_end()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .min_w_0()
                        .child(
                            // One line of text (`leading-none`): the unit shares the value's baseline.
                            div()
                                .tw_tabular_nums()
                                .flex()
                                .items_start()
                                .text_size(px(32.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .line_height(relative(1.))
                                .text_color(value_color)
                                .child(
                                    div()
                                        .mt(readout_margins[0])
                                        // `tracking-[-0.035em]`
                                        .child(text::tracked(
                                            &latest.map_or("—".to_string(), |v| (self.format_value)(v)),
                                            32.,
                                            -0.035,
                                        )),
                                )
                                .children((!self.unit.is_empty()).then(|| {
                                    div()
                                        .mt(readout_margins[1])
                                        .ml_1p5()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(muted())
                                        .child(self.unit.clone())
                                })),
                        )
                        .children(delta.map(|delta| {
                            let up = delta >= 0.;
                            div()
                                .tw_tabular_nums()
                                .mt_1p5()
                                .flex()
                                .gap(px(3.))
                                .text_size(px(12.))
                                .text_color(muted())
                                .child(
                                    div()
                                        .text_color(chart::hex(if up { EMERALD_500 } else { ROSE_500 }))
                                        .child(format!("{} {}", if up { "▲" } else { "▼" }, pct_text(delta.abs()))),
                                )
                                .child(format!("over the last {span}"))
                        })),
                )
                .child(
                    div()
                        .id(key(&id, "pause"))
                        .relative()
                        .track_focus(&pause_focus)
                        .flex()
                        .h_8()
                        .items_center()
                        .gap_2()
                        .rounded_full()
                        .bg(chart::hover_ground(&theme))
                        .pl_3()
                        .pr_3p5()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(chart::pick(&theme, NEUTRAL_600, NEUTRAL_300))
                        .cursor_pointer()
                        .hover(|s| {
                            s.bg(if theme.is_dark() {
                                chart::white(0.09)
                            } else {
                                chart::black(0.07)
                            })
                        })
                        .child(div().relative().flex().size_2().children(ping).child(
                            div().relative().size_2().rounded_full().bg(chart::hex(if paused {
                                AMBER_400
                            } else {
                                EMERALD_500
                            })),
                        ))
                        .child(if paused { "Paused" } else { "Live" })
                        .children(chart::focus_outlines(
                            pause_visible,
                            px(9999.),
                            Some(chart::button_ring(&theme)),
                            1.,
                            &theme,
                        ))
                        .on_click(move |_, _, cx| {
                            toggle.update(cx, |s, cx| {
                                s.manual_pause = !manual;
                                s.dirty = true;
                                cx.notify();
                            })
                        }),
                )
        });

        let color = self.color;
        // `stroke-white dark:stroke-[#0b0b0c]`: the card's ground.
        let ring = card_ground(&theme);
        let grid = if theme.is_dark() {
            chart::white(0.07)
        } else {
            chart::black(0.06)
        };
        let cross = if theme.is_dark() {
            chart::white(0.25)
        } else {
            chart::black(0.2)
        };
        let window_seconds = self.window_seconds;
        let frame: Option<Rc<Frame>> = frame.map(Rc::new);
        let plot = {
            let state = state.clone();
            let frame = frame.clone();

            canvas(
                move |bounds, window, _| {
                    let surface = gpui::Bounds::new(
                        point(bounds.origin.x + px(ML), bounds.origin.y + px(MT)),
                        gpui::size(px(iw), px(ih)),
                    );
                    window.insert_hitbox(surface, gpui::HitboxBehavior::Normal)
                },
                move |bounds, hitbox, window, cx| {
                    if !measured {
                        return;
                    }
                    let origin = bounds.origin;
                    let tick = TextStyle::new(cx, 11., muted()).tabular();
                    for (i, label) in labels.iter().enumerate() {
                        let gy = MT + ih / 2. * i as f32;
                        chart::rect(window, origin, ML, gy - 0.5, width - MR - ML, 1., 0., grid);
                        chart::text(
                            window,
                            cx,
                            origin,
                            (ML - 8., gy),
                            label,
                            Anchor::End,
                            Baseline::Middle,
                            &tick,
                        );
                    }
                    let axis = TextStyle::new(cx, 11., muted());
                    for (i, p) in [0f32, 0.5, 1.].iter().enumerate() {
                        let anchor = [Anchor::Start, Anchor::Middle, Anchor::End][i];
                        let text = if i == 2 {
                            "now".to_string()
                        } else {
                            format!("−{}s", chart::js_round(window_seconds * (1. - *p as f64)))
                        };
                        chart::text(
                            window,
                            cx,
                            origin,
                            (ML + iw * p, height - 6.),
                            &text,
                            anchor,
                            Baseline::Alphabetic,
                            &axis,
                        );
                    }
                    if let Some(frame) = &frame {
                        let clip =
                            gpui::Bounds::new(point(origin.x + px(ML), origin.y), gpui::size(px(iw + MR), px(height)));
                        let line = if frame.points.len() > 1 {
                            chart::flatten(frame.points[0], &chart::monotone(&frame.points))
                        } else {
                            Vec::new()
                        };
                        window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                            if line.len() > 1 {
                                let base = MT + ih;
                                let mut area = line.clone();
                                area.push((line[line.len() - 1].0, base));
                                area.push((line[0].0, base));
                                chart::fill_polygon(
                                    window,
                                    origin,
                                    &area,
                                    linear_gradient(
                                        180.,
                                        linear_color_stop(color.opacity(0.26), 0.),
                                        linear_color_stop(color.opacity(0.), 1.),
                                    ),
                                );
                                chart::stroke_line(window, origin, &line, 2., color);
                            }
                        });
                        if let Some(head) = frame.head {
                            if let Some((r, opacity)) = halo
                                && !hovering
                            {
                                chart::circle(window, origin, head, r, color.opacity(opacity), None);
                            }
                            chart::circle(window, origin, head, 4., color, Some((2., ring)));
                        }
                    }
                    if let Some(scrub) = scrub
                        && scrub_opacity > 0.
                    {
                        chart::dashed_line(
                            window,
                            origin,
                            (scrub.x, MT),
                            (scrub.x, MT + ih),
                            1.,
                            &[2., 3.],
                            cross.opacity(scrub_opacity),
                        );
                        chart::circle(
                            window,
                            origin,
                            (scrub.x, scrub.y),
                            5.,
                            color.opacity(scrub_opacity),
                            Some((2., ring.opacity(scrub_opacity))),
                        );
                    }
                    let move_state = state.clone();
                    chart::on_pointer_move(window, &hitbox, bounds, move |local, _, _, cx| {
                        move_state.update(cx, |s, cx| {
                            s.hover_x = local.map(|p| p.0);
                            s.dirty = true;
                            cx.notify();
                        });
                    });
                    let down_state = state.clone();
                    chart::on_pointer_down(window, &hitbox, bounds, move |local, _, _, cx| {
                        down_state.update(cx, |s, cx| {
                            s.hover_x = local.map(|p| p.0);
                            s.dirty = true;
                            cx.notify();
                        });
                    });
                },
            )
            .size_full()
        };

        let tooltip = Tooltip::new(
            key(&id, "tooltip"),
            scrub.filter(|_| hovering).map(|s| (s.x, s.y)),
            width,
        )
        .children(scrub.map(|scrub| {
            div()
                .child(
                    div()
                        .tw_tabular_nums()
                        .flex()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(chart::strong(&theme))
                        .child((self.format_value)(scrub.v))
                        .children((!self.unit.is_empty()).then(|| {
                            div()
                                .ml_1()
                                .font_weight(FontWeight::NORMAL)
                                .text_color(muted())
                                .child(self.unit.clone())
                        })),
                )
                .child(
                    div()
                        .tw_tabular_nums()
                        .mt_0p5()
                        .text_color(muted())
                        .child(if scrub.ago < 0.5 {
                            "now".to_string()
                        } else {
                            format!("{}s ago", chart::to_fixed(scrub.ago, 1))
                        }),
                )
        }));

        div()
            .relative()
            .w_full()
            .line_height(relative(1.5))
            .child(size_state.probe())
            .children(readout)
            .child(div().relative().h(px(height)).child(plot).child(tooltip))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(buf: Vec<TimestampedPoint>, dc: f64) -> LiveState {
        LiveState {
            buf,
            latest: None,
            first: None,
            manual_pause: false,
            hover_x: None,
            dirty: false,
            dc,
            last_frame: Instant::now(),
            domain: None,
            last_labels: None,
            labels: Default::default(),
            _feed: None,
        }
    }

    #[test]
    fn readings_stay_in_order() {
        let mut s = state(Vec::new(), 0.);
        s.push(1., Some(100.));
        s.push(2., Some(50.));
        s.push(f64::NAN, Some(200.));
        assert_eq!(s.buf.iter().map(|p| p.t).collect::<Vec<_>>(), vec![100., 101.]);
        assert_eq!((s.first, s.latest), (Some(1.), Some(2.)));
    }

    #[test]
    fn old_readings_are_forgotten_but_two_are_kept() {
        let buf = (0..10)
            .map(|i| TimestampedPoint {
                t: i as f64 * 1000.,
                v: 1.,
            })
            .collect();
        let mut s = state(buf, 20_000.);
        // Paused at 20s with a 10s window: readings before 5s (but the one just before it) go.
        s.advance(16., 1000., 10_000., true);
        assert_eq!(s.buf.first().map(|p| p.t), Some(4000.));
    }

    #[test]
    fn the_range_pads_the_line_on_screen() {
        let buf = vec![
            TimestampedPoint { t: 0., v: 100. },
            TimestampedPoint { t: 1000., v: 200. },
        ];
        let mut s = state(buf, 1000.);
        let (lo, hi) = s.ease_domain(16., 1000., None);
        assert!((lo - 84.).abs() < 1e-9 && (hi - 216.).abs() < 1e-9);
    }
}
