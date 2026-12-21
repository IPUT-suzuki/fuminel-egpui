//! EasyUI's Liquid Toggle (<https://easyui.site/components/liquid-toggle>).
//!
//! ## EasyUI との違い
//!
//! - フォーカスとキー操作（Space・Enter・矢印）のために、`Entity`（[`Render`]）です。
//!   `cx.new(|cx| LiquidToggle::new(cx).width(88.).height(44.))` で作ります
//! - 塊の放射状のグラデーション（`radialGradient`、中心 35%・35%、半径 85%、opacity 1 から 0.75）は、GPUI に無いので、
//!   塊を中心のほうへ縮めた形を 6 枚重ねて、中心ほど濃くしています
//! - 動いている間に塊を伸ばす量は、EasyUI と同じく 1 フレーム（framer-motion の `change` の 1 回、GPUI では描く 1 回）の
//!   進みの 6 倍です。EasyUI と同じく、画面の書き換えが速いほど 1 フレームの進みが小さく、伸びも小さくなります
//! - `offLabel`・`onLabel` は読み上げ用の名前で、画面に出ないので、ありません
//! - `prefers-reduced-motion` はありません

use std::rc::Rc;
use web_time::Instant;

use gpui::{
    App, Bounds, Context, ElementId, FocusHandle, Focusable, FontWeight, Hsla, IntoElement, KeyDownEvent,
    ParentElement, PathBuilder, Pixels, Point, Render, Styled, Window, canvas, div, point, prelude::*, px, rgb,
};

use crate::focus;
use crate::motion::{self, Easing, Spring, Tween};
use crate::pressable::{self, OutlineTransition, child_id};
use crate::theme::ActiveTheme;

type ChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App) + 'static>;

/// An on/off switch whose knob is a blob that stretches and wobbles as it travels.
///
/// ```no_run
/// use egpui::LiquidToggle;
/// # fn view(cx: &mut gpui::App) -> gpui::Entity<LiquidToggle> {
/// use gpui::AppContext as _;
/// cx.new(|cx| LiquidToggle::new(cx).width(88.).height(44.))
/// # }
/// ```
pub struct LiquidToggle {
    focus_handle: FocusHandle,
    controlled: Option<bool>,
    internal: bool,
    on_change: Option<ChangeHandler>,
    disabled: bool,
    accent_color: Option<Hsla>,
    show_labels: bool,
    width: f32,
    height: f32,
    stretch: Stretch,
}

/// framer-motion's `stretch` value before its spring: set from how fast the blob moves, and shrunk every 32ms.
struct Stretch {
    value: f32,
    progress: f32,
    sampled: Option<Instant>,
    decayed: Option<Instant>,
}

