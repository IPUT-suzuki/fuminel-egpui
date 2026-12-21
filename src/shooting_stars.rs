//! EasyUI's Shooting Stars (<https://easyui.site/components/shooting-stars>): a twinkling night sky with soft
//! nebulae, crossed now and then by meteors that shed embers. The stars shift with the pointer, and a click sends a
//! meteor from where it is. It fills its parent; its children are centered over the sky.
//!
//! # EasyUI との違い
//!
//! - `<canvas>` の代わりに、`gpui::canvas` の paint で描く。円は角の丸い quad、星形と流れ星の筋は三角形に分けた path にする
//! - canvas のグラデーションは、色の違う細い帯を並べて描く。放射状のもの（星雲・流れ星の頭の光・火球の光）は同心の輪、
//!   流れ星の筋は筋に沿って分けた区間にする
//! - 星と流れ星は、元と同じく描くたびに 1 歩進める（120 Hz の画面では 60 Hz の 2 倍の速さで動く。Chrome の元も同じ）。
//!   流れ星を出す間隔（`interval`）は、元と同じく時間で数える
//! - `background` は、CSS の背景（グラデーションも書ける）の代わりに 1 色で受け、色は CSS の文字列の代わりに `Hsla` で受ける
//! - `speed` と `trail_length` は、範囲を `(最小, 最大)` で受ける。1 つの値にするには同じ値を 2 つ渡す
//! - 星は、元と同じく props が変わったとき・大きさが変わったときに作り直す（元は親が描き直すたびに作り直す）
//! - 画面の外に出たときに止める IntersectionObserver の働きと、`prefers-reduced-motion` で止める働きは無い

use std::f32::consts::PI;
use web_time::Instant;

use gpui::{
    AnyElement, App, Bounds, ContentMask, ElementId, Hsla, IntoElement, ParentElement, Pixels, Point, RenderOnce, Rgba,
    Styled, Window, canvas, div, point, prelude::*, px,
};

use crate::canvas_2d::{self, Ellipse, Gradient, Mix, Rng, Stop, faded, gradient_line, radial_gradient, rgba};
use crate::motion::{self, Easing, Tween};

/// A night sky crossed by meteors.
///
/// ```no_run
/// use egpui::ShootingStars;
/// use gpui::{ParentElement, Styled};
/// # fn view() -> impl gpui::IntoElement {
/// gpui::div().h_96().child(ShootingStars::new("sky").nebula(false).child("Shooting Stars"))
/// # }
/// ```
#[derive(IntoElement)]
pub struct ShootingStars {
    id: ElementId,
    background: Hsla,
    config: Config,
    paused: bool,
    children: Vec<AnyElement>,
}

/// What the sky is made from: the stars are made again when it changes.
#[derive(Clone, PartialEq)]
struct Config {
    star_count: usize,
    star_colors: Vec<Hsla>,
    min_star_size: f32,
    max_star_size: f32,
    twinkle_speed: f32,
    trail_color: Hsla,
    head_color: Hsla,
    interval: f32,
    speed: (f32, f32),
    trail_length: (f32, f32),
    angle: f32,
    max_active_shooting_stars: usize,
    show_embers: bool,
    nebula: bool,
    click_to_spawn: bool,
    parallax: bool,
}

/// EasyUI's other names for [`ShootingStars`].
pub type SpaceBackground = ShootingStars;
/// EasyUI's other names for [`ShootingStars`].
pub type MeteorShower = ShootingStars;

