//! EasyUI's LockInput (<https://easyui.site/components/lock-input>): a field whose focus "locks" into place, the
//! focus ring scaling out from 0.94 to 1 and the border tweening to the active color.
//!
//! The field itself is a [`TextInput`] the parent makes and keeps, as the `<input>` LockInput forwards its
//! attributes to (`value`, `placeholder`, `disabled`, `onChange`…); [`LockInput`] draws its box, label, icons and
//! messages:
//!
//! ```no_run
//! use egpui::{LockInput, TextInput};
//! use gpui::{Context, Entity, Window, prelude::*};
//!
//! struct Signup {
//!     email: Entity<TextInput>,
//! }
//!
//! impl Signup {
//!     fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
//!         Self {
//!             email: cx.new(|cx| TextInput::new(window, cx).placeholder("you@studio.dev")),
//!         }
//!     }
//! }
//!
//! impl Render for Signup {
//!     fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
//!         LockInput::new(&self.email).label("Email")
//!     }
//! }
//! ```
//!
//! # EasyUI との違い
//!
//! - The ring's `scale` (0.94 to 1) moves its four edges in toward its center by a share of its size, and scales
//!   its radius and spread with it (GPUI has no `transform`).
//! - The inset 1px `box-shadow` of the border lock is a 1px border on a layer over the field.
//! - `leftIcon` and `rightIcon` take an [`Icon`], which LockInput colors (`text-primary` while focused,
//!   `text-subtle` otherwise): GPUI's `svg` does not take its parent's text color, as `currentColor` does.
//! - The label's `tracking-tight` is drawn with [`TrackedText`](crate::text::TrackedText), which also breaks it into
//!   lines: GPUI's own text has no letter spacing.
//! - `disabled` is the [`TextInput`]'s ([`TextInput::disabled`]), as LockInput passes it to its `<input>`.

use gpui::{
    App, Entity, FontWeight, Hsla, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div,
    prelude::*, px, relative, rgb,
};

use crate::focus::{focus_visible, outline};
use crate::icon::Icon;
use crate::motion::{self, Spring, Tween, WithMotion};
use crate::tailwind::TailwindText;
use crate::tailwind::{ROSE_400, ROSE_500};
use crate::text::TrackedText;
use crate::text_input::{InputFrame, TextInput};
use crate::theme::ActiveTheme;

/// A field with a label, icons, a description or an error, and a focus ring that locks into place.
#[derive(IntoElement)]
pub struct LockInput {
    input: Entity<TextInput>,
    label: Option<SharedString>,
    description: Option<SharedString>,
    error: Option<SharedString>,
    left_icon: Option<Icon>,
    right_icon: Option<Icon>,
}

impl LockInput {
    /// The box of `input`.
    pub fn new(input: &Entity<TextInput>) -> Self {
        Self {
            input: input.clone(),
            label: None,
            description: None,
            error: None,
            left_icon: None,
            right_icon: None,
        }
    }

    /// The label above the field.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Helper text below the field, shown while there is no error.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// An error message: draws the field in red and shows the message below it.
    pub fn error(mut self, error: impl Into<SharedString>) -> Self {
        self.error = Some(error.into());
        self
    }

    /// An icon at the start of the field.
    pub fn left_icon(mut self, icon: Icon) -> Self {
        self.left_icon = Some(icon);
        self
    }

    /// An icon at the end of the field.
    pub fn right_icon(mut self, icon: Icon) -> Self {
        self.right_icon = Some(icon);
        self
    }
}

/// `rgba(244, 63, 94, …)`: the red LockInput writes out in its `box-shadow`s.
fn ring_red(alpha: f32) -> Hsla {
    let mut color: Hsla = rgb(0xf43f5e).into();
    color.a = alpha;
    color
}

impl RenderOnce for LockInput {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (focused, disabled, id) = {
            let input = self.input.read(cx);
            (
                input.is_focused(window),
                input.is_disabled(),
                self.input.entity_id().as_u64() as usize,
            )
        };
        self.input
            .update(cx, |input, _| input.set_placeholder_color(theme.text_muted));
        let error = self.error.is_some();
        let target = if focused { 1. } else { 0. };
        let lock = motion::animate(window, cx, ("lock-input", id), target, Spring::SNAPPY);
        let colors = motion::animate(window, cx, ("lock-input-colors", id), target, Tween::tailwind(0.2));

