//! What the effects' `<canvas>` code draws, for GPUI: random numbers as `Math.random()` and mulberry32 give them,
//! colors from `0xRRGGBB`, polygons (ellipses, rounded rectangles, convex clipping) and their fills, shapes made of
//! triangles, gradients drawn as bands of solid color, and framer-motion's keyframes. A simulation that EasyUI steps
//! on each `requestAnimationFrame` steps on each draw.
//!
//! GPUI draws a frame from scratch each time and fills a path with one color, so a canvas gradient becomes many
//! thin bands, each a path of one color, and a round-capped line becomes a rectangle and two half discs.

use std::{
    cell::RefCell,
    f32::consts::PI,
    sync::Arc,
    sync::atomic::{AtomicU64, Ordering},
};
use web_time::{SystemTime, UNIX_EPOCH};

use gpui::{
    App, Background, Corners, FillOptions, FillRule, Hsla, Image, ImageFormat, PathBuilder, PathStyle, Pixels, Point,
    RenderImage, Rgba, SMOOTH_SVG_SCALE_FACTOR, SvgSize, Window, fill, point, px, size,
};

use crate::motion::Easing;

/// Random numbers in `[0, 1)`, as `Math.random()`.
pub(crate) struct Rng(u64);

impl Rng {
    /// A generator seeded from the clock, different for each one made.
    pub(crate) fn new() -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos() as u64)
            .unwrap_or(0);
        Self(
            time ^ COUNT
                .fetch_add(1, Ordering::Relaxed)
                .wrapping_mul(0x9e37_79b9_7f4a_7c15),
        )
    }

    /// The next number in `[0, 1)`.
    pub(crate) fn next(&mut self) -> f32 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        (z >> 40) as f32 / (1u64 << 24) as f32
    }

    /// One of `items`, each as likely.
    pub(crate) fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        let index = ((self.next() * items.len() as f32) as usize).min(items.len() - 1);
        &items[index]
    }
}

/// A random number in `[0, 1)`, as `Math.random()`: from one [`Rng`] for each thread, seeded from the clock.
pub(crate) fn random() -> f32 {
    thread_local! {
        static RNG: RefCell<Rng> = RefCell::new(Rng::new());
    }
    RNG.with(|rng| rng.borrow_mut().next())
}

/// `n` characters of `Math.random().toString(36)`.
pub(crate) fn random_base36(n: usize) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    (0..n)
        .map(|_| DIGITS[((random() * 36.) as usize).min(35)] as char)
        .collect()
}

/// JavaScript's `mulberry32(seed)`: the seeded random numbers (from 0 to 1) EasyUI's sample data and particle clouds
/// start from.
pub(crate) fn mulberry32(seed: u32) -> impl FnMut() -> f64 {
    let mut seed = seed;
    move || {
        seed = seed.wrapping_add(0x6d2b_79f5);
        let mut t = (seed ^ (seed >> 15)).wrapping_mul(1 | seed);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.
    }
}

/// `#rrggbb`.
pub(crate) fn hex(color: u32) -> Hsla {
    gpui::rgb(color).into()
}

/// `#rrggbb` at `alpha`.
pub(crate) fn hexa(color: u32, alpha: f32) -> Hsla {
    hex(color).alpha(alpha)
}

/// `0xRRGGBB` as a color, with `alpha`.
pub(crate) fn rgba(color: u32, alpha: f32) -> Rgba {
    Rgba {
        r: ((color >> 16) & 0xff) as f32 / 255.,
        g: ((color >> 8) & 0xff) as f32 / 255.,
        b: (color & 0xff) as f32 / 255.,
        a: alpha,
    }
}

/// `color` with its alpha multiplied by `factor` (canvas's `globalAlpha`), clamped to 0 to 1.
pub(crate) fn faded(color: Rgba, factor: f32) -> Hsla {
    Rgba {
        a: (color.a * factor).clamp(0., 1.),
        ..color
    }
    .into()
}

/// A color stop of a gradient: where it is (0 to 1) and its color.
pub(crate) type Stop = (f32, Rgba);