impl ShootingStars {
    /// 120 stars on a deep blue night (`#020617`), a sky-blue meteor every 2.2 seconds.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            background: rgba(0x020617, 1.).into(),
            config: Config {
                star_count: 120,
                star_colors: [0xffffff, 0xe0f2fe, 0xc7d2fe, 0xfef08a]
                    .map(|color| rgba(color, 1.).into())
                    .to_vec(),
                min_star_size: 0.6,
                max_star_size: 2.2,
                twinkle_speed: 1.,
                trail_color: rgba(0x38bdf8, 1.).into(),
                head_color: gpui::white(),
                interval: 2200.,
                speed: (12., 22.),
                trail_length: (90., 180.),
                angle: 42.,
                max_active_shooting_stars: 2,
                show_embers: true,
                nebula: true,
                click_to_spawn: true,
                parallax: true,
            },
            paused: false,
            children: Vec::new(),
        }
    }

    /// The color of the sky.
    pub fn background(mut self, color: impl Into<Hsla>) -> Self {
        self.background = color.into();
        self
    }

    /// How many stars there are.
    pub fn star_count(mut self, count: usize) -> Self {
        self.config.star_count = count;
        self
    }

    /// The colors of the stars, each picked at random.
    pub fn star_colors(mut self, colors: impl IntoIterator<Item = impl Into<Hsla>>) -> Self {
        self.config.star_colors = colors.into_iter().map(Into::into).collect();
        self
    }

    /// The smallest radius (px) of a star.
    pub fn min_star_size(mut self, size: f32) -> Self {
        self.config.min_star_size = size;
        self
    }

    /// The largest radius (px) of a star.
    pub fn max_star_size(mut self, size: f32) -> Self {
        self.config.max_star_size = size;
        self
    }

    /// How fast the stars twinkle (1 is EasyUI's pace).
    pub fn twinkle_speed(mut self, speed: f32) -> Self {
        self.config.twinkle_speed = speed;
        self
    }

    /// The color of the meteors' trails (some take a cyan, blue or gold of their own).
    pub fn trail_color(mut self, color: impl Into<Hsla>) -> Self {
        self.config.trail_color = color.into();
        self
    }

    /// The color of the meteors' heads.
    pub fn head_color(mut self, color: impl Into<Hsla>) -> Self {
        self.config.head_color = color.into();
        self
    }

    /// About how long (ms) between two meteors.
    pub fn interval(mut self, interval: f32) -> Self {
        self.config.interval = interval;
        self
    }

    /// How far (px) a meteor goes each frame, from `min` to `max`.
    pub fn speed(mut self, min: f32, max: f32) -> Self {
        self.config.speed = (min, max);
        self
    }

    /// How long (px) a meteor's trail grows, from `min` to `max`.
    pub fn trail_length(mut self, min: f32, max: f32) -> Self {
        self.config.trail_length = (min, max);
        self
    }

    /// The meteors' direction, in degrees clockwise from the right (45 is down and to the right).
    pub fn angle(mut self, degrees: f32) -> Self {
        self.config.angle = degrees;
        self
    }

    /// How many meteors may cross at once.
    pub fn max_active_shooting_stars(mut self, count: usize) -> Self {
        self.config.max_active_shooting_stars = count;
        self
    }

    /// Whether the meteors shed glowing embers.
    pub fn show_embers(mut self, show: bool) -> Self {
        self.config.show_embers = show;
        self
    }

    /// Whether soft violet and cyan nebulae glow behind the stars.
    pub fn nebula(mut self, nebula: bool) -> Self {
        self.config.nebula = nebula;
        self
    }

    /// Whether a click sends a meteor from where it is.
    pub fn click_to_spawn(mut self, spawn: bool) -> Self {
        self.config.click_to_spawn = spawn;
        self
    }

    /// Whether the stars shift with the pointer, the nearer ones more.
    pub fn parallax(mut self, parallax: bool) -> Self {
        self.config.parallax = parallax;
        self
    }

    /// Stops the sky where it is.
    pub fn paused(mut self, paused: bool) -> Self {
        self.paused = paused;
        self
    }
}

