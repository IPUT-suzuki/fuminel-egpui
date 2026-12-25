//! EasyUI's Form (<https://easyui.site/components/form>): the pieces of a form, to put together. [`Form`],
//! [`FormItem`], [`FormLabel`], [`FormControl`], [`FormDescription`] and [`FormMessage`] lay a form out; the fields
//! are [`Input`], [`Textarea`], [`Select`], [`Checkbox`], [`RadioGroup`] (or [`RadioGroupItem`]s) and [`Switch`].
//!
//! [`Input`] and [`Textarea`] draw the box of a [`TextInput`] the parent makes and keeps, as they forward their
//! attributes (`value`, `placeholder`, `type="password"`, `disabled`, `onChange`…) to it:
//!
//! ```no_run
//! use egpui::form::{Input, Select, SelectOption, Switch};
//! use egpui::{Form, FormControl, FormItem, FormLabel, TextInput};
//! use gpui::{Context, Entity, Window, prelude::*};
//!
//! struct Settings {
//!     name: Entity<TextInput>,
//! }
//!
//! impl Settings {
//!     fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
//!         let name = cx.new(|cx| TextInput::new(window, cx).placeholder("Enter project name"));
//!         Self { name }
//!     }
//! }
//!
//! impl Render for Settings {
//!     fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
//!         let name = self.name.clone();
//!         Form::new("settings")
//!             // Enter in a one-line field submits, as in a browser.
//!             .on_submit(move |_, cx| println!("{}", name.read(cx).value()))
//!             .child(
//!                 FormItem::new()
//!                     .child(FormLabel::new("Project Name").required(true))
//!                     .child(FormControl::new().child(Input::new(&self.name))),
//!             )
//!             .child(Select::new("region").options([
//!                 SelectOption::new("us-east", "US East (N. Virginia)"),
//!                 SelectOption::new("eu-central", "EU Central (Frankfurt)"),
//!             ]))
//!             .child(Switch::new("tls").label("Automatic TLS Certificates").default_checked(true))
//!     }
//! }
//! ```
//!
//! # EasyUI との違い
//!
//! - The fields are [`egpui::form`](self) items (`egpui::form::Input`…), and only the `Form…` pieces are at the crate
//!   root: names such as `Input` and `Switch` would read as the only ones of their kind there.
//! - [`Form`] submits on Enter in a one-line field, a checkbox, a radio or a closed select, as a browser does; a
//!   submit button calls the same handler from its own `on_click` (GPUI has no `type="submit"`). `noValidate` has
//!   nothing to turn off.
//! - [`FormItem`]'s `error` prop is left out: EasyUI takes it and does nothing with it.
//! - [`FormMessage`] takes its message as text ([`FormMessage::error`]), which it keeps to show while it leaves.
//! - [`FormLabel`]'s `htmlFor` is [`FormLabel::html_for`], a [`FocusHandle`] to focus on click. It takes its
//!   children as text, which it spaces by `tracking-tight` with [`TrackedText`](crate::text::TrackedText): GPUI's
//!   own text has no letter spacing. A label of several lines puts its `*` after its widest line, beside the text,
//!   where the browser puts it after the last word (the `*` is a flex item, not inline).
//! - The `:focus-visible` rings: a text field and [`Select`] show theirs while they have the focus, as a browser's
//!   do; [`Switch`] (a `<button>`) shows its `focus-ring` after Tab only, and a click focuses it without. The
//!   `sr-only` `<input>`s of [`Checkbox`] and [`RadioGroupItem`] are elements of no size: tab stops that show no
//!   ring, which a click on the box does not focus (a click on the label does).
//! - [`Select`] takes the keys of a `<select>` on macOS: closed, Space and ↑↓ open it and Enter submits the form;
//!   open, ↑↓ move, Enter and Space pick, Escape closes. Typing letters to jump to an option is left out.
//! - [`Textarea`]'s `resize-y` is left out: its box is 90px high (its `min-h-[90px]`, as 2 rows are less), and
//!   scrolls.
//! - [`Select`]'s list, which a browser hands to the OS, is a panel below the field in the theme's colors, the
//!   chosen option checked; `children` (`<option>`s) are its [`SelectOption`]s.
//! - [`RadioGroupItem`]'s dot slides from the item checked before (`layoutId`) between the items of one `name` drawn
//!   in the same parent; [`RadioGroup`] also moves the choice with the arrow keys and makes one Tab stop of its
//!   items, as a browser does for radios of one name.
//! - Icons ([`Input::left_icon`]…) take an [`Icon`], which the field colors `text-subtle`: GPUI's `svg`
//!   does not take its parent's text color.

