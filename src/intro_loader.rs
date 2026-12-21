//! EasyUI's Intro Loader (<https://easyui.site/components/intro-loader>): a welcome screen that says hello in one
//! language after another, then fades away.
//!
//! Each greeting shows for [`IntroLoader::interval_ms`]; 450ms after the last one's time is up, the screen fades out
//! over 0.65s and [`IntroLoader::on_complete`] runs. Esc or the Skip button ends it at once. Full screen, it is drawn
//! over the whole window; inline, it is 320px tall (384px from 640px wide) and a Replay Intro button takes its place
//! when it ends.
//!
//! # EasyUI との違い
//!
//! - The blurs are not drawn: the ambient light is a circle's soft `BoxShadow`, and a greeting and the leaving screen do
//!   not blur. A greeting's `scale` (0.94 to 1) changes its font size instead; the leaving screen's (1.02) and the
//!   Replay Intro button's (0.95 to 1) are not drawn.
//! - The progress bar's three-color gradient is two 2-color gradients side by side.
//! - Esc is taken from the window's keystrokes before anything else gets them, as EasyUI's listener on `window` does.
//! - It runs its greetings when the system asks for reduced motion: GPUI does not read `prefers-reduced-motion`. (EasyUI
//!   then ends at once.)
//! - `show_lang_badge` is taken but not drawn, as in EasyUI. The greeting is not announced to screen readers
//!   (`aria-live`): EGPUI fills no accessibility tree.
//! - The timings come from the time it started, not from a repeating timer.
//! - The Skip button's `shadow-sm` also darkens it a little through its 90% background: GPUI draws a `BoxShadow` under
//!   the element too, where CSS draws it only outside.

use std::rc::Rc;
use std::sync::Arc;
use web_time::{Duration, Instant};

use gpui::{
    AnyElement, App, ElementId, FontWeight, Hsla, IntoElement, ParentElement, Refineable, RenderOnce, SharedString,
    StyleRefinement, Styled, Subscription, Window, div, linear_color_stop, linear_gradient, prelude::*, px, relative,
    rgb, rgba,
};

use crate::focus::{is_focus_visible, keyed_focus};
use crate::icon::{Icon, IconName};
use crate::motion::{self, Easing, Spring, Transition, Tween};
use crate::overlay::{Ring, child_id, focus_rings, overlay};
use crate::tailwind::TailwindText;
use crate::tailwind::WHITE;
use crate::tailwind::{BREAKPOINT_MD, BREAKPOINT_SM, TailwindShadow};
use crate::text::TrackedText;
use crate::theme::{ActiveTheme, gaussian_shadow};

/// A greeting of an [`IntroLoader`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GreetingItem {
    /// What it says.
    pub text: SharedString,
    /// Its language ("EN"; not drawn, as in EasyUI).
    pub lang: Option<SharedString>,
}

impl GreetingItem {
    /// A greeting in `lang`.
    pub fn new(text: impl Into<SharedString>, lang: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            lang: Some(lang.into()),
        }
    }
}

impl From<&'static str> for GreetingItem {
    fn from(text: &'static str) -> Self {
        Self {
            text: text.into(),
            lang: None,
        }
    }
}

impl From<SharedString> for GreetingItem {
    fn from(text: SharedString) -> Self {
        Self { text, lang: None }
    }
}

/// EasyUI's greetings: English, Spanish, French, Italian, Japanese and Hindi.
pub fn default_greetings() -> Vec<GreetingItem> {
    [
        ("Hello", "EN"),
        ("Hola", "ES"),
        ("Bonjour", "FR"),
        ("Ciao", "IT"),
        ("こんにちは", "JA"),
        ("नमस्कार", "HI"),
    ]
    .into_iter()
    .map(|(text, lang)| GreetingItem::new(text, lang))
    .collect()
}

type Callback = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// A welcome screen of greetings. See the [module](self).
#[derive(IntoElement)]
pub struct IntroLoader {
    id: ElementId,
    greetings: Vec<GreetingItem>,
    on_complete: Option<Callback>,
    full_screen: bool,
    interval_ms: u64,
    show_progress: bool,
    show_lang_badge: bool,
    allow_skip: bool,
    speed_multiplier: f32,
    style: StyleRefinement,
}

