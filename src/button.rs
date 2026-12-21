//! EasyUI's Button (<https://easyui.site/components/button>).
//!
//! # EasyUI との違い
//!
//! - `whileTap`'s `scale: 0.97` shrinks the ground, the border and the shadow about the center; the label and the
//!   icons keep their size (GPUI cannot scale an element with its text).
//! - The `gradient` variant's shimmer is left out: EasyUI moves it on `group-hover`, and the button is not a `group`
//!   itself, so it shows only under an ancestor with Tailwind's `group` class. The variant is drawn as `secondary`.
//! - `default` is the same as `primary` in EasyUI, and is [`ButtonVariant::Primary`] here.
//! - The link's `underline-offset-4` is left out: GPUI draws an underline at the font's own offset.
//! - `aria-busy` is left out.

use std::f32::consts::TAU;
use web_time::Instant;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Hsla, IntoElement, ParentElement, Radians, RenderOnce,
    SharedString, Styled, Window, div, prelude::*, px, rems, rgb,
};

use crate::focus::{self, accepts_click, focus_ring, is_focus_visible};
use crate::icon::{Icon, IconName};
use crate::motion::{self, Easing, Spring, Tween};
use crate::pointer::Pointer;
use crate::pressable::{child_id, scaled};
use crate::tailwind::TailwindShadow;
use crate::tailwind::{EMERALD_400, EMERALD_500, EMERALD_600, ROSE_400, ROSE_500, TailwindText, WHITE};
use crate::theme::{ActiveTheme, Theme};

/// The look of a [`Button`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ButtonVariant {
    /// Filled with the text color: the main action.
    #[default]
    Primary,
    /// On a surface, with a border.
    Secondary,
    /// Only a border.
    Outline,
    /// No ground and no border until hovered.
    Ghost,
    /// Red: removes or stops something.
    Destructive,
    /// Green: confirms something.
    Success,
    /// Text only, underlined when hovered. Takes no [`ButtonSize`].
    Link,
    /// EasyUI's `gradient`: drawn as [`ButtonVariant::Secondary`] (see the module's notes).
    Gradient,
}

/// The size of a [`Button`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ButtonSize {
    /// 32px high.
    Sm,
    /// 40px high.
    #[default]
    Md,
    /// 48px high.
    Lg,
    /// A 40px square, for a button with only an icon.
    Icon,
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A button: a label with optional icons before and after it.
///
/// ```no_run
/// use egpui::{Button, ButtonVariant};
/// # fn view() -> impl gpui::IntoElement {
/// Button::new("save")
///     .label("Save")
///     .variant(ButtonVariant::Secondary)
///     .on_click(|_, _, _| println!("saved"))
/// # }
/// ```
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: Option<SharedString>,
    variant: ButtonVariant,
    size: ButtonSize,
    disabled: bool,
    loading: bool,
    loading_text: Option<SharedString>,
    full_width: bool,
    font_weight: FontWeight,
    left_icon: Option<AnyElement>,
    right_icon: Option<AnyElement>,
    on_click: Option<ClickHandler>,
}

impl Button {
    /// A primary, medium button with no label yet. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            label: None,
            variant: ButtonVariant::default(),
            size: ButtonSize::default(),
            disabled: false,
            loading: false,
            loading_text: None,
            full_width: false,
            font_weight: FontWeight::MEDIUM,
            left_icon: None,
            right_icon: None,
            on_click: None,
        }
    }

    /// The text on the button.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The look of the button.
    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    /// The size of the button.
    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    /// Dims the button and stops it from being hovered or clicked.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// EasyUI's `isLoading`: a spinning [`IconName::LoaderCircle`] in place of the left icon, and the button dimmed
    /// and not clickable, as when disabled.
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    /// EasyUI's `loadingText`: the text in place of the label while loading.
    pub fn loading_text(mut self, text: impl Into<SharedString>) -> Self {
        self.loading_text = Some(text.into());
        self
    }

    /// The label's weight (EasyUI's `font-medium`, unless a class changes it).
    pub fn font_weight(mut self, weight: FontWeight) -> Self {
        self.font_weight = weight;
        self
    }

    /// Makes the button as wide as its parent.
    pub fn full_width(mut self, full_width: bool) -> Self {
        self.full_width = full_width;
        self
    }

    /// An icon before the label.
    pub fn left_icon(mut self, icon: impl IntoElement) -> Self {
        self.left_icon = Some(icon.into_any_element());
        self
    }

    /// An icon after the label.
    pub fn right_icon(mut self, icon: impl IntoElement) -> Self {
        self.right_icon = Some(icon.into_any_element());
        self
    }

    /// Runs `handler` when the button is clicked.
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