/// A [`Stop`] of `#rrggbb` written as its three bytes, at `alpha`, for a `const` list of stops.
pub(crate) const fn rgba_stop(offset: f32, r: u8, g: u8, b: u8, alpha: f32) -> Stop {
    (
        offset,
        Rgba {
            r: r as f32 / 255.,
            g: g as f32 / 255.,
            b: b as f32 / 255.,
            a: alpha,
        },
    )
}

/// How a gradient mixes the colors of two stops, in sRGB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mix {
    /// Each channel as it is: the gradients of SVG and of the canvas.
    Straight,
    /// Each channel multiplied by the alpha: CSS's gradients, where a stop of `transparent` does not darken its
    /// neighbour.
    Premultiplied,
}

/// The color of a gradient at `t`: `stops` are offsets from 0 to 1 in order and their colors. Before the first stop it
/// is the first stop's color, past the last the last one's.
pub(crate) fn gradient_at<C: Copy + Into<Rgba>>(stops: &[(f32, C)], t: f32, mix: Mix) -> Rgba {
    let (first, last) = (stops[0], stops[stops.len() - 1]);
    if t <= first.0 {
        return first.1.into();
    }
    if t >= last.0 {
        return last.1.into();
    }
    let index = stops.windows(2).position(|pair| t <= pair[1].0).unwrap_or(0);
    let ((t0, a), (t1, b)) = (stops[index], stops[index + 1]);
    let (a, b): (Rgba, Rgba) = (a.into(), b.into());
    let k = if t1 > t0 { (t - t0) / (t1 - t0) } else { 1. };
    let lerp = |x: f32, y: f32| x + (y - x) * k;
    let alpha = lerp(a.a, b.a);
    match mix {
        Mix::Premultiplied if alpha > 0. => {
            let channel = |x: f32, y: f32| lerp(x * a.a, y * b.a) / alpha;
            Rgba {
                r: channel(a.r, b.r),
                g: channel(a.g, b.g),
                b: channel(a.b, b.b),
                a: alpha,
            }
        }
        _ => Rgba {
            r: lerp(a.r, b.r),
            g: lerp(a.g, b.g),
            b: lerp(a.b, b.b),
            a: alpha,
        },
    }
}

/// A shape made of triangles, filled with one color where any of them covers it: GPUI fills a path by the winding of
/// its contours, so every triangle is wound the same way.
pub(crate) struct Mesh {
    builder: Option<PathBuilder>,
}

impl Mesh {
    /// An empty shape.
    pub(crate) fn new() -> Self {
        Self { builder: None }
    }

    /// Adds a triangle.
    pub(crate) fn triangle(&mut self, a: Point<Pixels>, b: Point<Pixels>, c: Point<Pixels>) {
        let area = f32::from(b.x - a.x) * f32::from(c.y - a.y) - f32::from(c.x - a.x) * f32::from(b.y - a.y);
        let (b, c) = if area < 0. { (c, b) } else { (b, c) };
        let builder = self.builder.get_or_insert_with(|| {
            PathBuilder::fill().with_style(PathStyle::Fill(FillOptions {
                fill_rule: FillRule::NonZero,
            }))
        });
        builder.move_to(a);
        builder.line_to(b);
        builder.line_to(c);
        builder.close();
    }

    /// Adds a convex polygon (or one that every point of it sees `points[0]` from).
    pub(crate) fn fan(&mut self, points: &[Point<Pixels>]) {
        for pair in points[1..].windows(2) {
            self.triangle(points[0], pair[0], pair[1]);
        }
    }

    /// Adds a disc.
    pub(crate) fn disc(&mut self, center: Point<Pixels>, radius: f32) {
        let segments = segments_for(radius);
        let at = |i: usize| {
            let angle = i as f32 / segments as f32 * 2. * PI;
            point(center.x + px(radius * angle.cos()), center.y + px(radius * angle.sin()))
        };
        for i in 0..segments {
            self.triangle(center, at(i), at(i + 1));
        }
    }

