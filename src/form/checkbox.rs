//! [`Checkbox`]: a checkbox with a label and a description.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, IntoElement, KeyboardButton, KeyboardClickEvent,
    ParentElement, RenderOnce, SharedString, Styled, Window, div, prelude::*, px, rgb,
};

use super::{CHECKED, choice_text, field::set_hovered, submit};
use crate::focus::keyed_focus;
use crate::icon::{Icon, IconName};
use crate::motion::{self, Spring};
use crate::motion::{Tween, WithMotion};
use crate::theme::ActiveTheme;

type ChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App) + 'static>;

/// A 16px checkbox with a label and a description beside it.
#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    label: Option<AnyElement>,
    description: Option<SharedString>,
    checked: Option<bool>,
    default_checked: bool,
    disabled: bool,
    on_change: Option<ChangeHandler>,
}

impl Checkbox {
    /// An unchecked checkbox.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            label: None,
            description: None,
            checked: None,
            default_checked: false,
            disabled: false,
            on_change: None,
        }
    }

    /// The label beside the box; clicking it toggles the box.
    pub fn label(mut self, label: impl IntoElement) -> Self {
        self.label = Some(label.into_any_element());
        self
    }

    /// A line below the label.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Whether it is checked, which the parent keeps; toggling runs [`Checkbox::on_change`] only.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    /// Whether it is checked at first, while no [`Checkbox::checked`] is given.
    pub fn default_checked(mut self, checked: bool) -> Self {
        self.default_checked = checked;
        self
    }

    /// Dims it (to 30%) and stops it from toggling.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Runs `handler` with the new state when it is toggled.
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let own = window.use_keyed_state((id.clone(), "checked"), cx, |_, _| self.default_checked);
        let checked = self.checked.unwrap_or(*own.read(cx));
        let focus: FocusHandle = keyed_focus(window, cx, (id.clone(), "focus"), !self.disabled);
        let hovered = window.use_keyed_state((id.clone(), "hovered"), cx, |_, _| false);
        let f = |on: bool| if on { 1. } else { 0. };
        // `transition-all duration-150` between the empty, hovered and checked boxes.
        let hover = motion::animate(window, cx, (id.clone(), "hover"), f(*hovered.read(cx)), Tween::TAILWIND);
        let filled = motion::animate(window, cx, (id.clone(), "filled"), f(checked), Tween::TAILWIND);
        let border = motion::mix_css(
            motion::mix_css(theme.border, theme.border_hover, hover),
            rgb(CHECKED),
            filled,
        );
        let bg = motion::mix_css(theme.surface_raised, rgb(CHECKED), filled);

        let toggle = {
            let controlled = self.checked.is_some();
            let on_change = self.on_change.clone();
            let disabled = self.disabled;
            Rc::new(move |window: &mut Window, cx: &mut App| {
                if disabled {
                    return;
                }
                let next = !checked;
                if !controlled {
                    own.update(cx, |own, cx| {
                        *own = next;
                        cx.notify();
                    });
                }
                if let Some(on_change) = &on_change {
                    on_change(&next, window, cx);
                }
            })
        };
        // Mounted with the box checked, without `AnimatePresence`: it pops in, and goes at once.
        let check = checked.then(|| {
            div().flex().items_center().justify_center().with_motion(
                (id.clone(), "check"),
                Spring::SNAPPY,
                |mark, delta| {
                    // A subpixel check mark can round to a zero-sized SVG in GPUI.
                    if delta * 12. < 1. {
                        return mark;
                    }
                    mark.opacity(delta.clamp(0., 1.)).child(
                        Icon::new(IconName::Check)
                            .size(px(12.) * delta)
                            .stroke_width(3.)
                            .color(rgb(0x050505)),
                    )
                },
            )
        });

        let key_toggle = toggle.clone();
        let box_toggle = toggle.clone();
        let label_toggle = toggle;
        let label_focus = focus.clone();
        let disabled = self.disabled;
        div()
            .id(id.clone())
            .flex()
            .items_start()
            .gap_2p5()
            .when(self.disabled, |row| row.opacity(0.3).cursor_not_allowed())
            .child(
                div()
                    .id((id.clone(), "control"))
                    .relative()
                    .mt_0p5()
                    .flex()
                    .items_center()
                    .justify_center()
                    // The `sr-only` `<input>`: a tab stop of no size, so that a click on the box does not focus it.
                    // Its outline is clipped away, and `focus-ring` is on the box, which takes no focus.
                    .when(!disabled, |control| {
                        control.child(
                            div()
                                .id((id.clone(), "input"))
                                .absolute()
                                .size_0()
                                .track_focus(&focus)
                                .on_key_down(|event, window, cx| {
                                    if event.keystroke.key == "enter" && !event.keystroke.modifiers.modified() {
                                        submit(window, cx);
                                    }
                                })
                                // A checkbox toggles on Space's key up; Enter does not click it.
                                .on_click(move |event, window, cx| {
                                    if let ClickEvent::Keyboard(KeyboardClickEvent {
                                        button: KeyboardButton::Space,
                                        ..
                                    }) = event
                                    {
                                        key_toggle(window, cx);
                                    }
                                }),
                        )
                    })
                    .child(
                        div()
                            .id((id.clone(), "box"))
                            .size_4()
                            .rounded(px(4.))
                            .border_1()
                            .border_color(border)
                            .bg(bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .map(|square| {
                                if self.disabled {
                                    square.cursor_not_allowed()
                                } else {
                                    square.cursor_pointer()
                                }
                            })
                            .on_hover(move |over, _, cx| set_hovered(&hovered, *over, cx))
                            .on_click(move |_, window, cx| box_toggle(window, cx))
                            .children(check),
                    ),
            )
            .children(choice_text(self.label, self.description, cx).map(|text| {
                text.id((id, "label"))
                    .cursor_pointer()
                    // `<label htmlFor>`: it focuses the checkbox and clicks it.
                    .on_click(move |_, window, cx| {
                        if !disabled {
                            window.focus(&label_focus, cx);
                        }
                        label_toggle(window, cx);
                    })
            }))
    }
}
