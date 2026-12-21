//! EasyUI's Thinking Orb (<https://easyui.site/components/thinking-orb>).
//!
//! ## EasyUI との違い
//!
//! - `<canvas>` の 2D は、`gpui::canvas` で代えた。粒は丸い quad、`shadowBlur` は丸い `BoxShadow`、
//!   `createRadialGradient` は 1 色ずつの輪を重ねて描く
//! - 中心の光りの `shadowBlur`（光りの円の形をぼかした影）は、光りの中ほどの大きさの丸い影で代えた
//! - `dark` を渡さないときは、`document.documentElement` の `dark` の代わりに [`Theme::is_dark`](crate::Theme::is_dark)
//!   で決める
//! - 画面の外で止まる動き（`IntersectionObserver`）と、`prefers-reduced-motion` で止まる動きは無い

use web_time::Instant;

use gpui::{
    App, ElementId, Hsla, IntoElement, ParentElement, Refineable, RenderOnce, Rgba, StyleRefinement, Styled, Window,
    canvas, div, px,
};

use crate::canvas_2d;
use crate::theme::ActiveTheme;
use crate::vector::{self, Affine, P, Paint, Radial};

/// What a [`ThinkingOrb`] looks like it is doing: each moves its particles in its own way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ThinkingOrbState {
    /// Steady work.
    #[default]
    Working,
    /// Particles wander.
    Searching,
    /// Particles gather and part quickly.
    Solving,
    /// A calm, slow pulse.
    Listening,
    /// Fast rotation.
    Connecting,
    /// Particles interlace.
    Weaving,
    /// A drawn-in, gentle sway.
    Composing,
    /// The slowest, deepest pulse.
    Breathing,
    /// The sphere bulges and flattens.
    Shaping,
}

impl ThinkingOrbState {
    /// Every state, in EasyUI's order.
    pub const ALL: [Self; 9] = [
        Self::Working,
        Self::Searching,
        Self::Solving,
        Self::Listening,
        Self::Connecting,
        Self::Weaving,
        Self::Composing,
        Self::Breathing,
        Self::Shaping,
    ];

    /// EasyUI's name of the state (`"working"`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Searching => "searching",
            Self::Solving => "solving",
            Self::Listening => "listening",
            Self::Connecting => "connecting",
            Self::Weaving => "weaving",
            Self::Composing => "composing",
            Self::Breathing => "breathing",
            Self::Shaping => "shaping",
        }
    }

    fn config(self) -> Config {
        let c = |energy, turbulence, rotation, pulse, compression, wave, drift, core_glow| Config {
            energy,
            turbulence,
            rotation,
            pulse,
            compression,
            wave,
            _drift: drift,
            core_glow,
        };
        match self {
            Self::Working => c(0.8, 0.2, 0.35, 0.7, 1.0, 0.2, 0.12, 0.9),
            Self::Searching => c(1.15, 0.5, 0.8, 0.55, 1.02, 0.45, 0.28, 0.75),
            Self::Solving => c(1.35, 0.7, 0.95, 0.85, 0.92, 0.65, 0.38, 1.0),
            Self::Listening => c(0.4, 0.08, 0.12, 1.2, 1.04, 0.06, 0.03, 0.65),
            Self::Connecting => c(0.95, 0.28, 1.3, 0.5, 1.0, 0.3, 0.4, 0.85),
            Self::Weaving => c(1.1, 0.6, 0.45, 0.65, 0.88, 0.9, 0.25, 0.8),
            Self::Composing => c(0.75, 0.18, 0.2, 0.9, 0.75, 0.35, 0.1, 0.7),
            Self::Breathing => c(0.25, 0.04, 0.06, 1.5, 1.1, 0.03, 0.02, 0.5),
            Self::Shaping => c(0.95, 0.42, 0.5, 0.7, 0.92, 0.75, 0.25, 0.85),
        }
    }
}

#[derive(Clone, Copy)]
struct Config {
    energy: f32,
    turbulence: f32,
    rotation: f32,
    pulse: f32,
    compression: f32,
    wave: f32,
    // EasyUI's presets carry it, and nothing reads it.
    _drift: f32,
    core_glow: f32,
}

