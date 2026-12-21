//! EasyUI's Glitch Text (<https://easyui.site/components/glitch-text>).
//!
//! ## EasyUI との違い
//!
//! - 文字は `canvas` に 1 字ずつ描く。大きさは、同じ文字を透明にした要素で決める
//! - `skewX` は、文字を横に 10 本の帯に分け、帯ごとに横へずらして代えた
//! - `scaleX` は、字の大きさを変えずに、字の間隔を中心から広げ縮めして代えた
//! - `clip-path`（slice の帯）は、`with_content_mask` の帯で代えた
//! - `filter: blur` と `text-shadow` は、同じ文字を少しずつずらして薄く重ねて代えた
//! - `mix-blend-mode`（`screen`・`difference`）は無い。色の層はふつうに重ねる
//! - pulse の `color` の `"inherit"` は、元の文字の色との間を補間する
//! - `tracking-*` は、`text::TrackedText` で大きさを決め、字を 1 つごとに `tracking` の分ずつずらして描いて代えた。
//!   `className` の `tracking-*` は [`GlitchText::tracking`] で渡す
//! - `as`（HTML の要素の名前）は無い
//! - `prefers-reduced-motion` で止まる動きは無い

use web_time::Instant;

use gpui::{
    App, Bounds, ClickEvent, ContentMask, ElementId, Font, FontWeight, Hsla, IntoElement, ParentElement, Pixels,
    Refineable, RenderOnce, SharedString, StyleRefinement, Styled, Window, bounds, canvas, div, point, prelude::*, px,
    rgb, size,
};

use crate::motion::{self, Easing, lerp, mix};
use crate::text::TrackedText;
use crate::theme::ActiveTheme;
use crate::vector::{self, Line};

/// How a [`GlitchText`] glitches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum GlitchVariant {
    /// Two colored copies split off around the skewed text (chromatic aberration).
    #[default]
    RgbSplit,
    /// Two horizontal bands slide sideways in the two colors.
    Slice,
    /// The text jumps and blurs as on a VHS tape losing tracking.
    Vhs,
    /// The letters scramble and decode, left to right.
    Scramble,
    /// The text surges in size and glow.
    Pulse,
}

/// When a [`GlitchText`] glitches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum GlitchTrigger {
    /// In bursts, again and again.
    #[default]
    Continuous,
    /// While the pointer is over it.
    Hover,
    /// Once each time it is clicked.
    Click,
}

/// How far a [`GlitchText`] moves when it glitches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum GlitchIntensity {
    /// 0.6 times the movement.
    Low,
    /// The movement as designed.
    #[default]
    Medium,
    /// 1.8 times the movement.
    High,
}

impl GlitchIntensity {
    fn multiplier(self) -> f32 {
        match self {
            Self::Low => 0.6,
            Self::Medium => 1.,
            Self::High => 1.8,
        }
    }
}

const GLYPH_CHARS: &str = "!<>-_\\/[]{}—=+*^?#_0123456789ABCDEF";

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Bold text that glitches: splits into colors, slices, jitters, scrambles or pulses.
///
/// Its [`Styled`] methods restyle the text (size, weight, color, family).
///
/// ```no_run
/// use egpui::{GlitchText, GlitchVariant};
/// use gpui::Styled;
/// # fn view() -> impl gpui::IntoElement {
/// GlitchText::new("title", "CYBERPUNK SLICE")
///     .variant(GlitchVariant::Slice)
///     .color1(gpui::rgb(0x22c55e))
///     .color2(gpui::rgb(0xa855f7))
///     .text_3xl()
/// # }
/// ```
#[derive(IntoElement)]
pub struct GlitchText {
    id: ElementId,
    text: SharedString,
    variant: GlitchVariant,
    trigger: GlitchTrigger,
    color1: Hsla,
    color2: Hsla,
    intensity: GlitchIntensity,
    duration: f32,
    repeat_delay: f32,
    tracking: f32,
    on_click: Option<ClickHandler>,
    style: StyleRefinement,
}

