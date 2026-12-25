//! EasyUI's Undo Toast (<https://easyui.site/components/undo-toast>): a toast at an edge of the window with an Undo
//! button and a bar counting down to its closing; the pointer over it stops the count.
//!
//! # EasyUI との違い
//!
//! - The toast's `scale` (0.96 when it enters, 0.94 when it leaves) is not drawn: GPUI cannot scale a `div` and its
//!   text. It still fades and moves 16px in and 10px out on `springSnappy`.
//! - When the text changes after Undo, the toast takes its new size at once: GPUI has no `layout` animation.
//! - `role="status"` and `aria-live` are not set: EGPUI fills no accessibility tree.

use std::rc::Rc;
use web_time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, BoxShadow, ContentMask, Div, ElementId, Entity, FontWeight, Hsla, IntoElement,
    ParentElement, Pixels, Refineable, RenderOnce, SharedString, Stateful, StyleRefinement, Styled, Task, Window,
    canvas, div, fill, point, prelude::*, px, relative, rgb, rgba,
};

use crate::focus::{is_focus_visible, keyed_focus};
use crate::icon::{Icon, IconName};
use crate::motion::{self, Spring, Tween};
use crate::overlay::{Countdown, EdgeAlign, Ring, child_id, edge_layer_at, focus_rings};
use crate::pointer::Pointer;
use crate::pressable::CLICK_KEYS;
use crate::tailwind::TailwindText;
use crate::tailwind::{AMBER_400, BREAKPOINT_SM, EMERALD_400, ROSE_400, SKY_400};
use crate::theme::{ActiveTheme, Theme, shadow};
use crate::truncate::TruncatedText;

/// The tone of an [`UndoToast`]: the icon at its left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum UndoToastVariant {
    /// A trash can.
    #[default]
    Default,
    /// A green check.
    Success,
    /// An amber triangle.
    Warning,
    /// A rose circle.
    Error,
    /// A sky-blue "i".
    Info,
}

/// Where in the window an [`UndoToast`] shows, 20px from the edges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum UndoToastPosition {
    /// At the top left.
    TopLeft,
    /// At the middle of the top.
    TopCenter,
    /// At the top right.
    TopRight,
    /// At the bottom left.
    BottomLeft,
    /// At the middle of the bottom.
    #[default]
    BottomCenter,
    /// At the bottom right.
    BottomRight,
}

impl UndoToastPosition {
    fn top(self) -> bool {
        matches!(
            self,
            UndoToastPosition::TopLeft | UndoToastPosition::TopCenter | UndoToastPosition::TopRight
        )
    }

    fn align(self) -> EdgeAlign {
        match self {
            UndoToastPosition::TopLeft | UndoToastPosition::BottomLeft => EdgeAlign::Start,
            UndoToastPosition::TopCenter | UndoToastPosition::BottomCenter => EdgeAlign::Center,
            UndoToastPosition::TopRight | UndoToastPosition::BottomRight => EdgeAlign::End,
        }
    }
}

type Handler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;
type MetricsEdit = Box<dyn Fn(&mut UndoToastMetrics)>;
type ColorsEdit = Box<dyn Fn(&mut UndoToastColors)>;
type MotionEdit = Box<dyn Fn(&mut UndoToastMotion)>;

/// The sizes of an [`UndoToast`], in px, as [`UndoToast::metrics`] gets them.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct UndoToastMetrics {
    /// The narrowest the toast gets. `None` is 340px, or 280px in a window narrower than 640px.
    pub min_width: Option<f32>,
    /// The widest the toast gets.
    pub max_width: f32,
    /// Whether the toast is as wide as the window and `max_width` let it be, rather than as its content.
    pub fill_width: bool,
    /// The room inside the toast's edge. `None` is 16px, or 14px in a window narrower than 640px.
    pub padding: Option<f32>,
    /// From the toast to the window's left and right edges.
    pub side_margin: f32,
    /// The size of the message's text.
    pub title_size: f32,
    /// The height of the message's line.
    pub title_line_height: f32,
    /// The weight of the message.
    pub title_weight: FontWeight,
    /// The room after the message.
    pub text_padding_right: f32,
    /// Whether the progress bar follows the toast's bottom corners rather than running into them.
    pub rounded_progress: bool,
    /// The scale the toast's ground, edge and shadow come in from; what is in it keeps its size.
    pub enter_scale: f32,
    /// The width of the focus ring of the toast's buttons.
    pub focus_ring_width: f32,
    /// How far out of a button its focus ring is.
    pub focus_ring_offset: f32,
}

