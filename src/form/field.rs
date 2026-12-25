//! [`Input`] and [`Textarea`]: the boxes of a one-line and of a multiline [`TextInput`].

use gpui::{
    App, Div, ElementId, Entity, Hsla, IntoElement, MouseButton, ParentElement, Pixels, RenderOnce, Styled, Window,
    div, prelude::*, px, rgb,
};

use crate::focus::{keyed_focus, outline};
use crate::icon::{Icon, IconName};
use crate::motion;
use crate::motion::Tween;
use crate::tailwind::ROSE_500;
use crate::tailwind::TailwindText;
use crate::text_input::{InputFrame, TextInput};
use crate::theme::{ActiveTheme, Theme};

/// The border and the focus rings of a text field's box, `transition-all duration-150` between rest, hover and
/// focus.
pub(super) struct Look {
    pub(super) border: Hsla,
    /// From 0 (blurred) to 1 (focused).
    focus: f32,
    focused: bool,
}

/// The [`Look`] of the field `key` names.
pub(super) fn look(
    key: ElementId,
    focused: bool,
    hovered: bool,
    error: bool,
    window: &mut Window,
    cx: &mut App,
) -> Look {
    let theme = cx.theme().clone();
    let f = |on: bool| if on { 1. } else { 0. };
    let focus = motion::animate(window, cx, (key.clone(), "focus"), f(focused), Tween::TAILWIND);
    let hover = motion::animate(window, cx, (key, "hover"), f(hovered), Tween::TAILWIND);
    let red: Hsla = rgb(ROSE_500).into();
    // `border-border hover:border-border-hover focus:border-border-hover`, and with an error
    // `border-rose-500/50 focus:border-rose-500` (`hover:` still wins over the plain red, coming later).
    let rest = if error { red.opacity(0.5) } else { theme.border };
    let on_focus = if error { red } else { theme.border_hover };
    Look {
        border: motion::mix_css(motion::mix_css(rest, theme.border_hover, hover), on_focus, focus),
        focus,
        focused,
    }
}

/// `focus-visible:ring-2 focus-visible:ring-[var(--indicator-active)]` and `.focus-ring`'s outline over it.
pub(super) fn rings(look: &Look, radius: Pixels, theme: &Theme) -> impl Iterator<Item = Div> {
    let t = look.focus.clamp(0., 1.);
    // The ring's `box-shadow` grows from `0 0 #0000` and shrinks back; the outline goes as the focus does, after
    // growing from `outline: none`'s 3px and 0 offset.
    let ring = (t > 0.001).then(|| outline(radius, 2. * t, 0., theme.indicator_active.opacity(t)));
    let line = look.focused.then(|| {
        outline(
            radius,
            motion::lerp(3., 1., t),
            motion::lerp(0., 1., t),
            motion::mix_css(theme.text_primary, theme.accent_ring, t),
        )
    });
    ring.into_iter().chain(line)
}

/// Keeps whether the mouse is over a field's box, keyed by its input.
fn hover_state(input: &Entity<TextInput>, window: &mut Window, cx: &mut App) -> Entity<bool> {
    window.use_keyed_state(
        ("form-field-hovered", input.entity_id().as_u64() as usize),
        cx,
        |_, _| false,
    )
}

pub(super) fn set_hovered(state: &Entity<bool>, hovered: bool, cx: &mut App) {
    state.update(cx, |state, cx| {
        if *state != hovered {
            *state = hovered;
            cx.notify();
        }
    });
}

/// The box of a one-line [`TextInput`], with icons and a show-password button.
#[derive(IntoElement)]
pub struct Input {
    input: Entity<TextInput>,
    left_icon: Option<Icon>,
    right_icon: Option<Icon>,
    error: bool,
    show_password_toggle: bool,
}

impl Input {
    /// The box of `input`.
    pub fn new(input: &Entity<TextInput>) -> Self {
        Self {
            input: input.clone(),
            left_icon: None,
            right_icon: None,
            error: false,
            show_password_toggle: false,
        }
    }

    /// An icon at the start of the field.
    pub fn left_icon(mut self, icon: Icon) -> Self {
        self.left_icon = Some(icon);
        self
    }

    /// An icon at the end of the field (in place of the show-password button).
    pub fn right_icon(mut self, icon: Icon) -> Self {
        self.right_icon = Some(icon);
        self
    }

    /// Draws the field in red.
    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }

    /// For a password field ([`TextInput::password`]), a button that shows and hides the password.
    pub fn show_password_toggle(mut self, show: bool) -> Self {
        self.show_password_toggle = show;
        self
    }
}