        let icon_color = motion::mix_css(theme.text_subtle, theme.text_primary, colors);
        let border = if error {
            motion::mix_css(hsla(ROSE_500).alpha(0.5), hsla(ROSE_500), colors)
        } else {
            theme.border
        };
        // The ring scales from 0.94 about its center: each edge comes in by a share of the field's size.
        let scale = motion::lerp(0.94, 1., lock);
        let inset = relative((1. - scale) / 2.);
        let ring_color = if error { ring_red(0.45) } else { theme.accent_ring };
        let lock_color = if error { ring_red(0.6) } else { theme.border_hover };
        let radius = theme.rounded_lg();

        let input = self.input.clone();
        let has_left = self.left_icon.is_some();
        let has_right = self.right_icon.is_some();
        let icon = |icon: Icon| icon.color(icon_color);
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_1p5()
            .children(self.label.map(|label| {
                // `<label htmlFor>`: a click focuses the field.
                div()
                    .id(("lock-input-label", id))
                    .tw_text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_primary)
                    .when(!disabled, |label| {
                        label.on_click(move |_, window, cx| input.update(cx, |input, cx| input.focus(window, cx)))
                    })
                    // `block … tracking-tight`: spaced, and broken into lines at the label's width.
                    .child(TrackedText::new(label, -0.025).wrap())
            }))
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .id(("lock-input-box", id))
                            .w_full()
                            .h_11()
                            .pl(if has_left { px(36.) } else { px(14.) })
                            .pr(if has_right { px(36.) } else { px(14.) })
                            .flex()
                            .items_center()
                            .bg(theme.surface_raised)
                            .rounded(radius)
                            .border_1()
                            .border_color(border)
                            .tw_text_base()
                            .text_color(theme.text_primary)
                            .when(disabled, |field| field.opacity(0.3).cursor_not_allowed())
                            .input_frame(&self.input, cx)
                            .child(div().flex_1().min_w_0().child(self.input.clone())),
                    )
                    // The focus ring, locking into place: a line around the scaled box, as the `box-shadow` paints
                    // only outside the box (a GPUI shadow would cover the field too).
                    .child(
                        div()
                            .absolute()
                            .left(inset)
                            .right(inset)
                            .top(inset)
                            .bottom(inset)
                            .child(outline(
                                radius * scale,
                                2. * scale,
                                0.,
                                ring_color.opacity(lock.clamp(0., 1.)),
                            )),
                    )
                    // The border lock.
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(radius)
                            .border_1()
                            .border_color(lock_color.opacity(lock.clamp(0., 1.))),
                    )
                    .children(
                        self.left_icon
                            .map(|left| div().absolute().left_3().flex().items_center().child(icon(left))),
                    )
                    .children(
                        self.right_icon
                            .map(|right| div().absolute().right_3().flex().items_center().child(icon(right))),
                    )
                    // The page's `:focus-visible` outline, which `outline-none` does not take away; its color
                    // tweens from `outline-ring/50` with `transition-colors`.
                    .when(focused, |field| {
                        field.child(focus_visible(
                            radius,
                            motion::mix_css(theme.accent_ring.opacity(0.5), theme.indicator_active, colors),
                        ))
                    }),
            )
            .when_some(self.description.filter(|_| !error), |column, description| {
                column.child(
                    div()
                        .tw_text_xs()
                        .line_height(px(19.5))
                        .text_color(theme.text_muted)
                        .child(description),
                )
            })
            .when_some(self.error, |column, error| {
                column.child(
                    div()
                        .relative()
                        .tw_text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(hsla(ROSE_400))
                        .child(error)
                        .with_motion(("lock-input-error", id), Spring::SNAPPY, |message, delta| {
                            message.opacity(delta.clamp(0., 1.)).top(px(-2. * (1. - delta)))
                        }),
                )
            })
    }
}

fn hsla(color: u32) -> Hsla {
    rgb(color).into()
}
