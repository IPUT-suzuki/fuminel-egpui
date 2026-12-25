//! EasyUI's iOS-style Search Bar (<https://easyui.site/components/ios-search-bar>): a rounded search pill that widens
//! with a spring while it is focused or holds a query, with a clear button that pops in.
//!
//! It is a view, as it holds its text and its focus:
//!
//! ```no_run
//! use egpui::IOSSearchBar;
//! use gpui::{Context, Entity, Window, prelude::*};
//!
//! struct Telemetry {
//!     search: Entity<IOSSearchBar>,
//! }
//!
//! impl Telemetry {
//!     fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
//!         let search = cx.new(|cx| {
//!             IOSSearchBar::new(window, cx)
//!                 .placeholder("Search telemetry...")
//!                 .on_change(|query, _, _| println!("{query}"))
//!                 .on_submit(|query, _, _| println!("search {query}"))
//!         });
//!         Self { search }
//!     }
//! }
//! # impl Render for Telemetry {
//! #     fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { self.search.clone() }
//! # }
//! ```
//!
//! # EasyUI との違い
//!
//! - `value` and `onChange` are a controlled pair in React; here the bar holds the text in its [`TextInput`] and
//!   reports each change to [`IOSSearchBar::on_change`]. [`IOSSearchBar::set_value`] puts a value in from outside.
//! - The clear button's `scale` (0.8 to 1) is its size about its center; Tailwind's `sm:` (the ⌘K hint) is a window
//!   at least 640px wide.
//! - [`IOSSearchBar::field`] draws the bar around a text input of the app's own.
//! - `collapsedWidth` and `expandedWidth` are GPUI lengths: px, rems or a fraction of the parent's width. Two of a
//!   kind are animated between; a px and a fraction change at once.

use std::rc::Rc;

use gpui::{
    AbsoluteLength, AnyElement, App, Context, DefiniteLength, Entity, FocusHandle, Focusable, Hsla, IntoElement,
    KeyDownEvent, ParentElement, Pixels, Render, SharedString, Styled, Window, div, prelude::*, px, relative, rgb,
};

use crate::focus::{is_focus_visible, outline};
use crate::form::keep_from_submitting;
use crate::icon::{Icon, IconName};
use crate::motion::{self, Easing, Spring, Tween};
use crate::tailwind::BREAKPOINT_SM;
use crate::tailwind::TailwindShadow;
use crate::text_input::{InputFrame, TextInput, TextInputEvent};
use crate::theme::{ActiveTheme, Theme};

type MetricsEdit = Box<dyn Fn(&mut IOSSearchBarMetrics)>;
type ColorsEdit = Box<dyn Fn(&mut IOSSearchBarColors)>;
type MotionEdit = Box<dyn Fn(&mut IOSSearchBarMotion)>;

/// The sizes of an [`IOSSearchBar`], in px, as [`IOSSearchBar::metrics`] gets them.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct IOSSearchBarMetrics {
    /// The bar's height.
    pub height: f32,
    /// The bar's corners. `None` rounds its ends.
    pub radius: Option<f32>,
    /// The room at either end inside the bar.
    pub padding_x: f32,
    /// Between the magnifier and the field.
    pub icon_margin: f32,
    /// The size of the field's text.
    pub text_size: f32,
    /// The height of the field's line.
    pub line_height: f32,
    /// Whether the focused bar casts a shadow.
    pub focus_shadow: bool,
}

impl Default for IOSSearchBarMetrics {
    fn default() -> Self {
        Self {
            height: 40.,
            radius: None,
            padding_x: 14.,
            icon_margin: 10.,
            text_size: 16.,
            line_height: 24.,
            focus_shadow: true,
        }
    }
}

/// How the parts of an [`IOSSearchBar`] move, as [`IOSSearchBar::motion`] gets it.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct IOSSearchBarMotion {
    /// The clear button fading in and out.
    pub clear_fade: Tween,
    /// The clear button growing in and shrinking out.
    pub clear_scale: Tween,
}

impl Default for IOSSearchBarMotion {
    fn default() -> Self {
        Self {
            clear_fade: CLEAR,
            clear_scale: CLEAR,
        }
    }
}

