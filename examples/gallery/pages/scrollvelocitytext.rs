use web_time::Instant;

use egpui::TailwindText;
use egpui::{ActiveTheme, Icon, IconName, ScrollVelocityText, focus, motion::Easing};
use gpui::{
    AnyView, App, Context, FocusHandle, FontWeight, Hsla, ScrollHandle, SharedString, Window, div, point, prelude::*,
    px, rgb,
};

use super::meteors::{demo_button, outline, range};
use egpui::TailwindShadow;

pub fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| ScrollVelocityTextPage {
        scroll: ScrollHandle::new(),
        // Chrome stops Tab at a scroll container that has nothing focusable in it, and scrolls it with the keys.
        area_focus: cx.focus_handle().tab_stop(true),
        glide: None,
        intensity: 1.2,
    })
    .into()
}

/// A smooth scroll (`behavior: "smooth"`) under way: from, to, and when it began.
struct Glide {
    from: f32,
    to: f32,
    started: Instant,
}

struct ScrollVelocityTextPage {
    scroll: ScrollHandle,
    area_focus: FocusHandle,
    glide: Option<Glide>,
    intensity: f32,
}

/// Chrome's `behavior: 'smooth'` as measured on easyui.site: 120px in 0.27s, 360px in 0.47s, on this curve.
const GLIDE_EASING: Easing = Easing::CubicBezier(0.4, 0., 0., 1.);

/// How long Chrome takes to scroll `distance` pixels smoothly: 25ms times the square root of the pixels.
fn glide_seconds(distance: f32) -> f32 {
    0.025 * distance.abs().sqrt()
}

impl ScrollVelocityTextPage {
    /// Scrolls smoothly to `to` pixels down (`None` for `by` pixels from where it is).
    fn glide(&mut self, to: Option<f32>, by: f32, cx: &mut Context<Self>) {
        let now = -f32::from(self.scroll.offset().y);
        let max = f32::from(self.scroll.max_offset().y);
        let to = to.unwrap_or(now + by).clamp(0., max);
        self.glide = Some(Glide {
            from: now,
            to,
            started: Instant::now(),
        });
        cx.notify();
    }
}

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

/// A number as JavaScript writes it in a template string: no trailing zeros (`1`, `1.2`).
fn js_number(value: f32) -> String {
    let text = format!("{value:.1}");
    text.strip_suffix(".0").map(str::to_string).unwrap_or(text)
}