impl LiquidToggle {
    /// An off toggle of 56 × 32px.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            controlled: None,
            internal: false,
            on_change: None,
            disabled: false,
            accent_color: None,
            show_labels: true,
            width: 56.,
            height: 32.,
            stretch: Stretch {
                value: 0.,
                progress: 0.,
                sampled: None,
                decayed: None,
            },
        }
    }

    /// Makes the parent hold the value; see [`LiquidToggle::set_value`].
    pub fn value(mut self, value: bool) -> Self {
        self.controlled = Some(value);
        self
    }

    /// Changes the value the parent holds.
    pub fn set_value(&mut self, value: bool, cx: &mut Context<Self>) {
        self.controlled = Some(value);
        cx.notify();
    }

    /// The value while the toggle holds it itself.
    pub fn default_value(mut self, value: bool) -> Self {
        self.internal = value;
        self
    }

    /// Runs `handler` with the new value when toggled.
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// Dims the toggle and stops it from changing.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The blob's color, in place of near-white (dark theme) or near-black (light theme).
    pub fn accent_color(mut self, color: impl Into<Hsla>) -> Self {
        self.accent_color = Some(color.into());
        self
    }

    /// Shows OFF and ON inside the track.
    pub fn show_labels(mut self, show: bool) -> Self {
        self.show_labels = show;
        self
    }

    /// The width in px.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// The height in px.
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// Whether the toggle is on.
    pub fn is_on(&self) -> bool {
        self.controlled.unwrap_or(self.internal)
    }

    fn set(&mut self, value: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.controlled.is_none() {
            self.internal = value;
        }
        if let Some(on_change) = self.on_change.clone() {
            on_change(&value, window, cx);
        }
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        if focus::modified_move(&event.keystroke) {
            return;
        }
        let on = self.is_on();
        match event.keystroke.key.as_str() {
            "space" | "enter" => self.set(!on, window, cx),
            "right" | "down" if !on => self.set(true, window, cx),
            "left" | "up" if on => self.set(false, window, cx),
            "right" | "down" | "left" | "up" => {}
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Updates the stretch for the blob drawn at `progress` now, as EasyUI's change listener and 32ms timer do: the
    /// listener runs once a frame, and takes the progress since the frame before as the velocity.
    fn sample_stretch(&mut self, progress: f32, now: Instant) -> f32 {
        let stretch = &mut self.stretch;
        if stretch.sampled.is_some() && progress != stretch.progress {
            let per_frame = (progress - stretch.progress).abs();
            stretch.value = (per_frame * 6.).min(1.);
        }
        let decayed = *stretch.decayed.get_or_insert(now);
        let ticks = (now.duration_since(decayed).as_millis() / 32) as i32;
        if ticks > 0 {
            for _ in 0..ticks {
                stretch.value = if stretch.value > 0.01 { stretch.value * 0.85 } else { 0. };
            }
            stretch.decayed = Some(decayed + std::time::Duration::from_millis(32 * ticks as u64));
        }
        stretch.progress = progress;
        stretch.sampled = Some(now);
        stretch.value
    }
}

impl Focusable for LiquidToggle {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

const BLOB_POINTS: usize = 12;

/// The 12 anchors of the blob in a `width` × `height` toggle, at `progress` (0 off, 1 on) and `stretch`.
fn blob_points(width: f32, height: f32, progress: f32, stretch: f32) -> [Point<f32>; BLOB_POINTS] {
    let padding = 4.;
    let radius = (height - padding * 2.) / 2.;
    let left = padding + radius;
    let right = width - padding - radius;
    let center_y = height / 2.;
    let radius_x = radius * (1. + stretch * 0.35);
    let radius_y = radius * (1. - stretch * 0.12);
    let center_x = left + (right - left) * progress;
    std::array::from_fn(|i| {
        let angle = std::f32::consts::TAU * i as f32 / BLOB_POINTS as f32 - std::f32::consts::FRAC_PI_2;
        let wobble = 1. + stretch * 0.18 * (angle * 3. + progress * std::f32::consts::TAU).sin();
        point(
            center_x + angle.cos() * radius_x * wobble,
            center_y + angle.sin() * radius_y * wobble,
        )
    })
}

fn middle(a: Point<f32>, b: Point<f32>) -> Point<f32> {
    point((a.x + b.x) / 2., (a.y + b.y) / 2.)
}

/// How many shrunken copies of the blob, besides the blob itself, draw its radial gradient.
const LAYERS: usize = 6;

/// The size of the blob's `layer`th shrunken copy (0 is the blob, [`LAYERS`] the smallest).
fn layer_scale(layer: usize) -> f32 {
    1. - layer as f32 / (LAYERS + 1) as f32
}

/// The gradient's opacity at the edge of a copy of the blob shrunk to `scale`. The gradient falls linearly from 1
/// to 0.75 at 85% of the blob's box from its center; the blob's edge is on average 0.7 of the box from there.
fn gradient_opacity(scale: f32) -> f32 {
    1. - 0.25 * (scale * 0.7 / 0.85).min(1.)
}

/// The opacity to paint the `layer`th copy at over the larger ones, so that the stack reaches the gradient's opacity
/// there: a copy of opacity `own` over a stack of opacity `below` makes `1 - (1 - own) (1 - below)`.
fn copy_opacity(layer: usize) -> f32 {
    let below = if layer == 0 {
        0.
    } else {
        gradient_opacity(layer_scale(layer - 1))
    };
    1. - (1. - gradient_opacity(layer_scale(layer))) / (1. - below)
}

fn paint_blob(window: &mut Window, bounds: Bounds<Pixels>, points: &[Point<f32>; BLOB_POINTS], color: Hsla) {
    let origin = point(f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let (mut min, mut max) = (points[0], points[0]);
    for p in points {
        min = point(min.x.min(p.x), min.y.min(p.y));
        max = point(max.x.max(p.x), max.y.max(p.y));
    }
    let focus = point(min.x + (max.x - min.x) * 0.35, min.y + (max.y - min.y) * 0.35);
    let outline = |path: &mut PathBuilder, scale: f32| {
        let at = |p: Point<f32>| {
            let p = point(focus.x + (p.x - focus.x) * scale, focus.y + (p.y - focus.y) * scale);
            point(px(origin.x + p.x), px(origin.y + p.y))
        };
        path.move_to(at(middle(points[BLOB_POINTS - 1], points[0])));
        for i in 0..BLOB_POINTS {
            let control = points[i];
            let next = points[(i + 1) % BLOB_POINTS];
            path.curve_to(at(middle(control, next)), at(control));
        }
        path.close();
    };
    // Each copy is the whole blob shrunk, painted over the larger ones at the opacity that brings the stack there up
    // to the gradient's: no edge of one lies next to the edge of another, where the two would each cover part of a
    // pixel and let what is under them show between.
    for layer in 0..=LAYERS {
        let mut path = PathBuilder::fill();
        outline(&mut path, layer_scale(layer));
        if let Ok(path) = path.build() {
            window.paint_path(path, color.opacity(copy_opacity(layer)));
        }
    }
}

impl Render for LiquidToggle {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let id: ElementId = ("liquid-toggle", cx.entity_id()).into();
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let on = self.is_on();
        let target = if on { 1. } else { 0. };

        let progress = motion::animate(
            window,
            cx,
            child_id(&id, "progress"),
            target,
            Spring::new(280., 24., 0.55),
        );
        let raw = self.sample_stretch(progress, Instant::now());
        if raw > 0. {
            window.request_animation_frame();
        }
        let stretch = motion::animate(window, cx, child_id(&id, "stretch"), raw, Spring::new(240., 18., 0.4));

        let fade = Tween::new(0.3, Easing::CubicBezier(0.22, 1., 0.36, 1.));
        let off_opacity = motion::animate(window, cx, child_id(&id, "off"), if on { 0. } else { 0.6 }, fade);
        let on_opacity = motion::animate(window, cx, child_id(&id, "on"), if on { 0.7 } else { 0. }, fade);

        let blob = self
            .accent_color
            .unwrap_or_else(|| rgb(if dark { 0xfafafa } else { 0x0a0a0a }).into());
        let (width, height) = (self.width, self.height);
        let points = blob_points(width, height, progress, stretch);
        // `.focus-ring`, its color moved by `transition-colors` from the inherited text color.
        let focus_visible = !self.disabled && focus::is_focus_visible(&self.focus_handle, window, cx);
        let outline = pressable::css_outline(
            window,
            cx,
            child_id(&id, "outline"),
            focus_visible,
            px(height / 2.),
            1.,
            1.,
            theme.accent_ring,
            OutlineTransition::Colors(Tween::TAILWIND, theme.text_primary),
        );

        let labels = self.show_labels.then(|| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_between()
                .px_2p5()
                .text_size(px(10.))
                .font_weight(FontWeight::MEDIUM)
                .child(
                    div()
                        .text_color(if dark { theme.text_subtle } else { theme.text_muted })
                        .opacity(off_opacity)
                        .child("OFF"),
                )
                .child(
                    div()
                        .ml_auto()
                        .text_color(theme.text_secondary)
                        .opacity(on_opacity)
                        .child("ON"),
                )
        });

        div()
            .id(id)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .w(px(width))
            .h(px(height))
            .rounded_full()
            .border_1()
            .border_color(theme.border)
            .bg(if dark { theme.surface_raised } else { theme.surface })
            // A `<button>` with `tabIndex={disabled ? -1 : 0}`: a disabled one takes no focus, from Tab or a click.
            .track_focus(&self.focus_handle.clone().tab_stop(!self.disabled))
            .on_key_down(cx.listener(Self::key_down))
            .map(|toggle| {
                if self.disabled {
                    toggle
                        .opacity(0.4)
                        .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
                } else {
                    toggle
                        .cursor_pointer()
                        .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                            // Space and Enter toggle on their key down, which `preventDefault`s the browser's click.
                            if event.is_keyboard() {
                                return;
                            }
                            let on = this.is_on();
                            this.set(!on, window, cx);
                        }))
                }
            })
            .children(labels)
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| paint_blob(window, bounds, &points, blob),
                )
                .absolute()
                .top_0()
                .left_0()
                .w(px(width))
                .h(px(height)),
            )
            .children(outline.map(|outline| pressable::border_box(1.).child(outline)))
    }
}

