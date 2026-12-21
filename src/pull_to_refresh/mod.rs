//! EasyUI's Pull to Refresh (<https://easyui.site/components/pull-to-refresh>): content that is pulled down with the
//! mouse and refreshes when let go far enough, over a financial card when given no content.
//!
//! ## EasyUI との違い
//!
//! - The pointer is the mouse: a press on the content starts the pull, and the tabs, chart and buttons of the card
//!   keep their presses to themselves. In content given as children, a press on an element that takes the focus
//!   on a press (a button) starts no pull, as EasyUI skips presses inside a `button`.
//! - framer-motion moves the content with a spring that follows a value, which itself springs to place on release;
//!   both are kept here, the release starting from rest.
//! - The card's value crossfades without its 2px blur, and its chart's glow (`feGaussianBlur`) is wider, fainter
//!   lines under it. The indicator has no `backdrop-blur`.
//! - The letter-spacing of the card's labels, value, change and tabs, and of the indicator's text, is drawn by
//!   `text::TrackedText`, which paints each glyph after the spacing of the characters before it.
//! - The card's chart is drawn at its box's width by 116px as EasyUI stretches it, its circles and lines keeping
//!   their shape.
//! - The selected range's pill shows behind its label. On easyui.site its `-z-10` puts it under the card's own ground
//!   (the nearest stacking context is outside the card), which hides it; the pill is kept as the source means it.
//! - The screen-reader button (`sr-only`) is an empty tab stop after the content, refreshing on Enter and Space; its
//!   text is not read out, as EGPUI fills no accessibility tree. `className` and `prefers-reduced-motion` are not
//!   taken.
//! - The card's value, its whole part and its cents, sit on one baseline (`items-baseline`) by the top margins
//!   `text::baseline_margins` gives: GPUI's text gives taffy no baseline, and `items_baseline()` lines the bottoms up.

mod financial_stats_card;

pub use financial_stats_card::{
    FinancialAction, FinancialDataPoint, FinancialStatsCard, default_financial_data, format_money, smooth_path,
};

use std::rc::Rc;
use web_time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt, AnyElement, App, ElementId, Entity, FocusHandle, FontWeight, Hsla, IntoElement,
    MouseButton, ParentElement, PathBuilder, Pixels, Point, RenderOnce, Result, SharedString, Styled, Task, Window,
    canvas, div, percentage, point, prelude::*, px, rems, rgb, size,
};

use crate::focus::{focus_visible, is_focus_visible, keyed_focus};
use crate::icon::{Icon, IconName};
use crate::motion::{self, Easing, Spring, Transition, Tween};
use crate::pointer;
use crate::showcase::{RemScaled, child_id};
use crate::tailwind::TailwindText;
use crate::tailwind::{NEUTRAL_200, NEUTRAL_400, NEUTRAL_600, NEUTRAL_800, WHITE};
use crate::text::TrackedText;
use crate::theme::{ActiveTheme, shadow};

/// Where a pull is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PullStatus {
    /// At rest.
    Idle,
    /// Pulled, not yet far enough.
    Pulling,
    /// Pulled far enough: letting go refreshes.
    Ready,
    /// Refreshing.
    Refreshing,
    /// Refreshed, about to go back.
    Complete,
}

/// What a custom indicator is drawn from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PullState {
    /// Where the pull is.
    pub status: PullStatus,
    /// How far the content is pulled, after the resistance.
    pub pull_distance: f32,
    /// How far towards the threshold, from 0 to 1.
    pub progress: f32,
    /// How far a pull must go to refresh.
    pub threshold: f32,
}

/// How far `delta` of mouse travel pulls the content: it gives way less the further it goes, up to `max_pull`.
pub fn damped_pull(delta: f32, resistance: f32, threshold: f32, max_pull: f32) -> f32 {
    if delta <= 0. {
        return 0.;
    }
    let factor = 1. - (-(delta * resistance) / threshold).exp();
    (max_pull * factor).min(max_pull)
}