/// The colors of an [`IOSSearchBar`], as [`IOSSearchBar::colors`] gets them.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct IOSSearchBarColors {
    /// The bar's ground.
    pub background: Hsla,
    /// The bar's ground while the field has the focus.
    pub background_focused: Hsla,
    /// The bar's edge.
    pub border: Hsla,
    /// The bar's edge under the pointer.
    pub border_hover: Hsla,
    /// The bar's edge while the field has the focus.
    pub border_focused: Hsla,
    /// The typed text and the cursor.
    pub text: Hsla,
    /// The placeholder.
    pub placeholder: Hsla,
    /// The magnifier.
    pub icon: Hsla,
    /// The magnifier while the field has the focus.
    pub icon_focused: Hsla,
    /// The outline around the focused field. Transparent hides it.
    pub field_outline: Hsla,
    /// The clear button's ground.
    pub clear_background: Hsla,
    /// The clear button's ground under the pointer.
    pub clear_background_hover: Hsla,
    /// The clear button's ×.
    pub clear_icon: Hsla,
    /// The clear button's × under the pointer.
    pub clear_icon_hover: Hsla,
}

impl IOSSearchBarColors {
    fn of(theme: &Theme) -> Self {
        Self {
            background: theme.surface,
            background_focused: theme.surface_raised,
            border: theme.border,
            border_hover: theme.border_hover,
            border_focused: theme.border_hover,
            text: theme.text_primary,
            placeholder: hex(0x6b6b6b),
            icon: theme.text_subtle,
            icon_focused: theme.text_primary,
            field_outline: theme.indicator_active,
            clear_background: theme.surface_raised,
            clear_background_hover: theme.surface_hover,
            clear_icon: theme.text_subtle,
            clear_icon_hover: hex(0xffffff),
        }
    }
}

/// Whether Escape empties the field, rather than leaving it.
fn escape_empties(escape_clears: bool, has_value: bool) -> bool {
    escape_clears && has_value
}

/// The clear button's `transition: { duration: 0.15 }`, which framer-motion runs with `easeOut` for both its
/// opacity and its `scale` (measured on easyui.site).
const CLEAR: Tween = Tween::new(0.15, Easing::EASE_OUT);

type TextHandler = Rc<dyn Fn(&str, &mut Window, &mut App) + 'static>;
type ClearHandler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

type Filled = Rc<dyn Fn(&App) -> bool>;
type FieldBuild = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// The field of the app's own, as [`IOSSearchBar::field`] takes it.
#[derive(Clone)]
struct OwnField {
    focus: FocusHandle,
    filled: Filled,
    build: FieldBuild,
}

/// A search pill in the style of iOS.
pub struct IOSSearchBar {
    input: Entity<TextInput>,
    /// What the builder set, put into the field when the bar is first drawn.
    pending: Pending,
    disabled: bool,
    auto_focus: bool,
    collapsed_width: DefiniteLength,
    expanded_width: DefiniteLength,
    hovered: bool,
    /// The clear `<button>`: a tab stop while it shows.
    clear: FocusHandle,
    clear_hovered: bool,
    on_change: Option<TextHandler>,
    on_submit: Option<TextHandler>,
    on_clear: Option<ClearHandler>,
    hint: bool,
    escape_clears: bool,
    field: Option<OwnField>,
    clear_focusable: bool,
    metrics: Option<MetricsEdit>,
    colors: Option<ColorsEdit>,
    motion: Option<MotionEdit>,
}