#[cfg(test)]
mod tests {
    use super::{LAYERS, blob_points, copy_opacity, gradient_opacity, layer_scale};

    #[test]
    fn a_resting_blob_is_a_circle_at_its_side() {
        let off = blob_points(88., 44., 0., 0.);
        // The radius is (44 - 8) / 2 = 18, centered 4 + 18 = 22 from the left.
        for p in off {
            let distance = ((p.x - 22.).powi(2) + (p.y - 22.).powi(2)).sqrt();
            assert!((distance - 18.).abs() < 1e-3);
        }
        let on = blob_points(88., 44., 1., 0.);
        assert!((on[0].x - 66.).abs() < 1e-3);
    }

    #[test]
    fn the_rings_follow_the_gradient() {
        // At the edge, 0.7 of the box from the center: 1 - 0.25 × 0.7 / 0.85.
        assert!((gradient_opacity(layer_scale(0)) - (1. - 0.25 * 0.7 / 0.85)).abs() < 1e-4);
        // Inside the smallest copy, a seventh of the way out.
        assert!((gradient_opacity(layer_scale(LAYERS)) - (1. - 0.25 * 0.1 / 0.85)).abs() < 1e-4);
    }

    #[test]
    fn the_stacked_copies_reach_the_gradient() {
        let mut stack = 0f32;
        for layer in 0..=LAYERS {
            stack = 1. - (1. - copy_opacity(layer)) * (1. - stack);
            assert!((stack - gradient_opacity(layer_scale(layer))).abs() < 1e-5);
        }
    }
}