impl GlitchText {
    /// `text`, splitting into green and purple every 3 seconds. `id` keeps the glitch's timing from one frame to the
    /// next.
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            variant: GlitchVariant::default(),
            trigger: GlitchTrigger::default(),
            color1: rgb(0x00e571).into(),
            color2: rgb(0x8b00ff).into(),
            intensity: GlitchIntensity::default(),
            duration: 0.5,
            repeat_delay: 2.5,
            tracking: 0.,
            on_click: None,
            style: StyleRefinement::default(),
        }
    }

    /// The letter spacing in em, as `className`'s `tracking-*` gives it (`tracking-widest` is 0.1). The scramble
    /// variant spaces its letters 0.05em (`tracking-wider`) whatever this is, as its own `span` sets it.
    pub fn tracking(mut self, em: f32) -> Self {
        self.tracking = em;
        self
    }

    /// How it glitches.
    pub fn variant(mut self, variant: GlitchVariant) -> Self {
        self.variant = variant;
        self
    }

    /// When it glitches.
    pub fn trigger(mut self, trigger: GlitchTrigger) -> Self {
        self.trigger = trigger;
        self
    }

    /// The first glitch color.
    pub fn color1(mut self, color: impl Into<Hsla>) -> Self {
        self.color1 = color.into();
        self
    }

    /// The second glitch color.
    pub fn color2(mut self, color: impl Into<Hsla>) -> Self {
        self.color2 = color.into();
        self
    }

    /// EasyUI's older name of [`GlitchText::color1`].
    pub fn green_color(self, color: impl Into<Hsla>) -> Self {
        self.color1(color)
    }

    /// EasyUI's older name of [`GlitchText::color2`].
    pub fn purple_color(self, color: impl Into<Hsla>) -> Self {
        self.color2(color)
    }

    /// How far it moves when it glitches.
    pub fn intensity(mut self, intensity: GlitchIntensity) -> Self {
        self.intensity = intensity;
        self
    }

    /// How long one burst lasts, in seconds.
    pub fn duration(mut self, seconds: f32) -> Self {
        self.duration = seconds;
        self
    }

    /// The rest between bursts, in seconds ([`GlitchTrigger::Continuous`]).
    pub fn repeat_delay(mut self, seconds: f32) -> Self {
        self.repeat_delay = seconds;
        self
    }

    /// Runs `handler` when it is clicked.
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl Styled for GlitchText {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

struct Glitch {
    started: Instant,
    /// When hovering or a click began the burst that is playing.
    active_since: Option<Instant>,
    /// When hovering ended, and how far into its burst the glitch was then.
    released: Option<(Instant, f32)>,
}

/// How far a looping burst of `duration` seconds is, `elapsed` seconds in: forward, a rest, backward, a rest
/// (framer-motion's `repeatType: "reverse"` with `repeatDelay`).
fn looping(elapsed: f32, duration: f32, repeat_delay: f32) -> f32 {
    let duration = duration.max(1e-3);
    let cycle = duration + repeat_delay.max(0.);
    let round = (elapsed / cycle).floor();
    let progress = ((elapsed - round * cycle) / duration).min(1.);
    if round as i64 % 2 == 1 { 1. - progress } else { progress }
}

/// When the glitch is: how far into a burst, or easing back from one.
#[derive(Clone, Copy, Debug)]
enum Phase {
    /// In a burst, at this progress of a layer whose duration is the burst's.
    Burst { elapsed: f32 },
    /// Easing back to rest, `t` (0 to 1) of the way, from a burst that was this far in.
    Release { elapsed: f32, t: f32 },
    /// At rest.
    Rest,
}

/// One layer's value for keyframes `values` and rest value `rest`, its burst lasting `duration` seconds.
fn layer_value(phase: Phase, continuous: bool, repeat_delay: f32, duration: f32, values: &[f32], rest: f32) -> f32 {
    let progress = |elapsed: f32| {
        if continuous {
            looping(elapsed, duration, repeat_delay)
        } else {
            (elapsed / duration.max(1e-3)).min(1.)
        }
    };
    match phase {
        // `ease: "easeInOut"` between each two keyframes.
        Phase::Burst { elapsed } => motion::keyframes(values, progress(elapsed), Easing::EASE_IN_OUT),
        Phase::Release { elapsed, t } => lerp(
            motion::keyframes(values, progress(elapsed), Easing::EASE_IN_OUT),
            rest,
            Easing::EASE_IN_OUT.apply(t),
        ),
        Phase::Rest => rest,
    }
}

/// How one copy of the text is drawn.
#[derive(Clone, Copy, Debug)]
struct Layer {
    dx: f32,
    dy: f32,
    /// `skewX`, in degrees.
    skew: f32,
    /// `scaleX`: the spacing of the glyphs from the center.
    spread: f32,
    /// `scale`: the size of the glyphs, about the center.
    scale: f32,
    color: Hsla,
    opacity: f32,
    /// A horizontal band to draw only, as fractions of the height from the top.
    band: Option<(f32, f32)>,
    /// A blur's radius, in pixels, drawn as faint copies around the text.
    blur: f32,
    /// A glow's radius, and its color.
    glow: Option<(f32, Hsla)>,
}

impl Layer {
    fn plain(color: Hsla) -> Self {
        Self {
            dx: 0.,
            dy: 0.,
            skew: 0.,
            spread: 1.,
            scale: 1.,
            color,
            opacity: 1.,
            band: None,
            blur: 0.,
            glow: None,
        }
    }
}

/// Paints `text` for `layer`, `tracking` em apart, centered in `area`.
fn paint_layer(
    window: &mut Window,
    area: Bounds<Pixels>,
    text: &str,
    (font, font_size, tracking): (&Font, Pixels, f32),
    layer: Layer,
) {
    if layer.opacity <= 0.005 || layer.color.a <= 0. {
        return;
    }
    let (x0, y0) = vector::origin_of(area);
    let (width, height) = vector::size_of(area);
    let (cx, cy) = (x0 + width / 2., y0 + height / 2.);
    let line: Line = vector::shape(window, text, font, font_size * layer.scale);
    // CSS puts the spacing after each character, the last one too, and the box holds it.
    let spacing = f32::from(font_size) * layer.scale * tracking;
    // The text centered in its box, scaled about the box's center.
    let left = cx - (line.width + spacing * line.glyphs.len() as f32) / 2.;
    let baseline = line.baseline(cy - height * layer.scale / 2., height * layer.scale);
    let spread = layer.spread;
    let place = move |dx: f32| move |index: usize, x: f32| cx + (left + x + spacing * index as f32 - cx) * spread + dx;

    let copies: Vec<(f32, f32, f32)> = if layer.blur > 0.05 {
        let r = layer.blur * 0.7;
        let mut copies = vec![(0., 0., 1. - (0.35 * layer.blur).min(0.6))];
        for (ox, oy) in [(r, 0.), (-r, 0.), (0., r), (0., -r)] {
            copies.push((ox, oy, (0.18 * layer.blur).min(0.3)));
        }
        copies
    } else {
        vec![(0., 0., 1.)]
    };

    let strips = if layer.skew.abs() > 0.05 { 10 } else { 1 };
    let tan = layer.skew.to_radians().tan();
    let (band_top, band_bottom) = layer.band.unwrap_or((-1., 2.));
    for strip in 0..strips {
        let top = y0 + height * strip as f32 / strips as f32;
        let bottom = y0 + height * (strip + 1) as f32 / strips as f32;
        let (top, bottom) = if strips == 1 {
            (y0 - height, y0 + 2. * height)
        } else {
            (top, bottom)
        };
        let top = top.max(y0 + height * band_top) + layer.dy;
        let bottom = bottom.min(y0 + height * band_bottom) + layer.dy;
        if bottom <= top {
            continue;
        }
        // `skewX` about the center: a row's shift grows with its distance from the middle.
        let shift = if strips == 1 {
            0.
        } else {
            tan * ((top + bottom) / 2. - layer.dy - cy)
        };
        let mask = ContentMask {
            bounds: bounds(point(px(x0 - width), px(top)), size(px(width * 3.), px(bottom - top))),
        };
        window.with_content_mask(Some(mask), |window| {
            if let Some((radius, glow)) = layer.glow
                && radius > 0.2
            {
                for ring in [radius * 0.25, radius * 0.5] {
                    for step in 0..8 {
                        let angle = step as f32 / 8. * std::f32::consts::TAU;
                        let (ox, oy) = (angle.cos() * ring, angle.sin() * ring);
                        vector::paint_line(
                            window,
                            &line,
                            baseline + layer.dy + oy,
                            font_size * layer.scale,
                            glow.opacity(layer.opacity * 0.12),
                            place(layer.dx + shift + ox),
                        );
                    }
                }
            }
            for &(ox, oy, alpha) in &copies {
                vector::paint_line(
                    window,
                    &line,
                    baseline + layer.dy + oy,
                    font_size * layer.scale,
                    layer.color.opacity(layer.color.a * layer.opacity * alpha),
                    place(layer.dx + shift + ox),
                );
            }
        });
    }
}

/// A random glyph of [`GLYPH_CHARS`], the same for one burst, frame and letter.
fn scramble_glyph(burst: u64, frame: u64, index: usize) -> char {
    let glyphs: Vec<char> = GLYPH_CHARS.chars().collect();
    let mut x = burst
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .wrapping_add(frame.wrapping_mul(0xbf58_476d_1ce4_e5b9))
        .wrapping_add((index as u64).wrapping_mul(0x94d0_49bb_1331_11eb));
    x ^= x >> 31;
    x = x.wrapping_mul(0x2545_f491_4f6c_dd1d);
    x ^= x >> 29;
    glyphs[(x % glyphs.len() as u64) as usize]
}

/// The scramble variant's text `elapsed` seconds into a burst.
fn scrambled(text: &str, elapsed: f32, duration: f32, burst: u64) -> String {
    let max_frames = (duration * 25.).round().max(8.);
    // `setInterval(…, 35)`: the first frame comes 35ms in.
    let frame = (elapsed / 0.035).floor();
    if frame < 1. {
        return text.to_string();
    }
    if frame >= max_frames {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let revealed = (frame / max_frames * chars.len() as f32).floor() as usize;
    chars
        .iter()
        .enumerate()
        .map(|(index, &c)| {
            if c == ' ' || index < revealed {
                c
            } else {
                scramble_glyph(burst, frame as u64, index)
            }
        })
        .collect()
}

impl RenderOnce for GlitchText {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let state = window.with_id(id.clone(), |window| {
            window.use_keyed_state("glitch", cx, |_, _| Glitch {
                started: Instant::now(),
                active_since: None,
                released: None,
            })
        });
        let (trigger, duration, repeat_delay) = (self.trigger, self.duration, self.repeat_delay);
        let continuous = trigger == GlitchTrigger::Continuous;

        let (phase, burst_elapsed, burst_id) = {
            let glitch = state.read(cx);
            if continuous {
                let elapsed = glitch.started.elapsed().as_secs_f32();
                (Phase::Burst { elapsed }, elapsed, 0)
            } else if let Some(since) = glitch.active_since {
                let elapsed = since.elapsed().as_secs_f32();
                let id = since.duration_since(glitch.started).as_nanos() as u64;
                (Phase::Burst { elapsed }, elapsed, id)
            } else if let Some((at, elapsed)) = glitch.released {
                let t = at.elapsed().as_secs_f32() / duration.max(1e-3);
                if t >= 1. {
                    (Phase::Rest, f32::MAX, 0)
                } else {
                    (Phase::Release { elapsed, t }, f32::MAX, 0)
                }
            } else {
                (Phase::Rest, f32::MAX, 0)
            }
        };
        let active = matches!(phase, Phase::Burst { .. });
        // A click's burst ends after one duration.
        if trigger == GlitchTrigger::Click && active && burst_elapsed >= duration {
            state.update(cx, |glitch, _| glitch.active_since = None);
        }
        let animating = continuous
            || matches!(phase, Phase::Release { .. })
            || (active && burst_elapsed < duration * 1.1 + 0.05)
            || (self.variant == GlitchVariant::Scramble
                && active
                && burst_elapsed < (duration * 25.).round().max(8.) * 0.035 + 0.05);
        if animating {
            window.request_animation_frame();
        }

        let mult = self.intensity.multiplier();
        let (c1, c2) = (self.color1, self.color2);
        let variant = self.variant;
        // The scramble variant's letters: a burst every `duration + repeat_delay` when continuous.
        let shown: SharedString = if variant == GlitchVariant::Scramble && active {
            let (elapsed, burst) = if continuous {
                let cycle = duration + repeat_delay;
                let round = (burst_elapsed / cycle.max(1e-3)).floor();
                (burst_elapsed - round * cycle, round as u64)
            } else {
                (burst_elapsed, burst_id)
            };
            scrambled(&self.text, elapsed, duration, burst).into()
        } else {
            self.text.clone()
        };

        let value = |duration_scale: f32, values: &[f32], rest: f32| {
            layer_value(phase, continuous, repeat_delay, duration * duration_scale, values, rest)
        };
        let m = mult;
        let layers: Vec<LayerSpec> = match variant {
            GlitchVariant::RgbSplit => vec![
                LayerSpec::Color {
                    color: c1,
                    layer: Layer {
                        dx: value(0.9, &[0., -3. * m, 4. * m, -2. * m, 3. * m, 0.], 0.),
                        dy: value(0.9, &[0., 2. * m, -3. * m, m, -2. * m, 0.], 0.),
                        opacity: value(0.9, &[0., 0.85, 0.3, 0.9, 0.2, 0.], 0.),
                        ..Layer::plain(c1)
                    },
                },
                LayerSpec::Color {
                    color: c2,
                    layer: Layer {
                        dx: value(1.1, &[0., 3.5 * m, -3. * m, 2.5 * m, -1.5 * m, 0.], 0.),
                        dy: value(1.1, &[0., -2. * m, 2.5 * m, -m, 1.5 * m, 0.], 0.),
                        opacity: value(1.1, &[0., 0.75, 0.4, 0.85, 0.15, 0.], 0.),
                        ..Layer::plain(c2)
                    },
                },
                LayerSpec::Text(Layer {
                    skew: value(1., &[0., -18. * m, 12. * m, -4. * m, 0.], 0.),
                    spread: value(1., &[1., 1.08 * m, 0.96, 1.04, 1.], 1.),
                    ..Layer::plain(gpui::transparent_black())
                }),
            ],
            GlitchVariant::Slice => {
                let slice = |scale: f32, xs: [f32; 5], ys: [f32; 4], opacities: [f32; 5], color: Hsla, band| Layer {
                    dx: value(scale, &xs, 0.),
                    dy: value(scale, &ys, 0.),
                    opacity: value(scale, &opacities, 1.),
                    band: Some(band),
                    ..Layer::plain(color)
                };
                vec![
                    LayerSpec::Text(Layer::plain(gpui::transparent_black())),
                    LayerSpec::Tinted {
                        color: c1,
                        active,
                        layer: slice(
                            1.,
                            [0., -12. * m, 8. * m, -5. * m, 0.],
                            [0., m, -m, 0.],
                            [1., 0.9, 1., 0.85, 1.],
                            c1,
                            (0.12, 0.42),
                        ),
                    },
                    LayerSpec::Tinted {
                        color: c2,
                        active,
                        layer: slice(
                            0.95,
                            [0., 14. * m, -10. * m, 6. * m, 0.],
                            [0., -m, 1.5 * m, 0.],
                            [1., 0.85, 1., 0.9, 1.],
                            c2,
                            (0.55, 0.88),
                        ),
                    },
                ]
            }
            GlitchVariant::Vhs => vec![
                LayerSpec::Color {
                    color: c1,
                    layer: Layer {
                        dx: value(1., &[0., -4. * m, 3. * m, -2. * m, 0.], 0.),
                        opacity: value(1., &[0., 0.7, 0.2, 0.6, 0.], 0.),
                        ..Layer::plain(c1)
                    },
                },
                LayerSpec::Text(Layer {
                    dy: value(1., &[0., -3. * m, 2. * m, -m, 0.], 0.),
                    skew: value(1., &[0., 12. * m, -8. * m, 4. * m, 0.], 0.),
                    blur: value(1., &[0., 1., 0.2, 0.8, 0.], 0.),
                    ..Layer::plain(gpui::transparent_black())
                }),
            ],
            GlitchVariant::Scramble => {
                let mut layers = Vec::new();
                if active {
                    layers.push(LayerSpec::Color {
                        color: c1,
                        layer: Layer {
                            opacity: 0.4,
                            blur: 1.,
                            ..Layer::plain(c1)
                        },
                    });
                }
                layers.push(LayerSpec::Text(Layer::plain(gpui::transparent_black())));
                layers
            }
            GlitchVariant::Pulse => {
                let tint = value(1., &[0., 1., 0., 1., 0.], 0.);
                let glow = value(1., &[0., 24., 6., 20., 0.], 0.);
                // Which of the two colors the keyframe nearest is tinted with.
                let toward_second = value(1., &[0., 0., 0., 1., 1.], 0.);
                LayerSpec::pulse(
                    value(1., &[1., 1.04 * m, 0.98, 1.03, 1.], 1.),
                    tint,
                    glow,
                    mix(c1, c2, toward_second),
                )
            }
        };

        let font_mono = (variant == GlitchVariant::Scramble).then(|| theme.font_mono.clone());
        let tracking = if variant == GlitchVariant::Scramble {
            0.05
        } else {
            self.tracking
        };
        let text: SharedString = shown.clone();
        let drawing = canvas(
            |_, _, _| {},
            move |area, _, window, _| {
                let style = window.text_style();
                let mut font = style.font();
                if let Some(family) = &font_mono {
                    font.family = family.clone();
                }
                let font_size = style.font_size.to_pixels(window.rem_size());
                let inherit = style.color;
                for spec in &layers {
                    let layer = spec.resolve(inherit);
                    paint_layer(window, area, &text, (&font, font_size, tracking), layer);
                }
            },
        )
        .absolute()
        .inset_0();

        let mut element = div()
            .id(id)
            .relative()
            .flex_none()
            .font_weight(FontWeight::BOLD)
            .whitespace_nowrap()
            .cursor_default();
        if variant == GlitchVariant::Scramble {
            element = element.font_family(theme.font_mono.clone());
        }
        element.style().refine(&self.style);
        if trigger == GlitchTrigger::Hover {
            let state = state.clone();
            element = element.on_hover(move |hovered, _, cx| {
                state.update(cx, |glitch, cx| {
                    if *hovered {
                        glitch.active_since = Some(Instant::now());
                        glitch.released = None;
                    } else if let Some(since) = glitch.active_since.take() {
                        glitch.released = Some((Instant::now(), since.elapsed().as_secs_f32()));
                    }
                    cx.notify();
                })
            });
        }
        let on_click = self.on_click;
        if on_click.is_some() || trigger == GlitchTrigger::Click {
            let state = state.clone();
            element = element.on_click(move |event, window, cx| {
                if let Some(on_click) = &on_click {
                    on_click(event, window, cx);
                }
                if trigger == GlitchTrigger::Click {
                    state.update(cx, |glitch, cx| {
                        glitch.active_since = Some(Instant::now());
                        glitch.released = None;
                        cx.notify();
                    });
                }
            });
        }
        element
            // Lays the box out; the canvas draws the visible copies over it.
            .child(
                div()
                    .text_color(gpui::transparent_black())
                    .child(TrackedText::new(shown, tracking)),
            )
            .child(drawing)
    }
}

/// A layer whose color may be the inherited text color, known only when painting.
#[derive(Clone, Copy, Debug)]
enum LayerSpec {
    /// The text in its own color.
    Text(Layer),
    /// A copy in a glitch color.
    Color { color: Hsla, layer: Layer },
    /// A copy in a glitch color while glitching, else in the text's color.
    Tinted { color: Hsla, active: bool, layer: Layer },
    /// The pulse: the text tinted toward `color` by `tint`, with a glow.
    Pulse {
        scale: f32,
        tint: f32,
        glow: f32,
        color: Hsla,
    },
}

impl LayerSpec {
    fn pulse(scale: f32, tint: f32, glow: f32, color: Hsla) -> Vec<Self> {
        vec![Self::Pulse {
            scale,
            tint,
            glow,
            color,
        }]
    }

    fn resolve(&self, inherit: Hsla) -> Layer {
        match *self {
            Self::Text(layer) => Layer {
                color: inherit,
                ..layer
            },
            Self::Color { color, layer } => Layer { color, ..layer },
            Self::Tinted { color, active, layer } => Layer {
                color: if active { color } else { inherit },
                ..layer
            },
            Self::Pulse {
                scale,
                tint,
                glow,
                color,
            } => Layer {
                scale,
                glow: Some((glow, color)),
                ..Layer::plain(mix(inherit, color, tint))
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // repeatType "reverse" plays every other burst backward; getting the parity wrong snaps the text at each burst.
    #[test]
    fn looping_bursts_alternate_direction_and_rest_at_their_ends() {
        assert_eq!(looping(0., 0.5, 2.5), 0.);
        assert!((looping(0.25, 0.5, 2.5) - 0.5).abs() < 1e-5);
        assert_eq!(looping(1., 0.5, 2.5), 1.);
        assert!((looping(3.25, 0.5, 2.5) - 0.5).abs() < 1e-5);
        assert_eq!(looping(4., 0.5, 2.5), 0.);
    }

    #[test]
    fn scrambling_reveals_from_the_left_and_keeps_spaces() {
        let text = "AB CD";
        let early = scrambled(text, 0.04, 0.5, 1);
        assert_eq!(early.chars().nth(2), Some(' '));
        assert_eq!(scrambled(text, 1., 0.5, 1), text);
        let late = scrambled(text, 0.035 * 10., 0.5, 1);
        assert!(late.starts_with("AB"), "{late}");
    }
}
