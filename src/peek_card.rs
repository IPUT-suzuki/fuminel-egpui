//! EasyUI's Peek Card (<https://easyui.site/components/peek-card>): a card of details (a payment, its customer and
//! its figures) that shows above or below its trigger a moment after the pointer comes over it.
//!
//! The card shows [`PeekCard::delay`] after the pointer comes over the trigger or the card, and hides when it leaves
//! them; a click on the trigger shows or hides it, and a click elsewhere hides it. It is drawn over the rest of the
//! window.
//!
//! # EasyUI との違い
//!
//! - The card's `scale` (0.96) is not drawn: GPUI cannot scale a `div` and its text. It still fades and moves 6px in
//!   (4px out).
//! - The card is drawn over the window (`deferred`), which puts its copy button at the end of GPUI's tab order: Tab
//!   on the trigger moves to it, and on from it to what follows the trigger, as in EasyUI's DOM. Shift+Tab from what
//!   follows the trigger moves to the trigger, where a browser moves to the copy button.
//! - `actions` and the customer's `avatar` are taken but not drawn, as in EasyUI.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnimationExt, AnyElement, App, Bounds, BoxShadow, ClipboardItem, ElementId, Entity, FocusHandle, FontWeight, Hsla,
    IntoElement, ParentElement, Pixels, Refineable, RenderOnce, SharedString, StyleRefinement, Styled, Task, Window,
    deferred, div, prelude::*, px, relative, rgb, rgba,
};

use crate::focus::{is_focus_visible, keyed_focus, popover_tab};
use crate::icon::{Icon, IconName};
use crate::layout;
use crate::motion::{self, Spring, Transition, Tween};
use crate::overlay::{Ring, child_id, focus_rings, pulse};
use crate::tailwind::TailwindText;
use crate::tailwind::{BREAKPOINT_SM, EMERALD_400, WHITE};
use crate::theme::{ActiveTheme, Theme, shadow};
use crate::truncate::TruncatedText;

/// The customer of a [`PeekCardData`].
#[derive(Clone, Debug, PartialEq)]
pub struct PeekCustomer {
    /// Their name; its first two letters are their avatar.
    pub name: SharedString,
    /// Their email, which the card's copy button copies.
    pub email: SharedString,
    /// An image of them (not drawn, as in EasyUI).
    pub avatar: Option<SharedString>,
}

/// What a [`PeekAction`] does.
pub type PeekActionHandler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// An action of a [`PeekCardData`] (not drawn, as in EasyUI).
#[derive(Clone)]
pub struct PeekAction {
    /// Its label.
    pub label: SharedString,
    /// What it does.
    pub on_click: Option<PeekActionHandler>,
}

/// What a [`PeekCard`] shows.
#[derive(Clone)]
pub struct PeekCardData {
    /// The heading.
    pub title: SharedString,
    /// The smaller text under it.
    pub subtitle: Option<SharedString>,
    /// The amount at the heading's right.
    pub amount: Option<SharedString>,
    /// The status at the bottom right ("Active" when none).
    pub status: Option<SharedString>,
    /// Who it is about.
    pub customer: Option<PeekCustomer>,
    /// When it happened, at the bottom; without it there is no bottom row.
    pub timestamp: Option<SharedString>,
    /// Labels and values, one to a row.
    pub metadata: Vec<(SharedString, SharedString)>,
    /// Actions (not drawn, as in EasyUI).
    pub actions: Vec<PeekAction>,
}

impl Default for PeekCardData {
    /// EasyUI's sample payment.
    fn default() -> Self {
        Self {
            title: "Payment #3948".into(),
            subtitle: Some("Stripe Direct Charge".into()),
            amount: Some("$249.00".into()),
            status: Some("Succeeded".into()),
            customer: Some(PeekCustomer {
                name: "Alexander Wright".into(),
                email: "alex.w@acme-corp.com".into(),
                avatar: None,
            }),
            timestamp: Some("Oct 24, 2026 at 2:15 PM".into()),
            metadata: vec![
                ("Method".into(), "Mastercard •••• 4242".into()),
                ("Fee".into(), "$7.52 (3%)".into()),
                ("Risk Score".into(), "Normal (08)".into()),
            ],
            actions: Vec::new(),
        }
    }
}