impl IntroLoader {
    /// A full-screen welcome of EasyUI's six greetings. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            greetings: default_greetings(),
            on_complete: None,
            full_screen: true,
            interval_ms: 240,
            show_progress: true,
            show_lang_badge: true,
            allow_skip: true,
            speed_multiplier: 1.,
            style: StyleRefinement::default(),
        }
    }

    /// The greetings, in order.
    pub fn greetings<G: Into<GreetingItem>>(mut self, greetings: impl IntoIterator<Item = G>) -> Self {
        self.greetings = greetings.into_iter().map(Into::into).collect();
        self
    }

    /// Runs when it ends, by itself or skipped.
    pub fn on_complete(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_complete = Some(Rc::new(handler));
        self
    }

    /// Whether it covers the whole window (`true`) or sits in its parent.
    pub fn full_screen(mut self, full_screen: bool) -> Self {
        self.full_screen = full_screen;
        self
    }

    /// How long each greeting shows, in milliseconds (240).
    pub fn interval_ms(mut self, ms: u64) -> Self {
        self.interval_ms = ms;
        self
    }

    /// Whether a thin bar at the bottom fills as the greetings go by (`true`).
    pub fn show_progress(mut self, show: bool) -> Self {
        self.show_progress = show;
        self
    }

    /// Taken for EasyUI's prop; nothing draws it (`true`).
    pub fn show_lang_badge(mut self, show: bool) -> Self {
        self.show_lang_badge = show;
        self
    }

    /// Whether Esc and a Skip button end it (`true`).
    pub fn allow_skip(mut self, allow: bool) -> Self {
        self.allow_skip = allow;
        self
    }

    /// How many times faster than usual it goes (1).
    pub fn speed_multiplier(mut self, speed: f32) -> Self {
        self.speed_multiplier = speed;
        self
    }
}

impl Styled for IntroLoader {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

#[derive(Clone, Copy)]
enum Stage {
    Greeting { started: Instant },
    Done { started: Instant, at: Instant },
}

struct IntroState {
    stage: Stage,
    cycle: usize,
    on_complete: Option<Callback>,
    skip: Option<Subscription>,
}

impl IntroState {
    /// Ends the greetings; true if they were still running.
    fn finish(&mut self) -> bool {
        match self.stage {
            Stage::Greeting { started } => {
                self.stage = Stage::Done {
                    started,
                    at: Instant::now(),
                };
                self.skip = None;
                true
            }
            Stage::Done { .. } => false,
        }
    }
}

const EASE: Easing = Easing::CubicBezier(0.22, 1., 0.36, 1.);
const GREETING_SECONDS: f32 = 0.22;
const EXIT_SECONDS: f32 = 0.65;

/// The greeting shown `elapsed` after the start, how long ago it came, and whether the greetings are over, with
/// EasyUI's timers: the next greeting every `interval`, the end `finish` after the last greeting's time is up.
fn timeline(elapsed: Duration, count: usize, interval: Duration, finish: Duration) -> (usize, Duration, bool) {
    let last = count.saturating_sub(1);
    let step = ((elapsed.as_secs_f64() / interval.as_secs_f64()) as usize).min(last);
    let since = elapsed.saturating_sub(interval * step as u32);
    let over = elapsed >= interval * count.max(1) as u32 + finish;
    (step, since, over)
}

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

fn keyed(id: &ElementId, name: &'static str, cycle: usize) -> ElementId {
    ElementId::NamedChild(Arc::new(child_id(id, name)), cycle.to_string().into())
}

fn complete(state: &gpui::Entity<IntroState>, window: &mut Window, cx: &mut App) {
    let on_complete = state.update(cx, |state, cx| {
        let finished = state.finish();
        cx.notify();
        finished.then(|| state.on_complete.clone()).flatten()
    });
    if let Some(on_complete) = on_complete {
        on_complete(window, cx);
    }
}

impl RenderOnce for IntroLoader {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let speed = self.speed_multiplier.max(0.001);
        let interval = Duration::from_millis(((self.interval_ms as f32 / speed).round() as u64).max(100));
        let finish = Duration::from_millis((450. / speed).round() as u64);
        let count = self.greetings.len();

        let state = window.use_keyed_state(child_id(&id, "intro"), cx, |_, _| IntroState {
            stage: Stage::Greeting {
                started: Instant::now(),
            },
            cycle: 0,
            on_complete: None,
            skip: None,
        });
        let allow_skip = self.allow_skip;
        let window_id = window.window_handle().window_id();
        let weak = state.downgrade();
        state.update(cx, |state, cx| {
            state.on_complete = self.on_complete.clone();
            let running = matches!(state.stage, Stage::Greeting { .. });
            if allow_skip && running && state.skip.is_none() {
                state.skip = Some(cx.intercept_keystrokes(move |event, window, cx| {
                    if event.keystroke.key == "escape"
                        && window.window_handle().window_id() == window_id
                        && let Some(state) = weak.upgrade()
                    {
                        complete(&state, window, cx);
                    }
                }));
            } else if !allow_skip {
                state.skip = None;
            }
        });