type OnRefresh = Rc<dyn Fn(&mut Window, &mut App) -> Task<Result<()>> + 'static>;
type Indicator = Rc<dyn Fn(&PullState, &mut Window, &mut App) -> AnyElement + 'static>;

/// Content that is pulled down with the mouse: let go past `threshold` (or flicked down) and it holds while
/// `on_refresh` runs, then springs back. `R` refreshes too while it has the keyboard's focus. With no children it
/// shows a [`FinancialStatsCard`], whose figures change when refreshed.
///
/// ```no_run
/// use egpui::PullToRefresh;
/// # fn view() -> impl gpui::IntoElement {
/// PullToRefresh::new("feed").threshold(80.)
/// # }
/// ```
#[derive(IntoElement)]
pub struct PullToRefresh {
    id: ElementId,
    on_refresh: Option<OnRefresh>,
    threshold: f32,
    max_pull: f32,
    resistance: f32,
    refreshing_hold_offset: f32,
    disabled: bool,
    pull_indicator: Option<Indicator>,
    show_default_indicator: bool,
    children: Vec<AnyElement>,
}

impl PullToRefresh {
    /// A pull to refresh over EasyUI's financial card.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            on_refresh: None,
            threshold: 68.,
            max_pull: 110.,
            resistance: 0.45,
            refreshing_hold_offset: 48.,
            disabled: false,
            pull_indicator: None,
            show_default_indicator: true,
            children: Vec::new(),
        }
    }

    /// Runs `handler` to refresh; the content holds until its task ends. Without it, the card's figures change after
    /// 1.1s.
    pub fn on_refresh(mut self, handler: impl Fn(&mut Window, &mut App) -> Task<Result<()>> + 'static) -> Self {
        self.on_refresh = Some(Rc::new(handler));
        self
    }

    /// How far, in pixels after the resistance, a pull must go to refresh.
    pub fn threshold(mut self, threshold: f32) -> Self {
        self.threshold = threshold;
        self
    }

    /// The furthest the content goes, in pixels.
    pub fn max_pull(mut self, max_pull: f32) -> Self {
        self.max_pull = max_pull;
        self
    }

    /// How easily the content gives way.
    pub fn resistance(mut self, resistance: f32) -> Self {
        self.resistance = resistance;
        self
    }

    /// How far down the content holds while refreshing, in pixels.
    pub fn refreshing_hold_offset(mut self, offset: f32) -> Self {
        self.refreshing_hold_offset = offset;
        self
    }

    /// Turns the pull off.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Draws `indicator` above the content, in place of the built-in pill.
    pub fn pull_indicator(
        mut self,
        indicator: impl Fn(&PullState, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.pull_indicator = Some(Rc::new(indicator));
        self
    }

    /// Shows the built-in pill above the content.
    pub fn show_default_indicator(mut self, show: bool) -> Self {
        self.show_default_indicator = show;
        self
    }
}

impl ParentElement for PullToRefresh {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum RawMove {
    /// Follows the mouse.
    Set,
    /// Springs to its target.
    Spring(Spring),
}

struct Drag {
    start: Point<Pixels>,
    started: Instant,
}

struct PullInternal {
    status: PullStatus,
    progress: f32,
    pull: f32,
    drag: Option<Drag>,
    raw_target: f32,
    raw_move: RawMove,
    refreshes: u32,
    demo: Vec<(SharedString, FinancialDataPoint)>,
    seed: u64,
    focus: FocusHandle,
    _refresh: Option<Task<()>>,
}

impl PullInternal {
    fn spring_to(&mut self, target: f32, spring: Spring) {
        self.raw_target = target;
        self.raw_move = RawMove::Spring(spring);
    }