/// Where a [`PeekCard`] shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum PeekPlacement {
    /// Above the trigger.
    Top,
    /// Below the trigger.
    Bottom,
    /// Above, unless there is less than 220px above it and more below.
    #[default]
    Auto,
    /// Below, unless there is under [`PeekCardMetrics::room_below`] there and more above.
    PreferBottom,
}

/// Where a [`PeekCard`]'s card stands across its trigger.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum PeekAlign {
    /// Its middle at the trigger's middle.
    #[default]
    Center,
    /// Its left edge at the trigger's left edge.
    Start,
}

/// The sizes of a [`PeekCard`]'s card, in px, as [`PeekCard::metrics`] gets them.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct PeekCardMetrics {
    /// The card's width. `None` is 320px, or 288px in a window narrower than 640px.
    pub width: Option<f32>,
    /// The room inside the card's edge.
    pub padding: f32,
    /// The card's corners.
    pub radius: Pixels,
    /// Between the trigger and the card.
    pub gap: f32,
    /// How far the card moves away from the trigger as it comes in.
    pub enter_travel: f32,
    /// How far it moves back as it goes.
    pub exit_travel: f32,
    /// The scale the card's ground, edge and shadow come in from and go to; what is in it keeps its size.
    pub scale: f32,
    /// The room below that [`PeekPlacement::PreferBottom`] wants.
    pub room_below: f32,
    /// The corners of the focus ring around the trigger.
    pub trigger_radius: Pixels,
}

/// The colors of a [`PeekCard`], as [`PeekCard::colors`] gets them.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct PeekCardColors {
    /// The card's ground.
    pub background: Hsla,
    /// The card's edge.
    pub border: Hsla,
    /// The card's text.
    pub text: Hsla,
    /// The card's shadows.
    pub shadow: Vec<BoxShadow>,
    /// The ring around the trigger while a key has its focus.
    pub focus_ring: Hsla,
}

/// How a [`PeekCard`]'s card moves, as [`PeekCard::motion`] gets it.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct PeekCardMotion {
    /// Coming in.
    pub enter: Transition,
    /// Going.
    pub exit: Transition,
    /// The card fading as it goes, when not along [`PeekCardMotion::exit`].
    pub exit_fade: Option<Transition>,
}

impl Default for PeekCardMotion {
    fn default() -> Self {
        Self {
            enter: Spring::SNAPPY.into(),
            exit: Tween::ease_in_out(0.12).into(),
            exit_fade: None,
        }
    }
}

type MetricsEdit = Box<dyn Fn(&mut PeekCardMetrics)>;
type ColorsEdit = Box<dyn Fn(&mut PeekCardColors)>;
type MotionEdit = Box<dyn Fn(&mut PeekCardMotion)>;

type ContentBuilder = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement + 'static>;

/// A card of details over its trigger. See the [module](self).
///
/// ```no_run
/// use egpui::PeekCard;
/// use gpui::{div, prelude::*};
/// # fn view() -> impl gpui::IntoElement {
/// PeekCard::new("payment").child(div().child("Payment #3948"))
/// # }
/// ```
#[derive(IntoElement)]
pub struct PeekCard {
    id: ElementId,
    children: Vec<AnyElement>,
    data: PeekCardData,
    render_content: Option<ContentBuilder>,
    delay: Duration,
    hover_on_card: bool,
    placement: PeekPlacement,
    is_loading: bool,
    align: PeekAlign,
    toggle_on_click: bool,
    metrics: Option<MetricsEdit>,
    colors: Option<ColorsEdit>,
    motion: Option<MotionEdit>,
    style: StyleRefinement,
}