impl ParentElement for ShootingStars {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

struct Star {
    x: f32,
    y: f32,
    base_x: f32,
    base_y: f32,
    size: f32,
    color: Rgba,
    opacity: f32,
    min_opacity: f32,
    max_opacity: f32,
    phase1: f32,
    phase2: f32,
    freq1: f32,
    freq2: f32,
    radiant: bool,
    depth: f32,
}

struct Ember {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    size: f32,
    color: Rgba,
    alpha: f32,
    life: f32,
    max_life: f32,
}

struct Meteor {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    dir_x: f32,
    dir_y: f32,
    length: f32,
    width: f32,
    speed: f32,
    head_color: Rgba,
    trail_color: Rgba,
    fireball: bool,
    flare_phase: f32,
    life: f32,
    max_life: f32,
}

impl Meteor {
    fn progress(&self) -> f32 {
        self.life / self.max_life
    }

    /// The burst of light where it meets thicker air.
    fn flare_boost(&self) -> f32 {
        let distance = (self.progress() - self.flare_phase).abs();
        if distance < 0.09 {
            (1. - distance / 0.09) * if self.fireball { 0.6 } else { 0.35 }
        } else {
            0.
        }
    }
}

struct Pointer {
    x: f32,
    y: f32,
    target_x: f32,
    target_y: f32,
}

struct Sky {
    stars: Vec<Star>,
    meteors: Vec<Meteor>,
    embers: Vec<Ember>,
    pointer: Pointer,
    last_spawn: Instant,
    made_for: Option<(Config, f32, f32)>,
    bounds: Bounds<Pixels>,
    rng: Rng,
}

impl Config {
    fn meteor(&self, rng: &mut Rng, width: f32, height: f32, at: Option<(f32, f32)>) -> Meteor {
        let angle = (self.angle + (rng.next() - 0.5) * 24.) * PI / 180.;
        let (dir_x, dir_y) = (angle.cos(), angle.sin());
        let speed = self.speed.0 + rng.next() * (self.speed.1 - self.speed.0);
        let length = self.trail_length.0 + rng.next() * (self.trail_length.1 - self.trail_length.0);
        let fireball = rng.next() < 0.12;
        let width_px = if fireball {
            2.2 + rng.next() * 1.5
        } else {
            0.9 + rng.next() * 1.2
        };
        let (x, y) = at.unwrap_or_else(|| {
            let roll = rng.next();
            if roll < 0.7 {
                let x = rng.next() * width;
                (x, rng.next() * (height * 0.8))
            } else if roll < 0.85 {
                let x = rng.next() * (width + 100.) - 50.;
                (x, -10. - rng.next() * 40.)
            } else {
                let x = -20. - rng.next() * 40.;
                (x, rng.next() * (height * 0.6))
            }
        });
        let burn = if fireball {
            280. + rng.next() * 220.
        } else {
            150. + rng.next() * 200.
        };
        let max_life = (burn / speed.max(1.)).ceil().max(12.);
        let sheaths = [
            self.trail_color.into(),
            rgba(0x67e8f9, 1.),
            rgba(0x93c5fd, 1.),
            rgba(0xa5f3fc, 1.),
            rgba(0xfde047, 1.),
        ];
        let trail_color = if fireball {
            rgba(0xfde047, 1.)
        } else {
            *rng.pick(&sheaths)
        };
        Meteor {
            x,
            y,
            vx: dir_x * speed,
            vy: dir_y * speed,
            dir_x,
            dir_y,
            length,
            width: width_px,
            speed,
            head_color: self.head_color.into(),
            trail_color,
            fireball,
            flare_phase: 0.45 + rng.next() * 0.25,
            life: 0.,
            max_life,
        }
    }
}

impl Sky {
    fn make(&mut self, config: &Config, width: f32, height: f32, now: Instant) {
        let rng = &mut self.rng;
        let colors: Vec<Rgba> = config.star_colors.iter().map(|&color| color.into()).collect();
        let twinkle = config.twinkle_speed.max(0.1);
        self.stars = (0..config.star_count)
            .map(|_| {
                let x = rng.next() * width;
                let y = rng.next() * height;
                // Most stars are tiny and far.
                let size = config.min_star_size + rng.next().powf(2.4) * (config.max_star_size - config.min_star_size);
                let color = colors.get(((rng.next() * colors.len() as f32) as usize).min(colors.len().max(1) - 1));
                let min_opacity = 0.12 + rng.next() * 0.2;
                let max_opacity = 0.65 + rng.next() * 0.35;
                let depth = 0.15 + rng.next() * 0.85;
                let radiant = rng.next() < 0.1 && size > 1.6;
                Star {
                    x,
                    y,
                    base_x: x,
                    base_y: y,
                    size,
                    color: color.copied().unwrap_or(rgba(0xffffff, 1.)),
                    opacity: min_opacity + rng.next() * (max_opacity - min_opacity),
                    min_opacity,
                    max_opacity,
                    phase1: rng.next() * PI * 2.,
                    phase2: rng.next() * PI * 2.,
                    freq1: (0.012 + rng.next() * 0.035) * twinkle,
                    freq2: (0.008 + rng.next() * 0.02) * twinkle,
                    radiant,
                    depth,
                }
            })
            .collect();
        self.meteors.clear();
        self.embers.clear();
        self.last_spawn = now;
    }

