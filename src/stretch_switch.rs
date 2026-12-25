//! EasyUI's StretchSwitch (<https://easyui.site/components/stretch-switch>).
//!
//! ## EasyUI との違い
//!
//! - 押している間の横 1.18 倍・縦 0.86 倍は、つまみの中心を保って幅と高さを変えています

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, FocusHandle, Hsla, IntoElement, ParentElement, Pixels, Refineable, RenderOnce,
    SharedString, StyleRefinement, Styled, Window, div, prelude::*, px, relative,
};

use crate::focus::{self, keyed_focus};
use crate::motion::Tween;
use crate::motion::{self, Spring};
use crate::pointer::Pointer;
use crate::pressable::{self, OutlineTransition, child_id};
use crate::tailwind::TailwindShadow;
use crate::tailwind::TailwindText;
use crate::theme::{ActiveTheme, Theme};

type ChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App) + 'static>;
type ToggleHandler = Rc<dyn Fn(&mut Window, &mut App)>;
type MetricsEdit = Box<dyn Fn(&mut StretchSwitchMetrics)>;
type ColorsEdit = Box<dyn Fn(&mut StretchSwitchColors)>;
type MotionEdit = Box<dyn Fn(&mut StretchSwitchMotion)>;
type StyleEdit = Box<dyn Fn(StyleRefinement) -> StyleRefinement>;

/// The sizes of a [`StretchSwitch`], in px, as [`StretchSwitch::metrics`] gets them.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct StretchSwitchMetrics {
    /// The track's width, its border included.
    pub width: f32,
    /// The track's height, its border included.
    pub height: f32,
    /// The thumb's width and height.
    pub thumb: f32,
    /// The room between the track's border and the thumb at either end.
    pub padding: f32,
    /// The track's border.
    pub border: f32,
    /// The opacity of a disabled switch.
    pub disabled_opacity: f32,
    /// The focus ring's width.
    pub focus_ring_width: f32,
    /// How far out of the track (or of the button, with [`StretchSwitch::leading`]) the focus ring is.
    pub focus_ring_offset: f32,
    /// The corners of what the focus ring goes around.
    pub focus_ring_radius: Pixels,
}

impl Default for StretchSwitchMetrics {
    fn default() -> Self {
        Self {
            width: 36.,
            height: 20.,
            thumb: 14.,
            padding: 2.,
            border: 1.,
            disabled_opacity: 0.3,
            focus_ring_width: 1.,
            focus_ring_offset: 1.,
            focus_ring_radius: px(10.),
        }
    }
}

impl StretchSwitchMetrics {
    /// How far the thumb goes from off to on. EasyUI counts it from the track's width with its border.
    fn travel(&self) -> f32 {
        self.width - self.thumb - self.padding * 2.
    }
}

/// The colors of a [`StretchSwitch`], as [`StretchSwitch::colors`] gets them.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct StretchSwitchColors {
    /// The track, off.
    pub track_off: Hsla,
    /// The track, on.
    pub track_on: Hsla,
    /// The track's border, off.
    pub border_off: Hsla,
    /// The track's border, on.
    pub border_on: Hsla,
    /// The thumb, off.
    pub thumb_off: Hsla,
    /// The thumb, on.
    pub thumb_on: Hsla,
    /// The focus ring.
    pub focus_ring: Hsla,
}

impl StretchSwitchColors {
    fn of(theme: &Theme) -> Self {
        Self {
            track_off: theme.surface_raised,
            track_on: theme.text_primary,
            border_off: theme.border,
            border_on: theme.text_primary,
            thumb_off: theme.text_secondary,
            thumb_on: theme.bg,
            focus_ring: theme.accent_ring,
        }
    }
}

/// How a [`StretchSwitch`] moves, as [`StretchSwitch::motion`] gets it.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct StretchSwitchMotion {
    /// The thumb going to the other end.
    pub thumb: Spring,
    /// The track's colors.
    pub track: Tween,
    /// The thumb stretching while it is held and back. `None` stretches it at once.
    pub stretch: Option<Spring>,
    /// The focus ring's color coming in.
    pub focus_ring: Tween,
}

impl Default for StretchSwitchMotion {
    fn default() -> Self {
        Self {
            thumb: Spring::SNAPPY,
            track: Tween::tailwind(0.2),
            stretch: None,
            focus_ring: Tween::tailwind(0.2),
        }
    }
}

/// A small switch whose thumb stretches while pressed and springs to its side.
///
/// ```no_run
/// use egpui::StretchSwitch;
/// # fn view() -> impl gpui::IntoElement {
/// StretchSwitch::new("motion")
///     .default_checked(true)
///     .label("Reduce motion")
///     .description("Disable spring animations")
/// # }
/// ```
#[derive(IntoElement)]
pub struct StretchSwitch {
    id: ElementId,
    checked: Option<bool>,
    default_checked: bool,
    disabled: bool,
    focusable_when_disabled: bool,
    on_change: Option<ChangeHandler>,
    label: Option<AnyElement>,
    description: Option<SharedString>,
    leading: Option<AnyElement>,
    button_style: Option<StyleEdit>,
    focus_handle: Option<FocusHandle>,
    metrics: Option<MetricsEdit>,
    colors: Option<ColorsEdit>,
    motion: Option<MotionEdit>,
}