impl PeekCard {
    /// A peek card of EasyUI's sample payment. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            children: Vec::new(),
            data: PeekCardData::default(),
            render_content: None,
            delay: Duration::from_millis(200),
            hover_on_card: true,
            placement: PeekPlacement::default(),
            is_loading: false,
            align: PeekAlign::default(),
            toggle_on_click: true,
            metrics: None,
            colors: None,
            motion: None,
            style: StyleRefinement::default(),
        }
    }

    /// What the card shows.
    pub fn data(mut self, data: PeekCardData) -> Self {
        self.data = data;
        self
    }

    /// Draws the card's content with `render`, in place of the data.
    pub fn render_content<E: IntoElement>(mut self, render: impl FnOnce(&mut Window, &mut App) -> E + 'static) -> Self {
        self.render_content = Some(Box::new(move |window, cx| render(window, cx).into_any_element()));
        self
    }

    /// Whether the pointer on the card keeps it: it opens the card after [`PeekCard::delay`], and closes it as it
    /// leaves (`true` by default). With `false` the card ignores the pointer, so a card the pointer left the trigger
    /// of stays closed.
    pub fn hover_on_card(mut self, hover: bool) -> Self {
        self.hover_on_card = hover;
        self
    }

    /// How long the pointer is over the trigger before the card shows (200ms).
    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    /// Where the card shows.
    pub fn placement(mut self, placement: PeekPlacement) -> Self {
        self.placement = placement;
        self
    }

    /// Shows pulsing gray bars in place of the content.
    pub fn is_loading(mut self, loading: bool) -> Self {
        self.is_loading = loading;
        self
    }

    /// Where the card stands across the trigger.
    pub fn align(mut self, align: PeekAlign) -> Self {
        self.align = align;
        self
    }

    /// Whether a click on the trigger hides a card that is showing. Without it a click only shows the card.
    pub fn toggle_on_click(mut self, toggle_on_click: bool) -> Self {
        self.toggle_on_click = toggle_on_click;
        self
    }

    /// Changes the card's sizes.
    pub fn metrics(mut self, edit: impl Fn(&mut PeekCardMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }

    /// Changes the theme's colors of the card.
    pub fn colors(mut self, edit: impl Fn(&mut PeekCardColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes how the card moves.
    pub fn motion(mut self, edit: impl Fn(&mut PeekCardMotion) + 'static) -> Self {
        self.motion = Some(Box::new(edit));
        self
    }

    fn resolved(&self, theme: &Theme) -> (PeekCardMetrics, PeekCardColors, PeekCardMotion) {
        let mut metrics = PeekCardMetrics {
            width: None,
            padding: 16.,
            radius: theme.rounded_xl(),
            gap: 8.,
            enter_travel: 6.,
            exit_travel: 4.,
            scale: 1.,
            room_below: 180.,
            trigger_radius: theme.rounded(),
        };
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        let mut colors = PeekCardColors {
            background: theme.surface,
            border: theme.border,
            text: theme.text_primary,
            shadow: vec![shadow(0., 16., 40., 0., rgba(0x00000099).into())],
            focus_ring: theme.accent_ring,
        };
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        let mut motions = PeekCardMotion::default();
        if let Some(edit) = &self.motion {
            edit(&mut motions);
        }
        (metrics, colors, motions)
    }
}

/// The trigger's styles (`className`).
impl Styled for PeekCard {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for PeekCard {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

#[derive(Default)]
struct PeekState {
    open: bool,
    below: bool,
    room_below: f32,
    pending: Option<Task<()>>,
    copied: Option<Task<()>>,
    bounds: Bounds<Pixels>,
    /// Whether the focus was on the trigger or inside it (the card is inside it in EasyUI's DOM) when last drawn.
    focus_within: bool,
}

impl PeekState {
    fn place(&mut self, placement: PeekPlacement, window_height: Pixels) {
        let above = self.bounds.top();
        let below = window_height - self.bounds.bottom();
        self.below = match placement {
            PeekPlacement::Top => false,
            PeekPlacement::Bottom => true,
            PeekPlacement::Auto => above < px(220.) && below > above,
            PeekPlacement::PreferBottom => below >= px(self.room_below) || above < below,
        };
    }
}

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

/// Shows the card after `delay`, placed by where the trigger is then.
fn open_after(state: &Entity<PeekState>, delay: Duration, placement: PeekPlacement, window: &mut Window, cx: &mut App) {
    let target = state.clone();
    let task = window.spawn(cx, async move |cx| {
        cx.background_executor().timer(delay).await;
        cx.update(|window, cx| {
            let height = window.viewport_size().height;
            target.update(cx, |state, cx| {
                state.place(placement, height);
                state.open = true;
                cx.notify();
            })
        })
        .ok();
    });
    state.update(cx, |state, _| state.pending = Some(task));
}

fn hover_handler(
    state: &Entity<PeekState>,
    delay: Duration,
    placement: PeekPlacement,
) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    let state = state.clone();
    move |hovered, window, cx| {
        if *hovered {
            open_after(&state, delay, placement, window, cx);
        } else {
            state.update(cx, |state, cx| {
                state.pending = None;
                state.open = false;
                cx.notify();
            });
        }
    }
}

impl RenderOnce for PeekCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let (metrics, colors, motions) = self.resolved(cx.theme());
        let state = window.use_keyed_state(child_id(&id, "state"), cx, |_, _| PeekState::default());
        state.update(cx, |state, _| state.room_below = metrics.room_below);
        // `tabIndex={0}`, and `onFocus` and `onBlur`, which bubble: the card opens when the focus comes to the trigger
        // or into the card, and closes when it leaves them.
        let focus = keyed_focus(window, cx, child_id(&id, "focus"), true);
        let focus_within = focus.contains_focused(window, cx);
        if focus_within != state.read(cx).focus_within {
            let height = window.viewport_size().height;
            state.update(cx, |state, _| {
                state.focus_within = focus_within;
                state.pending = None;
                if focus_within {
                    state.place(self.placement, height);
                }
                state.open = focus_within;
            });
        }
        let custom_content = self.render_content.is_some();
        let copy_focus = keyed_focus(window, cx, child_id(&id, "copy-focus"), true);
        let copy_visible = is_focus_visible(&copy_focus, window, cx);
        let (open, below, copied) = {
            let state = state.read(cx);
            (state.open, state.below, state.copied.is_some())
        };
        let theme = cx.theme().clone();
        let delay = self.delay;
        let placement = self.placement;

        // In with `springSnappy`, out with a 0.12s tween.
        let transition = if open { motions.enter } else { motions.exit };
        let fade = motions
            .exit_fade
            .map(|exit| if open { motions.enter } else { exit })
            .and_then(|transition| motion::presence(window, cx, child_id(&id, "fade"), open, transition));
        let align = self.align;
        let card = motion::presence(window, cx, child_id(&id, "presence"), open, transition).map(|shown| {
            let travel = (1. - shown)
                * if open {
                    metrics.enter_travel
                } else {
                    metrics.exit_travel
                };
            let y = if below { -travel } else { travel };
            // A fade of its own has its own course, and goes by it once it has gone.
            let opacity = match motions.exit_fade {
                Some(_) => fade.unwrap_or(0.),
                None => shown,
            };
            let width = match metrics.width {
                Some(width) => px(width),
                None if window.viewport_size().width >= BREAKPOINT_SM => px(320.),
                None => px(288.),
            };
            let content = match self.render_content {
                Some(render) => render(window, cx),
                None if self.is_loading => skeleton(&id, &theme).into_any_element(),
                None => {
                    details(&id, &self.data, &state, copied, (&copy_focus, copy_visible), &theme).into_any_element()
                }
            };
            let outside = {
                let state = state.clone();
                move |event: &gpui::MouseDownEvent, _: &mut Window, cx: &mut App| {
                    if !state.read(cx).bounds.contains(&event.position) {
                        state.update(cx, |state, cx| {
                            state.pending = None;
                            state.open = false;
                            cx.notify();
                        });
                    }
                }
            };
            let card = div()
                .id(child_id(&id, "card"))
                .debug_selector(|| "peek-card".into())
                .occlude()
                .relative()
                .top(px(y))
                .opacity(opacity.clamp(0., 1.))
                .flex_none()
                .w(width)
                .rounded(metrics.radius)
                .border_1()
                .p(px(metrics.padding))
                .text_color(colors.text)
                .font_family(theme.font_sans.clone())
                .cursor_default()
                .when(self.hover_on_card, |card| {
                    card.on_hover(hover_handler(&state, delay, placement))
                })
                .when(open, |card| card.on_mouse_down_out(outside));
            let card = if metrics.scale == 1. {
                card.border_color(colors.border)
                    .bg(colors.background)
                    .shadow(colors.shadow.clone())
                    .child(content)
            } else {
                // The ground alone scales, about the card's middle: GPUI cannot scale a `div` and its text.
                let scale = motion::lerp(metrics.scale, 1., shown);
                // The card's box with its border, from whose edges the ground is inset; GPUI places an absolute child
                // inside the border.
                let edge = px(-1.);
                card.border_color(gpui::transparent_black())
                    .child(
                        div().absolute().top(edge).left(edge).right(edge).bottom(edge).child(
                            div()
                                .debug_selector(|| "peek-card-ground".into())
                                .absolute()
                                .inset(relative((1. - scale) / 2.))
                                .rounded(metrics.radius)
                                .border_1()
                                .border_color(colors.border)
                                .bg(colors.background)
                                .shadow(colors.shadow.clone()),
                        ),
                    )
                    .child(div().relative().child(content))
            };
            // `left-1/2 -translate-x-1/2`, and `bottom-full mb-2` or `top-full mt-2`.
            let edge = div().absolute().left_0().right_0().flex();
            let edge = match align {
                PeekAlign::Center => edge.justify_center(),
                PeekAlign::Start => edge.justify_start(),
            };
            let edge = if below {
                edge.top_full().items_start().child(card.mt(px(metrics.gap)))
            } else {
                edge.bottom_full().items_end().child(card.mb(px(metrics.gap)))
            };
            deferred(edge).with_priority(1)
        });

        let measure = {
            let state = state.clone();
            layout::on_bounds(move |bounds, _, cx| state.update(cx, |state, _| state.bounds = bounds))
        };

        let toggle_on_click = self.toggle_on_click;
        let toggle = {
            let state = state.clone();
            move |event: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                // A `div` with `tabIndex` is not clicked by Enter or Space, as a button is.
                if event.is_keyboard() {
                    return;
                }
                let height = window.viewport_size().height;
                state.update(cx, |state, cx| {
                    state.place(placement, height);
                    state.pending = None;
                    state.open = !(toggle_on_click && state.open);
                    cx.notify();
                });
            }
        };

        // The copy button follows the trigger in EasyUI's DOM.
        let shows_copy = card.is_some() && !custom_content && !self.is_loading && self.data.customer.is_some();
        let stops = if shows_copy { vec![copy_focus] } else { Vec::new() };
        let focus_visible = is_focus_visible(&focus, window, cx);
        let mut trigger = div()
            .id(id)
            .track_focus(&focus)
            .on_key_down({
                let focus = focus.clone();
                move |event, window, cx| {
                    popover_tab(event, &focus, &stops, window, cx);
                }
            })
            .relative()
            .flex()
            .items_center()
            .cursor_pointer()
            .rounded(metrics.trigger_radius)
            .font_family(theme.font_sans.clone())
            .on_hover(hover_handler(&state, delay, placement))
            .on_click(toggle);
        trigger.style().refine(&self.style);
        trigger
            .child(measure)
            .children(self.children)
            // `focus-ring rounded`
            .children(focus_rings(
                focus_visible,
                metrics.trigger_radius,
                0.,
                &[Ring::focus_ring(&theme).color(colors.focus_ring)],
            ))
            .children(card)
    }
}