/// A sphere of glowing particles around a breathing core: an indicator that an assistant is thinking.
///
/// ```no_run
/// use egpui::{ThinkingOrb, ThinkingOrbState};
/// # fn view() -> impl gpui::IntoElement {
/// ThinkingOrb::new("orb").state(ThinkingOrbState::Solving).size(72.)
/// # }
/// ```
#[derive(IntoElement)]
pub struct ThinkingOrb {
    id: ElementId,
    state: ThinkingOrbState,
    size: f32,
    speed: f32,
    dark: Option<bool>,
    paused: bool,
    style: StyleRefinement,
}

impl ThinkingOrb {
    /// A 64px orb, working. `id` keeps its particles from one frame to the next.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            state: ThinkingOrbState::default(),
            size: 64.,
            speed: 1.,
            dark: None,
            paused: false,
            style: StyleRefinement::default(),
        }
    }

    /// What it looks like it is doing.
    pub fn state(mut self, state: ThinkingOrbState) -> Self {
        self.state = state;
        self
    }

    /// The diameter, in pixels: 20 to 24 inline, 64 to 96 for an assistant, 120 and up for a hero.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// How fast it moves: 1 is normal.
    pub fn speed(mut self, speed: f32) -> Self {
        self.speed = speed;
        self
    }

    /// White particles for a dark ground (`true`) or graphite ones for a light ground (`false`). Unset, the
    /// theme decides.
    pub fn dark(mut self, dark: bool) -> Self {
        self.dark = Some(dark);
        self
    }

    /// Freezes it where it is.
    pub fn paused(mut self, paused: bool) -> Self {
        self.paused = paused;
        self
    }
}

impl Styled for ThinkingOrb {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

#[derive(Clone, Copy)]
struct Particle {
    theta: f32,
    phi: f32,
    radius: f32,
    speed: f32,
    size: f32,
    phase: f32,
    depth: f32,
}

fn particles(count: usize) -> Vec<Particle> {
    use std::f32::consts::PI;
    (0..count)
        .map(|i| Particle {
            // A golden spiral over the sphere.
            phi: (1. - 2. * (i as f32 + 0.5) / count as f32).acos(),
            theta: PI * (1. + 5f32.sqrt()) * i as f32,
            radius: 0.75 + canvas_2d::random() * 0.25,
            speed: 0.15 + canvas_2d::random() * 0.85,
            size: 0.4 + canvas_2d::random() * 1.1,
            phase: canvas_2d::random() * PI * 2.,
            depth: canvas_2d::random(),
        })
        .collect()
}

fn particle_count(size: f32) -> usize {
    if size <= 24. {
        45
    } else if size <= 48. {
        90
    } else if size <= 80. {
        160
    } else {
        220
    }
}

struct Orb {
    particles: Vec<Particle>,
    time: f32,
    last: Option<Instant>,
}

fn rgba(r: f32, g: f32, b: f32, a: f32) -> Hsla {
    Rgba {
        r: r / 255.,
        g: g / 255.,
        b: b / 255.,
        a,
    }
    .into()
}

impl RenderOnce for ThinkingOrb {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let dark = self.dark.unwrap_or_else(|| cx.theme().is_dark());
        let count = particle_count(self.size);
        let orb = window.with_id(self.id.clone(), |window| {
            window.use_keyed_state("orb", cx, |_, _| Orb {
                particles: particles(count),
                time: 0.,
                last: None,
            })
        });
        let (paused, speed) = (self.paused, self.speed);
        let (particles, time) = orb.update(cx, |orb, _| {
            if orb.particles.len() != count {
                orb.particles = particles(count);
            }
            if paused {
                orb.last = None;
            } else {
                let now = Instant::now();
                let delta = orb
                    .last
                    .map_or(0.016, |last| now.duration_since(last).as_secs_f32().min(0.04));
                orb.last = Some(now);
                orb.time += delta * speed;
            }
            (orb.particles.clone(), orb.time)
        });
        if !paused {
            window.request_animation_frame();
        }

        let (state, size) = (self.state, self.size);
        let drawing = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let origin = vector::origin_of(bounds);
                paint_orb(window, origin, size, state, dark, time, &particles);
            },
        )
        .size_full();

        let mut orb = div().relative().flex_none().size(px(size));
        orb.style().refine(&self.style);
        orb.child(drawing)
    }
}

