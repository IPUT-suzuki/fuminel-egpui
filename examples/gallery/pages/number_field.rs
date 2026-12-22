use egpui::{NumberField, WaveSlider, number_field::NumberChanged};
use gpui::{AnyView, App, AppContext as _, Context, Entity, Subscription, Window, div, prelude::*};

pub fn build(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let field = cx.new(|cx| NumberField::new(17., (10., 40.), window, cx).decimals(1, cx).unit("px"));
        let changed = cx.subscribe(&field, |_, _, _: &NumberChanged, cx| cx.notify());
        NumberFieldPage {
            field,
            _changed: changed,
        }
    })
    .into()
}

struct NumberFieldPage {
    field: Entity<NumberField>,
    _changed: Subscription,
}

impl Render for NumberFieldPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = self.field.clone();
        div()
            .w_full()
            .py_12()
            .flex()
            .items_center()
            .justify_center()
            .child(
                WaveSlider::new("size")
                    .min(10.)
                    .max(40.)
                    .value(self.field.read(cx).value())
                    .show_value(false)
                    .on_change(move |value, _, cx| field.update(cx, |field, cx| field.set_value(*value, cx))),
            )
            .child(self.field.clone())
    }
}