    fn random(&mut self) -> f64 {
        // xorshift64*
        self.seed ^= self.seed >> 12;
        self.seed ^= self.seed << 25;
        self.seed ^= self.seed >> 27;
        (self.seed.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64 / (1u64 << 53) as f64
    }

    /// EasyUI's simulated refresh: the `1D` value moves by -1.8% to +1.7%, and each point of its chart by up to 3.
    fn fluctuate(&mut self) {
        let multiplier = self.random() * 0.035 - 0.018;
        let shifts: Vec<f64> = (0..self
            .demo
            .iter()
            .find(|(range, _)| range == "1D")
            .map_or(0, |(_, data)| data.points.len()))
            .map(|_| self.random() * 6. - 3.)
            .collect();
        let Some((_, day)) = self.demo.iter_mut().find(|(range, _)| range == "1D") else {
            return;
        };
        let base = day.value * (1. + multiplier);
        let change = base - 42145.85;
        let percent = change / 42145.85 * 100.;
        let sign = |value: f64| if value >= 0. { "+" } else { "−" };
        day.value = base;
        day.display_value = format!("${}", format_money(base)).into();
        day.change = format!(
            "{}{} · {}{:.1}%",
            sign(change),
            format_money(change.abs()),
            sign(percent),
            percent.abs()
        )
        .into();
        for (point, shift) in day.points.iter_mut().zip(shifts) {
            *point = (*point as f64 + shift).clamp(12., 92.) as f32;
        }
    }
}

#[derive(Clone)]
struct Settings {
    disabled: bool,
    threshold: f32,
    max_pull: f32,
    resistance: f32,
    hold: f32,
    on_refresh: Option<OnRefresh>,
}

fn execute_refresh(state: &Entity<PullInternal>, settings: &Settings, window: &mut Window, cx: &mut App) {
    if settings.disabled || state.read(cx).status == PullStatus::Refreshing {
        return;
    }
    state.update(cx, |state, cx| {
        state.status = PullStatus::Refreshing;
        state.progress = 1.;
        state.spring_to(settings.hold, Spring::new(300., 26., 0.75));
        cx.notify();
    });
    let work = settings.on_refresh.as_ref().map(|on_refresh| on_refresh(window, cx));
    let weak = state.downgrade();
    let task = window.spawn(cx, async move |cx| {
        let update = |cx: &mut gpui::AsyncWindowContext, change: &dyn Fn(&mut PullInternal)| {
            cx.update(|_, cx| {
                if let Some(state) = weak.upgrade() {
                    state.update(cx, |state, cx| {
                        change(state);
                        cx.notify();
                    });
                }
            })
            .ok();
        };
        let result = match work {
            Some(work) => work.await,
            None => {
                cx.background_executor().timer(Duration::from_millis(1100)).await;
                update(cx, &|state| state.fluctuate());
                Ok(())
            }
        };
        if result.is_ok() {
            update(cx, &|state| {
                state.status = PullStatus::Complete;
                state.refreshes += 1;
            });
            cx.background_executor().timer(Duration::from_millis(380)).await;
        }
        update(cx, &|state| {
            state.spring_to(0., Spring::new(260., 28., 0.85));
            state.status = PullStatus::Idle;
            state.progress = 0.;
            state.pull = 0.;
        });
    });
    state.update(cx, |state, _| state._refresh = Some(task));
}

fn pull_moved(state: &Entity<PullInternal>, settings: &Settings, position: Point<Pixels>, cx: &mut App) {
    state.update(cx, |state, cx| {
        let Some(drag) = &state.drag else {
            return;
        };
        if settings.disabled || matches!(state.status, PullStatus::Refreshing | PullStatus::Complete) {
            return;
        }
        let delta = position - drag.start;
        let (dx, dy) = (f32::from(delta.x), f32::from(delta.y));
        if dx.abs() > dy.abs() && dx.abs() > 12. {
            return;
        }
        if dy > 0. {
            let pulled = damped_pull(dy, settings.resistance, settings.threshold, settings.max_pull);
            state.pull = pulled;
            state.raw_target = pulled;
            state.raw_move = RawMove::Set;
            state.progress = (pulled / settings.threshold).min(1.);
            state.status = if pulled >= settings.threshold {
                PullStatus::Ready
            } else {
                PullStatus::Pulling
            };
        } else {
            state.raw_target = 0.;
            state.raw_move = RawMove::Set;
            state.progress = 0.;
            state.status = PullStatus::Idle;
        }
        cx.notify();
    });
}

fn pull_released(state: &Entity<PullInternal>, settings: &Settings, window: &mut Window, cx: &mut App) {
    let Some(drag) = state.update(cx, |state, _| state.drag.take()) else {
        return;
    };
    let (status, pull) = {
        let state = state.read(cx);
        (state.status, state.pull)
    };
    let milliseconds = (drag.started.elapsed().as_secs_f32() * 1000.).max(1.);
    if status == PullStatus::Ready || pull >= settings.threshold || pull / milliseconds > 0.35 {
        execute_refresh(state, settings, window, cx);
    } else {
        state.update(cx, |state, cx| {
            state.spring_to(0., Spring::new(300., 26., 0.7));
            state.status = PullStatus::Idle;
            state.progress = 0.;
            state.pull = 0.;
            cx.notify();
        });
    }
}

impl RenderOnce for PullToRefresh {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let id = self.id.clone();
        let state = window.use_keyed_state(id.clone(), cx, |_, cx| PullInternal {
            status: PullStatus::Idle,
            progress: 0.,
            pull: 0.,
            drag: None,
            raw_target: 0.,
            raw_move: RawMove::Set,
            refreshes: 0,
            demo: default_financial_data(),
            seed: web_time::SystemTime::now()
                .duration_since(web_time::UNIX_EPOCH)
                .map_or(0, |time| time.as_nanos() as u64)
                | 1,
            focus: cx.focus_handle(),
            _refresh: None,
        });
        let settings = Settings {
            disabled: self.disabled,
            threshold: self.threshold,
            max_pull: self.max_pull,
            resistance: self.resistance,
            hold: self.refreshing_hold_offset,
            on_refresh: self.on_refresh.clone(),
        };
        let (status, progress, pull, raw_target, raw_move, dragging, focus, refreshes) = {
            let state = state.read(cx);
            (
                state.status,
                state.progress,
                state.pull,
                state.raw_target,
                state.raw_move,
                state.drag.is_some(),
                state.focus.clone(),
                state.refreshes,
            )
        };
        let raw = motion::animate(
            window,
            cx,
            child_id(&id, "raw"),
            raw_target,
            match raw_move {
                RawMove::Set => Transition::from(Tween::new(0., Easing::Linear)),
                RawMove::Spring(spring) => Transition::from(spring),
            },
        );
        let smooth = motion::animate(window, cx, child_id(&id, "smooth"), raw, Spring::new(380., 28., 0.65));
        let held = matches!(status, PullStatus::Refreshing | PullStatus::Complete);
        let threshold = self.threshold;
        let (indicator_opacity, indicator_scale) = if held {
            (1., 1.)
        } else {
            let opacity = if raw <= threshold * 0.3 {
                motion::lerp(0., 0.75, (raw / (threshold * 0.3)).max(0.))
            } else {
                motion::lerp(0.75, 1., ((raw - threshold * 0.3) / (threshold * 0.7)).min(1.))
            };
            (opacity, motion::lerp(0.75, 1., (raw / threshold).clamp(0., 1.)))
        };