/// `animate-pulse` gray bars.
fn skeleton(id: &ElementId, theme: &Theme) -> impl IntoElement {
    let bar = |height: f32| div().h(px(height)).rounded(theme.rounded()).bg(theme.surface_raised);
    div()
        .flex()
        .flex_col()
        .gap_2p5()
        .child(bar(16.).w(relative(2. / 3.)))
        .child(bar(40.))
        .child(bar(16.).w(relative(0.5)))
        .with_animation(
            child_id(id, "pulse"),
            gpui::Animation::new(Duration::from_secs(2)).repeat(),
            |bars, t| bars.opacity(pulse(t)),
        )
}

fn details(
    id: &ElementId,
    data: &PeekCardData,
    state: &Entity<PeekState>,
    copied: bool,
    (copy_focus, copy_visible): (&FocusHandle, bool),
    theme: &Theme,
) -> impl IntoElement {
    let header = div()
        .flex()
        .items_start()
        .justify_between()
        .gap_2()
        .border_b_1()
        .border_color(theme.border)
        .pb_2p5()
        .child(
            div()
                .child(
                    div()
                        .tw_text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .child(data.title.clone()),
                )
                .children(
                    data.subtitle
                        .clone()
                        .map(|subtitle| div().text_size(px(11.)).text_color(theme.text_subtle).child(subtitle)),
                ),
        )
        .children(data.amount.clone().map(|amount| {
            div()
                .font_family(theme.font_mono.clone())
                .tw_text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_primary)
                .bg(theme.surface_raised)
                .px_2()
                .py_0p5()
                .rounded(theme.rounded())
                .border_1()
                .border_color(theme.border)
                .child(amount)
        }));

    let customer = data.customer.clone().map(|customer| {
        let initials: String = customer.name.chars().take(2).collect::<String>().to_uppercase();
        let group = "peek-card-copy";
        let email = customer.email.clone();
        let state = state.clone();
        div()
            .flex()
            .items_center()
            .justify_between()
            .p_2()
            .rounded(theme.rounded_lg())
            .bg(theme.surface_raised)
            .border_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .child(
                        div()
                            .size_6()
                            .flex_none()
                            .rounded_full()
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(10.))
                            .text_color(theme.text_primary)
                            .child(initials),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text_primary)
                                    .truncate()
                                    .child(TruncatedText::new(customer.name.clone())),
                            )
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(theme.text_subtle)
                                    .truncate()
                                    .child(TruncatedText::new(customer.email.clone())),
                            ),
                    ),
            )
            .child(
                div()
                    .id(child_id(id, "copy"))
                    .track_focus(copy_focus)
                    .group(group)
                    .flex_none()
                    .p_1()
                    .rounded(theme.rounded())
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.surface))
                    .on_click(move |_, window, cx| {
                        cx.write_clipboard(
                            gpui::ClipboardKind::Standard,
                            ClipboardItem::new_string(email.to_string()),
                        );
                        // "Copied" for 2 seconds.
                        let target = state.clone();
                        let task = window.spawn(cx, async move |cx| {
                            cx.background_executor().timer(Duration::from_secs(2)).await;
                            target.update(cx, |state, cx| {
                                state.copied = None;
                                cx.notify();
                            });
                        });
                        state.update(cx, |state, cx| {
                            state.copied = Some(task);
                            cx.notify();
                        });
                    })
                    .child(if copied {
                        Icon::new(IconName::Check)
                            .size(px(12.))
                            .color(hex(EMERALD_400))
                            .into_any_element()
                    } else {
                        Icon::new(IconName::Copy)
                            .size(px(12.))
                            .color(theme.text_subtle)
                            .group_hover_color(group, hex(WHITE))
                            .into_any_element()
                    })
                    .children(focus_rings(copy_visible, theme.rounded(), 0., &[Ring::page(theme)])),
            )
    });

    let metadata = (!data.metadata.is_empty()).then(|| {
        div()
            .flex()
            .flex_col()
            .gap_1p5()
            .text_size(px(11.))
            .children(data.metadata.iter().map(|(label, value)| {
                div()
                    .flex()
                    .justify_between()
                    .text_color(theme.text_secondary)
                    .child(label.clone())
                    .child(
                        div()
                            .font_family(theme.font_mono.clone())
                            .text_color(theme.text_primary)
                            .child(value.clone()),
                    )
            }))
    });

    let footer = data.timestamp.clone().map(|timestamp| {
        div()
            .pt_2()
            .border_t_1()
            .border_color(theme.border)
            .flex()
            .justify_between()
            .items_center()
            .text_size(px(10.))
            .text_color(theme.text_subtle)
            .font_family(theme.font_mono.clone())
            .child(timestamp)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_color(hex(EMERALD_400))
                    .child(div().size_1p5().rounded_full().bg(hex(EMERALD_400)))
                    .child(data.status.clone().unwrap_or_else(|| "Active".into())),
            )
    });

    div()
        .flex()
        .flex_col()
        .gap_3()
        .tw_text_xs()
        .child(header)
        .children(customer)
        .children(metadata)
        .children(footer)
}