/// The colors of an [`UndoToast`], as [`UndoToast::colors`] gets them.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct UndoToastColors {
    /// The toast's ground.
    pub background: Hsla,
    /// The toast's edge and the icon's.
    pub border: Hsla,
    /// The message and the undo button's label.
    pub text: Hsla,
    /// The toast's shadows.
    pub shadow: Vec<BoxShadow>,
    /// The square behind the icon.
    pub icon_background: Hsla,
    /// The check shown once the action is undone.
    pub restored_icon: Hsla,
    /// The undo button's ground.
    pub undo_background: Hsla,
    /// The undo button's ground under the pointer.
    pub undo_background_hover: Hsla,
    /// The undo button's edge.
    pub undo_border: Hsla,
    /// The undo button's edge under the pointer.
    pub undo_border_hover: Hsla,
    /// The undo button's arrow.
    pub undo_icon: Hsla,
    /// The × .
    pub close_icon: Hsla,
    /// The × under the pointer.
    pub close_icon_hover: Hsla,
    /// The ground of the × under the pointer.
    pub close_background_hover: Hsla,
    /// The progress bar's track.
    pub progress_track: Hsla,
    /// What is left of the time on the progress bar.
    pub progress: Hsla,
    /// The ring around a button that a key has the focus on.
    pub focus_ring: Hsla,
}

/// How an [`UndoToast`] moves, as [`UndoToast::motion`] gets it.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct UndoToastMotion {
    /// The buttons' colors coming in under the pointer. `None` changes them at once.
    pub hover: Option<Tween>,
    /// Whether the check grows in as the action is undone.
    pub restored_pop: bool,
}

// After Undo, the restored message shows this long before the toast closes.
const RESTORED_FOR: Duration = Duration::from_millis(1400);

/// A toast with an Undo button that closes by itself. See the [module](self).
///
/// ```no_run
/// use egpui::UndoToast;
/// # fn view(open: bool) -> impl gpui::IntoElement {
/// UndoToast::new("archived")
///     .open(open)
///     .title("Project archived")
///     .on_undo(|_, _| { /* restore the project */ })
///     .on_dismiss(|_, _| { /* set open to false */ })
/// # }
/// ```
#[derive(IntoElement)]
pub struct UndoToast {
    id: ElementId,
    open: bool,
    title: SharedString,
    description: SharedString,
    undo_label: SharedString,
    restored_message: SharedString,
    duration: Duration,
    variant: UndoToastVariant,
    position: UndoToastPosition,
    on_undo: Option<Handler>,
    on_dismiss: Option<Handler>,
    show_progress: bool,
    icon: Option<AnyElement>,
    restored: bool,
    show_close_when_restored: bool,
    pause_on_focus: bool,
    act_on_key_down: bool,
    priority: usize,
    metrics: Option<MetricsEdit>,
    colors: Option<ColorsEdit>,
    motion: Option<MotionEdit>,
    style: StyleRefinement,
}