        let indicator = (self.show_default_indicator && self.pull_indicator.is_none()).then(|| {
            let hex = |value: u32| Hsla::from(rgb(value));
            let icon: AnyElement = match status {
                PullStatus::Refreshing => div()
                    .size_4()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(IconName::RefreshCw)
                            .size(px(14. * indicator_scale))
                            .color(hex(0xe5e5e5))
                            .with_animation(
                                child_id(&id, "spin"),
                                Animation::new(Duration::from_millis(750)).repeat(),
                                |icon, delta| icon.rotate(percentage(delta)),
                            ),
                    )
                    .into_any_element(),
                PullStatus::Complete => {
                    let popped = motion::animate_from(
                        window,
                        cx,
                        child_id(&id, format!("complete-{refreshes}")),
                        0.,
                        1.,
                        Spring::SNAPPY,
                    );
                    let grow = rems(0.5 * (popped - 1.));
                    div()
                        .size_4()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .size(rems(popped))
                                .m(grow)
                                .flex_none()
                                .rounded_full()
                                .bg(theme.surface_hover)
                                .border_1()
                                .border_color(hex(0x2a2a2a))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(IconName::Check)
                                        .size(px(12. * popped.max(0.)))
                                        .stroke_width(2.5)
                                        .color(theme.text_primary),
                                ),
                        )
                        .into_any_element()
                }
                _ => {
                    let turned = motion::animate(
                        window,
                        cx,
                        child_id(&id, "arrow"),
                        if status == PullStatus::Ready { 180. } else { 0. },
                        Spring::SNAPPY,
                    );
                    let track = if dark {
                        hex(WHITE).opacity(0.15)
                    } else {
                        hex(NEUTRAL_200)
                    };
                    div()
                        .relative()
                        .size_4()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(progress_ring(progress, track).absolute().inset_0())
                        .child(
                            Icon::new(IconName::ArrowDown)
                                .size(px(10. * indicator_scale))
                                .color(if dark { hex(0xa3a3a3) } else { hex(NEUTRAL_400) })
                                .rotate(gpui::Radians(turned.to_radians())),
                        )
                        .into_any_element()
                }
            };
            let label = match status {
                PullStatus::Refreshing => "Refreshing...",
                PullStatus::Complete => "Updated",
                PullStatus::Ready => "Release to refresh",
                _ => "Pull to refresh",
            };
            let pill = div()
                .flex()
                .items_center()
                .gap_2()
                .px_3p5()
                .py_1p5()
                .rounded_full()
                .bg(if dark {
                    hex(0x1e1e1e).opacity(0.95)
                } else {
                    hex(WHITE).opacity(0.95)
                })
                .border_1()
                .border_color(if dark {
                    hex(0x303030)
                } else {
                    hex(NEUTRAL_200).opacity(0.9)
                })
                .shadow(vec![shadow(
                    0.,
                    4. * indicator_scale,
                    16. * indicator_scale,
                    0.,
                    Hsla::from(rgb(0x000000)).opacity(if dark { 0.45 } else { 0.08 }),
                )])
                .text_color(if dark { theme.text_primary } else { hex(NEUTRAL_800) })
                .tw_text_xs()
                .font_weight(FontWeight::MEDIUM)
                .child(icon)
                .child(
                    div()
                        .text_size(rems(11. / 16.))
                        .font_family(theme.font_sans.clone())
                        .text_color(if dark { theme.text_secondary } else { hex(NEUTRAL_600) })
                        .child(TrackedText::new(label, -0.025)),
                );
            div()
                .absolute()
                .top(px(-44.))
                .left_0()
                .right_0()
                .h_10()
                .flex()
                .items_center()
                .justify_center()
                .opacity(indicator_opacity)
                .child(RemScaled {
                    rem: window.rem_size() * indicator_scale,
                    child: pill.into_any_element(),
                })
        });
        let custom = self.pull_indicator.as_ref().map(|indicator| {
            indicator(
                &PullState {
                    status,
                    pull_distance: pull,
                    progress,
                    threshold,
                },
                window,
                cx,
            )
        });

        let content: AnyElement = if self.children.is_empty() {
            FinancialStatsCard::new(child_id(&id, "card"))
                .data_map(state.read(cx).demo.clone())
                .is_refreshing(status == PullStatus::Refreshing)
                .show_metrics(true)
                .into_any_element()
        } else {
            div().children(self.children).into_any_element()
        };

        let listeners = {
            let state = state.clone();
            let settings = settings.clone();
            let moved = state.clone();
            let move_settings = settings.clone();
            pointer::follow(
                move |event, _, cx| pull_moved(&moved, &move_settings, event.position, cx),
                move |_, window, cx| pull_released(&state, &settings, window, cx),
            )
        };

        let disabled = self.disabled;
        // `tabIndex={disabled ? -1 : 0}`: a click focuses it either way.
        let focus = focus.tab_stop(!disabled);
        let focus_shown = is_focus_visible(&focus, window, cx);
        // The `sr-only` button: `disabled` while disabled or refreshing.
        let refresh_button = (!disabled && status != PullStatus::Refreshing).then(|| {
            let refresh_focus = keyed_focus(window, cx, child_id(&id, "refresh-focus"), true);
            let (state, settings) = (state.clone(), settings.clone());
            div()
                .id(child_id(&id, "refresh-button"))
                .absolute()
                .size_0()
                .overflow_hidden()
                .track_focus(&refresh_focus)
                .on_click(move |_, window, cx| execute_refresh(&state, &settings, window, cx))
        });
        let down = state.clone();
        let keys = (state.clone(), settings.clone());
        div()
            .id(id.clone())
            .track_focus(&focus)
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .justify_start()
            .w_full()
            .max_w(px(384.))
            .map(|panel| {
                if disabled {
                    panel.cursor_default()
                } else if dragging {
                    panel.cursor_grabbing()
                } else {
                    panel.cursor_grab()
                }
            })
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                // A focusable element under the pointer has taken the focus: EasyUI's `target.closest('button')`.
                if window.default_prevented() {
                    return;
                }
                down.update(cx, |state, cx| {
                    if disabled || matches!(state.status, PullStatus::Refreshing | PullStatus::Complete) {
                        return;
                    }
                    state.drag = Some(Drag {
                        start: event.position,
                        started: Instant::now(),
                    });
                    cx.notify();
                });
            })
            .on_key_down(move |event, window, cx| {
                let keystroke = &event.keystroke;
                if keystroke.key.eq_ignore_ascii_case("r")
                    && !keystroke.modifiers.platform
                    && !keystroke.modifiers.control
                {
                    cx.stop_propagation();
                    execute_refresh(&keys.0, &keys.1, window, cx);
                }
            })
            .children(custom)
            .child(div().w_full().relative().top(px(smooth)).child(content))
            .children(indicator)
            .child(listeners)
            .children(refresh_button)
            // `outline-none` gives way to the page's `:focus-visible` outline.
            .when(focus_shown, |panel| {
                panel.child(focus_visible(px(0.), cx.theme().indicator_active))
            })
    }
}