mod checkbox;
mod field;
mod radio;
mod select;
mod switch;

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, FocusHandle, FontWeight, IntoElement, MouseButton, ParentElement, RenderOnce,
    SharedString, Styled, Window, div, prelude::*, px, rgb,
};

use crate::icon::{Icon, IconName};
use crate::layout;
use crate::motion::{self, Spring};
use crate::text::TrackedText;
use crate::theme::ActiveTheme;

/// Tailwind's `tracking-tight`, in em.
const TIGHT: f32 = -0.025;

pub use checkbox::Checkbox;
pub use field::{Input, Textarea};
pub use radio::{RadioGroup, RadioGroupItem, RadioOption};
pub use select::{Select, SelectOption};
pub use switch::Switch;

use crate::tailwind::TailwindText;
#[cfg(doc)]
use crate::text_input::TextInput;

type Handler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

mod submit {
    gpui::actions!(
        form,
        [
            /// A browser's implicit submission: Enter in a one-line field, a checkbox, a radio or a closed select.
            Submit
        ]
    );
}

/// Submits the [`Form`] the focused field is in, if any: what Enter does in a one-line field, a checkbox, a radio
/// and a closed select. A button's Enter clicks it instead, and a submit button calls the form's handler itself.
pub(crate) fn submit(window: &mut Window, cx: &mut App) {
    window.dispatch_action(Box::new(submit::Submit), cx);
}

/// Keeps Enter in the fields inside `element` from submitting the [`Form`] around it, as `preventDefault()` on the
/// key does.
pub(crate) fn keep_from_submitting<E: InteractiveElement>(element: E) -> E {
    element.on_action(|_: &submit::Submit, _, _| {})
}

/// `text-[#FF7A7A]`: the red of a required mark and of a message.
const RED: u32 = 0xff7a7a;
/// `#FAFAFA`: a checked box, radio and switch.
const CHECKED: u32 = 0xfafafa;
/// `text-[11px] leading-relaxed`.
const SMALL_LINE: f32 = 11. * 1.625;

/// The `<form>`: its children in a column, 16px apart. Enter in a one-line field, a checkbox, a radio or a closed
/// select inside it submits, as in a browser.
#[derive(IntoElement)]
pub struct Form {
    id: ElementId,
    children: Vec<AnyElement>,
    on_submit: Option<Handler>,
}

impl Form {
    /// An empty form.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            children: Vec::new(),
            on_submit: None,
        }
    }

    /// Runs `handler` when Enter is pressed in a one-line field, a checkbox, a radio or a closed select of the form.
    pub fn on_submit(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_submit = Some(Rc::new(handler));
        self
    }
}

impl ParentElement for Form {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Form {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let on_submit = self.on_submit;
        div()
            .id(self.id)
            .w_full()
            .flex()
            .flex_col()
            .gap_4()
            .on_action(move |_: &submit::Submit, window, cx| {
                if let Some(on_submit) = &on_submit {
                    on_submit(window, cx);
                }
            })
            .children(self.children)
    }
}

/// A field with its label and messages: its children in a column, 6px apart.
#[derive(IntoElement, Default)]
pub struct FormItem {
    children: Vec<AnyElement>,
}

impl FormItem {
    /// An empty item.
    pub fn new() -> Self {
        Self::default()
    }
}

impl ParentElement for FormItem {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for FormItem {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div().w_full().flex().flex_col().gap_1p5().children(self.children)
    }
}

/// The label of a field, with a red `*` when it is required.
#[derive(IntoElement)]
pub struct FormLabel {
    label: SharedString,
    required: bool,
    html_for: Option<FocusHandle>,
}

impl FormLabel {
    /// A label reading `label`.
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            required: false,
            html_for: None,
        }
    }

    /// Adds the red `*`.
    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    /// Focuses `handle` when the label is clicked (`htmlFor`), such as a [`TextInput`]'s.
    pub fn html_for(mut self, handle: FocusHandle) -> Self {
        self.html_for = Some(handle);
        self
    }
}