impl StretchSwitch {
    /// An off switch with no label.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            checked: None,
            default_checked: false,
            disabled: false,
            focusable_when_disabled: false,
            on_change: None,
            label: None,
            description: None,
            leading: None,
            button_style: None,
            focus_handle: None,
            metrics: None,
            colors: None,
            motion: None,
        }
    }

    /// Makes the parent hold whether it is on.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    /// Whether it starts on, while the switch holds its value itself.
    pub fn default_checked(mut self, checked: bool) -> Self {
        self.default_checked = checked;
        self
    }

    /// Dims the switch and stops it from changing.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Runs `handler` with the new value when toggled.
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// The text before the switch; clicking it toggles the switch too.
    pub fn label(mut self, label: impl IntoElement) -> Self {
        self.label = Some(label.into_any_element());
        self
    }

    /// The smaller text under the label.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Puts `element` before the track inside the switch's button, 10px before it: a click on it toggles too, and the
    /// focus ring goes around both.
    pub fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading = Some(element.into_any_element());
        self
    }

    /// Styles the switch's button, which holds [`StretchSwitch::leading`] and the track, centered: a larger area to
    /// press, for one.
    pub fn button_style(mut self, style: impl Fn(StyleRefinement) -> StyleRefinement + 'static) -> Self {
        self.button_style = Some(Box::new(style));
        self
    }

    /// Whether Tab stops at a disabled switch and its focus ring shows there (`false` by default, as a disabled
    /// `<button>`). A click still gives a disabled switch no focus.
    pub fn focusable_when_disabled(mut self, focusable: bool) -> Self {
        self.focusable_when_disabled = focusable;
        self
    }

    /// Gives the switch your focus handle in place of one of its own, to move the focus to it.
    pub fn focus_handle(mut self, handle: &FocusHandle) -> Self {
        self.focus_handle = Some(handle.clone());
        self
    }

    /// Changes the switch's sizes.
    pub fn metrics(mut self, edit: impl Fn(&mut StretchSwitchMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }

    /// Changes the theme's colors of the switch.
    pub fn colors(mut self, edit: impl Fn(&mut StretchSwitchColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes how the switch moves.
    pub fn motion(mut self, edit: impl Fn(&mut StretchSwitchMotion) + 'static) -> Self {
        self.motion = Some(Box::new(edit));
        self
    }

    fn resolved(&self, theme: &Theme) -> (StretchSwitchMetrics, StretchSwitchColors, StretchSwitchMotion) {
        let mut metrics = StretchSwitchMetrics::default();
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        let mut colors = StretchSwitchColors::of(theme);
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        let mut motions = StretchSwitchMotion::default();
        if let Some(edit) = &self.motion {
            edit(&mut motions);
        }
        (metrics, colors, motions)
    }
}

impl RenderOnce for StretchSwitch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (metrics, colors, motions) = self.resolved(cx.theme());
        let id = self.id;
        let default_checked = self.default_checked;
        let internal = window.use_keyed_state(child_id(&id, "checked"), cx, |_, _| default_checked);
        let current = self.checked.unwrap_or(*internal.read(cx));
        let enabled = !self.disabled;

        let toggle: ToggleHandler = {
            let controlled = self.checked.is_some();
            let internal = internal.clone();
            let on_change = self.on_change.clone();
            Rc::new(move |window, cx| {
                let next = !current;
                if !controlled {
                    internal.update(cx, |checked, cx| {
                        *checked = next;
                        cx.notify();
                    });
                }
                if let Some(on_change) = &on_change {
                    on_change(&next, window, cx);
                }
            })
        };

        let switch_id = child_id(&id, "switch");
        let pointer = Pointer::of(window, cx, &switch_id);
        let pressed = pointer.pressed && enabled;
        // A `<button>`: a tab stop unless disabled; a disabled one takes no focus from a click either.
        let focusable = enabled || self.focusable_when_disabled;
        let focus = match &self.focus_handle {
            Some(handle) => handle.clone().tab_stop(focusable),
            None => keyed_focus(window, cx, child_id(&id, "focus"), focusable),
        };
        let focus_visible = focusable && focus::is_focus_visible(&focus, window, cx);
        let x = motion::animate(
            window,
            cx,
            child_id(&id, "x"),
            if current { metrics.travel() } else { 0. },
            motions.thumb,
        );
        let on = motion::animate(
            window,
            cx,
            child_id(&id, "colors"),
            if current { 1. } else { 0. },
            motions.track,
        );
        // `.focus-ring`, its color moved by `transition-colors duration-200` from the inherited text color.
        let text = cx.theme().text_primary;
        let outline = pressable::css_outline(
            window,
            cx,
            child_id(&id, "outline"),
            focus_visible,
            metrics.focus_ring_radius,
            metrics.focus_ring_width,
            metrics.focus_ring_offset,
            colors.focus_ring,
            OutlineTransition::Colors(motions.focus_ring, text),
        );

        let pick = |off: Hsla, on_color: Hsla| motion::mix_css(off, on_color, on);
        let (mut stretch_x, mut stretch_y) = if pressed { (1.18, 0.86) } else { (1., 1.) };
        if let Some(spring) = motions.stretch {
            stretch_x = motion::animate(window, cx, child_id(&id, "stretch-x"), stretch_x, spring);
            stretch_y = motion::animate(window, cx, child_id(&id, "stretch-y"), stretch_y, spring);
        }

        let track = div()
            .relative()
            .flex_none()
            .w(px(metrics.width))
            .h(px(metrics.height))
            .rounded_full()
            .border(px(metrics.border))
            .border_color(pick(colors.border_off, colors.border_on))
            .bg(pick(colors.track_off, colors.track_on))
            .child(
                div()
                    .absolute()
                    .left(px(metrics.padding + x))
                    .top(relative(0.5))
                    .mt(px(-metrics.thumb / 2.))
                    .size(px(metrics.thumb))
                    .child(
                        pressable::scaled_xy(stretch_x, stretch_y)
                            .rounded_full()
                            .tw_shadow_xs()
                            .bg(if current { colors.thumb_on } else { colors.thumb_off }),
                    ),
            );
        let outline_box = |border: f32| outline.map(|outline| pressable::border_box(border).child(outline));
        // Without content or a style of the caller's, the button is the track itself.
        let switch = if self.leading.is_none() && self.button_style.is_none() {
            track.id(switch_id).children(outline_box(metrics.border))
        } else {
            let mut button = div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .gap(px(10.))
                .rounded(metrics.focus_ring_radius);
            if let Some(style) = &self.button_style {
                button.style().refine(&style(StyleRefinement::default()));
            }
            button
                .id(switch_id)
                .children(self.leading)
                .child(track)
                .children(outline_box(0.))
        };
        let switch = switch.track_focus(&focus);
        let switch = pointer.track(switch).map(|switch| {
            if enabled {
                let toggle = toggle.clone();
                switch
                    .cursor_pointer()
                    .on_click(move |_, window, cx| toggle(window, cx))
            } else {
                switch.on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
            }
        });

        let theme = cx.theme();
        let text = (self.label.is_some() || self.description.is_some()).then(|| {
            div()
                .id(child_id(&id, "text"))
                .text_left()
                .when(enabled, |text| {
                    let toggle = toggle.clone();
                    text.cursor_pointer().on_click(move |_, window, cx| toggle(window, cx))
                })
                .children(self.label.map(|label| {
                    div()
                        .tw_text_xs()
                        .line_height(relative(1.25))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(theme.text_primary)
                        .child(label)
                }))
                .children(self.description.map(|description| {
                    div()
                        .text_size(px(11.))
                        .line_height(relative(1.625))
                        .mt_0p5()
                        .text_color(theme.text_muted)
                        .child(description)
                }))
        });

        div()
            .id(id)
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .when(!enabled, |row| row.opacity(metrics.disabled_opacity))
            .children(text)
            .child(switch)
    }
}

