//! EasyUI's OTP Input (<https://easyui.site/components/otp-input>): a row of one-digit boxes for a one-time passcode,
//! the focus moving on as each digit is typed and back with Backspace, and a pasted code filling every box.
//!
//! It is a view, as each box is a [`TextInput`]:
//!
//! ```no_run
//! use egpui::OTPInput;
//! use gpui::{Context, Entity, Window, prelude::*};
//!
//! struct Verify {
//!     code: Entity<OTPInput>,
//! }
//!
//! impl Verify {
//!     fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
//!         let code = cx.new(|cx| {
//!             OTPInput::new(window, cx)
//!                 .length(6)
//!                 .auto_focus(true)
//!                 .on_complete(|code, _, _| println!("{code}"))
//!         });
//!         Self { code }
//!     }
//! }
//! # impl Render for Verify {
//! #     fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { self.code.clone() }
//! # }
//! ```
//!
//! # EasyUI との違い
//!
//! - `value` is the code it starts with, and [`OTPInput::set_value`] changes it from outside; React's controlled
//!   `value` would also stop the boxes from changing until the parent passes a new one.
//! - The pop (`scale: [1, 1.25, 1]` with a spring) is left out: framer-motion springs from the first keyframe to the
//!   last, 1 to 1, so easyui.site's boxes do not move either.
//! - `className` and `boxClassName` are left out (GPUI has no class names).

use std::rc::Rc;

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Render, SharedString, Styled, Subscription, TextAlign, Window, div, prelude::*, px, rgb,
};

use crate::focus::focus_visible;
use crate::tailwind::{GRAY_200, WHITE};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::ActiveTheme;

type CodeHandler = Rc<dyn Fn(&str, &mut Window, &mut App) + 'static>;
type Accept = Rc<dyn Fn(&str) -> String + 'static>;
type Edit<T> = Box<dyn Fn(&mut T)>;

/// The colors of an [`OTPInput`], as [`OTPInput::colors`] changes them. They start as EasyUI's, light or dark by the
/// theme.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct OTPInputColors {
    /// The ground of a box.
    pub background: Hsla,
    /// The character in a box.
    pub text: Hsla,
    /// The border of a box.
    pub border: Hsla,
    /// The border of the box that has the focus.
    pub border_focused: Hsla,
    /// The text between the groups of [`OTPInput::groups`].
    pub separator: Hsla,
    /// The cursor of an empty box that has the focus. `None` is the text field's own (the color of the text). Read when
    /// the boxes are first drawn.
    pub caret: Option<Hsla>,
    /// The ground of the selected character. `None` is the text field's own. Read when the boxes are first drawn.
    pub selection: Option<Hsla>,
    /// The `focus-visible` outline round the box that has the focus (see [`OTPInput::focus_outline`]).
    pub focus_outline: Hsla,
}

impl OTPInputColors {
    fn of(theme: &crate::theme::Theme) -> Self {
        let dark = theme.is_dark();
        Self {
            background: if dark { theme.surface } else { hex(GRAY_200) },
            text: if dark { hex(WHITE) } else { gpui::black() },
            // `border-white focus:border-[#7C3AED] dark:border-border`: in the dark, `dark:` wins over `focus:`.
            border: if dark { theme.border } else { hex(WHITE) },
            border_focused: if dark { theme.border } else { hex(0x7c3aed) },
            separator: theme.text_subtle,
            caret: None,
            selection: None,
            focus_outline: theme.indicator_active,
        }
    }
}

/// The sizes of an [`OTPInput`], as [`OTPInput::metrics`] changes them. They start as EasyUI's (`h-12 w-10 gap-2`,
/// 18px text).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct OTPInputMetrics {
    /// The width of a box, in px (ignored with [`OTPInputMetrics::fill`]).
    pub box_width: f32,
    /// The height of a box, in px.
    pub box_height: f32,
    /// Whether the row is as wide as its parent and the boxes share it equally (`flex-1`), in place of boxes
    /// [`box_width`](OTPInputMetrics::box_width) wide.
    pub fill: bool,
    /// The space between two boxes, and between a box and a separator, in px.
    pub gap: f32,
    /// The corners of a box, in px. `None` is the theme's `rounded-md`.
    pub radius: Option<f32>,
    /// The size of the character, and of the separator, in px.
    pub font_size: f32,
    /// The line height of the character, and of the separator, in px.
    pub line_height: f32,
    /// The family of the character and the separator. `None` is the parents'.
    pub font_family: Option<SharedString>,
    /// The width of the cursor of an empty box that has the focus, in px. `None` is the text field's own, 1px. Read when
    /// the boxes are first drawn.
    pub caret_width: Option<f32>,
    /// The height of that cursor, in px. `None` is the text field's own, about as tall as the font (1.2 times its size).
    /// Read when the boxes are first drawn.
    pub caret_height: Option<f32>,
    /// Whether the character is put at a whole pixel, as the layout puts the box of a character of its own (a
    /// browser puts it where the centering says, between pixels). Read when the boxes are first drawn.
    pub snap_text: bool,
    /// The opacity of the boxes when they are disabled.
    pub disabled_opacity: f32,
}