/// The colors of a variant: at rest, and what hovering changes.
struct Colors {
    bg: Option<Hsla>,
    border: Option<Hsla>,
    text: Hsla,
    hover_bg: Option<Hsla>,
    hover_border: Option<Hsla>,
    hover_text: Option<Hsla>,
}

impl Colors {
    fn of(variant: ButtonVariant, theme: &Theme) -> Self {
        let dark = theme.is_dark();
        let plain = |bg, border, text| Colors {
            bg,
            border,
            text,
            hover_bg: Some(theme.surface_hover),
            hover_border: border.map(|_| theme.border_hover),
            hover_text: None,
        };
        let tinted = |color: u32, text: u32| Colors {
            bg: Some(hsla(color).alpha(0.1)),
            border: Some(hsla(color).alpha(0.3)),
            text: hsla(text),
            hover_bg: Some(hsla(color)),
            hover_border: None,
            hover_text: Some(hsla(WHITE)),
        };
        match variant {
            ButtonVariant::Primary => Colors {
                bg: Some(theme.text_primary),
                border: None,
                text: theme.bg,
                hover_bg: None,
                hover_border: None,
                hover_text: None,
            },
            ButtonVariant::Secondary | ButtonVariant::Gradient => {
                plain(Some(theme.surface), Some(theme.border), theme.text_primary)
            }
            ButtonVariant::Outline => plain(None, Some(theme.border), theme.text_primary),
            ButtonVariant::Ghost => Colors {
                hover_text: Some(theme.text_primary),
                ..plain(None, None, theme.text_secondary)
            },
            ButtonVariant::Destructive => tinted(ROSE_500, if dark { ROSE_400 } else { ROSE_500 }),
            ButtonVariant::Success => tinted(EMERALD_500, if dark { EMERALD_400 } else { EMERALD_600 }),
            ButtonVariant::Link => Colors {
                bg: None,
                border: None,
                text: theme.text_primary,
                hover_bg: None,
                hover_border: None,
                hover_text: None,
            },
        }
    }
}