    /// Adds a line from `from` to `to`, `width` wide, with round ends when `round` (canvas's `lineCap = "round"`)
    /// and square ends at the points themselves when not (`"butt"`).
    pub(crate) fn line(&mut self, from: Point<Pixels>, to: Point<Pixels>, width: f32, round: bool) {
        let (dx, dy) = (f32::from(to.x - from.x), f32::from(to.y - from.y));
        let length = (dx * dx + dy * dy).sqrt();
        let half = width / 2.;
        if length < 1e-4 {
            if round {
                self.disc(from, half);
            }
            return;
        }
        let (nx, ny) = (-dy / length * half, dx / length * half);
        let offset = |p: Point<Pixels>, k: f32| point(p.x + px(nx * k), p.y + px(ny * k));
        let (a, b, c, d) = (offset(from, 1.), offset(to, 1.), offset(to, -1.), offset(from, -1.));
        self.triangle(a, b, c);
        self.triangle(a, c, d);
        if round {
            let base = ny.atan2(nx);
            self.half_disc(to, half, base, -1.);
            self.half_disc(from, half, base, 1.);
        }
    }

    /// Half a disc at `center`, from the angle `start` turning by π in the direction `turn` (1 or -1).
    fn half_disc(&mut self, center: Point<Pixels>, radius: f32, start: f32, turn: f32) {
        let segments = (segments_for(radius) / 2).max(3);
        let at = |i: usize| {
            let angle = start + turn * PI * i as f32 / segments as f32;
            point(center.x + px(radius * angle.cos()), center.y + px(radius * angle.sin()))
        };
        for i in 0..segments {
            self.triangle(center, at(i), at(i + 1));
        }
    }

    /// Paints the shape, if any, in `color`.
    pub(crate) fn paint(self, window: &mut Window, color: impl Into<Background>) {
        if let Some(Ok(path)) = self.builder.map(PathBuilder::build) {
            window.paint_path(path, color);
        }
    }
}

/// Enough segments for a circle of `radius` to look round.
fn segments_for(radius: f32) -> usize {
    ((radius.max(0.).sqrt() * 4.).ceil() as usize).clamp(8, 128)
}

/// A star of four points `2r` from `center`, each side a quadratic curve bowed to the center (canvas's
/// `quadraticCurveTo` with the center as its control point).
pub(crate) fn star(window: &mut Window, center: Point<Pixels>, r: f32, color: Hsla) {
    let tips = [(0., -2. * r), (2. * r, 0.), (0., 2. * r), (-2. * r, 0.), (0., -2. * r)];
    let mut mesh = Mesh::new();
    const STEPS: usize = 6;
    for pair in tips.windows(2) {
        let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
        // With its control point at the center, the curve is (1 - t)² p0 + t² p1 from the center.
        let at = |t: f32| {
            let (a, b) = ((1. - t) * (1. - t), t * t);
            point(center.x + px(a * x0 + b * x1), center.y + px(a * y0 + b * y1))
        };
        for step in 0..STEPS {
            mesh.triangle(
                center,
                at(step as f32 / STEPS as f32),
                at((step + 1) as f32 / STEPS as f32),
            );
        }
    }
    mesh.paint(window, color);
}

/// A disc, as a quad with round corners.
pub(crate) fn circle(window: &mut Window, center: Point<Pixels>, radius: f32, color: impl Into<Background>) {
    if radius <= 0. {
        return;
    }
    let r = px(radius);
    let mut quad = fill(
        gpui::Bounds::new(point(center.x - r, center.y - r), size(r * 2., r * 2.)),
        color,
    );
    quad.corner_radii = Corners::all(r);
    window.paint_quad(quad);
}

/* --------------------------------- Polygons --------------------------------- */

/// A point of a polygon, in window pixels or in a shape's own units.
pub(crate) type P = (f32, f32);

/// A point in window pixels, as GPUI takes it.
pub(crate) fn to_point((x, y): P) -> Point<Pixels> {
    point(px(x), px(y))
}

/// The outline of an ellipse centered on `center`, turned `rotation` radians clockwise, as `segments` points clockwise
/// on the screen.
pub(crate) fn ellipse(center: P, rx: f32, ry: f32, rotation: f32, segments: usize) -> Vec<P> {
    let (sin, cos) = rotation.sin_cos();
    (0..segments)
        .map(|i| {
            let a = i as f32 / segments as f32 * std::f32::consts::TAU;
            let (x, y) = (rx * a.cos(), ry * a.sin());
            (center.0 + x * cos - y * sin, center.1 + x * sin + y * cos)
        })
        .collect()
}