impl OTPInputMetrics {
    fn of() -> Self {
        Self {
            box_width: 40.,
            box_height: 48.,
            fill: false,
            gap: 8.,
            radius: None,
            font_size: 18.,
            line_height: 28.,
            font_family: None,
            caret_width: None,
            caret_height: None,
            snap_text: false,
            disabled_opacity: 0.5,
        }
    }
}

/// The names a window test finds the parts of an [`OTPInput`] by (GPUI's `debug_selector`), as [`OTPInput::selectors`]
/// sets them. None has a name by default.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct OTPInputSelectors {
    /// The row of boxes.
    pub root: Option<SharedString>,
    /// The boxes: the box at index `i` is named `{boxes}-{i}`.
    pub boxes: Option<SharedString>,
}

/// A row of one-digit boxes for a one-time passcode.
pub struct OTPInput {
    length: usize,
    boxes: Vec<Entity<TextInput>>,
    digits: Vec<String>,
    disabled: bool,
    auto_focus: bool,
    aria_label: SharedString,
    groups: Vec<usize>,
    separator: SharedString,
    accept: Accept,
    contiguous: bool,
    focus_outline: bool,
    colors: Option<Edit<OTPInputColors>>,
    metrics: Option<Edit<OTPInputMetrics>>,
    selectors: Option<Edit<OTPInputSelectors>>,
    on_change: Option<CodeHandler>,
    on_complete: Option<CodeHandler>,
    on_submit: Option<CodeHandler>,
    _subscriptions: Vec<Subscription>,
}