    fn step(&mut self, config: &Config, width: f32, height: f32, now: Instant) {
        let pointer = &mut self.pointer;
        if config.parallax {
            pointer.x += (pointer.target_x - pointer.x) * 0.05;
            pointer.y += (pointer.target_y - pointer.y) * 0.05;
        }
        for star in &mut self.stars {
            star.phase1 += star.freq1;
            star.phase2 += star.freq2;
            let sine = (star.phase1.sin() * star.phase2.cos() + 1.) / 2.;
            star.opacity = star.min_opacity + sine * (star.max_opacity - star.min_opacity);
            if config.parallax {
                star.x = star.base_x + pointer.x * star.depth * 18.;
                star.y = star.base_y + pointer.y * star.depth * 18.;
            }
        }

        let since_spawn = if now >= self.last_spawn {
            now.duration_since(self.last_spawn).as_secs_f32() * 1000.
        } else {
            -(self.last_spawn.duration_since(now).as_secs_f32() * 1000.)
        };
        if since_spawn > config.interval && self.meteors.len() < config.max_active_shooting_stars {
            let meteor = config.meteor(&mut self.rng, width, height, None);
            self.meteors.push(meteor);
            let jitter = (self.rng.next() - 0.5) * 600.;
            let jitter_later = jitter >= 0.;
            let jitter = std::time::Duration::from_secs_f32(jitter.abs() / 1000.);
            self.last_spawn = if jitter_later {
                now + jitter
            } else {
                now.checked_sub(jitter).unwrap_or(now)
            };
        }

        let (rng, embers) = (&mut self.rng, &mut self.embers);
        self.meteors.retain_mut(|meteor| {
            meteor.life += 1.;
            meteor.x += meteor.vx;
            meteor.y += meteor.vy;
            if meteor.life >= meteor.max_life
                || meteor.x > width + 300.
                || meteor.x < -300.
                || meteor.y > height + 300.
                || meteor.y < -300.
            {
                return false;
            }
            if config.show_embers && (rng.next() < 0.35 || meteor.flare_boost() > 0.08) {
                let spread = (rng.next() - 0.5) * 3.;
                let vx = -meteor.dir_x * (0.8 + rng.next() * 1.5) + (rng.next() - 0.5) * 0.5;
                let vy = -meteor.dir_y * (0.8 + rng.next() * 1.5) + (rng.next() - 0.5) * 0.5;
                let size = 0.6 + rng.next() * 1.2;
                let color = if rng.next() < 0.4 {
                    rgba(0xffffff, 1.)
                } else {
                    meteor.trail_color
                };
                embers.push(Ember {
                    x: meteor.x - meteor.dir_x * 6. + -meteor.dir_y * spread,
                    y: meteor.y - meteor.dir_y * 6. + meteor.dir_x * spread,
                    vx,
                    vy,
                    size,
                    color,
                    alpha: 0.85,
                    life: 0.,
                    max_life: 15. + rng.next() * 20.,
                });
            }
            true
        });

        self.embers.retain_mut(|ember| {
            ember.life += 1.;
            ember.x += ember.vx;
            ember.y += ember.vy;
            ember.life < ember.max_life
        });
    }

