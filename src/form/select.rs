//! [`Select`]: a `<select>` of [`SelectOption`]s.

use std::rc::Rc;

use gpui::{
    App, Bounds, ElementId, FocusHandle, IntoElement, KeyDownEvent, MouseButton, ParentElement, Pixels, RenderOnce,
    SharedString, Styled, Window, deferred, div, prelude::*, px,
};

use super::field::{look, rings};
use super::submit;
use crate::focus::{self, keyed_focus};
use crate::icon::{Icon, IconName};
use crate::layout;
use crate::tailwind::TailwindShadow;
use crate::tailwind::TailwindText;
use crate::theme::ActiveTheme;
use crate::truncate::TruncatedText;

type ChangeHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App) + 'static>;

/// An option of a [`Select`].
#[derive(Clone, Debug)]
pub struct SelectOption {
    value: SharedString,
    label: SharedString,
    disabled: bool,
}

impl SelectOption {
    /// An option worth `value`, reading `label`.
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            disabled: false,
        }
    }

    /// Makes the option impossible to pick.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// A field that picks one of its options from a list.
#[derive(IntoElement)]
pub struct Select {
    id: ElementId,
    options: Vec<SelectOption>,
    value: Option<SharedString>,
    default_value: Option<SharedString>,
    error: bool,
    disabled: bool,
    on_change: Option<ChangeHandler>,
    pick_again: bool,
}

struct State {
    /// The value picked, while no [`Select::value`] is given.
    value: Option<SharedString>,
    open: bool,
    /// The option under the mouse or the arrow keys, while the list is open.
    highlight: usize,
    hovered: bool,
    field: Bounds<Pixels>,
}