        // The greetings end by themselves.
        if let Stage::Greeting { started } = state.read(cx).stage
            && timeline(started.elapsed(), count, interval, finish).2
        {
            let state = state.clone();
            window.defer(cx, move |window, cx| complete(&state, window, cx));
        }

        let (stage, cycle) = {
            let state = state.read(cx);
            (state.stage, state.cycle)
        };
        // A skipped intro keeps the greeting it was showing while it fades.
        let (started, ended) = match stage {
            Stage::Greeting { started } => (started, None),
            Stage::Done { started, at } => (started, Some(at)),
        };
        let shown_for = ended.map_or_else(|| started.elapsed(), |at| at.duration_since(started));
        let (index, _, _) = timeline(shown_for, count, interval, finish);
        let since = started.elapsed().saturating_sub(interval * index as u32);
        let exit = ended.map_or(0., |at| (at.elapsed().as_secs_f32() / EXIT_SECONDS).min(1.));
        let done = matches!(stage, Stage::Done { .. });
        if exit < 1. {
            window.request_animation_frame();
        }

        let wide = window.viewport_size().width >= BREAKPOINT_SM;
        let medium = window.viewport_size().width >= BREAKPOINT_MD;
        let inline_height = if wide { px(384.) } else { px(320.) };

        if exit >= 1. {
            if self.full_screen {
                return div().into_any_element();
            }
            // `mode="wait"`: the Replay Intro button comes once the screen has left.
            let shown = motion::animate_from(window, cx, keyed(&id, "replay", cycle), 0., 1., Spring::GENTLE);
            let replay = {
                let state = state.clone();
                move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                    state.update(cx, |state, cx| {
                        state.stage = Stage::Greeting {
                            started: Instant::now(),
                        };
                        state.cycle += 1;
                        cx.notify();
                    });
                }
            };
            let focus = keyed_focus(window, cx, child_id(&id, "replay-focus"), true);
            let focus_visible = is_focus_visible(&focus, window, cx);
            return div()
                .flex()
                .items_center()
                .justify_center()
                .w_full()
                .h(inline_height)
                .opacity(shown.clamp(0., 1.))
                .child(
                    div()
                        .id(child_id(&id, "replay-button"))
                        .track_focus(&focus)
                        .flex()
                        .items_center()
                        .gap_2()
                        .rounded(theme.rounded_xl())
                        .bg(theme.surface)
                        .px_4()
                        .py_2p5()
                        .tw_text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(hex(WHITE))
                        .border_1()
                        .border_color(theme.border)
                        .hover(|style| style.bg(hex(0x262626)).border_color(theme.border_hover))
                        .tw_shadow_sm()
                        .cursor_pointer()
                        .on_click(replay)
                        .child(Icon::new(IconName::RotateCw).size(px(14.)).color(hex(WHITE)))
                        .child("Replay Intro")
                        // `focus-ring`
                        .children(focus_rings(
                            focus_visible,
                            theme.rounded_xl(),
                            1.,
                            &[Ring::focus_ring(&theme)],
                        )),
                )
                .into_any_element();
        }