    fn paint(&self, config: &Config, bounds: Bounds<Pixels>, window: &mut Window) {
        let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        let at = |x: f32, y: f32| point(bounds.origin.x + px(x), bounds.origin.y + px(y));
        let clear = rgba(0x0f172a, 0.);

        if config.nebula {
            let nebulae: [(f32, f32, f32, &[Stop]); 3] = [
                (
                    0.25,
                    0.35,
                    0.55,
                    &[(0., rgba(0x6366f1, 0.12)), (0.6, rgba(0x4f46e5, 0.04)), (1., clear)],
                ),
                (
                    0.8,
                    0.65,
                    0.45,
                    &[(0., rgba(0xa855f7, 0.09)), (0.5, rgba(0x7e22ce, 0.03)), (1., clear)],
                ),
                (0.5, 0.15, 0.4, &[(0., rgba(0x06b6d4, 0.08)), (1., clear)]),
            ];
            for (x, y, radius, stops) in nebulae {
                let r1 = width * radius;
                radial_gradient(
                    window,
                    Ellipse::circle(at(width * x, height * y), r1),
                    10. / r1,
                    1.,
                    Gradient {
                        stops,
                        bands: 40,
                        mix: Mix::Straight,
                        alpha: 1.,
                    },
                );
            }
        }

        for star in &self.stars {
            let center = at(star.x, star.y);
            if star.radiant {
                let color = faded(star.color, star.opacity);
                canvas_2d::star(window, center, star.size * 1.2, color);
                canvas_2d::circle(window, center, star.size * 0.6, color);
            } else {
                canvas_2d::circle(window, center, star.size, faded(star.color, star.opacity));
                if star.size > 1.2 {
                    canvas_2d::circle(window, center, star.size * 2.2, faded(star.color, star.opacity * 0.18));
                }
            }
        }

        for meteor in &self.meteors {
            let trail = meteor.length.min((meteor.life + 1.) * meteor.speed * 1.5);
            let (tail_x, tail_y) = (meteor.x - meteor.dir_x * trail, meteor.y - meteor.dir_y * trail);
            let boost = meteor.flare_boost();
            let alpha = ((meteor.progress() * PI).sin() + boost).min(1.);
            let head = at(meteor.x, meteor.y);
            let tail = at(tail_x, tail_y);

            if meteor.fireball && boost > 0.18 {
                let r1 = width.min(height) * 0.45;
                radial_gradient(
                    window,
                    Ellipse::circle(head, r1),
                    2. / r1,
                    1.,
                    Gradient {
                        stops: &[
                            (0., rgba(0xfde047, 0.07)),
                            (0.6, rgba(0xfef08a, 0.02)),
                            (1., rgba(0x000000, 0.)),
                        ],
                        bands: 32,
                        mix: Mix::Straight,
                        alpha: 1.,
                    },
                );
            }

            let sheath = [
                (0., rgba(0x000000, 0.)),
                (0.5, meteor.trail_color),
                (1., meteor.head_color),
            ];
            gradient_line(
                window,
                (tail, head),
                (0., 1.),
                meteor.width * 2.6,
                &sheath,
                24,
                true,
                (alpha * 0.75).clamp(0., 1.),
            );
            let core = [
                (0., rgba(0xffffff, 0.)),
                (0.65, rgba(0xffffff, 0.8)),
                (1., rgba(0xffffff, 1.)),
            ];
            let core_from = at(tail_x + (meteor.x - tail_x) * 0.2, tail_y + (meteor.y - tail_y) * 0.2);
            gradient_line(
                window,
                (core_from, head),
                (0.2, 1.),
                (meteor.width * 0.9).max(0.7),
                &core,
                20,
                true,
                alpha.clamp(0., 1.),
            );

            let head_alpha = (alpha * 1.1).clamp(0., 1.);
            canvas_2d::circle(window, head, meteor.width * 1.1, faded(rgba(0xffffff, 1.), head_alpha));
            let bloom = meteor.width * if meteor.fireball { 6.5 } else { 4.2 };
            radial_gradient(
                window,
                Ellipse::circle(head, bloom),
                0.5 / bloom,
                1.,
                Gradient {
                    stops: &[
                        (0., rgba(0xffffff, 0.95)),
                        (0.35, meteor.trail_color),
                        (1., rgba(0x000000, 0.)),
                    ],
                    bands: 16,
                    mix: Mix::Straight,
                    alpha: head_alpha,
                },
            );
        }

        for ember in &self.embers {
            let alpha = (1. - ember.life / ember.max_life) * ember.alpha;
            canvas_2d::circle(window, at(ember.x, ember.y), ember.size, faded(ember.color, alpha));
        }
    }
}

impl RenderOnce for ShootingStars {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let sky = window.use_keyed_state(self.id.clone(), cx, |_, _| Sky {
            stars: Vec::new(),
            meteors: Vec::new(),
            embers: Vec::new(),
            pointer: Pointer {
                x: 0.,
                y: 0.,
                target_x: 0.,
                target_y: 0.,
            },
            last_spawn: Instant::now(),
            made_for: None,
            bounds: Bounds::default(),
            rng: Rng::new(),
        });
        let shown = motion::animate_from(
            window,
            cx,
            (self.id.clone(), "ready"),
            0.,
            1.,
            Tween::new(0.8, Easing::EASE_OUT),
        );
        let (config, paused) = (self.config, self.paused);
        let (parallax, click_to_spawn) = (config.parallax, config.click_to_spawn);