impl Select {
    /// A select with no options.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            options: Vec::new(),
            value: None,
            default_value: None,
            error: false,
            disabled: false,
            on_change: None,
            pick_again: false,
        }
    }

    /// The options, in order.
    pub fn options(mut self, options: impl IntoIterator<Item = SelectOption>) -> Self {
        self.options = options.into_iter().collect();
        self
    }

    /// The value picked, which the parent keeps; picking another runs [`Select::on_change`] only.
    pub fn value(mut self, value: impl Into<SharedString>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// The value picked at first, while no [`Select::value`] is given (the first option otherwise, as a browser).
    pub fn default_value(mut self, value: impl Into<SharedString>) -> Self {
        self.default_value = Some(value.into());
        self
    }

    /// Draws the field in red.
    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }

    /// Dims the field (to 30%) and stops it from opening.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Runs [`Select::on_change`] for the option already picked too, such as to try again what failed (default: false).
    pub fn pick_again(mut self, pick_again: bool) -> Self {
        self.pick_again = pick_again;
        self
    }

    /// Runs `handler` with the value of the option picked, when it is another.
    pub fn on_change(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

/// The next option from `from` that can be picked, `step` (1 or -1) at a time; `from` when there is none.
fn step_enabled(options: &[SelectOption], from: usize, step: isize) -> usize {
    let mut index = from as isize + step;
    while index >= 0 && (index as usize) < options.len() {
        if !options[index as usize].disabled {
            return index as usize;
        }
        index += step;
    }
    from
}

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let options = Rc::new(self.options);
        let first = options
            .iter()
            .find(|option| !option.disabled)
            .map(|option| option.value.clone());
        let default_value = self.default_value.clone().or(first);
        let state = window.use_keyed_state((id.clone(), "state"), cx, |_, _| State {
            value: default_value,
            open: false,
            highlight: 0,
            hovered: false,
            field: Bounds::default(),
        });
        let focus: FocusHandle = keyed_focus(window, cx, (id.clone(), "focus"), !self.disabled);
        let focused = focus.is_focused(window);
        // The list closes as the field loses the focus.
        if !focused && state.read(cx).open {
            state.update(cx, |state, _| state.open = false);
        }
        let controlled = self.value.is_some();
        let value = self.value.clone().or_else(|| state.read(cx).value.clone());
        let selected = options.iter().position(|option| Some(&option.value) == value.as_ref());
        let (open, highlight, hovered) = {
            let state = state.read(cx);
            (state.open, state.highlight, state.hovered)
        };
        let look = look((id.clone(), "look").into(), focused, hovered, self.error, window, cx);
        let radius = theme.rounded_lg();
        let disabled = self.disabled;

        let pick = {
            let state = state.clone();
            let options = options.clone();
            let on_change = self.on_change.clone();
            let pick_again = self.pick_again;
            Rc::new(move |index: usize, window: &mut Window, cx: &mut App| {
                state.update(cx, |state, cx| {
                    state.open = false;
                    cx.notify();
                });
                let Some(option) = options.get(index).filter(|option| !option.disabled) else {
                    return;
                };
                if Some(index) == selected && !pick_again {
                    return;
                }
                if !controlled {
                    state.update(cx, |state, cx| {
                        state.value = Some(option.value.clone());
                        cx.notify();
                    });
                }
                if let Some(on_change) = &on_change {
                    on_change(&option.value, window, cx);
                }
            })
        };
        let set_open = {
            let state = state.clone();
            move |open: bool, cx: &mut App| {
                state.update(cx, |state, cx| {
                    state.open = open;
                    state.highlight = selected.unwrap_or(0);
                    cx.notify();
                });
            }
        };

        let on_key = {
            let state = state.clone();
            let options = options.clone();
            let pick = pick.clone();
            let set_open = set_open.clone();
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                if disabled {
                    return;
                }
                let keystroke = &event.keystroke;
                if keystroke.modifiers.modified() && keystroke.key != "tab" {
                    return;
                }
                let key = keystroke.key.as_str();
                // Closed, a `<select>` on macOS opens on Space and the arrows; Enter submits the form around it.
                if !open {
                    if matches!(key, "space" | "up" | "down") {
                        set_open(true, cx);
                        cx.stop_propagation();
                    } else if key == "enter" {
                        submit(window, cx);
                    }
                    return;
                }
                match key {
                    "up" | "down" => {
                        let step = if key == "up" { -1 } else { 1 };
                        state.update(cx, |state, cx| {
                            state.highlight = step_enabled(&options, state.highlight, step);
                            cx.notify();
                        });
                    }
                    "enter" | "space" => pick(highlight, window, cx),
                    "escape" => set_open(false, cx),
                    "tab" => {
                        set_open(false, cx);
                        focus::tab(event, window, cx);
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }
        };

        let label = selected.map(|index| options[index].label.clone()).unwrap_or_default();
        let menu = open.then(|| {
            let close = set_open.clone();
            let field = state.read(cx).field;
            deferred(
                div()
                    .id((id.clone(), "list"))
                    .absolute()
                    .top(px(44.))
                    .left_0()
                    .right_0()
                    .p_1()
                    .flex()
                    .flex_col()
                    .bg(theme.surface_raised)
                    .border_1()
                    .border_color(theme.border)
                    .rounded(radius)
                    .tw_shadow_lg()
                    .occlude()
                    // Pressing the field again closes it from the field's own handler.
                    .on_mouse_down_out(move |event, _, cx| {
                        if !field.contains(&event.position) {
                            close(false, cx);
                        }
                    })
                    .children(options.iter().enumerate().map(|(index, option)| {
                        let pick = pick.clone();
                        let state = state.clone();
                        let enabled = !option.disabled;
                        div()
                            .id((id.clone(), index.to_string()))
                            .h_8()
                            .px_2()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .rounded(theme.rounded_md())
                            .tw_text_xs()
                            .text_color(if enabled {
                                theme.text_primary
                            } else {
                                theme.text_disabled
                            })
                            .when(enabled && index == highlight, |row| row.bg(theme.surface_hover))
                            .when(enabled, |row| row.cursor_pointer())
                            .on_hover(move |hovered, _, cx| {
                                if *hovered && enabled {
                                    state.update(cx, |state, cx| {
                                        state.highlight = index;
                                        cx.notify();
                                    });
                                }
                            })
                            .on_click(move |_, window, cx| pick(index, window, cx))
                            .child(option.label.clone())
                            .when(Some(index) == selected, |row| {
                                row.child(Icon::new(IconName::Check).size(px(12.)).color(theme.text_primary))
                            })
                    })),
            )
            .with_priority(1)
        });

        let hover_state = state.clone();
        let toggle = set_open.clone();
        div()
            .relative()
            .w_full()
            .flex()
            .items_center()
            .child(
                div()
                    .id((id.clone(), "field"))
                    .track_focus(&focus)
                    .on_key_down(on_key)
                    .w_full()
                    .h_10()
                    .pl(px(14.))
                    .pr_8()
                    .flex()
                    .items_center()
                    .bg(if disabled { theme.surface } else { theme.surface_raised })
                    .rounded(radius)
                    .border_1()
                    .border_color(look.border)
                    .tw_text_xs()
                    .text_color(theme.text_primary)
                    .when(disabled, |field| field.opacity(0.3).cursor_not_allowed())
                    .when(!disabled, |field| field.cursor_pointer())
                    .on_hover(move |hovered, _, cx| {
                        hover_state.update(cx, |state, cx| {
                            if state.hovered != *hovered {
                                state.hovered = *hovered;
                                cx.notify();
                            }
                        })
                    })
                    // Pressing elsewhere takes the focus away, as in a browser; with the list open, it only closes
                    // the list.
                    .on_mouse_down_out({
                        let focus = focus.clone();
                        move |_, window, cx| {
                            if !open && focus.is_focused(window) {
                                window.blur(cx);
                            }
                        }
                    })
                    // A `<select>` opens on mouse down; the focus moves to it as it tracks its handle.
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        if !disabled {
                            toggle(!open, cx);
                        }
                    })
                    .child(div().flex_1().min_w_0().truncate().child(TruncatedText::new(label)))
                    .child({
                        let state = state.clone();
                        layout::on_bounds(move |bounds, _, cx| state.update(cx, |state, _| state.field = bounds))
                    }),
            )
            .child(
                div()
                    .absolute()
                    .right_3()
                    .flex()
                    .items_center()
                    .child(Icon::new(IconName::ChevronDown).size(px(14.)).color(theme.text_subtle)),
            )
            .children(rings(&look, radius, &theme))
            .children(menu)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrow_keys_skip_disabled_options_and_stop_at_the_ends() {
        let options = [
            SelectOption::new("a", "A"),
            SelectOption::new("b", "B").disabled(true),
            SelectOption::new("c", "C"),
        ];
        assert_eq!(step_enabled(&options, 0, 1), 2);
        assert_eq!(step_enabled(&options, 2, 1), 2);
        assert_eq!(step_enabled(&options, 2, -1), 0);
        assert_eq!(step_enabled(&options, 0, -1), 0);
    }
}