impl IOSSearchBar {
    /// An empty bar with EasyUI's placeholder (`Search...`), 220px wide, 340px while in use.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new(window, cx).placeholder("Search..."));
        cx.subscribe_in(&input, window, Self::on_input).detach();
        Self {
            input,
            pending: Pending::default(),
            disabled: false,
            auto_focus: false,
            collapsed_width: px(220.).into(),
            expanded_width: px(340.).into(),
            hovered: false,
            clear: cx.focus_handle().tab_stop(true),
            clear_hovered: false,
            on_change: None,
            on_submit: None,
            on_clear: None,
            hint: true,
            escape_clears: false,
            field: None,
            clear_focusable: true,
            metrics: None,
            colors: None,
            motion: None,
        }
    }

    /// The text it starts with.
    pub fn default_value(mut self, value: impl Into<String>) -> Self {
        self.pending.value = Some(value.into());
        self
    }

    /// The placeholder.
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.pending.placeholder = Some(placeholder.into());
        self
    }

    /// Disables the field (dimmed to 40%).
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Focuses the field when the bar is first drawn.
    pub fn auto_focus(mut self, auto_focus: bool) -> Self {
        self.auto_focus = auto_focus;
        self
    }

    /// The width while it is neither focused nor holds a query.
    pub fn collapsed_width(mut self, width: impl Into<DefiniteLength>) -> Self {
        self.collapsed_width = width.into();
        self
    }

    /// The width while it is focused or holds a query.
    pub fn expanded_width(mut self, width: impl Into<DefiniteLength>) -> Self {
        self.expanded_width = width.into();
        self
    }

    /// Runs `handler` with the text whenever the user changes it, and with `""` when it is cleared.
    pub fn on_change(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` with the text when Enter is pressed.
    pub fn on_submit(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_submit = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` when the clear button is clicked.
    pub fn on_clear(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_clear = Some(Rc::new(handler));
        self
    }

    /// Whether the ⌘K hint shows while the bar is narrow (it does by default).
    pub fn hint(mut self, hint: bool) -> Self {
        self.hint = hint;
        self
    }

    /// Whether Escape empties a field that holds text and leaves the focus in it, reporting the change as the clear
    /// button does, and only then leaves the field. The key that empties it goes no further. Without it, Escape leaves
    /// the field at once.
    pub fn escape_clears(mut self, escape_clears: bool) -> Self {
        self.escape_clears = escape_clears;
        self
    }

    /// Draws what `build` returns in place of the bar's own field, for an app that keeps a text input of its own.
    /// `focus` is that input's focus handle (the bar lights and widens while it has the focus), and `filled` tells
    /// whether it holds text (the clear button shows). The bar then draws the box, the magnifier and the clear button:
    /// the text, the keys and the focus stay with the app. The clear button runs [`IOSSearchBar::on_clear`] and nothing
    /// else (see [`IOSSearchBar::clear_focusable`] too). [`IOSSearchBar::value`], [`IOSSearchBar::set_value`] and the
    /// builder's methods about the text and its keys are about the bar's own field, which is not drawn.
    pub fn field<E: IntoElement>(
        mut self,
        focus: &FocusHandle,
        filled: impl Fn(&App) -> bool + 'static,
        build: impl Fn(&mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.field = Some(OwnField {
            focus: focus.clone(),
            filled: Rc::new(filled),
            build: Rc::new(move |window, cx| build(window, cx).into_any_element()),
        });
        self
    }

    /// Whether the clear button takes the focus, from Tab or a click (it does by default). Without it, a click on the
    /// button does not move the focus to it, and Tab does not stop at it.
    pub fn clear_focusable(mut self, focusable: bool) -> Self {
        self.clear_focusable = focusable;
        self
    }

    /// Changes the bar's sizes.
    pub fn metrics(mut self, edit: impl Fn(&mut IOSSearchBarMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }

    /// Changes the theme's colors of the bar.
    pub fn colors(mut self, edit: impl Fn(&mut IOSSearchBarColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes how the bar's parts move.
    pub fn motion(mut self, edit: impl Fn(&mut IOSSearchBarMotion) + 'static) -> Self {
        self.motion = Some(Box::new(edit));
        self
    }

    fn resolved_motion(&self) -> IOSSearchBarMotion {
        let mut motions = IOSSearchBarMotion::default();
        if let Some(edit) = &self.motion {
            edit(&mut motions);
        }
        motions
    }

    /// The text.
    pub fn value<'a>(&self, cx: &'a App) -> &'a str {
        self.input.read(cx).value()
    }

    /// Replaces the text, running no handler.
    pub fn set_value(&mut self, value: impl AsRef<str>, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.set_value(value, cx));
        cx.notify();
    }

    /// Disables or enables the field.
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.disabled = disabled;
        self.input.update(cx, |input, cx| input.set_disabled(disabled, cx));
        cx.notify();
    }

    fn on_input(
        &mut self,
        input: &Entity<TextInput>,
        event: &TextInputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TextInputEvent::Change => {
                let value = input.read(cx).value().to_owned();
                if let Some(on_change) = self.on_change.clone() {
                    on_change(&value, window, cx);
                }
            }
            TextInputEvent::Enter => {
                let value = input.read(cx).value().to_owned();
                if let Some(on_submit) = self.on_submit.clone() {
                    on_submit(&value, window, cx);
                }
            }
            TextInputEvent::Escape if escape_empties(self.escape_clears, !input.read(cx).value().is_empty()) => {
                self.clear(window, cx)
            }
            TextInputEvent::Escape => window.blur(cx),
            _ => {}
        }
        cx.notify();
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A field of the app's own is the app's to empty and to focus.
        let own = self.field.is_none();
        self.clear_hovered = false;
        if own {
            self.input.update(cx, |input, cx| input.clear(cx));
            if let Some(on_change) = self.on_change.clone() {
                on_change("", window, cx);
            }
        }
        if let Some(on_clear) = self.on_clear.clone() {
            on_clear(window, cx);
        }
        if own {
            self.input.update(cx, |input, cx| input.focus(window, cx));
        }
        cx.notify();
    }
}

