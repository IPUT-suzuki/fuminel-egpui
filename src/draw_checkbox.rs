//! EasyUI's DrawCheckbox (<https://easyui.site/components/draw-checkbox>): the checkmark draws itself and settles
//! with a tiny overshoot, and the box pops from 0.9 to 1.04 to 1 when it is checked.
//!
//! # EasyUI との違い
//!
//! - The box's `scale` keyframes change its width and height about its center (GPUI has no `transform`), and the
//!   checkmark's `scale` the size it is drawn at.
//! - The checkmark is drawn with `canvas`: its two strokes are cut to the drawn `pathLength`, with round caps and
//!   joins from round quads (GPUI's path strokes have square ends).
//! - The indeterminate bar's `scaleX` from its left edge is its width.
//! - The hidden `<input type="checkbox">` (`sr-only`) is an element of no size with the focus handle: a tab stop,
//!   toggled by Space, and Enter submits the [`Form`](crate::Form) around it. The ring (`peer-focus-visible:ring-2`)
//!   shows after Tab moved the focus to it. A click on the box toggles it and takes the focus from the field that had
//!   it, as a click on a `<div>` does; a click on the label also focuses the checkbox, without the ring.

use web_time::Instant;

use gpui::{
    AnimationExt, AnyElement, App, Bounds, ClickEvent, ElementId, FontWeight, Hsla, IntoElement, KeyboardButton,
    KeyboardClickEvent, ParentElement, PathBuilder, Pixels, Point, RenderOnce, SharedString, Styled, Window, canvas,
    div, fill, point, prelude::*, px, size,
};

use crate::focus::{is_focus_visible, keyed_focus};
use crate::form;
use crate::motion::{self, Easing, Spring, Tween, WithMotion};
use crate::tailwind::TailwindText;
use crate::theme::{ActiveTheme, shadow};

/// The box's and the checkmark's settle: `duration: 0.32` (0.36 for the checkmark's scale), `ease: [0.16, 1, 0.3, 1]`.
const SETTLE: Easing = Easing::CubicBezier(0.16, 1., 0.3, 1.);
/// The checkmark's `pathLength`: `duration: 0.28`, `ease: [0.65, 0, 0.35, 1]`.
const DRAW: Tween = Tween::new(0.28, Easing::CubicBezier(0.65, 0., 0.35, 1.));
/// framer-motion's ease for a transition that names a duration and no ease.
const EASE_OUT: Easing = Easing::EASE_OUT;

/// The checkmark's path, `M3.5 8.5 L6.5 11.5 L12.5 5`, in its 16×16 view box.
const CHECK: [(f32, f32); 3] = [(3.5, 8.5), (6.5, 11.5), (12.5, 5.)];

type ChangeHandler = Box<dyn Fn(&bool, &mut Window, &mut App) + 'static>;

/// A checkbox whose checkmark draws itself.
///
/// ```no_run
/// use egpui::DrawCheckbox;
/// # fn view() -> impl gpui::IntoElement {
/// DrawCheckbox::new("updates")
///     .default_checked(true)
///     .label("Product updates")
///     .on_change(|checked, _, _| println!("{checked}"))
/// # }
/// ```
#[derive(IntoElement)]
pub struct DrawCheckbox {
    id: ElementId,
    label: Option<AnyElement>,
    description: Option<SharedString>,
    indeterminate: bool,
    checked: Option<bool>,
    default_checked: bool,
    disabled: bool,
    on_change: Option<ChangeHandler>,
}

impl DrawCheckbox {
    /// An unchecked box. `id` tells it apart from the other elements of its parent and keeps its state.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            label: None,
            description: None,
            indeterminate: false,
            checked: None,
            default_checked: false,
            disabled: false,
            on_change: None,
        }
    }

    /// The label beside the box.
    pub fn label(mut self, label: impl IntoElement) -> Self {
        self.label = Some(label.into_any_element());
        self
    }

    /// Helper text below the label.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Shows a horizontal bar in place of the checkmark.
    pub fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
        self
    }

    /// Whether it is checked, held by the parent (controlled).
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    /// Whether it starts checked, when it holds its own state (uncontrolled).
    pub fn default_checked(mut self, checked: bool) -> Self {
        self.default_checked = checked;
        self
    }

    /// Dims it to 30% and stops it from being toggled.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Runs `handler` with the new state when it is toggled.
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }
}