#[cfg(test)]
mod tests {
    use gpui::TestBackgroundExecutorExt as _;
    use gpui::{Bounds, point, px, size};

    use super::{PeekPlacement, PeekState};

    #[test]
    fn a_card_that_prefers_below_goes_above_only_without_the_room() {
        let below = |top: f32, window: f32| {
            let mut state = PeekState {
                room_below: 180.,
                bounds: Bounds::new(point(px(0.), px(top)), size(px(100.), px(20.))),
                ..PeekState::default()
            };
            state.place(PeekPlacement::PreferBottom, px(window));
            state.below
        };
        // 200px under the trigger.
        assert!(below(500., 720.));
        // 100px under it, 500px over it.
        assert!(!below(500., 620.));
        // 100px under it, but less over it.
        assert!(below(50., 170.));
    }

    #[gpui::test]
    fn a_card_the_pointer_left_opens_again_from_it_unless_told(cx: &mut gpui::TestAppContext) {
        use std::{cell::Cell, rc::Rc, time::Duration};

        use gpui::{Bounds, IntoElement, Modifiers, ParentElement, Pixels, Styled, canvas, div, point, px};

        for hover_on_card in [true, false] {
            let drawn: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::default();
            let (_, mut cx) = cx.add_window_view({
                let drawn = drawn.clone();
                move |_, _| crate::focus::Holder {
                    draw: Rc::new(move || {
                        let drawn = drawn.clone();
                        let trigger = div().w(px(100.)).h(px(20.));
                        let card = super::PeekCard::new("p")
                            .hover_on_card(hover_on_card)
                            .render_content(move |_, _| {
                                canvas(move |bounds, _, _| drawn.set(Some(bounds)), |_, _, _, _| {})
                                    .w_full()
                                    .h(px(60.))
                            })
                            .child(trigger);
                        // Room above, and no stretching of the trigger to the window's width.
                        div().flex().pt(px(300.)).pl(px(300.)).child(card).into_any_element()
                    }),
                    keys: Default::default(),
                }
            });
            let cx = &mut cx;
            cx.run_until_parked_with_frame();
            let settle = |cx: &mut gpui::VisualTestContext| {
                cx.background_executor().advance_clock(Duration::from_millis(300));
                cx.run_frame();
                // The card's course runs by the clock of the test.
                cx.background_executor().advance_clock(Duration::from_millis(400));
                for _ in 0..2 {
                    cx.update(|window, _| window.refresh());
                    cx.run_until_parked_with_frame();
                }
            };
            cx.simulate_mouse_move(point(px(320.), px(310.)), None, Modifiers::default());
            settle(cx);
            let card = drawn.get().expect("open");
            // Off the trigger, then onto the card while it leaves.
            cx.simulate_mouse_move(point(px(1.), px(1.)), None, Modifiers::default());
            cx.simulate_mouse_move(card.center(), None, Modifiers::default());
            settle(cx);
            drawn.set(None);
            settle(cx);
            assert_eq!(drawn.get().is_some(), hover_on_card);
        }
    }