fn paint_orb(
    window: &mut Window,
    origin: P,
    size: f32,
    state: ThinkingOrbState,
    dark: bool,
    time: f32,
    particles: &[Particle],
) {
    let config = state.config();
    let center = size / 2.;
    let base_radius = size * 0.36;
    let at = |x: f32, y: f32| (origin.0 + x, origin.1 + y);
    let to_window = Affine::translate(origin.0, origin.1);

    // 1. The halo, over the whole square.
    let halo = if dark {
        [
            (0., rgba(255., 255., 255., 0.06)),
            (0.35, rgba(255., 255., 255., 0.02)),
            (0.7, rgba(255., 255., 255., 0.005)),
            (1., rgba(0., 0., 0., 0.)),
        ]
    } else {
        [
            (0., rgba(0., 0., 0., 0.05)),
            (0.4, rgba(0., 0., 0., 0.015)),
            (0.8, rgba(0., 0., 0., 0.003)),
            (1., rgba(255., 255., 255., 0.)),
        ]
    };
    let square = [(0., 0.), (size, 0.), (size, size), (0., size)];
    vector::fill_radial(
        window,
        &square,
        Radial {
            center: (center, center),
            radius: (base_radius * 1.55, base_radius * 1.55),
            stops: &halo,
        },
        &to_window,
        1.,
    );

    // 2. Breathing and precession.
    let breathing = 1. + (time * config.pulse * 1.35).sin() * 0.045 * config.energy;
    let rotation = time * config.rotation * 0.65;

    // 3. The particles.
    for particle in particles {
        let mut theta = particle.theta + rotation * (0.65 + particle.depth * 0.45);
        let mut phi = particle.phi;
        let wave_a = (theta * 3. + time * (1.05 + config.energy * 0.8)).sin();
        let wave_b = (phi * 3. - time * 0.5).cos();
        let turbulence = wave_a * wave_b * config.turbulence * 0.06;
        let mut r = particle.radius * breathing * config.compression * (1. + turbulence);

        match state {
            ThinkingOrbState::Searching => {
                r += (time * 1.6 + particle.phase).sin() * 0.03;
                theta += (time * 1.2 + particle.phase).sin() * 0.02;
            }
            ThinkingOrbState::Solving => {
                let converge = (time * 2.8 + particle.phase).sin();
                r += converge * 0.045;
                phi += converge * 0.02;
            }
            ThinkingOrbState::Listening => r += (time * 0.75 + particle.phase).sin() * 0.012,
            ThinkingOrbState::Connecting => {
                theta += particle.radius * time * 0.5;
                phi += (time * 1.1 + particle.phase).sin() * 0.03;
            }
            ThinkingOrbState::Weaving => {
                theta += (phi * 6. + time * 1.4).sin() * 0.05;
                phi += (theta * 4. + time * 1.1).cos() * 0.045;
            }
            ThinkingOrbState::Composing => {
                r *= 0.96;
                phi += (time * 1.4 + particle.phase).sin() * 0.015;
            }
            ThinkingOrbState::Shaping => r *= 1. + (theta * 2. + time * 0.9).sin() * 0.08,
            ThinkingOrbState::Working | ThinkingOrbState::Breathing => {}
        }

        let mut x = phi.sin() * theta.cos() * r;
        let mut y = phi.cos() * r;
        let z = phi.sin() * theta.sin();
        let flow = (theta * 3. + time).sin() * (phi * 2. - time * 0.4).sin();
        x += flow * config.wave * 0.025;
        y += (theta * 2. - time * 0.8).cos() * config.wave * 0.02;

        let perspective = 1. / (1.22 - z * 0.22);
        let screen = at(
            center + x * base_radius * perspective,
            center + y * base_radius * perspective,
        );
        let depth = (z + 1.) / 2.;
        let brightness = 0.2 + depth * 0.8;
        let p_size = particle.size * (0.5 + depth * 0.85) * (size / 64.);
        let mut alpha = brightness * (0.25 + particle.depth * 0.55) * config.energy;
        if depth < 0.25 {
            alpha *= 0.5;
        }
        let alpha = alpha.clamp(0.05, 0.95);

        if config.energy > 0.8 && p_size > 0.85 && size >= 48. {
            let length = particle.speed * config.rotation * 2.2;
            let trail = (screen.0 - theta.cos() * length, screen.1 - theta.sin() * length);
            let stops = if dark {
                [
                    (0., rgba(255., 255., 255., 0.)),
                    (1., rgba(255., 255., 255., alpha * 0.18)),
                ]
            } else {
                [(0., rgba(20., 20., 26., 0.)), (1., rgba(20., 20., 26., alpha * 0.22))]
            };
            vector::stroke(
                window,
                &[trail, screen],
                false,
                (p_size * 0.5).max(0.35),
                Paint::Linear {
                    from: trail,
                    to: screen,
                    stops: &stops,
                },
                1.,
            );
        }

        let radius = p_size.max(0.35);
        if size >= 40. && depth > 0.4 {
            // The canvas's shadow takes its alpha from the shape it is cast by.
            let shadow = if dark {
                rgba(255., 255., 255., alpha * 0.35 * alpha)
            } else {
                rgba(0., 0., 0., alpha * 0.2 * alpha)
            };
            vector::glow(window, screen, radius, p_size * 4.5, shadow);
        }
        let fill = if dark {
            rgba(255., 255., 255., alpha)
        } else {
            rgba(20., 20., 28., alpha)
        };
        canvas_2d::circle(window, canvas_2d::to_point(screen), radius, fill);

        let sparkle = (time * (1.5 + particle.speed) + particle.phase * 5.).sin();
        if sparkle > 0.99 && depth > 0.7 && size >= 48. {
            let s = p_size * 2.;
            let color = if dark {
                rgba(255., 255., 255., alpha * 0.7)
            } else {
                rgba(20., 20., 28., alpha * 0.75)
            };
            let paint = Paint::Solid(color);
            vector::stroke(
                window,
                &[(screen.0 - s, screen.1), (screen.0 + s, screen.1)],
                false,
                0.4,
                paint,
                1.,
            );
            vector::stroke(
                window,
                &[(screen.0, screen.1 - s), (screen.0, screen.1 + s)],
                false,
                0.4,
                paint,
                1.,
            );
        }
    }

    // 4. The breathing core's bloom.
    let core_pulse = 1. + (time * config.pulse * 1.7).sin() * 0.1 * config.core_glow;
    let core_radius = size * 0.046 * core_pulse;
    let bloom = if dark {
        [
            (0., rgba(255., 255., 255., 0.92)),
            (0.18, rgba(255., 255., 255., 0.55)),
            (0.4, rgba(240., 240., 248., 0.18)),
            (0.7, rgba(220., 220., 235., 0.04)),
            (1., rgba(0., 0., 0., 0.)),
        ]
    } else {
        [
            (0., rgba(18., 18., 24., 0.92)),
            (0.2, rgba(35., 35., 45., 0.5)),
            (0.45, rgba(70., 70., 85., 0.16)),
            (0.75, rgba(100., 100., 120., 0.03)),
            (1., rgba(255., 255., 255., 0.)),
        ]
    };
    let shadow = if dark {
        rgba(255., 255., 255., 0.25)
    } else {
        rgba(0., 0., 0., 0.15)
    };
    vector::glow(window, at(center, center), core_radius * 1.3, size * 0.14, shadow);
    let bloom_radius = core_radius * 4.2;
    vector::fill_radial(
        window,
        &canvas_2d::ellipse((center, center), bloom_radius, bloom_radius, 0., 64),
        Radial {
            center: (center, center),
            radius: (bloom_radius, bloom_radius),
            stops: &bloom,
        },
        &to_window,
        1.,
    );

    // 5. The pinpoint hot center.
    let hot = if dark {
        [
            (0., rgba(255., 255., 255., 0.98)),
            (0.45, rgba(255., 255., 255., 0.45)),
            (1., rgba(255., 255., 255., 0.)),
        ]
    } else {
        [
            (0., rgba(10., 10., 15., 0.98)),
            (0.45, rgba(30., 30., 40., 0.45)),
            (1., rgba(0., 0., 0., 0.)),
        ]
    };
    let hot_radius = core_radius * 0.95;
    vector::fill_radial(
        window,
        &canvas_2d::ellipse((center, center), hot_radius, hot_radius, 0., 48),
        Radial {
            center: (center, center),
            radius: (hot_radius, hot_radius),
            stops: &hot,
        },
        &to_window,
        1.,
    );
}