/// The outline of a rectangle with rounded corners (`[top-left, top-right, bottom-right, bottom-left]`, each at most
/// half the shorter side), clockwise on the screen: 9 points a corner, or its own point for a corner of no radius.
pub(crate) fn rounded_rect(x: f32, y: f32, w: f32, h: f32, radii: [f32; 4]) -> Vec<P> {
    let max = (w / 2.).min(h / 2.).max(0.);
    let r = radii.map(|r| r.clamp(0., max));
    let corners = [
        (x + r[0], y + r[0], PI),
        (x + w - r[1], y + r[1], 1.5 * PI),
        (x + w - r[2], y + h - r[2], 0.),
        (x + r[3], y + h - r[3], 0.5 * PI),
    ];
    let mut points = Vec::with_capacity(36);
    for (i, (cx, cy, start)) in corners.into_iter().enumerate() {
        let radius = r[i];
        if radius <= 0.01 {
            points.push(match i {
                0 => (x, y),
                1 => (x + w, y),
                2 => (x + w, y + h),
                _ => (x, y + h),
            });
            continue;
        }
        let steps = 8;
        for s in 0..=steps {
            let a = start + (s as f32 / steps as f32) * std::f32::consts::FRAC_PI_2;
            points.push((cx + radius * a.cos(), cy + radius * a.sin()));
        }
    }
    points
}

/// Twice the signed area of a polygon: positive when it runs clockwise on a y-down screen.
pub(crate) fn signed_area(points: &[P]) -> f32 {
    (0..points.len())
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % points.len()]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum()
}

/// Whether the edge from `a` to `b` is too short to have a direction: where two arcs of a pill meet, rounding leaves such
/// an edge, pointing either way, and cutting along it would keep one side of the whole plane.
pub(crate) fn degenerate(a: P, b: P) -> bool {
    (b.0 - a.0).abs() + (b.1 - a.1).abs() < 1e-3
}

/// `subject` cut to the inside of `clip`, a convex polygon running either way round (Sutherland–Hodgman). Edges of
/// `clip` that are [`degenerate`] are passed over; a `clip` of fewer than three points has nothing inside.
pub(crate) fn clip_convex(subject: &[P], clip: &[P]) -> Vec<P> {
    if clip.len() < 3 {
        return Vec::new();
    }
    let mut output = subject.to_vec();
    // Clockwise on a y-down screen, the inside is to the right of each edge.
    let sign = if signed_area(clip) >= 0. { 1. } else { -1. };
    for i in 0..clip.len() {
        if output.is_empty() {
            break;
        }
        let a = clip[i];
        let b = clip[(i + 1) % clip.len()];
        if degenerate(a, b) {
            continue;
        }
        let inside = |p: P| sign * ((b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)) >= 0.;
        let cross = |p: P, q: P| {
            let (dx, dy) = (q.0 - p.0, q.1 - p.1);
            let (ex, ey) = (b.0 - a.0, b.1 - a.1);
            let denom = dx * ey - dy * ex;
            if denom.abs() < 1e-9 {
                return p;
            }
            let t = ((a.0 - p.0) * ey - (a.1 - p.1) * ex) / denom;
            (p.0 + dx * t, p.1 + dy * t)
        };
        let input = std::mem::take(&mut output);
        for j in 0..input.len() {
            let current = input[j];
            let previous = input[(j + input.len() - 1) % input.len()];
            match (inside(previous), inside(current)) {
                (true, true) => output.push(current),
                (true, false) => output.push(cross(previous, current)),
                (false, true) => {
                    output.push(cross(previous, current));
                    output.push(current);
                }
                (false, false) => {}
            }
        }
    }
    output
}

/// Fills a polygon (in window pixels).
pub(crate) fn fill_polygon(window: &mut Window, points: &[P], background: impl Into<Background>) {
    if points.len() < 3 {
        return;
    }
    let points: Vec<Point<Pixels>> = points.iter().map(|&(x, y)| point(px(x), px(y))).collect();
    let mut path = PathBuilder::fill();
    path.add_polygon(&points, true);
    if let Ok(path) = path.build() {
        window.paint_path(path, background);
    }
}