    #[gpui::test]
    fn a_scaled_ground_fills_the_open_card(cx: &mut gpui::TestAppContext) {
        use std::{rc::Rc, time::Duration};

        use gpui::{IntoElement, Modifiers, ParentElement, Styled, div, point, px};

        let (_, mut cx) = cx.add_window_view(|_, _| crate::focus::Holder {
            draw: Rc::new(|| {
                let card = super::PeekCard::new("p")
                    .metrics(|m| m.scale = 0.96)
                    .render_content(|_, _| div().w_full().h(px(60.)))
                    .child(div().w(px(100.)).h(px(20.)));
                // Room above, and no stretching of the trigger to the window's width.
                div().flex().pt(px(300.)).pl(px(300.)).child(card).into_any_element()
            }),
            keys: Default::default(),
        });
        let cx = &mut cx;
        cx.run_until_parked_with_frame();
        cx.simulate_mouse_move(point(px(320.), px(310.)), None, Modifiers::default());
        cx.background_executor().advance_clock(Duration::from_millis(300));
        // It comes in by the clock of the test.
        for _ in 0..3 {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked_with_frame();
            cx.background_executor().advance_clock(Duration::from_millis(400));
        }
        cx.update(|window, _| window.refresh());
        cx.run_until_parked_with_frame();
        let card = cx.debug_bounds("peek-card").expect("open");
        assert_eq!(cx.debug_bounds("peek-card-ground"), Some(card));
    }
}