        let greeting = self
            .greetings
            .get(index)
            .or(self.greetings.first())
            .map(|greeting| greeting.text.clone())
            .unwrap_or_default();
        let entered = EASE.apply((since.as_secs_f32() / GREETING_SECONDS).min(1.));
        let (font, line) = if medium {
            (48., 48.)
        } else if wide {
            (36., 40.)
        } else {
            (30., 36.)
        };
        let scale = motion::lerp(0.94, 1., entered);
        let greeting = div()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .px_4()
            .max_w(px(512.))
            .child(
                div()
                    .relative()
                    .top(px(10. * (1. - entered)))
                    .opacity(entered)
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(line))
                    .text_size(px(font * scale))
                    .line_height(px(line))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_primary)
                    .whitespace_nowrap()
                    // `tracking-tight`
                    .child(TrackedText::new(greeting, -0.025)),
            );

        let skip = self.allow_skip.then(|| {
            let shown = motion::animate_from(
                window,
                cx,
                keyed(&id, "skip", cycle),
                0.,
                1.,
                Transition::from(Tween::ease_in_out(0.3)).delay(0.1),
            );
            let state = state.clone();
            let group = "intro-loader-skip";
            let inset = if wide { px(24.) } else { px(16.) };
            let focus = keyed_focus(window, cx, child_id(&id, "skip-focus"), true);
            let focus_visible = is_focus_visible(&focus, window, cx);
            div()
                .id(child_id(&id, "skip"))
                .track_focus(&focus)
                .group(group)
                .absolute()
                .top(inset - px(6. * (1. - shown)))
                .right(inset)
                .opacity(shown.clamp(0., 1.))
                .flex()
                .items_center()
                .gap_1p5()
                .px_3()
                .py_1p5()
                .rounded_full()
                .bg(hex(0x181818).opacity(0.9))
                .border_1()
                .border_color(hex(0x333333))
                .hover(|style| {
                    style
                        .bg(theme.surface_raised)
                        .border_color(theme.border_hover)
                        .text_color(hex(WHITE))
                })
                .text_size(px(11.))
                .font_family(theme.font_mono.clone())
                .text_color(theme.text_secondary)
                .tw_shadow_sm()
                .cursor_pointer()
                .on_click(move |_, window, cx| complete(&state, window, cx))
                .child("Skip")
                .map(|button| {
                    if wide {
                        button.child(
                            div()
                                .text_size(px(9.))
                                .line_height(px(13.5))
                                .text_color(theme.text_subtle)
                                .bg(hex(0x222222))
                                .px_1()
                                .rounded(theme.rounded())
                                .border_1()
                                .border_color(theme.border)
                                .child("ESC"),
                        )
                    } else {
                        button.child(
                            Icon::new(IconName::X)
                                .size(px(12.))
                                .color(theme.text_secondary)
                                .group_hover_color(group, hex(WHITE)),
                        )
                    }
                })
                // `focus-ring`
                .children(focus_rings(focus_visible, px(9999.), 1., &[Ring::focus_ring(&theme)]))
        });

        let progress = self.show_progress.then(|| {
            let fraction = if done || count == 0 {
                1.
            } else {
                (index + 1) as f32 / count as f32
            };
            let width = motion::animate(
                window,
                cx,
                keyed(&id, "progress", cycle),
                fraction,
                Tween::new(GREETING_SECONDS, Easing::EASE_OUT),
            );
            let bar = div()
                .absolute()
                .bottom(if wide { px(32.) } else { px(24.) })
                .h(px(2.))
                .rounded_full()
                .bg(hex(WHITE).opacity(0.08))
                .overflow_hidden();
            let bar = if wide {
                bar.left(relative(1. / 3.)).right(relative(1. / 3.))
            } else {
                bar.left(px(32.)).right(px(32.))
            };
            // `from-white/40 via-white to-white/70`.
            bar.child(
                div()
                    .h_full()
                    .w(relative(width.max(0.)))
                    .rounded_full()
                    .overflow_hidden()
                    .flex()
                    .child(div().h_full().w(relative(0.5)).bg(linear_gradient(
                        90.,
                        linear_color_stop(hex(WHITE).opacity(0.4), 0.),
                        linear_color_stop(hex(WHITE), 1.),
                    )))
                    .child(div().h_full().w(relative(0.5)).bg(linear_gradient(
                        90.,
                        linear_color_stop(hex(WHITE), 0.),
                        linear_color_stop(hex(WHITE).opacity(0.7), 1.),
                    ))),
            )
        });

        let size = if wide { px(384.) } else { px(288.) };
        let ambient = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .child(
                div()
                    .size(size)
                    .rounded_full()
                    // `blur-[80px]`: a Gaussian of standard deviation 80px.
                    .shadow(vec![gaussian_shadow(0., 0., 80., 0., rgba(0xffffff09).into())]),
            );

        let mut screen = div()
            .id(id.clone())
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .opacity(1. - EASE.apply(exit))
            .child(ambient)
            .children(skip)
            .child(greeting)
            .children(progress);
        screen = if self.full_screen {
            screen
                .absolute()
                .inset_0()
                .bg(hex(0x090909))
                // The screen is modal: nothing below it takes the pointer.
                .occlude()
        } else {
            screen.relative().w_full().h(inline_height)
        };
        screen.style().refine(&self.style);
        let screen: AnyElement = screen.into_any_element();
        if self.full_screen {
            div().absolute().child(overlay(window, screen)).into_any_element()
        } else {
            screen
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greetings_follow_easyui_timers() {
        let ms = Duration::from_millis;
        // Six greetings, 240ms each, the end 450ms after the sixth one's time is up.
        assert_eq!(timeline(ms(0), 6, ms(240), ms(450)), (0, ms(0), false));
        assert_eq!(timeline(ms(500), 6, ms(240), ms(450)), (2, ms(20), false));
        assert_eq!(timeline(ms(1700), 6, ms(240), ms(450)), (5, ms(500), false));
        assert!(timeline(ms(1890), 6, ms(240), ms(450)).2);
    }
}