/// Fills a shape made of several outlines (in window pixels); where outlines overlap an odd number of times there is a
/// hole (SVG's `fill-rule: evenodd`).
pub(crate) fn fill_even_odd(window: &mut Window, outlines: &[Vec<P>], background: impl Into<Background>) {
    let mut path = PathBuilder::fill();
    for outline in outlines.iter().filter(|outline| outline.len() >= 3) {
        let points: Vec<Point<Pixels>> = outline.iter().map(|&(x, y)| point(px(x), px(y))).collect();
        path.add_polygon(&points, true);
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, background);
    }
}

/// Fills a polygon cut to the inside of each convex polygon of `clips` (in window pixels).
pub(crate) fn fill_clipped(window: &mut Window, points: &[P], clips: &[&[P]], background: impl Into<Background>) {
    let mut shape = points.to_vec();
    for clip in clips {
        shape = clip_convex(&shape, clip);
    }
    fill_polygon(window, &shape, background);
}

/// CSS's `radial-gradient`: `stops` (offsets from 0 at `center` to 1 on the ellipse `rx` × `ry`, turned `rotation`
/// radians), drawn inside `shape` (the element it is the background of, convex) and cut to each of `clips`. Past
/// the last stop, the shape takes the last stop's color. The stops mix premultiplied, as CSS mixes them.
pub(crate) struct Radial<'a> {
    pub center: P,
    pub rx: f32,
    pub ry: f32,
    pub rotation: f32,
    pub stops: &'a [(f32, Hsla)],
}

impl Radial<'_> {
    /// Paints the gradient inside the convex `shape` and `clips` (in window pixels) as `bands` rings of its colors.
    pub(crate) fn paint(&self, window: &mut Window, shape: &[P], clips: &[&[P]], bands: usize) {
        for (outlines, color) in self.rings(shape, clips, bands) {
            fill_even_odd(window, &outlines, color);
        }
    }

    /// The gradient inside the convex `shape` and `clips` as `bands` rings of its colors, outermost first: the
    /// outlines of each, to fill with the even-odd rule, and its color.
    ///
    /// An opaque gradient is a disc for each band from the outermost in, each painted over the last. A translucent
    /// one cannot be: each disc over the last would be rounded again to GPUI's 8-bit path texture, and a faint
    /// gradient would drift in hue. Its rings are the bands between two ellipses, the inner one left out, so that
    /// each pixel is painted once; the inner ellipse is cut a fiftieth of a pixel inside the outlines, so that where
    /// both meet an outline their cut edges do not lie on each other.
    pub(crate) fn rings(&self, shape: &[P], clips: &[&[P]], bands: usize) -> Vec<(Vec<Vec<P>>, Rgba)> {
        let mut rings = Vec::new();
        if self.stops.is_empty() {
            return rings;
        }
        let outlines: Vec<&[P]> = clips.iter().copied().chain(std::iter::once(shape)).collect();
        let cut = |polygon: Vec<P>, outlines: &[&[P]]| {
            let mut polygon = polygon;
            for outline in outlines {
                polygon = clip_convex(&polygon, outline);
            }
            polygon
        };
        let disc = |t: f32| ellipse(self.center, self.rx * t, self.ry * t, self.rotation, 72);
        let last = self.stops[self.stops.len() - 1].0.clamp(0.001, 1.);
        let band = |k: usize| {
            let from = last * (1. - k as f32 / bands as f32);
            let to = last * (1. - (k + 1) as f32 / bands as f32);
            (from, to, gradient_at(self.stops, (from + to) / 2., Mix::Premultiplied))
        };
        let outside = gradient_at(self.stops, 1., Mix::Premultiplied);
        let mut push = |outlines: Vec<Vec<P>>, color: Rgba| {
            if outlines[0].len() >= 3 {
                rings.push((outlines, color));
            }
        };

        if self.stops.iter().all(|(_, color)| color.a >= 0.999) {
            push(vec![cut(shape.to_vec(), clips)], outside);
            for k in 0..bands {
                let (from, _, color) = band(k);
                push(vec![cut(disc(from), &outlines)], color);
            }
            return rings;
        }

        let inset: Vec<Vec<P>> = outlines.iter().map(|outline| shrink(outline, 0.02)).collect();
        let inset: Vec<&[P]> = inset.iter().map(|outline| &outline[..]).collect();
        let mut outer = cut(disc(last), &outlines);
        if outside.a > 0.002 {
            push(vec![cut(shape.to_vec(), clips), cut(disc(last), &inset)], outside);
        }
        for k in 0..bands {
            let (_, to, color) = band(k);
            let (inner, next) = if k + 1 == bands {
                (Vec::new(), Vec::new())
            } else {
                (cut(disc(to), &inset), cut(disc(to), &outlines))
            };
            if color.a > 0.002 {
                push(vec![outer, inner], color);
            }
            outer = next;
        }
        rings
    }
}