#[cfg(test)]
mod tests {
    use gpui::red;

    use super::{StretchSwitch, StretchSwitchMetrics, Theme};

    #[test]
    fn the_thumb_goes_from_end_to_end() {
        assert_eq!(StretchSwitchMetrics::default().travel(), 18.);
        let unbordered = StretchSwitchMetrics {
            width: 40.,
            thumb: 18.,
            padding: 3.,
            border: 0.,
            ..StretchSwitchMetrics::default()
        };
        assert_eq!(unbordered.travel(), 16.);
    }

    #[test]
    fn sizes_and_colors_take_the_callers() {
        let theme = Theme::dark();
        let (metrics, colors, motions) = StretchSwitch::new("s")
            .metrics(|metrics| metrics.width = 28.)
            .colors(|colors| colors.track_on = red())
            .motion(|motion| motion.stretch = Some(motion.thumb))
            .resolved(&theme);
        assert_eq!(metrics.width, 28.);
        assert_eq!(metrics.height, StretchSwitchMetrics::default().height);
        assert_eq!(colors.track_on, red());
        assert_eq!(colors.track_off, theme.surface_raised);
        assert_eq!(motions.stretch, Some(motions.thumb));
    }

    #[gpui::test]
    fn tab_stops_at_a_disabled_switch_only_when_asked(cx: &mut gpui::TestAppContext) {
        use gpui::IntoElement;

        for asked in [false, true] {
            let handle = cx.update(|cx| cx.focus_handle());
            let (_, mut cx) = cx.add_window_view({
                let handle = handle.clone();
                move |_, _| crate::focus::Holder {
                    draw: std::rc::Rc::new(move || {
                        super::StretchSwitch::new("s")
                            .disabled(true)
                            .focusable_when_disabled(asked)
                            .focus_handle(&handle)
                            .into_any_element()
                    }),
                    keys: Default::default(),
                }
            });
            let cx = &mut cx;
            cx.run_until_parked_with_frame();
            cx.update(|window, cx| window.focus_next(cx));
            assert_eq!(cx.update(|window, _| handle.is_focused(window)), asked);
        }
    }
}