/// The indicator's ring: a faint circle, and the pull's progress over it clockwise from the top.
fn progress_ring(progress: f32, track: Hsla) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let unit = bounds.size.width / 16.;
            let center = bounds.center();
            let radius = unit * 6.5;
            let around = |share: f32, steps: usize| -> Vec<Point<Pixels>> {
                (0..=steps)
                    .map(|step| {
                        let angle = (-90. + 360. * share * step as f32 / steps as f32).to_radians();
                        point(center.x + radius * angle.cos(), center.y + radius * angle.sin())
                    })
                    .collect()
            };
            let mut circle = PathBuilder::stroke(unit * 1.6);
            circle.add_polygon(&around(1., 48)[..48], true);
            if let Ok(circle) = circle.build() {
                window.paint_path(circle, track);
            }
            let share = progress.clamp(0., 1.);
            if share > 0.001 {
                let color: Hsla = rgb(0xe5e5e5).into();
                let arc = around(share, (48. * share).ceil().max(2.) as usize);
                let mut path = PathBuilder::stroke(unit * 1.8);
                path.add_polygon(&arc, false);
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
                for end in [arc[0], arc[arc.len() - 1]] {
                    let cap = unit * 0.9;
                    window.paint_quad(
                        gpui::fill(
                            gpui::Bounds::new(end - point(cap, cap), size(cap * 2., cap * 2.)),
                            color,
                        )
                        .corner_radii(cap),
                    );
                }
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::damped_pull;

    #[test]
    fn gives_way_less_the_further_it_is_pulled() {
        assert_eq!(damped_pull(-10., 0.45, 68., 110.), 0.);
        let near = damped_pull(50., 0.45, 68., 110.);
        // 110 · (1 - e^(-50 · 0.45 / 68))
        assert!((near - 110. * (1. - (-50. * 0.45_f32 / 68.).exp())).abs() < 1e-4);
        assert!(damped_pull(10_000., 0.45, 68., 110.) <= 110.);
        assert!(damped_pull(100., 0.45, 68., 110.) - near < near);
    }
}