impl UndoToast {
    /// An open toast with EasyUI's texts. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            open: true,
            title: "Project archived".into(),
            description: "Changes will be permanent in a few seconds".into(),
            undo_label: "Undo".into(),
            restored_message: "Restored successfully".into(),
            duration: Duration::from_millis(5000),
            variant: UndoToastVariant::default(),
            position: UndoToastPosition::default(),
            on_undo: None,
            on_dismiss: None,
            show_progress: true,
            icon: None,
            restored: false,
            show_close_when_restored: true,
            pause_on_focus: false,
            act_on_key_down: false,
            priority: 1,
            metrics: None,
            colors: None,
            motion: None,
            style: StyleRefinement::default(),
        }
    }

    /// Whether the toast is shown (`true` by default). Turning it on again shows it anew.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// The message ("Project archived").
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = title.into();
        self
    }

    /// The smaller text under the title; an empty one shows none.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = description.into();
        self
    }

    /// The label of the Undo button ("Undo").
    pub fn undo_label(mut self, label: impl Into<SharedString>) -> Self {
        self.undo_label = label.into();
        self
    }

    /// The message shown after Undo ("Restored successfully").
    pub fn restored_message(mut self, message: impl Into<SharedString>) -> Self {
        self.restored_message = message.into();
        self
    }

    /// How long the toast stays before it closes (5 seconds); zero keeps it until closed.
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }

    /// The tone of the icon.
    pub fn variant(mut self, variant: UndoToastVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Where in the window the toast shows.
    pub fn position(mut self, position: UndoToastPosition) -> Self {
        self.position = position;
        self
    }

    /// Runs `handler` when Undo is clicked.
    pub fn on_undo(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_undo = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` when the toast closes: its time ran out, it was closed, or 1.4 seconds after Undo.
    pub fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }

    /// Whether the countdown bar is drawn along the bottom (`true` by default).
    pub fn show_progress(mut self, show: bool) -> Self {
        self.show_progress = show;
        self
    }

    /// An icon in place of the variant's.
    pub fn icon(mut self, icon: impl IntoElement) -> Self {
        self.icon = Some(icon.into_any_element());
        self
    }

    /// Shows the toast as undone, for an action undone from elsewhere. [`UndoToast::on_undo`] does not run;
    /// [`UndoToast::on_dismiss`] runs 1.4s later, as after its own undo.
    pub fn restored(mut self, restored: bool) -> Self {
        self.restored = restored;
        self
    }

    /// Whether the close (×) button stays once it is restored (`true` by default).
    pub fn show_close_when_restored(mut self, show: bool) -> Self {
        self.show_close_when_restored = show;
        self
    }

    /// Whether the time left also stops while the focus is on the toast or one of its buttons. It stops under the
    /// pointer either way.
    pub fn pause_on_focus(mut self, pause_on_focus: bool) -> Self {
        self.pause_on_focus = pause_on_focus;
        self
    }

    /// Whether Undo and × act as Enter or Space goes down on them. By default they act as it comes up, as GPUI
    /// clicks a focused element.
    pub fn act_on_key_down(mut self, act_on_key_down: bool) -> Self {
        self.act_on_key_down = act_on_key_down;
        self
    }

    /// The order among what is drawn over the window (`gpui::deferred`'s priority): the higher, the later. 1 by
    /// default, as the other overlays'.
    pub fn priority(mut self, priority: usize) -> Self {
        self.priority = priority;
        self
    }

    /// Changes the toast's sizes.
    pub fn metrics(mut self, edit: impl Fn(&mut UndoToastMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }

    /// Changes the theme's colors of the toast.
    pub fn colors(mut self, edit: impl Fn(&mut UndoToastColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes how the toast's parts move.
    pub fn motion(mut self, edit: impl Fn(&mut UndoToastMotion) + 'static) -> Self {
        self.motion = Some(Box::new(edit));
        self
    }

    fn resolved(&self, theme: &Theme) -> (UndoToastMetrics, UndoToastColors, UndoToastMotion) {
        let mut metrics = UndoToastMetrics {
            min_width: None,
            max_width: 448.,
            fill_width: false,
            padding: None,
            side_margin: 20.,
            title_size: 12.,
            title_line_height: 16.,
            title_weight: FontWeight::SEMIBOLD,
            text_padding_right: 4.,
            rounded_progress: false,
            enter_scale: 1.,
            focus_ring_width: 1.,
            focus_ring_offset: 1.,
        };
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        let mut colors = UndoToastColors {
            background: theme.surface,
            border: theme.border,
            text: theme.text_primary,
            shadow: vec![shadow(0., 12., 32., 0., rgba(0x00000099).into())],
            icon_background: theme.surface_raised,
            restored_icon: hex(EMERALD_400),
            undo_background: theme.surface_raised,
            undo_background_hover: theme.surface,
            undo_border: theme.border,
            undo_border_hover: theme.border_hover,
            undo_icon: theme.text_secondary,
            close_icon: theme.text_subtle,
            close_icon_hover: theme.text_primary,
            close_background_hover: theme.surface_raised,
            progress_track: theme.bg,
            progress: hex(0xfafafa),
            focus_ring: theme.accent_ring,
        };
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        let mut motions = UndoToastMotion {
            hover: None,
            restored_pop: true,
        };
        if let Some(edit) = &self.motion {
            edit(&mut motions);
        }
        (metrics, colors, motions)
    }
}

impl Styled for UndoToast {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

struct ToastState {
    open: bool,
    visible: bool,
    duration: Duration,
    countdown: Countdown,
    /// What closes the toast when its time is up; `None` until [`arm`] starts it, and after what it waits for changes.
    timer: Option<Task<()>>,
    /// [`UndoToast::on_dismiss`] as of the last frame drawn.
    on_dismiss: Option<Handler>,
    restored_at: Option<Instant>,
    hovered: bool,
    focused: bool,
}

impl ToastState {
    /// Starts showing the toast as undone, and tells whether it was not yet.
    fn restore(&mut self) -> bool {
        if self.restored_at.is_some() {
            return false;
        }
        self.restored_at = Some(Instant::now());
        self.timer = None;
        true
    }

    /// Stops the countdown while the pointer or the focus holds the toast.
    fn hold(&mut self, hovered: bool, focused: bool) {
        (self.hovered, self.focused) = (hovered, focused);
        if (hovered || focused) != self.countdown.paused() {
            self.countdown.set_paused(hovered || focused);
            self.timer = None;
        }
    }

    /// How long until the toast closes by itself, or `None` while nothing counts.
    fn closes_in(&self) -> Option<Duration> {
        match self.restored_at {
            _ if !self.visible => None,
            Some(at) => Some(RESTORED_FOR.saturating_sub(at.elapsed())),
            None => (!self.duration.is_zero() && !self.countdown.paused()).then(|| self.countdown.left()),
        }
    }

    /// Hides the toast, and tells whether it was shown.
    fn close(&mut self) -> bool {
        self.timer = None;
        std::mem::take(&mut self.visible)
    }
}

/// Hides a shown toast and runs its `on_dismiss`.
fn dismiss(state: &Entity<ToastState>, window: &mut Window, cx: &mut App) {
    let (shown, on_dismiss) = state.update(cx, |state, cx| {
        cx.notify();
        (state.close(), state.on_dismiss.clone())
    });
    if shown && let Some(on_dismiss) = on_dismiss {
        on_dismiss(window, cx);
    }
}

/// Starts the timer that closes a toast whose time is counting, unless it runs already. A timer closes the toast, not
/// the frames that draw its bar: a hidden window draws none.
fn arm(state: &Entity<ToastState>, window: &mut Window, cx: &mut App) {
    let toast = state.read(cx);
    if toast.timer.is_some() {
        return;
    }
    let Some(left) = toast.closes_in() else {
        return;
    };
    let weak = state.downgrade();
    let timer = window.spawn(cx, async move |cx| {
        cx.background_executor().timer(left).await;
        cx.update(|window, cx| {
            if let Some(state) = weak.upgrade() {
                dismiss(&state, window, cx);
            }
        })
        .ok();
    });
    state.update(cx, |state, _| state.timer = Some(timer));
}

/// `button` doing `act` on a click, and, `on_key_down`, as Enter or Space goes down on it instead of as it comes up.
fn pressed_by(button: Stateful<Div>, on_key_down: bool, act: Handler) -> Stateful<Div> {
    let by_key = act.clone();
    button
        .on_click(move |event, window, cx| {
            if !(on_key_down && event.is_keyboard()) {
                act(window, cx);
            }
        })
        .when(on_key_down, |button| {
            button.on_key_down(move |event, window, cx| {
                let stroke = &event.keystroke;
                if !event.is_held && !stroke.modifiers.modified() && CLICK_KEYS.contains(&stroke.key.as_str()) {
                    cx.stop_propagation();
                    by_key(window, cx);
                }
            })
        })
}

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

fn variant_icon(variant: UndoToastVariant, theme: &Theme) -> Icon {
    let (name, color) = match variant {
        UndoToastVariant::Success => (IconName::Check, hex(EMERALD_400)),
        UndoToastVariant::Warning => (IconName::TriangleAlert, hex(AMBER_400)),
        UndoToastVariant::Error => (IconName::CircleAlert, hex(ROSE_400)),
        UndoToastVariant::Info => (IconName::Info, hex(SKY_400)),
        UndoToastVariant::Default => (IconName::Trash2, theme.text_secondary),
    };
    Icon::new(name).color(color)
}

impl RenderOnce for UndoToast {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let duration = self.duration;
        let state = window.use_keyed_state(child_id(&id, "state"), cx, |_, _| ToastState {
            open: self.open,
            visible: self.open,
            duration,
            countdown: Countdown::new(duration),
            timer: None,
            on_dismiss: None,
            restored_at: None,
            hovered: false,
            focused: false,
        });
        let (metrics, colors, motions) = self.resolved(cx.theme());
        // Holds the focus of the toast's buttons, to tell whether one has it.
        let within = self
            .pause_on_focus
            .then(|| keyed_focus(window, cx, child_id(&id, "within"), false));
        let focused = within
            .as_ref()
            .is_some_and(|handle| handle.contains_focused(window, cx));

        // `open` turning on shows the toast anew; turning off hides it.
        state.update(cx, |state, _| {
            state.on_dismiss = self.on_dismiss.clone();
            if state.duration != duration {
                state.duration = duration;
                state.timer = None;
            }
            if state.open != self.open {
                state.open = self.open;
                state.visible = self.open;
                state.timer = None;
                if self.open {
                    state.restored_at = None;
                    state.countdown = Countdown::new(duration);
                }
            }
            if self.restored {
                state.restore();
            }
            if state.focused != focused {
                state.hold(state.hovered, focused);
            }
        });
        arm(&state, window, cx);

        let (visible, restored_at, left, paused) = {
            let state = state.read(cx);
            (
                state.visible,
                state.restored_at,
                state.countdown.left(),
                state.countdown.paused(),
            )
        };
        let restored = restored_at.is_some();
        // The frames of the bar running down.
        if visible && !restored && self.show_progress && !paused && !left.is_zero() {
            window.request_animation_frame();
        }

        let top = self.position.top();
        let Some(presence) = motion::presence(window, cx, child_id(&id, "presence"), visible, Spring::SNAPPY) else {
            return div().absolute().into_any_element();
        };
        let travel = if visible { 16. } else { 10. };
        let scale = motion::lerp(metrics.enter_scale, 1., presence);
        let y = (1. - presence) * if top { -travel } else { travel };

        let theme = cx.theme().clone();
        let sm = window.viewport_size().width >= BREAKPOINT_SM;
        let progress = if duration.is_zero() {
            1.
        } else {
            left.as_secs_f32() / duration.as_secs_f32()
        };

        let icon: AnyElement = if restored {
            let pop = if motions.restored_pop {
                motion::animate_from(window, cx, child_id(&id, "restored"), 0., 1., Spring::SNAPPY)
            } else {
                1.
            };
            Icon::new(IconName::Check)
                .color(colors.restored_icon)
                .scale(pop)
                .into_any_element()
        } else if let Some(icon) = self.icon {
            icon
        } else {
            variant_icon(self.variant, &theme).into_any_element()
        };

        let rings = [Ring::focus_ring(&theme).color(colors.focus_ring)];
        let rings = rings.map(|ring| ring.sized(metrics.focus_ring_width, metrics.focus_ring_offset));
        // How far a button's colors have come in under the pointer, when they move.
        let hover_of = |name: &'static str, window: &mut Window, cx: &mut App| {
            motions.hover.map(|tween| {
                let key = child_id(&id, name);
                let pointer = Pointer::of(window, cx, &key);
                let target = if pointer.hovered { 1. } else { 0. };
                let along = motion::animate(window, cx, child_id(&key, "along"), target, tween);
                (pointer, along)
            })
        };
        let undo_hover = hover_of("undo-hover", window, cx);
        let close_hover = hover_of("close-hover", window, cx);

        let undo = (!restored).then(|| {
            let state = state.clone();
            let on_undo = self.on_undo.clone();
            let focus = keyed_focus(window, cx, child_id(&id, "undo-focus"), true);
            let focus_visible = is_focus_visible(&focus, window, cx);
            let button = div()
                .id(child_id(&id, "undo"))
                .track_focus(&focus)
                .flex()
                .items_center()
                .gap_1()
                .px_2p5()
                .py_1()
                .rounded(theme.rounded_md())
                .border_1()
                .tw_text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.text)
                .cursor_pointer()
                .child(Icon::new(IconName::Undo2).size(px(12.)).color(colors.undo_icon))
                .child(self.undo_label)
                // `focus-ring`
                .children(focus_rings(focus_visible, theme.rounded_md(), 1., &rings));
            let undo: Handler = Rc::new(move |window, cx| {
                let first = state.update(cx, |state, cx| {
                    cx.notify();
                    state.restore()
                });
                arm(&state, window, cx);
                if first && let Some(on_undo) = &on_undo {
                    on_undo(window, cx);
                }
            });
            let button = pressed_by(button, self.act_on_key_down, undo);
            match &undo_hover {
                Some((pointer, along)) => pointer.track(
                    button
                        .bg(motion::mix_css(
                            colors.undo_background,
                            colors.undo_background_hover,
                            *along,
                        ))
                        .border_color(motion::mix_css(colors.undo_border, colors.undo_border_hover, *along)),
                ),
                None => button
                    .bg(colors.undo_background)
                    .border_color(colors.undo_border)
                    .hover(|style| {
                        style
                            .bg(colors.undo_background_hover)
                            .border_color(colors.undo_border_hover)
                    }),
            }
        });

        let close_group = "undo-toast-close";
        let close_focus = keyed_focus(window, cx, child_id(&id, "close-focus"), true);
        let close = div()
            .id(child_id(&id, "close"))
            .debug_selector(|| "undo-toast-close".into())
            .track_focus(&close_focus)
            .group(close_group)
            .p_1()
            .rounded(theme.rounded_md())
            .cursor_pointer()
            // `focus-ring`
            .children(focus_rings(
                is_focus_visible(&close_focus, window, cx),
                theme.rounded_md(),
                0.,
                &rings,
            ));
        let dismiss_toast: Handler = {
            let state = state.clone();
            Rc::new(move |window, cx| dismiss(&state, window, cx))
        };
        let close = pressed_by(close, self.act_on_key_down, dismiss_toast);
        let cross = Icon::new(IconName::X).size(px(14.));
        let close = match &close_hover {
            Some((pointer, along)) => {
                let clear = colors.close_background_hover.opacity(0.);
                pointer.track(
                    close
                        .bg(motion::mix_css(clear, colors.close_background_hover, *along))
                        .child(cross.color(motion::mix_css(colors.close_icon, colors.close_icon_hover, *along))),
                )
            }
            None => close.hover(|style| style.bg(colors.close_background_hover)).child(
                cross
                    .color(colors.close_icon)
                    .group_hover_color(close_group, colors.close_icon_hover),
            ),
        };

        let text = div()
            .flex_1()
            .min_w_0()
            .pr(px(metrics.text_padding_right))
            .child(
                div()
                    .text_size(px(metrics.title_size))
                    .line_height(px(metrics.title_line_height))
                    .font_weight(metrics.title_weight)
                    .text_color(colors.text)
                    .truncate()
                    .child(TruncatedText::new(if restored {
                        self.restored_message
                    } else {
                        self.title
                    })),
            )
            .children((!restored && !self.description.is_empty()).then(|| {
                div()
                    .mt_0p5()
                    .text_size(px(11.))
                    .line_height(relative(1.5))
                    .text_color(theme.text_secondary)
                    .truncate()
                    .child(TruncatedText::new(self.description))
            }));

        let row = div()
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .size_8()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(theme.rounded_lg())
                    .bg(colors.icon_background)
                    .border_1()
                    .border_color(colors.border)
                    .child(icon),
            )
            .child(text)
            .children((!restored || self.show_close_when_restored).then(|| {
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_1p5()
                    .children(undo)
                    .child(close)
            }));

        let bar = (self.show_progress && !restored).then(|| {
            let (track, left) = (colors.progress_track, colors.progress);
            if !metrics.rounded_progress {
                return div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(px(2.))
                    .bg(track)
                    .child(div().h_full().w(relative(progress)).bg(left))
                    .into_any_element();
            }
            let radius = theme.rounded_xl() - px(1.);
            canvas(
                |_, _, _| {},
                move |inside, _, window, _| paint_progress(window, inside, radius, progress, track, left),
            )
            .absolute()
            .inset_0()
            .into_any_element()
        });

        let mut toast = div()
            .id(child_id(&id, "toast"))
            .debug_selector(|| "undo-toast".into())
            .relative()
            .top(px(y))
            .opacity(presence.clamp(0., 1.))
            .overflow_hidden()
            .rounded(theme.rounded_xl())
            .border_1()
            .text_color(colors.text)
            .p(px(metrics.padding.unwrap_or(if sm { 16. } else { 14. })))
            .min_w(px(metrics.min_width.unwrap_or(if sm { 340. } else { 280. })))
            .max_w(px(metrics.max_width))
            .when(metrics.fill_width, |toast| toast.w_full())
            .font_family(theme.font_sans.clone())
            .when_some(within, |toast, handle| toast.track_focus(&handle))
            .on_hover(move |hovered, window, cx| {
                state.update(cx, |state, cx| {
                    state.hold(*hovered, state.focused);
                    cx.notify();
                });
                arm(&state, window, cx);
            });
        toast = if metrics.enter_scale == 1. {
            toast
                .border_color(colors.border)
                .bg(colors.background)
                .shadow(colors.shadow.clone())
                .child(row)
        } else {
            // The ground alone scales, about the toast's middle: GPUI cannot scale a `div` and its text. Nothing is
            // cut, so that its shadow shows.
            toast.style().overflow = Default::default();
            // The toast's box with its border, from whose edges the ground is inset; GPUI places an absolute child
            // inside the border.
            let edge = px(-1.);
            toast
                .border_color(gpui::transparent_black())
                .child(
                    div().absolute().top(edge).left(edge).right(edge).bottom(edge).child(
                        div()
                            .debug_selector(|| "undo-toast-ground".into())
                            .absolute()
                            .inset(relative((1. - scale) / 2.))
                            .rounded(theme.rounded_xl())
                            .border_1()
                            .border_color(colors.border)
                            .bg(colors.background)
                            .shadow(colors.shadow.clone()),
                    ),
                )
                .child(row)
        };
        let mut toast = toast.children(bar);
        toast.style().refine(&self.style);

        let layer = edge_layer_at(
            window,
            self.priority,
            px(metrics.side_margin),
            top,
            self.position.align(),
            toast,
        );
        div().absolute().child(layer).into_any_element()
    }
}

/// The progress bar along the bottom of `inside`, cut to its bottom corners.
fn paint_progress(
    window: &mut Window,
    inside: Bounds<Pixels>,
    radius: Pixels,
    progress: f32,
    track_color: Hsla,
    color: Hsla,
) {
    let track = Bounds::from_corners(point(inside.left(), inside.bottom() - px(2.)), inside.bottom_right());
    let left = Bounds::from_corners(
        track.origin,
        point(track.left() + track.size.width * progress, track.bottom()),
    );
    for (cut, color) in [(track, track_color), (left, color)] {
        window.with_content_mask(Some(ContentMask { bounds: cut }), |window| {
            window.paint_quad(fill(inside, color).corner_radii(radius));
        });
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestBackgroundExecutorExt as _;
    use std::time::Duration;

    use super::{Countdown, ToastState, UndoToast};
    use crate::theme::Theme;

    fn state() -> ToastState {
        ToastState {
            open: true,
            visible: true,
            duration: Duration::from_secs(5),
            countdown: Countdown::new(Duration::from_secs(5)),
            timer: None,
            on_dismiss: None,
            restored_at: None,
            hovered: false,
            focused: false,
        }
    }

    #[test]
    fn the_time_stops_while_the_pointer_or_the_focus_holds_the_toast() {
        let mut state = state();
        state.hold(true, false);
        state.hold(true, true);
        state.hold(false, true);
        assert!(state.countdown.paused());
        state.hold(false, false);
        assert!(!state.countdown.paused());
    }

    #[test]
    fn it_is_undone_once() {
        let mut state = state();
        assert!(state.restore());
        let at = state.restored_at;
        assert!(!state.restore());
        assert_eq!(state.restored_at, at);
    }

    #[test]
    fn sizes_and_colors_take_the_callers() {
        let theme = Theme::dark();
        let (metrics, colors, motions) = UndoToast::new("t")
            .metrics(|metrics| metrics.max_width = 384.)
            .colors(|colors| colors.progress = colors.text)
            .motion(|motion| motion.restored_pop = false)
            .resolved(&theme);
        assert_eq!((metrics.max_width, metrics.side_margin), (384., 20.));
        assert_eq!(colors.progress, theme.text_primary);
        assert_eq!(colors.background, theme.surface);
        assert!(!motions.restored_pop && motions.hover.is_none());
    }

    /// A test window with a toast, and how often its `on_dismiss` ran.
    fn page(
        restored: bool,
        cx: &mut gpui::TestAppContext,
    ) -> (std::rc::Rc<std::cell::Cell<u32>>, gpui::VisualTestContext) {
        use gpui::IntoElement;

        let dismissed = std::rc::Rc::new(std::cell::Cell::new(0));
        let (_, cx) = cx.add_window_view({
            let dismissed = dismissed.clone();
            move |_, _| crate::focus::Holder {
                draw: std::rc::Rc::new(move || {
                    let dismissed = dismissed.clone();
                    UndoToast::new("t")
                        .restored(restored)
                        .on_dismiss(move |_, _| dismissed.set(dismissed.get() + 1))
                        .into_any_element()
                }),
                keys: Default::default(),
            }
        });
        cx.run_until_parked_with_frame();
        (dismissed, cx)
    }

    /// Lets the timers run for `seconds`; no frame is asked for.
    fn pass(seconds: f32, cx: &mut gpui::VisualTestContext) {
        cx.background_executor().advance_clock(Duration::from_secs_f32(seconds));
        cx.run_until_parked_with_frame();
    }

    #[gpui::test]
    fn the_time_runs_out_without_a_frame(cx: &mut gpui::TestAppContext) {
        let (dismissed, mut cx) = page(false, cx);
        let cx = &mut cx;
        pass(4., cx);
        assert_eq!(dismissed.get(), 0);
        pass(1.1, cx);
        assert_eq!(dismissed.get(), 1);
        pass(10., cx);
        assert_eq!(dismissed.get(), 1);
    }

    #[gpui::test]
    fn the_pointer_stops_the_timer(cx: &mut gpui::TestAppContext) {
        use gpui::{Modifiers, point, px};

        let (dismissed, mut cx) = page(false, cx);
        let cx = &mut cx;
        let size = cx.update(|window, _| window.viewport_size());
        cx.simulate_mouse_move(
            point(size.width / 2., size.height - px(50.)),
            None,
            Modifiers::default(),
        );
        pass(10., cx);
        assert_eq!(dismissed.get(), 0);
        cx.simulate_mouse_move(point(px(1.), px(1.)), None, Modifiers::default());
        pass(5.1, cx);
        assert_eq!(dismissed.get(), 1);
    }

    #[gpui::test]
    fn an_undone_toast_closes_after_its_message(cx: &mut gpui::TestAppContext) {
        let (dismissed, mut cx) = page(true, cx);
        let cx = &mut cx;
        pass(1., cx);
        assert_eq!(dismissed.get(), 0);
        pass(0.5, cx);
        assert_eq!(dismissed.get(), 1);
    }

    #[gpui::test]
    fn the_buttons_act_as_the_key_goes_down_when_asked(cx: &mut gpui::TestAppContext) {
        use gpui::{IntoElement, KeyDownEvent, KeyUpEvent, Keystroke};

        for on_down in [false, true] {
            let dismissed = std::rc::Rc::new(std::cell::Cell::new(0));
            let (_, mut cx) = cx.add_window_view({
                let dismissed = dismissed.clone();
                move |_, _| crate::focus::Holder {
                    draw: std::rc::Rc::new(move || {
                        let dismissed = dismissed.clone();
                        UndoToast::new("t")
                            .act_on_key_down(on_down)
                            .on_dismiss(move |_, _| dismissed.set(dismissed.get() + 1))
                            .into_any_element()
                    }),
                    keys: Default::default(),
                }
            });
            let cx = &mut cx;
            cx.run_until_parked_with_frame();
            // Undo, then the ×.
            cx.update(|window, cx| {
                window.focus_next(cx);
                window.focus_next(cx);
            });
            cx.run_until_parked_with_frame();

            let keystroke = Keystroke::parse("enter").unwrap();
            cx.simulate_event(KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            });
            assert_eq!(dismissed.get(), u32::from(on_down), "{on_down}");
            cx.simulate_event(KeyUpEvent { keystroke });
            assert_eq!(dismissed.get(), 1, "{on_down}");
        }
    }

    #[gpui::test]
    fn a_scaled_ground_fills_the_toast_and_a_restored_one_may_have_no_button(cx: &mut gpui::TestAppContext) {
        for show in [true, false] {
            let (_, mut cx) = cx.add_window_view(move |_, _| crate::focus::Holder {
                draw: std::rc::Rc::new(move || {
                    use gpui::IntoElement;

                    UndoToast::new("t")
                        .open(true)
                        .title("Deleted")
                        .restored(true)
                        .show_close_when_restored(show)
                        .metrics(|m| m.enter_scale = 0.96)
                        .into_any_element()
                }),
                keys: Default::default(),
            });
            let cx = &mut cx;
            // It comes in by the clock of the test.
            for _ in 0..3 {
                cx.update(|window, _| window.refresh());
                cx.run_until_parked_with_frame();
                cx.background_executor()
                    .advance_clock(std::time::Duration::from_millis(400));
            }
            cx.update(|window, _| window.refresh());
            cx.run_until_parked_with_frame();
            let toast = cx.debug_bounds("undo-toast").expect("drawn");
            assert_eq!(cx.debug_bounds("undo-toast-ground"), Some(toast));
            assert_eq!(cx.debug_bounds("undo-toast-close").is_some(), show);
        }
    }
}