impl Render for ScrollVelocityTextPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        if let Some(glide) = &self.glide {
            let seconds = glide_seconds(glide.to - glide.from).max(f32::EPSILON);
            let t = (glide.started.elapsed().as_secs_f32() / seconds).min(1.);
            let y = glide.from + (glide.to - glide.from) * GLIDE_EASING.apply(t);
            self.scroll.set_offset(point(px(0.), px(-y)));
            if t >= 1. {
                self.glide = None;
            } else {
                window.request_animation_frame();
            }
        }

        let mut button = |id: &'static str, icon: IconName, label: &'static str, primary: bool| {
            demo_button(id, theme.rounded_lg(), 1., window, cx)
                .flex()
                .items_center()
                .gap_1()
                .when(primary, |button| {
                    button.gap_1p5().px_3().font_weight(FontWeight::MEDIUM)
                })
                .when(!primary, |button| button.px_2p5())
                .py_1p5()
                .rounded(theme.rounded_lg())
                .bg(hex(0x242424))
                .border_1()
                .border_color(hex(0x363636))
                .tw_text_xs()
                .text_color(if primary { theme.text_primary } else { hex(0xa3a3a3) })
                .cursor_pointer()
                .hover(move |button| {
                    if primary {
                        button.bg(hex(0x2c2c2c))
                    } else {
                        button.text_color(hex(0xffffff))
                    }
                })
                .group(id)
                .child(
                    Icon::new(icon)
                        .size(px(if primary { 14. } else { 12. }))
                        .color(if primary { hex(0xffffff) } else { hex(0xa3a3a3) })
                        .when(!primary, |icon| icon.group_hover_color(id, hex(0xffffff))),
                )
                .child(label)
        };
        let down = button("down", IconName::MoveDown, "Scroll Down", true);
        let up = button("up", IconName::MoveUp, "Scroll Up", true);
        let reset = button("reset", IconName::RotateCw, "Reset", false);
        let toolbar = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .p_3()
            .rounded(theme.rounded_xl())
            .bg(hex(0x202020))
            .border_1()
            .border_color(hex(0x363636))
            .tw_text_xs()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(down.on_click(cx.listener(|this, _, _, cx| this.glide(None, 120., cx))))
                    .child(up.on_click(cx.listener(|this, _, _, cx| this.glide(None, -120., cx))))
                    .child(reset.on_click(cx.listener(|this, _, _, cx| this.glide(Some(0.), 0., cx)))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .text_color(hex(0xa3a3a3))
                    .child("Intensity:")
                    .child(range(
                        "intensity",
                        self.intensity,
                        (0.5, 2.5, 0.1),
                        px(64.),
                        cx.listener(|this, value: &f32, _, cx| {
                            this.intensity = (value * 10.).round() / 10.;
                            cx.notify();
                        }),
                        window,
                        cx,
                    ))
                    .child(
                        div()
                            .w_6()
                            // "1.2x" has no place to break, so the browser lets it run past the 24px box.
                            .whitespace_nowrap()
                            .font_family(theme.font_mono.clone())
                            .text_size(px(11.))
                            .text_color(theme.text_primary)
                            .child(SharedString::from(format!("{}x", js_number(self.intensity)))),
                    ),
            );

        let track = div()
            .min_h(px(900.))
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .py_12()
            .child(
                div()
                    .px_3()
                    .py_1()
                    .rounded(theme.rounded_md())
                    .bg(hex(0x202020))
                    .border_1()
                    .border_color(hex(0x363636))
                    .text_size(px(11.))
                    .font_family(theme.font_mono.clone())
                    .text_color(hex(0xa3a3a3))
                    .child("Scroll the container down and up to observe kinetic velocity physics"),
            )
            .child(
                div()
                    .py_16()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .w_full()
                    .child(
                        ScrollVelocityText::new("velocity", "BUILD THE FUTURE")
                            .scroll_handle(&self.scroll)
                            .expand_distance(300.)
                            .intensity(self.intensity)
                            .min_letter_spacing(0.02)
                            .max_letter_spacing(0.6)
                            .max_scale(1.4)
                            .fade_start(0.6)
                            .tw_text_6xl()
                            .text_center()
                            .font_weight(FontWeight::BLACK)
                            .text_color(theme.text_primary)
                            .font_family(theme.font_mono.clone()),
                    )
                    .child(
                        div()
                            .max_w(gpui::rems(24.))
                            .px_2()
                            .tw_text_sm()
                            .text_center()
                            .text_color(hex(0xa3a3a3))
                            .child(
                                "Direction-aware letter-spacing expanding on downward momentum with zero per-frame \
                                 React re-renders.",
                            ),
                    ),
            )
            .child(
                div()
                    .tw_text_xs()
                    .font_family(theme.font_mono.clone())
                    .text_color(hex(0x737373))
                    .child("End of velocity track · Scroll back up to restore rest state"),
            );

        let radius = theme.rounded_2xl();
        let area = div()
            .id("track")
            .relative()
            .w_full()
            .h(px(380.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .track_focus(&self.area_focus)
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                // Chrome's keys for a focused scroll container: 40px a line, 87.5% of its height a page.
                let keystroke = &event.keystroke;
                let page = f32::from(this.scroll.bounds().size.height) * 0.875;
                let shift = keystroke.modifiers.shift;
                if (gpui::Modifiers {
                    shift: false,
                    ..keystroke.modifiers
                })
                .modified()
                {
                    return;
                }
                let (to, by) = match keystroke.key.as_str() {
                    "down" => (None, 40.),
                    "up" => (None, -40.),
                    "pagedown" => (None, page),
                    "pageup" => (None, -page),
                    "space" => (None, if shift { -page } else { page }),
                    "home" => (Some(0.), 0.),
                    "end" => (Some(f32::MAX), 0.),
                    _ => return,
                };
                cx.stop_propagation();
                this.glide(to, by, cx);
            }))
            .rounded(radius)
            .border_1()
            .border_color(hex(0x363636))
            .bg(theme.bg)
            .p_6()
            .tw_shadow_2xl()
            .child(track);
        // Chrome's `outline: auto` in the dark, as easyui.site shows it (no rule of `index.css` matches a scroll
        // container): 1px of #101010 each side of the edge, and over it 2px of `outline-ring/50` inside the edge.
        let ring = focus::is_focus_visible(&self.area_focus, window, cx).then(|| {
            div()
                .absolute()
                .inset_0()
                .child(outline(radius, 2., -1., hex(0x101010)))
                .child(outline(radius, 2., -2., theme.accent_ring.opacity(0.5)))
        });

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_4()
            .child(toolbar)
            .child(div().relative().child(area).children(ring))
    }
}