/// The convex `outline` with each point moved `by` toward its centre.
fn shrink(outline: &[P], by: f32) -> Vec<P> {
    let n = outline.len().max(1) as f32;
    let center = outline.iter().fold((0., 0.), |c, p| (c.0 + p.0 / n, c.1 + p.1 / n));
    outline
        .iter()
        .map(|&(x, y)| {
            let (dx, dy) = (x - center.0, y - center.1);
            let d = (dx * dx + dy * dy).sqrt();
            if d <= by {
                (x, y)
            } else {
                (x - dx / d * by, y - dy / d * by)
            }
        })
        .collect()
}

/// An ellipse a radial gradient spreads over: canvas's `createRadialGradient` with one center, or CSS's
/// `radial-gradient(ellipse …)`.
#[derive(Clone, Copy)]
pub(crate) struct Ellipse {
    /// Its center.
    pub center: Point<Pixels>,
    /// Its radius along its own x axis, at gradient position 1.
    pub radius_x: f32,
    /// Its radius along its own y axis, at gradient position 1.
    pub radius_y: f32,
    /// How far (radians) its x axis is turned clockwise.
    pub angle: f32,
}

impl Ellipse {
    /// A circle of `radius`.
    pub(crate) fn circle(center: Point<Pixels>, radius: f32) -> Self {
        Self {
            center,
            radius_x: radius,
            radius_y: radius,
            angle: 0.,
        }
    }

    /// The point at the fraction `r` of the radius, at `theta` around the center.
    fn at(&self, r: f32, theta: f32) -> Point<Pixels> {
        let (x, y) = (self.radius_x * r * theta.cos(), self.radius_y * r * theta.sin());
        let (sin, cos) = self.angle.sin_cos();
        point(
            self.center.x + px(x * cos - y * sin),
            self.center.y + px(x * sin + y * cos),
        )
    }
}

/// How a radial gradient is drawn: its stops, in how many rings, mixed as CSS or as a canvas mixes them, and an
/// opacity over it all (canvas's `globalAlpha`).
pub(crate) struct Gradient<'a> {
    pub stops: &'a [Stop],
    pub bands: usize,
    pub mix: Mix,
    pub alpha: f32,
}

/// A radial gradient over `ellipse`: position 0 of the gradient at the fraction `from` of the radius, position 1
/// at `to`, in rings of solid color. Inside `from` it is the first stop's color; past `to`, nothing.
pub(crate) fn radial_gradient(window: &mut Window, ellipse: Ellipse, from: f32, to: f32, gradient: Gradient) {
    let Gradient {
        stops,
        bands,
        mix,
        alpha,
    } = gradient;
    let segments = segments_for(ellipse.radius_x.max(ellipse.radius_y) * to);
    let ring = |r: f32| -> Vec<Point<Pixels>> {
        (0..=segments)
            .map(|i| ellipse.at(r, i as f32 / segments as f32 * 2. * PI))
            .collect()
    };
    let first = stops[0].1;
    if from > 0. && first.a * alpha > 0. {
        let mut mesh = Mesh::new();
        let outer = ring(from);
        for pair in outer.windows(2) {
            mesh.triangle(ellipse.center, pair[0], pair[1]);
        }
        mesh.paint(window, faded(first, alpha));
    }
    let mut inner = (from > 0.).then(|| ring(from));
    for band in 0..bands {
        let r = from + (to - from) * (band + 1) as f32 / bands as f32;
        let outer = ring(r);
        let color = gradient_at(stops, (band as f32 + 0.5) / bands as f32, mix);
        if color.a * alpha > 0.002 {
            let mut mesh = Mesh::new();
            match &inner {
                Some(inner) => {
                    for i in 0..segments {
                        mesh.triangle(inner[i], outer[i], outer[i + 1]);
                        mesh.triangle(inner[i], outer[i + 1], inner[i + 1]);
                    }
                }
                None => {
                    for pair in outer.windows(2) {
                        mesh.triangle(ellipse.center, pair[0], pair[1]);
                    }
                }
            }
            mesh.paint(window, faded(color, alpha));
        }
        inner = Some(outer);
    }
}