impl Focusable for IOSSearchBar {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.field {
            Some(field) => field.focus.clone(),
            None => self.input.focus_handle(cx),
        }
    }
}

#[derive(Default)]
struct Pending {
    placeholder: Option<SharedString>,
    value: Option<String>,
}

/// A length's value in px, or as a fraction of the parent's width.
enum Width {
    Px(Pixels),
    Fraction(f32),
}

fn width(length: DefiniteLength, rem: Pixels) -> Width {
    match length {
        DefiniteLength::Absolute(AbsoluteLength::Pixels(pixels)) => Width::Px(pixels),
        DefiniteLength::Absolute(AbsoluteLength::Rems(rems)) => Width::Px(rems.to_pixels(rem)),
        DefiniteLength::Fraction(fraction) => Width::Fraction(fraction),
    }
}

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

impl Render for IOSSearchBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pending = std::mem::take(&mut self.pending);
        let disabled = self.disabled;
        self.input.update(cx, |input, cx| {
            if let Some(placeholder) = pending.placeholder {
                input.set_placeholder(placeholder, cx);
            }
            if let Some(value) = pending.value {
                input.set_value(value, cx);
            }
            if input.is_disabled() != disabled {
                input.set_disabled(disabled, cx);
            }
        });
        if std::mem::take(&mut self.auto_focus) {
            let input = self.input.clone();
            cx.defer_in(window, move |_, window, cx| {
                input.update(cx, |input, cx| input.focus(window, cx))
            });
        }
        let theme = cx.theme().clone();
        let id = cx.entity_id().as_u64() as usize;
        let mut metrics = IOSSearchBarMetrics::default();
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        let mut colors = IOSSearchBarColors::of(&theme);
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        self.input
            .update(cx, |input, _| input.set_placeholder_color(colors.placeholder));
        let field = self.field.clone();
        let (focused, has_value) = match &field {
            Some(field) => (field.focus.is_focused(window), (field.filled)(cx)),
            None => {
                let input = self.input.read(cx);
                (input.is_focused(window), !input.value().is_empty())
            }
        };
        let expanded = focused || has_value;
        let open = motion::animate(
            window,
            cx,
            ("ios-search-bar", id),
            if expanded { 1. } else { 0. },
            Spring::SMOOTH,
        );
        let rem = window.rem_size();
        let width: DefiniteLength = match (width(self.collapsed_width, rem), width(self.expanded_width, rem)) {
            (Width::Px(from), Width::Px(to)) => (from + (to - from) * open).into(),
            (Width::Fraction(from), Width::Fraction(to)) => relative(motion::lerp(from, to, open)),
            _ => {
                if expanded {
                    self.expanded_width
                } else {
                    self.collapsed_width
                }
            }
        };

        // `transition-all duration-200` between the resting, hovered and focused grounds and borders.
        let focus = motion::animate(
            window,
            cx,
            ("ios-search-bar-focus", id),
            f(focused),
            Tween::tailwind(0.2),
        );
        let hover = motion::animate(
            window,
            cx,
            ("ios-search-bar-hover", id),
            f(self.hovered && !focused),
            Tween::tailwind(0.2),
        );
        let bg = motion::mix_css(colors.background, colors.background_focused, focus);
        let border = motion::mix_css(
            motion::mix_css(colors.border, colors.border_hover, hover),
            colors.border_focused,
            focus,
        );
        let icon = motion::animate(window, cx, ("ios-search-bar-icon", id), f(focused), Tween::TAILWIND);
        let search_color = motion::mix_css(colors.icon, colors.icon_focused, icon);
        let motions = self.resolved_motion();
        let clear = motion::presence(window, cx, ("ios-search-bar-clear", id), has_value, motions.clear_fade);
        let clear_scale = motion::animate_from(
            window,
            cx,
            ("ios-search-bar-clear-scale", id),
            0.,
            f(has_value),
            motions.clear_scale,
        );
        let clear_focused = is_focus_visible(&self.clear, window, cx);
        let clear_hover = motion::animate(
            window,
            cx,
            ("ios-search-bar-clear-hover", id),
            f(self.clear_hovered),
            Tween::TAILWIND,
        );
        let sm = window.viewport_size().width >= BREAKPOINT_SM;

        let bar = div().relative().flex().items_center().w(width);
        // The field passes Escape on: the one that empties it stops here.
        let bar = bar.on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
            let has_value = !this.input.read(cx).value().is_empty();
            if event.keystroke.key == "escape" && escape_empties(this.escape_clears, has_value) {
                cx.stop_propagation();
            }
        }));
        // `onSubmit` takes Enter: `preventDefault()` keeps it from submitting a form around the bar.
        let bar = if self.on_submit.is_some() {
            keep_from_submitting(bar)
        } else {
            bar
        };
        bar.child(
            div()
                .id(("ios-search-bar-box", id))
                .relative()
                .w_full()
                .flex()
                .items_center()
                .h(px(metrics.height))
                .px(px(metrics.padding_x))
                .map(|pill| match metrics.radius {
                    Some(radius) => pill.rounded(px(radius)),
                    None => pill.rounded_full(),
                })
                .border_1()
                .border_color(border)
                .bg(bg)
                .when(focused && metrics.focus_shadow, |pill| pill.tw_shadow_xs())
                .input_frame(&self.input, cx)
                .on_hover(cx.listener(|this, hovered, _, cx| {
                    this.hovered = *hovered;
                    cx.notify();
                }))
                .child(
                    div()
                        .mr(px(metrics.icon_margin))
                        .child(Icon::new(IconName::Search).color(search_color)),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(metrics.text_size))
                        .line_height(px(metrics.line_height))
                        .text_color(colors.text)
                        .when(self.disabled, |field| field.opacity(0.4).cursor_not_allowed())
                        .child(match &field {
                            Some(field) => (field.build)(window, cx),
                            None => self.input.clone().into_any_element(),
                        })
                        // `focus-visible:ring-2 focus-visible:ring-[var(--indicator-active)]`, which wins over
                        // `focus:ring-0`, around the field only.
                        .when(focused, |field| {
                            field.child(outline(px(0.), 2., 0., colors.field_outline))
                        }),
                )
                .when_some(clear, |pill, shown| {
                    // `scale: 0.8 → 1` about the button's center: 20px at rest.
                    let scale = motion::lerp(0.8, 1., clear_scale);
                    let side = px(20.) * scale;
                    pill.child(
                        div()
                            .ml_1p5()
                            .size_5()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .child(
                                // A `<button>`: a tab stop, clicked by Enter and Space too.
                                div()
                                    .id(("ios-search-bar-clear-button", id))
                                    .relative()
                                    .size(side)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .cursor_pointer()
                                    .opacity(shown)
                                    .bg(motion::mix_css(
                                        colors.clear_background,
                                        colors.clear_background_hover,
                                        clear_hover,
                                    ))
                                    .on_hover(cx.listener(|this, hovered, _, cx| {
                                        this.clear_hovered = *hovered;
                                        cx.notify();
                                    }))
                                    .when(self.clear_focusable, |button| button.track_focus(&self.clear))
                                    .on_click(cx.listener(|this, _, window, cx| this.clear(window, cx)))
                                    .child(Icon::new(IconName::X).size(px(12.) * scale).color(motion::mix_css(
                                        colors.clear_icon,
                                        colors.clear_icon_hover,
                                        clear_hover,
                                    )))
                                    // `focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-white`
                                    .when(clear_focused, |button| {
                                        button.child(outline(side / 2., 1., 0., hex(0xffffff)))
                                    }),
                            ),
                    )
                })
                .when(!expanded && sm && self.hint, |pill| {
                    pill.child(
                        div()
                            .ml_1()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap_0p5()
                            .text_size(px(9.))
                            .line_height(px(13.5))
                            .font_family(theme.font_mono.clone())
                            .text_color(theme.text_subtle)
                            .child(Icon::new(IconName::Command).size(px(10.)).color(theme.text_subtle))
                            .child("K"),
                    )
                }),
        )
    }
}

fn f(on: bool) -> f32 {
    if on { 1. } else { 0. }
}

#[cfg(test)]
mod tests {
    use super::{IOSSearchBarColors, IOSSearchBarMetrics, Theme, escape_empties, hex};

    #[test]
    fn escape_empties_only_a_field_that_holds_text_and_is_asked_to() {
        assert!(escape_empties(true, true));
        assert!(!escape_empties(true, false));
        assert!(!escape_empties(false, true));
    }

    #[test]
    fn the_default_bar_is_easyuis() {
        let theme = Theme::dark();
        let colors = IOSSearchBarColors::of(&theme);
        assert_eq!(
            (colors.background, colors.background_focused),
            (theme.surface, theme.surface_raised)
        );
        assert_eq!(colors.placeholder, hex(0x6b6b6b));
        let metrics = IOSSearchBarMetrics::default();
        assert_eq!((metrics.height, metrics.radius, metrics.padding_x), (40., None, 14.));
    }
}