impl RenderOnce for Input {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.input.entity_id().as_u64() as usize;
        let (disabled, password, revealed) = {
            let input = self.input.read(cx);
            (input.is_disabled(), input.is_password(), input.is_revealed())
        };
        self.input
            .update(cx, |input, _| input.set_placeholder_color(theme.text_subtle));
        let hovered = hover_state(&self.input, window, cx);
        let focused = self.input.read(cx).is_focused(window);
        let look = look(
            ("form-input", id).into(),
            focused,
            *hovered.read(cx),
            self.error,
            window,
            cx,
        );
        let radius = theme.rounded_lg();
        let toggle = password && self.show_password_toggle;
        let toggle_hovered = window.use_keyed_state(("form-input-toggle-hovered", id), cx, |_, _| false);
        let toggle_hover = motion::animate(
            window,
            cx,
            ("form-input-toggle-hover", id),
            if *toggle_hovered.read(cx) { 1. } else { 0. },
            Tween::TAILWIND,
        );

        let input = self.input.clone();
        let toggle_button = toggle.then(|| {
            let toggle_hovered = toggle_hovered.clone();
            // A `tabIndex={-1}` button: Tab passes it by, and a click focuses it, without its `focus-ring` outline
            // (a click shows no `:focus-visible`). Focused, Enter and Space click it.
            let focus = keyed_focus(window, cx, ("form-input-toggle-focus", id), false);
            div()
                .id(("form-input-toggle", id))
                .track_focus(&focus)
                .absolute()
                .right_3()
                .flex()
                .items_center()
                .rounded(theme.rounded())
                .cursor_pointer()
                .on_hover(move |hovered, _, cx| set_hovered(&toggle_hovered, *hovered, cx))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, _, cx| input.update(cx, |input, cx| input.set_revealed(!revealed, cx)))
                .child(
                    Icon::new(if revealed { IconName::EyeOff } else { IconName::Eye })
                        .size(px(14.))
                        .color(motion::mix_css(theme.text_subtle, theme.text_primary, toggle_hover)),
                )
        });
        let has_right = toggle || self.right_icon.is_some();
        div()
            .relative()
            .w_full()
            .flex()
            .items_center()
            .child(
                div()
                    .id(("form-input", id))
                    .w_full()
                    .h_10()
                    .pl(if self.left_icon.is_some() { px(36.) } else { px(14.) })
                    .pr(if has_right { px(36.) } else { px(14.) })
                    .flex()
                    .items_center()
                    .bg(if disabled { theme.surface } else { theme.surface_raised })
                    .rounded(radius)
                    .border_1()
                    .border_color(look.border)
                    .tw_text_xs()
                    .text_color(theme.text_primary)
                    .when(disabled, |field| field.opacity(0.3).cursor_not_allowed())
                    .on_hover(move |over, _, cx| set_hovered(&hovered, *over, cx))
                    .input_frame(&self.input, cx)
                    .child(div().flex_1().min_w_0().child(self.input.clone())),
            )
            .children(self.left_icon.map(|icon| {
                div()
                    .absolute()
                    .left_3()
                    .flex()
                    .items_center()
                    .child(icon.color(theme.text_subtle))
            }))
            .children(toggle_button)
            .children(self.right_icon.filter(|_| !toggle).map(|icon| {
                div()
                    .absolute()
                    .right_3()
                    .flex()
                    .items_center()
                    .child(icon.color(theme.text_subtle))
            }))
            .children(rings(&look, radius, &theme))
    }
}

/// The box of a multiline [`TextInput`], 90px high.
#[derive(IntoElement)]
pub struct Textarea {
    input: Entity<TextInput>,
    error: bool,
}

impl Textarea {
    /// The box of `input`, which [`TextInput::multiline`] makes multiline.
    pub fn new(input: &Entity<TextInput>) -> Self {
        Self {
            input: input.clone(),
            error: false,
        }
    }

    /// Draws the field in red.
    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }
}

impl RenderOnce for Textarea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.input.entity_id().as_u64() as usize;
        let disabled = self.input.read(cx).is_disabled();
        self.input
            .update(cx, |input, _| input.set_placeholder_color(theme.text_subtle));
        let hovered = hover_state(&self.input, window, cx);
        let focused = self.input.read(cx).is_focused(window);
        let look = look(
            ("form-textarea", id).into(),
            focused,
            *hovered.read(cx),
            self.error,
            window,
            cx,
        );
        let radius = theme.rounded_lg();
        div()
            .relative()
            .w_full()
            .child(
                div()
                    .id(("form-textarea", id))
                    .w_full()
                    .h(px(90.))
                    .p_3()
                    .bg(if disabled { theme.surface } else { theme.surface_raised })
                    .rounded(radius)
                    .border_1()
                    .border_color(look.border)
                    .tw_text_xs()
                    .line_height(px(12. * 1.625))
                    .text_color(theme.text_primary)
                    .when(disabled, |field| field.opacity(0.3).cursor_not_allowed())
                    .on_hover(move |over, _, cx| set_hovered(&hovered, *over, cx))
                    .input_frame(&self.input, cx)
                    .child(div().size_full().child(self.input.clone())),
            )
            .children(rings(&look, radius, &theme))
    }
}