impl OTPInput {
    /// Six empty boxes.
    pub fn new(_window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            length: 6,
            boxes: Vec::new(),
            digits: vec![String::new(); 6],
            disabled: false,
            auto_focus: false,
            aria_label: "One-time passcode".into(),
            groups: Vec::new(),
            separator: "-".into(),
            accept: Rc::new(|text| text.chars().filter(char::is_ascii_digit).collect()),
            contiguous: false,
            focus_outline: true,
            colors: None,
            metrics: None,
            selectors: None,
            on_change: None,
            on_complete: None,
            on_submit: None,
            _subscriptions: Vec::new(),
        }
    }

    /// How many boxes.
    pub fn length(mut self, length: usize) -> Self {
        self.length = length;
        self.groups.clear();
        self.digits.resize(length, String::new());
        self
    }

    /// The boxes in groups, [`OTPInput::separator`] between two groups, `groups[i]` boxes in the i-th: the number of
    /// boxes is their sum, in place of [`OTPInput::length`]. The separator is not typed.
    pub fn groups(mut self, groups: impl IntoIterator<Item = usize>) -> Self {
        self.groups = groups.into_iter().collect();
        self.length = self.groups.iter().sum();
        self.digits.resize(self.length, String::new());
        self
    }

    /// The text between two groups of [`OTPInput::groups`] (`-`).
    pub fn separator(mut self, separator: impl Into<SharedString>) -> Self {
        self.separator = separator.into();
        self
    }

    /// What a box takes: `accept` gets what was typed or pasted and returns the characters to keep, as they are to be
    /// shown (upper case, say). By default a box takes the ASCII digits. A character typed that `accept` leaves
    /// nothing of is not put in.
    pub fn accept(mut self, accept: impl Fn(&str) -> String + 'static) -> Self {
        self.accept = Rc::new(accept);
        self
    }

    /// Whether the characters are always the first boxes, with none empty before one filled (a code is a string, and
    /// the boxes show it): a box after the first empty one is not reached by a click, by → or by Tab, and emptying a
    /// box moves the ones after it back by one. By default each box is a field of its own, as EasyUI's.
    pub fn contiguous(mut self, contiguous: bool) -> Self {
        self.contiguous = contiguous;
        self
    }

    /// Whether the box that has the focus is ringed by the page's `:focus-visible` outline (it is by default).
    pub fn focus_outline(mut self, outline: bool) -> Self {
        self.focus_outline = outline;
        self
    }

    /// Changes the theme's colors of the boxes.
    pub fn colors(mut self, edit: impl Fn(&mut OTPInputColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes the sizes of the boxes.
    pub fn metrics(mut self, edit: impl Fn(&mut OTPInputMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }

    /// Names the row and the boxes for a window test to find them by.
    pub fn selectors(mut self, edit: impl Fn(&mut OTPInputSelectors) + 'static) -> Self {
        self.selectors = Some(Box::new(edit));
        self
    }

    /// The code it starts with: a digit for each box, from the first.
    pub fn value(mut self, value: impl AsRef<str>) -> Self {
        self.digits = Self::split(value.as_ref(), self.length);
        self
    }

    /// Focuses the first box when it is first drawn.
    pub fn auto_focus(mut self, auto_focus: bool) -> Self {
        self.auto_focus = auto_focus;
        self
    }

    /// Disables every box (dimmed to 50%).
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The name of the group for assistive technology (EasyUI's `aria-label`, `One-time passcode`).
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = label.into();
        self
    }

    /// Runs `handler` with the joined code whenever a digit changes.
    pub fn on_change(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` with the code when every box is filled.
    pub fn on_complete(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_complete = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` with the code as it is when Enter is pressed in a box, full or not (the page says whether it is
    /// enough).
    pub fn on_submit(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_submit = Some(Rc::new(handler));
        self
    }

    /// The code: the digits typed, joined.
    pub fn code(&self) -> String {
        self.digits.concat()
    }

    /// Moves the focus to the first empty box, or to the last when every box is filled (with
    /// [`OTPInput::contiguous`] that is the last box a click reaches). The boxes are made here when they are not yet, so
    /// that it can be called before the row is first drawn.
    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let colors = self.resolve_colors(cx);
        let metrics = self.resolve_metrics();
        self.ensure_boxes(&colors, &metrics, window, cx);
        self.sync_tab_stops(cx);
        let index = self.filled().min(self.length.saturating_sub(1));
        self.focus_box(index, window, cx);
    }

    /// Whether any of the boxes has the focus.
    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.boxes.iter().any(|input| input.read(cx).is_focused(window))
    }

    /// The colors of the boxes: the theme's, as [`OTPInput::colors`] changes them.
    fn resolve_colors(&self, cx: &App) -> OTPInputColors {
        let mut colors = OTPInputColors::of(cx.theme());
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        colors
    }

    /// The sizes of the boxes: EasyUI's, as [`OTPInput::metrics`] changes them.
    fn resolve_metrics(&self) -> OTPInputMetrics {
        let mut metrics = OTPInputMetrics::of();
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        metrics
    }

    /// Replaces the code, running no handler.
    pub fn set_value(&mut self, value: impl AsRef<str>, cx: &mut Context<Self>) {
        self.digits = Self::split(value.as_ref(), self.length);
        self.sync_boxes(cx);
        cx.notify();
    }

    /// Disables or enables every box.
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.disabled = disabled;
        for input in &self.boxes {
            input.update(cx, |input, cx| input.set_disabled(disabled, cx));
        }
        cx.notify();
    }

    /// `value?.[i] ?? ''` for each box: the characters of `value`, one a box.
    fn split(value: &str, length: usize) -> Vec<String> {
        let mut chars = value.chars();
        (0..length)
            .map(|_| chars.next().map(String::from).unwrap_or_default())
            .collect()
    }

    /// Makes a box for each digit the first time the row is drawn, or when the length has changed.
    fn ensure_boxes(
        &mut self,
        colors: &OTPInputColors,
        metrics: &OTPInputMetrics,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.boxes.len() == self.length {
            return;
        }
        self.digits.resize(self.length, String::new());
        self.boxes.truncate(self.length);
        self._subscriptions.truncate(self.length);
        for index in self.boxes.len()..self.length {
            let disabled = self.disabled;
            let digit = self.digits[index].clone();
            let (caret, selection) = (colors.caret, colors.selection);
            let caret_size = (metrics.caret_width.map(px), metrics.caret_height.map(px));
            let snap_text = metrics.snap_text;
            let input = cx.new(|cx| {
                let mut input = TextInput::new(window, cx)
                    .max_length(1)
                    .default_value(digit)
                    .text_align(TextAlign::Center)
                    .arrow_keys_to_owner(true)
                    .paste_to_owner(true)
                    .cursor_size(caret_size.0, caret_size.1)
                    .snap_centered_text(snap_text)
                    .disabled(disabled);
                if let Some(caret) = caret {
                    input = input.cursor_color(caret);
                }
                if let Some(selection) = selection {
                    input = input.selection_color(selection);
                }
                input
            });
            let subscription = cx.subscribe_in(&input, window, move |this, input, event, window, cx| {
                this.on_box(index, input, event, window, cx)
            });
            self.boxes.push(input);
            self._subscriptions.push(subscription);
        }
    }

    /// Puts each digit in its box.
    fn sync_boxes(&mut self, cx: &mut Context<Self>) {
        for (input, digit) in self.boxes.iter().zip(&self.digits) {
            if input.read(cx).value() != digit {
                input.update(cx, |input, cx| input.set_value(digit, cx));
            }
        }
    }

    /// Moves the focus to the box, selecting its character as an `<input>` does on `focus` (so that what is typed
    /// replaces it). The selection is made here and not left to the box's focus event, which a window that is not the
    /// active one never sends.
    fn focus_box(&self, index: usize, window: &mut Window, cx: &mut App) {
        if let Some(input) = self.boxes.get(index) {
            input.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(cx);
            });
        }
    }

    fn emit(&self, window: &mut Window, cx: &mut App) {
        let joined = self.code();
        if let Some(on_change) = self.on_change.clone() {
            on_change(&joined, window, cx);
        }
        if self.digits.iter().all(|digit| !digit.is_empty())
            && let Some(on_complete) = self.on_complete.clone()
        {
            on_complete(&joined, window, cx);
        }
    }

    /// How many characters are typed, counted from the first box, up to the first empty one.
    fn filled(&self) -> usize {
        self.digits
            .iter()
            .position(String::is_empty)
            .unwrap_or(self.digits.len())
    }

    /// The last box a click, → or Tab reaches: the first empty one with [`OTPInput::contiguous`], else the last.
    fn reach(&self) -> usize {
        if self.contiguous {
            self.filled().min(self.length.saturating_sub(1))
        } else {
            self.length.saturating_sub(1)
        }
    }

    /// Makes the boxes after the first empty one tab stops or not, by [`OTPInput::contiguous`]: Tab goes on to the
    /// next box only where it can be reached.
    fn sync_tab_stops(&self, cx: &mut Context<Self>) {
        let reach = self.reach();
        for (index, input) in self.boxes.iter().enumerate() {
            input.update(cx, |input, cx| input.set_tab_stop(index <= reach, cx));
        }
    }

    /// Puts `digit` in the box at `index` (emptying it, with [`OTPInput::contiguous`], moves the ones after it back),
    /// running no handler.
    fn put_digit_at(&mut self, index: usize, digit: &str, cx: &mut Context<Self>) {
        if self.contiguous && digit.is_empty() {
            // The code is a string: what was after the box is one box nearer.
            self.digits.remove(index);
            self.digits.push(String::new());
        } else {
            self.digits[index] = digit.to_owned();
        }
        self.sync_boxes(cx);
    }

    fn set_digit_at(&mut self, index: usize, digit: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.put_digit_at(index, digit, cx);
        self.emit(window, cx);
        cx.notify();
    }

    fn on_box(
        &mut self,
        index: usize,
        input: &Entity<TextInput>,
        event: &TextInputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TextInputEvent::Change => {
                let text = input.read(cx).value().to_owned();
                let digit = (self.accept)(&text)
                    .chars()
                    .last()
                    .map(String::from)
                    .unwrap_or_default();
                if !text.is_empty() && digit.is_empty() {
                    // A controlled `<input>` keeps its value when `onChange` takes nothing.
                    self.sync_boxes(cx);
                    return;
                }
                let filled = !digit.is_empty();
                self.put_digit_at(index, &digit, cx);
                // The focus moves before the handlers run, so that one that moves it elsewhere (when the code is
                // complete) has the last word.
                if filled && index + 1 < self.length {
                    self.focus_box(index + 1, window, cx);
                }
                self.emit(window, cx);
                cx.notify();
            }
            TextInputEvent::BackspaceAtStart => {
                if !self.digits[index].is_empty() {
                    self.set_digit_at(index, "", window, cx);
                } else if index > 0 {
                    self.focus_box(index - 1, window, cx);
                    self.set_digit_at(index - 1, "", window, cx);
                }
            }
            TextInputEvent::Left if index > 0 => self.focus_box(index - 1, window, cx),
            TextInputEvent::Right if index < self.reach() => self.focus_box(index + 1, window, cx),
            TextInputEvent::Focus if index > self.reach() => self.focus_box(self.reach(), window, cx),
            TextInputEvent::Focus => input.update(cx, |input, cx| input.select_all(cx)),
            TextInputEvent::Paste(text) => {
                let pasted: String = (self.accept)(text).chars().take(self.length).collect();
                if pasted.is_empty() {
                    return;
                }
                self.digits = Self::split(&pasted, self.length);
                self.sync_boxes(cx);
                // The focus moves before the handlers run, so that one that moves it elsewhere (when the code is
                // complete) has the last word.
                self.focus_box(pasted.chars().count().min(self.length - 1), window, cx);
                self.emit(window, cx);
                cx.notify();
            }
            TextInputEvent::Enter => {
                if let Some(on_submit) = self.on_submit.clone() {
                    on_submit(&self.code(), window, cx);
                }
            }
            TextInputEvent::Blur => cx.notify(),
            _ => {}
        }
    }
}