/// A line along a canvas linear gradient, with round ends when `round`: it goes from `from` to `to`, which are at
/// the positions `span` of the gradient, in `pieces` pieces of solid color, with `alpha` over it all.
#[allow(clippy::too_many_arguments)]
pub(crate) fn gradient_line(
    window: &mut Window,
    (from, to): (Point<Pixels>, Point<Pixels>),
    span: (f32, f32),
    width: f32,
    stops: &[Stop],
    pieces: usize,
    round: bool,
    alpha: f32,
) {
    let at = |t: f32| point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
    for piece in 0..pieces {
        let (t0, t1) = (piece as f32 / pieces as f32, (piece + 1) as f32 / pieces as f32);
        let color = gradient_at(stops, span.0 + (span.1 - span.0) * (t0 + t1) / 2., Mix::Straight);
        if color.a * alpha <= 0.002 {
            continue;
        }
        let mut mesh = Mesh::new();
        mesh.line(at(t0), at(t1), width, false);
        let half = width / 2.;
        if round && piece == 0 {
            let (dx, dy) = (f32::from(to.x - from.x), f32::from(to.y - from.y));
            mesh.half_disc(from, half, dx.atan2(-dy), 1.);
        }
        if round && piece + 1 == pieces {
            let (dx, dy) = (f32::from(to.x - from.x), f32::from(to.y - from.y));
            mesh.half_disc(to, half, dx.atan2(-dy), -1.);
        }
        mesh.paint(window, faded(color, alpha));
    }
}

/// framer-motion's keyframes: the value at `progress` (0 to 1) of moving through `values`, reached at `times`
/// (spaced evenly when `None`), each step along `easing`.
pub(crate) fn keyframes(values: &[f32], times: Option<&[f32]>, easing: Easing, progress: f32) -> f32 {
    let last = values.len() - 1;
    if last == 0 {
        return values[0];
    }
    let progress = progress.clamp(0., 1.);
    let time = |i: usize| times.map_or(i as f32 / last as f32, |times| times[i]);
    let index = (1..=last).find(|&i| progress <= time(i)).unwrap_or(last);
    let (t0, t1) = (time(index - 1), time(index));
    let k = if t1 > t0 { (progress - t0) / (t1 - t0) } else { 1. };
    values[index - 1] + (values[index] - values[index - 1]) * easing.apply(k)
}

/// The size of a BMP's headers: the file's, and a `BITMAPV4HEADER`.
pub(crate) const BMP_HEADER: usize = 14 + 108;

