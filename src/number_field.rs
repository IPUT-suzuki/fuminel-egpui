//! A field for a number between two ends, with its unit after it: type it, or step it with ↑ and ↓. It is not one of
//! EasyUI's components; it was drawn for Fuminel's settings page, to stand beside a [`crate::WaveSlider`] for the
//! values the slider does not stop at.
//!
//! The field reports a number as soon as what is typed is one it can take. Enter, or leaving the field, brings what is
//! typed to the nearest number it can take; Escape brings back the last one. Full-width digits count as digits.

use gpui::{
    App, Context, Entity, EventEmitter, IntoElement, MouseButton, SharedString, Subscription, TextAlign, Window, div,
    prelude::*, px,
};

use crate::focus::focus_ring;
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::ActiveTheme;

/// The user changed the number. [`NumberField::set_value`] does not send it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NumberChanged(pub f32);

/// A field for a number between two ends.
pub struct NumberField {
    input: Entity<TextInput>,
    value: f32,
    min: f32,
    max: f32,
    /// How many digits it keeps after the point.
    decimals: usize,
    unit: SharedString,
    _events: Subscription,
}

impl EventEmitter<NumberChanged> for NumberField {}

impl NumberField {
    /// A field of whole numbers from `min` to `max`, at `value`.
    pub fn new(value: f32, (min, max): (f32, f32), window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            TextInput::new(window, cx)
                .text_align(TextAlign::Right)
                .text_size(px(13.))
        });
        let events = cx.subscribe(&input, |field, input, event, cx| match event {
            TextInputEvent::Change => {
                let typed = read(input.read(cx).value());
                if let Some(typed) = typed.filter(|typed| field.nearest(*typed) == *typed) {
                    field.report(typed, cx);
                }
            }
            TextInputEvent::Enter | TextInputEvent::Blur => {
                if let Some(typed) = read(input.read(cx).value()) {
                    field.report(field.nearest(typed), cx);
                }
                field.write(cx);
                // What is typed next takes its place.
                if matches!(event, TextInputEvent::Enter) {
                    input.update(cx, |input, cx| input.select_all(cx));
                }
            }
            TextInputEvent::Escape => field.write(cx),
            TextInputEvent::Up => field.step(1., cx),
            TextInputEvent::Down => field.step(-1., cx),
            TextInputEvent::Focus => {
                input.update(cx, |input, cx| input.select_all(cx));
                cx.notify();
            }
            _ => {}
        });
        let field = Self {
            input,
            value,
            min,
            max,
            decimals: 0,
            unit: SharedString::default(),
            _events: events,
        };
        field.write(cx);
        field
    }

    /// How many digits the field keeps after the point; ↑ and ↓ step the last of them.
    pub fn decimals(mut self, decimals: usize, cx: &mut Context<Self>) -> Self {
        self.decimals = decimals;
        self.write(cx);
        self
    }

    /// The text after the number, such as `px`.
    pub fn unit(mut self, unit: impl Into<SharedString>) -> Self {
        self.unit = unit.into();
        self
    }

    /// The number.
    pub fn value(&self) -> f32 {
        self.value
    }

    /// Changes the number, unless it is this one already (what is being typed then stays).
    pub fn set_value(&mut self, value: f32, cx: &mut Context<Self>) {
        if self.value != value {
            self.value = value;
            self.write(cx);
            cx.notify();
        }
    }

    fn nearest(&self, typed: f32) -> f32 {
        round(typed.clamp(self.min, self.max), self.decimals)
    }

    fn step(&mut self, by: f32, cx: &mut Context<Self>) {
        let one = 10_f32.powi(-(self.decimals as i32));
        self.report(self.nearest(self.value + by * one), cx);
        self.write(cx);
    }

    fn report(&mut self, value: f32, cx: &mut Context<Self>) {
        if self.value != value {
            self.value = value;
            cx.emit(NumberChanged(value));
            cx.notify();
        }
    }

    /// Puts the number in the field.
    fn write(&self, cx: &mut Context<Self>) {
        let text = round(self.value, self.decimals).to_string();
        self.input.update(cx, |input, cx| input.set_value(text, cx));
    }
}

fn round(value: f32, decimals: usize) -> f32 {
    let scale = 10_f64.powi(decimals as i32);
    ((f64::from(value) * scale).round() / scale) as f32
}

/// The number typed, in half-width or full-width digits.
fn read(typed: &str) -> Option<f32> {
    let typed: String = typed
        .trim()
        .chars()
        .map(|c| match c {
            '０'..='９' => char::from(b'0' + (c as u32 - '０' as u32) as u8),
            '．' | '。' => '.',
            c => c,
        })
        .collect();
    typed.parse().ok().filter(|number: &f32| number.is_finite())
}

impl Render for NumberField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let focused = self.input.read(cx).is_focused(window);
        let input = self.input.clone();
        let radius = px(8.);
        div()
            .id("number-field")
            .relative()
            .flex_none()
            .w(px(76.))
            .h(px(32.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded(radius)
            .border_1()
            .border_color(theme.border)
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx: &mut App| {
                input.update(cx, |input, cx| input.focus(window, cx));
            })
            .child(div().flex_1().min_w_0().child(self.input.clone()))
            .when(!self.unit.is_empty(), |field| {
                field.child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.text_secondary)
                        .child(self.unit.clone()),
                )
            })
            .when(focused, |field| field.child(focus_ring(radius, theme.indicator_active)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_full_width_digits_and_nothing_else() {
        assert_eq!(read("１７．５"), Some(17.5));
        assert_eq!(read(" 40 "), Some(40.));
        assert_eq!((read(""), read("十"), read("inf")), (None, None, None));
    }

    #[test]
    fn rounds_to_its_digits() {
        assert_eq!((round(17.46, 1), round(17.46, 0)), (17.5, 17.));
        assert_eq!(round(0.1 + 0.2, 1).to_string(), "0.3");
    }
}