impl Focusable for OTPInput {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.boxes.first() {
            Some(input) => input.focus_handle(cx),
            None => cx.focus_handle(),
        }
    }
}

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

impl Render for OTPInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let colors = self.resolve_colors(cx);
        let metrics = self.resolve_metrics();
        let mut selectors = OTPInputSelectors::default();
        if let Some(edit) = &self.selectors {
            edit(&mut selectors);
        }
        self.ensure_boxes(&colors, &metrics, window, cx);
        self.sync_tab_stops(cx);
        if std::mem::take(&mut self.auto_focus) {
            let first = self.boxes.first().cloned();
            cx.defer_in(window, move |_, window, cx| {
                if let Some(first) = first {
                    first.update(cx, |input, cx| input.focus(window, cx));
                }
            });
        }
        let disabled = self.disabled;
        let reach = self.reach();
        let radius = metrics.radius.map_or_else(|| theme.rounded_md(), px);
        let fill = metrics.fill;
        // The index of the first box of each group after the first.
        let group_starts: Vec<usize> = self
            .groups
            .iter()
            .scan(0, |first, size| {
                *first += size;
                Some(*first)
            })
            .collect();
        let mut row = div()
            .flex()
            .items_center()
            .gap(px(metrics.gap))
            .when(fill, |row| row.w_full());
        for (index, input) in self.boxes.iter().enumerate() {
            if index > 0 && group_starts.contains(&index) {
                row = row.child(
                    div()
                        .flex_none()
                        .text_size(px(metrics.font_size))
                        .line_height(px(metrics.line_height))
                        .text_color(colors.separator)
                        .when_some(metrics.font_family.clone(), |separator, family| {
                            separator.font_family(family)
                        })
                        .child(self.separator.clone()),
                );
            }
            let focused = input.read(cx).is_focused(window);
            let target = self.boxes[index.min(reach)].clone();
            let right = target.clone();
            let digit = div()
                .id(("otp-input-box", index))
                .h(px(metrics.box_height))
                .when(fill, |digit| digit.w_full())
                .when(!fill, |digit| digit.w(px(metrics.box_width)))
                .flex()
                .items_center()
                .rounded(radius)
                .border_1()
                .border_color(if focused { colors.border_focused } else { colors.border })
                .bg(colors.background)
                .text_size(px(metrics.font_size))
                .line_height(px(metrics.line_height))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.text)
                .when_some(metrics.font_family.clone(), |digit, family| digit.font_family(family))
                .when(disabled, |digit| {
                    digit.opacity(metrics.disabled_opacity).cursor_not_allowed()
                })
                .when(!disabled, |digit| digit.cursor_text())
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    target.update(cx, |input, cx| input.focus(window, cx));
                    // Not `input_frame`: the box pressed is not always the one to type in.
                    window.prevent_default();
                })
                .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                    right.update(cx, |input, cx| input.open_menu(event, window, cx));
                })
                .child(input.clone());
            let digit = match &selectors.boxes {
                Some(name) => {
                    let name = format!("{name}-{index}");
                    digit.debug_selector(move || name.clone())
                }
                None => digit,
            };
            // The page's `:focus-visible` outline, which the box's `outline-none` does not take away.
            row = row.child(
                div()
                    .relative()
                    .when(fill, |wrapper| wrapper.flex_1().w_0().min_w_0())
                    .child(digit)
                    .when(focused && self.focus_outline, |wrapper| {
                        wrapper.child(focus_visible(radius, colors.focus_outline))
                    }),
            );
        }
        match &selectors.root {
            Some(name) => {
                let name = name.to_string();
                row.debug_selector(move || name.clone())
            }
            None => row,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Platform as _;
    use gpui::{Modifiers, TestAppContext, VisualTestContext};
    use std::cell::RefCell;

    #[test]
    fn a_value_is_split_into_one_character_a_box() {
        assert_eq!(OTPInput::split("12", 4), vec!["1", "2", "", ""]);
        assert_eq!(OTPInput::split("123456789", 3), vec!["1", "2", "3"]);
    }

    const BOXES: [&str; 4] = ["box-0", "box-1", "box-2", "box-3"];
    const ALPHABET: &str = "ABCDEFGHJKMNPQRSTUVWXYZ23456789";

    /// A window of an `OTPInput` of two groups of two, taking the characters of `ALPHABET` in capitals, with its boxes sharing the row.
    fn code_window(cx: &mut TestAppContext, contiguous: bool) -> (Entity<OTPInput>, VisualTestContext) {
        let (input, cx) = cx.add_window_view(|window, cx| {
            OTPInput::new(window, cx)
                .groups([2, 2])
                .accept(|text| text.to_uppercase().chars().filter(|c| ALPHABET.contains(*c)).collect())
                .contiguous(contiguous)
                .metrics(|m| {
                    m.fill = true;
                    m.gap = 6.;
                })
                .selectors(|s| {
                    s.root = Some("row".into());
                    s.boxes = Some("box".into());
                })
        });
        cx.run_until_parked_with_frame();
        (input, cx)
    }

    fn click_box(cx: &mut VisualTestContext, index: usize) {
        let center = cx.debug_bounds(BOXES[index]).expect("drawn").center();
        cx.simulate_click(center, Modifiers::none());
        cx.run_until_parked_with_frame();
    }

    fn focused_box(input: &Entity<OTPInput>, cx: &mut VisualTestContext) -> Option<usize> {
        cx.update(|window, cx| {
            input
                .read(cx)
                .boxes
                .iter()
                .position(|input| input.read(cx).is_focused(window))
        })
    }

    // The boxes of two groups share the row, with a "-" between the groups that no box is.
    #[gpui::test]
    fn groups_share_the_row_with_a_separator_between_them(cx: &mut TestAppContext) {
        let (input, mut cx) = code_window(cx, false);
        let cx = &mut cx;
        assert_eq!(input.read_with(cx, |input, _| input.boxes.len()), 4);
        let row = cx.debug_bounds("row").expect("drawn");
        let boxes: Vec<_> = BOXES.iter().map(|name| cx.debug_bounds(name).expect("drawn")).collect();
        // As wide as the window, not as the 40px boxes would make it.
        assert!(row.size.width > px(400.));
        // Equal, to the half pixel the layout rounds to.
        assert!(
            boxes
                .iter()
                .all(|b| (b.size.width - boxes[0].size.width).abs() <= px(1.) && b.size.height == px(48.))
        );
        assert_eq!(boxes[3].right(), row.right());
        // 6px either side of the separator, and 6px between the boxes of a group.
        assert_eq!(boxes[1].left() - boxes[0].right(), px(6.));
        assert!(boxes[2].left() - boxes[1].right() > px(12.));
    }

    // Typing puts a character in the box and moves on; what the code has none of is not put in.
    #[gpui::test]
    fn what_the_code_takes_goes_in_capitals_and_the_rest_is_left_out(cx: &mut TestAppContext) {
        let (input, mut cx) = code_window(cx, false);
        let cx = &mut cx;
        click_box(cx, 0);
        cx.simulate_input("a");
        assert_eq!(input.read_with(cx, |input, _| input.code()), "A");
        assert_eq!(focused_box(&input, cx), Some(1));
        // No I, L, O, 0 or 1 in the alphabet.
        cx.simulate_input("1");
        assert_eq!(input.read_with(cx, |input, _| input.code()), "A");
        assert_eq!(focused_box(&input, cx), Some(1));
    }

    // A code is a string: the boxes after the first empty one are not reached, and emptying a box moves the rest back.
    #[gpui::test]
    fn a_contiguous_code_is_reached_up_to_its_first_empty_box_and_closes_up(cx: &mut TestAppContext) {
        let (input, mut cx) = code_window(cx, true);
        let cx = &mut cx;
        click_box(cx, 0);
        cx.simulate_input("ab");
        assert_eq!(input.read_with(cx, |input, _| input.code()), "AB");
        assert_eq!(focused_box(&input, cx), Some(2));
        // The box after the first empty one is not a tab stop, and a click on it goes to the first empty one.
        let stops: Vec<bool> = input.read_with(cx, |input, cx| {
            input.boxes.iter().map(|b| b.focus_handle(cx).tab_stop).collect()
        });
        assert_eq!(stops, [true, true, true, false]);
        click_box(cx, 3);
        assert_eq!(focused_box(&input, cx), Some(2));
        // → does not go past it either.
        cx.simulate_keystrokes("right");
        assert_eq!(focused_box(&input, cx), Some(2));
        // Backspace in the empty box empties the one before it.
        cx.simulate_keystrokes("backspace");
        assert_eq!(input.read_with(cx, |input, _| input.code()), "A");
        assert_eq!(focused_box(&input, cx), Some(1));
        // Emptying a box of the middle moves the ones after it back.
        input.update(cx, |input, cx| input.set_value("ABCD", cx));
        cx.run_until_parked_with_frame();
        click_box(cx, 1);
        cx.simulate_keystrokes("backspace");
        assert_eq!(input.read_with(cx, |input, _| input.code()), "ACD");
        assert_eq!(focused_box(&input, cx), Some(1));
    }

    // By default each box is a field of its own, as EasyUI's: a hole stays, and the last box can be reached at once.
    #[gpui::test]
    fn without_contiguous_a_box_is_reached_wherever_it_is(cx: &mut TestAppContext) {
        let (input, mut cx) = code_window(cx, false);
        let cx = &mut cx;
        click_box(cx, 3);
        assert_eq!(focused_box(&input, cx), Some(3));
        cx.simulate_input("z");
        assert_eq!(input.read_with(cx, |input, _| input.digits.clone()), ["", "", "", "Z"]);
    }

    /// A window that draws its `OTPInput` only once `show` is set, to call it before its first draw.
    struct Host {
        input: Entity<OTPInput>,
        show: bool,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().when(self.show, |host| host.child(self.input.clone()))
        }
    }

    fn host_window(
        cx: &mut TestAppContext,
        value: &'static str,
    ) -> (Entity<OTPInput>, Entity<Host>, VisualTestContext) {
        let mut made = None;
        let (host, cx) = cx.add_window_view(|window, cx| {
            let input = cx.new(|cx| OTPInput::new(window, cx).groups([2, 2]).contiguous(true).value(value));
            made = Some(input.clone());
            Host { input, show: false }
        });
        cx.run_until_parked_with_frame();
        (made.expect("made"), host, cx)
    }

    // The boxes are made at the first draw: before it, `focus` makes them and puts the focus where the next
    // character goes.
    #[gpui::test]
    fn the_focus_goes_to_the_first_empty_box_even_before_the_row_is_drawn(cx: &mut TestAppContext) {
        for (value, at) in [("", 0), ("AB", 2), ("ABC", 3), ("ABCD", 3)] {
            let (input, host, mut cx) = host_window(cx, value);
            let cx = &mut cx;
            assert!(input.read_with(cx, |input, _| input.boxes.is_empty()), "not drawn yet");
            input.update_in(cx, |input, window, cx| input.focus(window, cx));
            cx.run_until_parked_with_frame();
            assert_eq!(input.read_with(cx, |input, _| input.boxes.len()), 4, "{value:?}");
            assert_eq!(focused_box(&input, cx), Some(at), "{value:?}");
            assert!(cx.update(|window, cx| input.read(cx).is_focused(window, cx)));
            // It stays so once the row is drawn.
            host.update(cx, |host, cx| {
                host.show = true;
                cx.notify();
            });
            cx.run_until_parked_with_frame();
            assert_eq!(focused_box(&input, cx), Some(at), "{value:?} after the draw");
        }
    }

    // Whether any box has the focus: none before, one after it moves, none once something else has it.
    #[gpui::test]
    fn the_row_is_focused_while_one_of_its_boxes_is(cx: &mut TestAppContext) {
        let (input, _host, mut cx) = host_window(cx, "");
        let cx = &mut cx;
        assert!(!cx.update(|window, cx| input.read(cx).is_focused(window, cx)));
        input.update_in(cx, |input, window, cx| input.focus(window, cx));
        assert!(cx.update(|window, cx| input.read(cx).is_focused(window, cx)));
        let other = cx.update(|_, cx| cx.focus_handle());
        cx.update(|window, cx| window.focus(&other, cx));
        assert!(!cx.update(|window, cx| input.read(cx).is_focused(window, cx)));
    }

    // Enter in a box hands the code, full or not, to the page.
    #[gpui::test]
    fn enter_in_a_box_hands_the_code_as_it_is_to_the_page(cx: &mut TestAppContext) {
        let submitted = Rc::new(RefCell::new(Vec::<String>::new()));
        let (input, mut cx) = cx.add_window_view({
            let submitted = submitted.clone();
            move |window, cx| {
                let submitted = submitted.clone();
                OTPInput::new(window, cx)
                    .groups([2, 2])
                    .accept(|text| {
                        text.to_uppercase()
                            .chars()
                            .filter(char::is_ascii_alphanumeric)
                            .collect()
                    })
                    .contiguous(true)
                    .on_submit(move |code, _, _| submitted.borrow_mut().push(code.to_owned()))
                    .selectors(|s| s.boxes = Some("box".into()))
            }
        });
        let cx = &mut cx;
        cx.run_until_parked_with_frame();
        click_box(cx, 0);
        cx.simulate_input("ab");
        cx.simulate_keystrokes("enter");
        // Not full: the page is told all the same, and decides.
        assert_eq!(*submitted.borrow(), ["AB"]);
        cx.simulate_input("cd");
        cx.simulate_keystrokes("enter");
        assert_eq!(*submitted.borrow(), ["AB", "ABCD"]);
        // Nothing else is run by it: the code is as it was.
        assert_eq!(input.read_with(cx, |input, _| input.code()), "ABCD");
    }

    /// An `OTPInput` of 2 + 2 boxes next to an element that takes the focus, which `on_complete` moves the focus to when
    /// `to_other` (as a page does to its next field).
    struct Pair {
        input: Entity<OTPInput>,
        other: FocusHandle,
    }

    impl Render for Pair {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .child(self.input.clone())
                .child(div().id("other").size_6().track_focus(&self.other))
        }
    }

    fn pair_window(
        cx: &mut TestAppContext,
        to_other: bool,
        contiguous: bool,
        value: &'static str,
    ) -> (Entity<OTPInput>, FocusHandle, VisualTestContext) {
        let mut made = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let other = cx.focus_handle();
            let moved_to = other.clone();
            let input = cx.new(|cx| {
                let input = OTPInput::new(window, cx)
                    .groups([2, 2])
                    .accept(|text| {
                        text.to_uppercase()
                            .chars()
                            .filter(char::is_ascii_alphanumeric)
                            .collect()
                    })
                    .contiguous(contiguous)
                    .value(value)
                    .selectors(|s| s.boxes = Some("box".into()));
                if to_other {
                    input.on_complete(move |_, window, cx| window.focus(&moved_to, cx))
                } else {
                    input
                }
            });
            made = Some((input.clone(), other.clone()));
            Pair { input, other }
        });
        cx.run_until_parked_with_frame();
        let (input, other) = made.expect("made");
        (input, other, cx)
    }

    // The focus goes to the next box before the handlers run: a page that moves it when the code is complete has the
    // last word, and one that does not leaves it where it has always been.
    #[gpui::test]
    fn what_on_complete_does_with_the_focus_stays_after_a_character_is_typed(cx: &mut TestAppContext) {
        for (to_other, value, typed) in [
            (false, "", "abcd"),
            (true, "", "abcd"),
            (false, "ABCD", "x"),
            (true, "ABCD", "x"),
        ] {
            let (input, other, mut cx) = pair_window(cx, to_other, false, value);
            let cx = &mut cx;
            if value.is_empty() {
                click_box(cx, 0);
            } else {
                // The character of a box taken out and typed again.
                click_box(cx, 1);
                cx.simulate_keystrokes("backspace");
            }
            cx.simulate_input(typed);
            assert!(input.read_with(cx, |input, _| input.digits.iter().all(|d| !d.is_empty())));
            if to_other {
                assert!(
                    cx.update(|window, _| other.is_focused(window)),
                    "{value:?}: the page's element has it"
                );
                assert_eq!(focused_box(&input, cx), None, "{value:?}");
            } else {
                // The last box when the last was typed; the one after the box retyped otherwise.
                let at = if value.is_empty() { 3 } else { 2 };
                assert_eq!(focused_box(&input, cx), Some(at), "{value:?}");
            }
        }
    }

    // The same for a paste.
    #[gpui::test]
    fn what_on_complete_does_with_the_focus_stays_after_a_paste(cx: &mut TestAppContext) {
        for to_other in [false, true] {
            let (input, other, mut cx) = pair_window(cx, to_other, true, "");
            let cx = &mut cx;
            cx.platform().write_clipboard(
                gpui::ClipboardKind::Standard,
                gpui::ClipboardItem::new_string("abcd".into()),
            );
            click_box(cx, 0);
            cx.simulate_keystrokes("secondary-v");
            assert_eq!(input.read_with(cx, |input, _| input.code()), "ABCD");
            if to_other {
                assert!(cx.update(|window, _| other.is_focused(window)));
                assert_eq!(focused_box(&input, cx), None);
            } else {
                assert_eq!(focused_box(&input, cx), Some(3));
            }
        }
    }

    // A browser gives no clipboard to a key press, and brings the text by its own paste.
    #[gpui::test]
    fn a_paste_the_browser_brings_fills_every_box(cx: &mut TestAppContext) {
        let (input, _, mut cx) = pair_window(cx, false, true, "");
        let cx = &mut cx;
        click_box(cx, 0);
        let first = input.read_with(cx, |input, _| input.boxes[0].clone());
        first.update_in(cx, |field, window, cx| {
            let item = gpui::ClipboardItem::new_string("abcd".into());
            gpui::EntityInputHandler::paste(field, item, window, cx);
        });
        assert_eq!(input.read_with(cx, |input, _| input.code()), "ABCD");
    }

    // Coming to a box that has a character, by ← or by a click, selects it, so that what is typed replaces it.
    #[gpui::test]
    fn a_box_with_a_character_has_it_selected_when_the_focus_comes_to_it(cx: &mut TestAppContext) {
        let (input, mut cx) = cx.add_window_view(|window, cx| {
            OTPInput::new(window, cx)
                .groups([2, 3])
                .accept(|text| {
                    text.to_uppercase()
                        .chars()
                        .filter(char::is_ascii_alphanumeric)
                        .collect()
                })
                .contiguous(true)
                .selectors(|s| s.boxes = Some("box".into()))
        });
        let cx = &mut cx;
        cx.run_until_parked_with_frame();
        let selected = |input: &Entity<OTPInput>, at: usize, cx: &mut VisualTestContext| {
            input.read_with(cx, |input, cx| {
                input.boxes[at].read(cx).selected_text().map(str::to_owned)
            })
        };
        click_box(cx, 0);
        cx.simulate_input("abcd");
        assert_eq!(focused_box(&input, cx), Some(4));
        cx.simulate_keystrokes("left");
        assert_eq!(focused_box(&input, cx), Some(3));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked_with_frame();
        assert_eq!(selected(&input, 3, cx).as_deref(), Some("D"), "by ←");
        cx.simulate_keystrokes("left");
        assert_eq!(selected(&input, 2, cx).as_deref(), Some("C"), "by ← again");
        cx.simulate_keystrokes("right");
        assert_eq!(selected(&input, 3, cx).as_deref(), Some("D"), "by →");
    }
}