/// Starts a 32-bit BMP of `width` × `height` pixels in `out` and gives its pixels, all transparent: from the top row
/// down, each pixel its blue, green, red and alpha bytes, the colors not premultiplied by the alpha.
pub(crate) fn bmp(out: &mut Vec<u8>, width: usize, height: usize) -> &mut [u8] {
    let data = width * height * 4;
    out.clear();
    out.reserve(BMP_HEADER + data);
    out.extend(b"BM");
    out.extend(((BMP_HEADER + data) as u32).to_le_bytes());
    out.extend([0; 4]);
    out.extend((BMP_HEADER as u32).to_le_bytes());
    out.extend(108u32.to_le_bytes());
    out.extend((width as i32).to_le_bytes());
    // A negative height: the rows go from the top down.
    out.extend((-(height as i32)).to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    // BI_BITFIELDS, so that the masks below give the alpha channel.
    out.extend(3u32.to_le_bytes());
    out.extend((data as u32).to_le_bytes());
    out.extend(2835u32.to_le_bytes());
    out.extend(2835u32.to_le_bytes());
    out.extend([0; 8]);
    for mask in [0x00ff_0000u32, 0x0000_ff00, 0x0000_00ff, 0xff00_0000] {
        out.extend(mask.to_le_bytes());
    }
    out.extend(b"BGRs");
    out.extend([0; 48]);
    out.resize(BMP_HEADER + data, 0);
    &mut out[BMP_HEADER..]
}

/// The picture of a BMP that [`bmp`] made, for `window.paint_image`.
pub(crate) fn bmp_image(bytes: Vec<u8>, cx: &App) -> Option<Arc<RenderImage>> {
    Image::from_bytes(ImageFormat::BMP, bytes)
        .to_image_data(cx.svg_renderer())
        .ok()
}

/// The picture of an SVG document, at the size its `width` and `height` give in pixels, in the straight BGRA that
/// GPUI draws.
pub(crate) fn svg_image(svg: &str, cx: &App) -> Option<Arc<RenderImage>> {
    let renderer = cx.svg_renderer();
    let parsed = renderer.parse_svg(svg.as_bytes()).ok()?;
    // GPUI rasterizes an SVG at `SMOOTH_SVG_SCALE_FACTOR` times the scale asked for: ask for one pixel per unit.
    renderer
        .render_parsed(&parsed, SvgSize::ScaleFactor(1. / SMOOTH_SVG_SCALE_FACTOR))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mulberry32_matches_javascript() {
        // mulberry32(7) in JavaScript.
        let mut next = mulberry32(7);
        for expected in [0.011_704_753, 0.061_958_257, 0.976_907_6] {
            assert!((next() as f32 - expected).abs() < 1e-6);
        }
    }

    #[test]
    fn clipping_keeps_the_overlap_either_way_round() {
        let square = rounded_rect(0., 0., 10., 10., [0.; 4]);
        let shifted = rounded_rect(5., 5., 10., 10., [0.; 4]);
        let overlap = clip_convex(&shifted, &square);
        assert!((signed_area(&overlap) / 2. - 25.).abs() < 1e-3);
        let reversed: Vec<P> = square.iter().rev().copied().collect();
        let overlap = clip_convex(&shifted, &reversed);
        assert!((signed_area(&overlap) / 2. - 25.).abs() < 1e-3);
        assert!(clip_convex(&shifted, &square[..2]).is_empty());
    }

    #[test]
    fn keyframes_pass_through_each_value_at_its_time() {
        let values = [0., 0., -6.5, -4.55, 1.5, 0.];
        let times = [0., 0.22, 0.48, 0.70, 0.88, 1.];
        for (value, time) in values.iter().zip(times) {
            let at = keyframes(&values, Some(&times), Easing::EASE_IN_OUT, time);
            assert!((at - value).abs() < 1e-4, "{time}: {at}");
        }
        // Halfway between two keyframes, an ease-in-out step is halfway between their values.
        let mid = keyframes(&[0., 10.], None, Easing::EASE_IN_OUT, 0.5);
        assert!((mid - 5.).abs() < 1e-2);
    }

    #[test]
    fn gradients_hold_their_ends_and_mix_between_stops() {
        let stops = [
            (0., rgba(0xff0000, 1.)),
            (0.5, rgba(0x00ff00, 1.)),
            (1., rgba(0x0000ff, 0.)),
        ];
        assert_eq!(gradient_at(&stops, -1., Mix::Straight).r, 1.);
        let quarter = gradient_at(&stops, 0.25, Mix::Straight);
        assert!((quarter.r - 0.5).abs() < 1e-5 && (quarter.g - 0.5).abs() < 1e-5);
        // Toward a transparent stop, a premultiplied mix keeps the color; a plain one moves to the stop's channels.
        let fading = gradient_at(&stops, 0.75, Mix::Premultiplied);
        assert!((fading.g - 1.).abs() < 1e-5 && (fading.a - 0.5).abs() < 1e-5);
        assert!((gradient_at(&stops, 0.75, Mix::Straight).g - 0.5).abs() < 1e-5);
    }
}