        let drawing = canvas(|_, _, _| {}, {
            let (sky, config) = (sky.clone(), config.clone());
            move |bounds, _, window, cx| {
                let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                if width <= 0. || height <= 0. {
                    return;
                }
                let now = Instant::now();
                sky.update(cx, |sky, _| {
                    sky.bounds = bounds;
                    let made_for = (config.clone(), width, height);
                    if sky.made_for.as_ref() != Some(&made_for) {
                        sky.make(&config, width, height, now);
                        sky.made_for = Some(made_for);
                    }
                    if !paused {
                        sky.step(&config, width, height, now);
                    }
                    window.with_content_mask(Some(ContentMask { bounds }), |window| {
                        sky.paint(&config, bounds, window)
                    });
                });
                if !paused {
                    window.request_animation_frame();
                }
            }
        })
        .absolute()
        .inset_0()
        .size_full();

        div()
            .id(self.id)
            .relative()
            .size_full()
            .overflow_hidden()
            .opacity(shown)
            .bg(self.background)
            .on_mouse_move({
                let sky = sky.clone();
                move |event, _, cx| {
                    if parallax {
                        sky.update(cx, |sky, _| {
                            let at: Point<Pixels> = event.position - sky.bounds.origin;
                            sky.pointer.target_x = f32::from(at.x) / f32::from(sky.bounds.size.width) - 0.5;
                            sky.pointer.target_y = f32::from(at.y) / f32::from(sky.bounds.size.height) - 0.5;
                        });
                    }
                }
            })
            .on_hover({
                let sky = sky.clone();
                move |hovered, _, cx| {
                    if !hovered {
                        sky.update(cx, |sky, _| {
                            sky.pointer.target_x = 0.;
                            sky.pointer.target_y = 0.;
                        });
                    }
                }
            })
            .on_click(move |event, _, cx| {
                if !click_to_spawn {
                    return;
                }
                sky.update(cx, |sky, _| {
                    let at = event.position() - sky.bounds.origin;
                    let (width, height) = (f32::from(sky.bounds.size.width), f32::from(sky.bounds.size.height));
                    let meteor = config.meteor(&mut sky.rng, width, height, Some((f32::from(at.x), f32::from(at.y))));
                    sky.meteors.push(meteor);
                });
            })
            .child(drawing)
            .when(!self.children.is_empty(), |root| {
                root.child(
                    div()
                        .relative()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .children(self.children),
                )
            })
    }
}