fn hsla(color: u32) -> Hsla {
    rgb(color).into()
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let colors = Colors::of(self.variant, &theme);
        let link = self.variant == ButtonVariant::Link;
        let enabled = !self.disabled && !self.loading;

        // A `<button>`: a tab stop unless disabled, clicked by Enter and Space (GPUI does that for a focused element).
        let focus = window
            .use_keyed_state(child_id(&self.id, "focus"), cx, |_, cx| {
                cx.focus_handle().tab_stop(true)
            })
            .read(cx)
            .clone();
        if !enabled && focus.is_focused(window) {
            focus::leave(window, cx);
        }
        let focus_visible = enabled && is_focus_visible(&focus, window, cx);
        // `.focus-ring` leaves `outline-color` at `currentcolor`, and `transition-colors` moves it to `accent_ring` in
        // 150ms when the outline appears; it goes at once.
        let ring_since = window.use_keyed_state(child_id(&self.id, "ring-since"), cx, |_, _| None::<Instant>);
        ring_since.update(cx, |since, _| match (focus_visible, *since) {
            (true, None) => *since = Some(Instant::now()),
            (false, Some(_)) => *since = None,
            _ => {}
        });
        let ring = ring_since.read(cx).map_or(1., |since| {
            let t = since.elapsed().as_secs_f32() / Tween::TAILWIND.duration;
            if t < 1. {
                window.request_animation_frame();
            }
            Easing::TAILWIND.apply(t.min(1.))
        });
        let pointer = Pointer::of(window, cx, &self.id);
        let state = pointer.clone();
        let hovered = enabled && state.hovered;
        // `transition-colors duration-150`: the colors move; the primary variant's `hover:opacity-90` does not.
        let hover = motion::animate(
            window,
            cx,
            child_id(&self.id, "hover"),
            hovered as u8 as f32,
            Tween::TAILWIND,
        );
        let pressed = enabled && state.pressed;
        let scale = motion::animate(
            window,
            cx,
            child_id(&self.id, "press"),
            if pressed { 0.97 } else { 1. },
            Spring::SNAPPY,
        );
        let clear = |color: Hsla| Hsla { a: 0., ..color };
        let between = |rest: Option<Hsla>, hovered: Option<Hsla>| -> Option<Hsla> {
            match (rest, hovered.or(rest)) {
                (None, None) => None,
                (rest, to) => {
                    let to = to.unwrap_or_else(|| clear(rest.unwrap_or_default()));
                    Some(motion::mix_css(rest.unwrap_or(clear(to)), to, hover))
                }
            }
        };
        let bg = between(colors.bg, colors.hover_bg);
        let border = between(colors.border, colors.hover_border);
        let text = motion::mix_css(colors.text, colors.hover_text.unwrap_or(colors.text), hover);

        let mut button = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .whitespace_nowrap()
            .font_weight(self.font_weight)
            .text_color(text);

        if !link {
            let radius = match self.size {
                ButtonSize::Sm => theme.rounded_md(),
                _ => theme.rounded_lg(),
            };
            button = match self.size {
                ButtonSize::Sm => button.h_8().px_3().gap_1p5().tw_text_xs(),
                ButtonSize::Md => button.h_10().px(rems(1.125)).gap_2().tw_text_sm(),
                ButtonSize::Lg => button.h_12().px_6().gap_2p5().tw_text_base(),
                ButtonSize::Icon => button.size_10(),
            };
            // The ground, the 1px border (transparent where a variant has none, so all are the same size) and the
            // shadow, which `whileTap` scales.
            let ground = scaled(scale)
                .rounded(radius * scale)
                .border_1()
                .border_color(border.unwrap_or(gpui::transparent_black()))
                .when_some(bg, |ground, bg| ground.bg(bg))
                .when(self.variant == ButtonVariant::Primary, |ground| ground.tw_shadow_xs());
            button = button.child(ground);
        }
        if self.full_width {
            button = button.w_full();
        }

        if enabled {
            button = button.cursor_pointer();
            if hovered && self.variant == ButtonVariant::Primary {
                button = button.opacity(0.9);
            }
            if hovered && link {
                button = button.underline();
            }
            if let Some(on_click) = self.on_click {
                let focus = focus.clone();
                button = button.on_click(move |event, window, cx| {
                    if accepts_click(&focus, event, cx) {
                        on_click(event, window, cx);
                    }
                });
            }
            button = pointer.track(button.track_focus(&focus));
        } else {
            button = button.opacity(0.3);
        }

        let spinner = self.loading.then(|| {
            let started = window.use_keyed_state(child_id(&self.id, "spin"), cx, |_, _| Instant::now());
            // `animate-spin`: a turn a second, linear.
            let turn = started.read(cx).elapsed().as_secs_f32().fract();
            window.request_animation_frame();
            let size = if self.size == ButtonSize::Sm { px(12.) } else { px(16.) };
            Icon::new(IconName::LoaderCircle)
                .size(size)
                .color(text)
                .rotate(Radians(turn * TAU))
        });
        let label = match (self.loading, self.loading_text) {
            (true, Some(loading_text)) => Some(loading_text),
            _ => self.label,
        };
        let left = match spinner {
            Some(spinner) => Some(spinner.into_any_element()),
            None => self.left_icon,
        };
        let right = (!self.loading).then_some(self.right_icon).flatten();

        let radius = match (link, self.size) {
            (true, _) => px(0.),
            (false, ButtonSize::Sm) => theme.rounded_md(),
            (false, _) => theme.rounded_lg(),
        };
        button
            .children(left.map(|icon| div().relative().flex_none().child(icon)))
            .children(label.map(|label| div().relative().child(label)))
            .children(right.map(|icon| div().relative().flex_none().child(icon)))
            // `.focus-ring:focus-visible`
            .when(focus_visible, |button| {
                button.child(focus_ring(radius, motion::mix_css(text, theme.accent_ring, ring)))
            })
    }
}