impl RenderOnce for FormLabel {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .flex()
            .tw_text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.text_primary)
            .when_some(self.html_for, |label, handle| {
                label.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    window.focus(&handle, cx);
                    // A focusable parent would take the focus next.
                    window.prevent_default();
                })
            })
            // `block … tracking-tight`, which the `*` takes too. The text breaks into lines at the label's width.
            .child(div().min_w_0().child(TrackedText::new(self.label, TIGHT).wrap()))
            .when(self.required, |label| {
                label.child(div().ml_1().text_color(rgb(RED)).child(TrackedText::new("*", TIGHT)))
            })
    }
}

/// The place of a field in a [`FormItem`] (`relative`, for anything the field puts over itself).
#[derive(IntoElement, Default)]
pub struct FormControl {
    children: Vec<AnyElement>,
}

impl FormControl {
    /// An empty control.
    pub fn new() -> Self {
        Self::default()
    }
}

impl ParentElement for FormControl {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for FormControl {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div().relative().w_full().children(self.children)
    }
}

/// Helper text below a field.
#[derive(IntoElement)]
pub struct FormDescription {
    text: AnyElement,
}

impl FormDescription {
    /// A description reading `text`.
    pub fn new(text: impl IntoElement) -> Self {
        Self {
            text: text.into_any_element(),
        }
    }
}

impl RenderOnce for FormDescription {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .text_size(px(11.))
            .line_height(px(SMALL_LINE))
            .text_color(cx.theme().text_subtle)
            .child(self.text)
    }
}

/// An error below a field, which opens down into place and closes up when it goes.
#[derive(IntoElement)]
pub struct FormMessage {
    id: ElementId,
    error: Option<SharedString>,
}

/// The message last shown, to draw while it leaves, and the height it takes.
struct Shown {
    message: SharedString,
    height: gpui::Pixels,
}

impl FormMessage {
    /// No message, until [`FormMessage::error`] gives one.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            error: None,
        }
    }

    /// The message to show; an empty one shows none.
    pub fn error(mut self, error: impl Into<SharedString>) -> Self {
        self.error = Some(error.into()).filter(|error: &SharedString| !error.is_empty());
        self
    }
}

impl RenderOnce for FormMessage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        // `pt-0.5` and a line of 11px text at the page's `line-height: 1.5`.
        let shown = window.use_keyed_state((id.clone(), "shown"), cx, |_, _| Shown {
            message: SharedString::default(),
            height: px(2. + 16.5),
        });
        if let Some(error) = &self.error {
            shown.update(cx, |shown, _| shown.message = error.clone());
        }
        let Some(progress) = motion::presence(
            window,
            cx,
            (id.clone(), "presence"),
            self.error.is_some(),
            Spring::SNAPPY,
        ) else {
            // Takes no room, and no gap in its item, as React renders nothing.
            return div().hidden();
        };
        let (message, height) = {
            let shown = shown.read(cx);
            (shown.message.clone(), shown.height)
        };
        let red = rgb(RED);
        div()
            .relative()
            .top(px(-4. * (1. - progress)))
            .h(height * progress.max(0.))
            .overflow_hidden()
            .opacity(progress.clamp(0., 1.))
            .child(
                div()
                    .relative()
                    .pt_0p5()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .text_size(px(11.))
                    .line_height(px(16.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(red)
                    .child(
                        Icon::new(IconName::CircleAlert)
                            .size(px(12.))
                            .color(red)
                            .into_any_element(),
                    )
                    .child(message)
                    // Records the height the message takes, for `height: auto`.
                    .child({
                        let shown = shown.clone();
                        layout::on_bounds(move |bounds, _, cx| {
                            shown.update(cx, |shown, _| shown.height = bounds.size.height)
                        })
                    }),
            )
    }
}

/// The label and the description beside a checkbox, a radio or a switch.
fn choice_text(label: Option<AnyElement>, description: Option<SharedString>, cx: &App) -> Option<gpui::Div> {
    if label.is_none() && description.is_none() {
        return None;
    }
    let theme = cx.theme();
    Some(
        div()
            .flex()
            .flex_col()
            .children(label.map(|label| {
                div()
                    .tw_text_xs()
                    .line_height(px(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_primary)
                    .child(label)
            }))
            .children(description.map(|description| {
                div()
                    .mt_0p5()
                    .text_size(px(11.))
                    .line_height(px(SMALL_LINE))
                    .text_color(theme.text_subtle)
                    .child(description)
            })),
    )
}