/// The points of the checkmark drawn up to `length` (0 to 1) of its length, in its view box.
fn drawn_check(length: f32) -> Vec<(f32, f32)> {
    let segment = |a: (f32, f32), b: (f32, f32)| ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    let lengths: Vec<f32> = CHECK.windows(2).map(|pair| segment(pair[0], pair[1])).collect();
    let mut left = lengths.iter().sum::<f32>() * length.clamp(0., 1.);
    let mut points = vec![CHECK[0]];
    for (pair, len) in CHECK.windows(2).zip(&lengths) {
        if left <= 0. {
            break;
        }
        let t = (left / len).min(1.);
        points.push((
            motion::lerp(pair[0].0, pair[1].0, t),
            motion::lerp(pair[0].1, pair[1].1, t),
        ));
        left -= len;
    }
    points
}

/// Strokes the polyline `points` (in a 16×16 view box drawn in `bounds`) `width` wide, with round caps and joins.
fn paint_stroke(points: &[(f32, f32)], width: f32, bounds: Bounds<Pixels>, color: Hsla, window: &mut Window) {
    let unit = bounds.size.width / 16.;
    let at = |(x, y): (f32, f32)| -> Point<Pixels> { bounds.origin + point(unit * x, unit * y) };
    let width = unit * width;
    if points.len() >= 2 {
        let mut path = PathBuilder::stroke(width);
        path.move_to(at(points[0]));
        for &p in &points[1..] {
            path.line_to(at(p));
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }
    for &p in points {
        let center = at(p);
        window.paint_quad(
            fill(
                Bounds::new(center - point(width / 2., width / 2.), size(width, width)),
                color,
            )
            .corner_radii(width / 2.),
        );
    }
}

/// When the box last turned checked (or indeterminate), for its pop.
struct Pop {
    shown: bool,
    since: Option<Instant>,
}

impl RenderOnce for DrawCheckbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let own = window.use_keyed_state((id.clone(), "checked"), cx, |_, _| self.default_checked);
        let checked = self.checked.unwrap_or(*own.read(cx));
        let show_check = checked || self.indeterminate;
        let focus = keyed_focus(window, cx, (id.clone(), "focus"), !self.disabled);
        let focused = is_focus_visible(&focus, window, cx);

        // `scale: showCheck ? [0.9, 1.04, 1] : 1` with `initial={false}`: the pop plays when it turns checked.
        let now = Instant::now();
        let pop = window.use_keyed_state((id.clone(), "pop"), cx, |_, _| Pop {
            shown: show_check,
            since: None,
        });
        let since = pop.update(cx, |pop, _| {
            if pop.shown != show_check {
                pop.shown = show_check;
                pop.since = show_check.then_some(now);
            }
            pop.since
        });
        let scale = match since {
            Some(since) => {
                let t = now.duration_since(since).as_secs_f32() / 0.32;
                if t < 1. {
                    window.request_animation_frame();
                }
                motion::keyframes(&[0.9, 1.04, 1.], t, SETTLE)
            }
            None => 1.,
        };
        let filled = motion::animate(
            window,
            cx,
            (id.clone(), "filled"),
            if show_check { 1. } else { 0. },
            Tween::new(0.32, SETTLE),
        );
        // framer-motion 13 mixes the two colors in sRGB as written (measured on easyui.site).
        let bg = motion::mix_css(theme.surface_raised, theme.accent, filled);
        let border = motion::mix_css(theme.border, theme.accent, filled);
        let mark = if theme.is_dark() { gpui::white() } else { gpui::black() };

        let toggle = {
            let own = own.clone();
            let controlled = self.checked.is_some();
            let on_change = self.on_change.map(std::rc::Rc::new);
            let disabled = self.disabled;
            move |window: &mut Window, cx: &mut App| {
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
            }
        };
        let toggle = std::rc::Rc::new(toggle);

        let box_size = px(16.) * scale;
        let check = (checked && !self.indeterminate).then(|| {
            div().absolute().inset_0().with_animation(
                (id.clone(), "check"),
                gpui::Animation::new(std::time::Duration::from_secs_f32(0.36)),
                move |layer, delta| {
                    let t = delta * 0.36;
                    let opacity = EASE_OUT.apply(t / 0.12);
                    let length = DRAW.easing.apply(t / DRAW.duration);
                    let check_scale = motion::keyframes(&[0.6, 1.18, 1.], t / 0.36, SETTLE);
                    layer.child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, _, window, _| {
                                // The 12px checkmark, centered in the box, scaled about its center.
                                let side = px(12.) * scale * check_scale;
                                let center = bounds.center();
                                let area = Bounds::new(center - point(side / 2., side / 2.), size(side, side));
                                paint_stroke(&drawn_check(length), 2.4, area, mark.opacity(opacity), window);
                            },
                        )
                        .size_full(),
                    )
                },
            )
        });
        // `w-2.5` laid out in the middle of the box, and `scaleX` from its left edge (`transformOrigin: left center`):
        // the bar grows in a box of its full width.
        let bar = self.indeterminate.then(|| {
            div().flex_none().w(px(10.) * scale).h(px(2.)).child(
                div().h(px(2.)).w(px(10.) * scale).rounded_full().bg(mark).with_motion(
                    (id.clone(), "bar"),
                    Spring::SNAPPY,
                    move |bar, delta| bar.w(px(10.) * scale * delta.max(0.)),
                ),
            )
        });

        let mut ring = Vec::new();
        if focused {
            ring = vec![
                shadow(0., 0., 0., 4., theme.indicator_active),
                shadow(0., 0., 0., 2., theme.bg),
            ];
        }

        let box_toggle = toggle.clone();
        let key_toggle = toggle.clone();
        let label_toggle = toggle.clone();
        let label_focus = focus.clone();
        let disabled = self.disabled;
        let has_text = self.label.is_some() || self.description.is_some();
        div()
            .id(id.clone())
            .flex()
            .items_start()
            .gap_2p5()
            .when(self.disabled, |row| row.opacity(0.3).cursor_not_allowed())
            .child(
                div()
                    .id((id.clone(), "box"))
                    .relative()
                    .mt_0p5()
                    .size_4()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    // The `<input>`: no size, so that a click on the box does not focus it.
                    .when(!disabled, |control| {
                        control.child(
                            div()
                                .id((id.clone(), "input"))
                                .absolute()
                                .size_0()
                                .track_focus(&focus)
                                .on_key_down(|event, window, cx| {
                                    if event.keystroke.key == "enter" && !event.keystroke.modifiers.modified() {
                                        form::submit(window, cx);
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
                            .id((id.clone(), "square"))
                            .size(box_size)
                            .flex_none()
                            .rounded(px(4.) * scale)
                            .border_1()
                            .border_color(border)
                            .bg(bg)
                            .shadow(ring)
                            .relative()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(!self.disabled, |square| square.cursor_pointer())
                            .on_click(move |_, window, cx| box_toggle(window, cx))
                            .children(check)
                            .children(bar),
                    ),
            )
            .when(has_text, |row| {
                row.child(
                    div()
                        .id((id, "label"))
                        .flex()
                        .flex_col()
                        .when(!self.disabled, |label| label.cursor_pointer())
                        // `<label htmlFor>`: it focuses the checkbox (without the ring) and clicks it.
                        .on_click(move |_, window, cx| {
                            if !disabled {
                                window.focus(&label_focus, cx);
                            }
                            label_toggle(window, cx);
                        })
                        .children(self.label.map(|label| {
                            div()
                                .tw_text_xs()
                                .line_height(px(15.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_primary)
                                .child(label)
                        }))
                        .children(self.description.map(|description| {
                            div()
                                .mt_0p5()
                                .text_size(px(11.))
                                .line_height(px(11. * 1.625))
                                .text_color(theme.text_muted)
                                .child(description)
                        })),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyframes_pass_through_each_value_at_its_share_of_the_time() {
        let values = [0.9, 1.04, 1.];
        assert!((motion::keyframes(&values, 0., Easing::Linear) - 0.9).abs() < 1e-6);
        assert!((motion::keyframes(&values, 0.5, Easing::Linear) - 1.04).abs() < 1e-4);
        assert!((motion::keyframes(&values, 0.25, Easing::Linear) - 0.97).abs() < 1e-4);
        assert!((motion::keyframes(&values, 1., Easing::Linear) - 1.).abs() < 1e-4);
        assert!((motion::keyframes(&values, 2., SETTLE) - 1.).abs() < 1e-4);
    }

    #[test]
    fn the_checkmark_is_cut_along_its_two_strokes() {
        assert_eq!(drawn_check(0.), vec![CHECK[0]]);
        assert_eq!(drawn_check(1.), CHECK.to_vec());
        // The first stroke is 3√2 ≈ 4.24 long and the second ≈ 9.12, so a third of the way is on the second.
        let third = drawn_check(1. / 3.);
        assert_eq!(third.len(), 3);
        assert_eq!(third[1], CHECK[1]);
        assert!(third[2].0 > CHECK[1].0 && third[2].0 < CHECK[2].0);
    }
}
