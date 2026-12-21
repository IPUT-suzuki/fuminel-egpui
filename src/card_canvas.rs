//! Drawing the cards group's components share, for what GPUI's elements cannot draw: CSS's 3D transforms seen
//! through a `perspective`, radial gradients, shapes clipped to rounded corners, turned text, and the bounds an
//! element was laid out at.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use web_time::{Duration, Instant};

use gpui::{
    App, Background, Bounds, ContentMask, Corners, ElementId, Font, FontWeight, Hsla, ImageCacheError, ImageId,
    ImageSource, ImgResourceLoader, IntoElement, PathBuilder, Pixels, Point, RenderImage, Rgba, SharedString, Styled,
    TextRun, Window, canvas, point, px, size,
};

use crate::canvas_2d::{Mix, gradient_at};
pub(crate) use crate::canvas_2d::{
    Radial, clip_convex, degenerate, ellipse, fill_clipped, fill_even_odd, fill_polygon as fill, hex, hexa,
    rounded_rect, signed_area,
};
pub(crate) use crate::svg_path::{cubic, quadratic};
use crate::text::TrackedLine;
use crate::theme::ActiveTheme;

/// A key for a piece of state of the component `id`.
pub(crate) fn key(id: &ElementId, name: &'static str) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), name.into())
}

/// A key for a piece of state of the component `id` that there is one of per `index`.
pub(crate) fn indexed_key(id: &ElementId, name: &'static str, index: usize) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), format!("{name}-{index}").into())
}

/// A flag of the component kept between frames (hovered, pressed), and the setter to call from its listeners.
pub(crate) fn flag(window: &mut Window, cx: &mut App, key: ElementId) -> (bool, Flag) {
    let state = window.use_keyed_state(key, cx, |_, _| false);
    (*state.read(cx), Flag(state))
}

/// Sets a [`flag`].
#[derive(Clone)]
pub(crate) struct Flag(gpui::Entity<bool>);

impl Flag {
    pub fn set(&self, value: bool, cx: &mut App) {
        self.0.update(cx, |flag, cx| {
            if *flag != value {
                *flag = value;
                cx.notify();
            }
        });
    }
}

/* ---------------------------------- Colors ---------------------------------- */

/* --------------------------------- Polygons --------------------------------- */

/// A point of a polygon, in window pixels.
pub(crate) type P2 = crate::canvas_2d::P;

/// A rectangle `w` × `h` centered on `center`, turned `rotation` radians clockwise, with CSS's `border-radius`
/// (each corner's radius is clamped so that two never overlap).
pub(crate) fn turned_rounded_rect(center: P2, w: f32, h: f32, radius: f32, rotation: f32) -> Vec<P2> {
    let (sin, cos) = rotation.sin_cos();
    rounded_rect(-w / 2., -h / 2., w, h, [radius; 4])
        .into_iter()
        .map(|(x, y)| (center.0 + x * cos - y * sin, center.1 + x * sin + y * cos))
        .collect()
}

/// Strokes an open or closed line.
pub(crate) fn stroke(window: &mut Window, points: &[P2], closed: bool, width: f32, color: Hsla) {
    if points.len() < 2 {
        return;
    }
    let points: Vec<Point<Pixels>> = points.iter().map(|&(x, y)| point(px(x), px(y))).collect();
    let mut path = PathBuilder::stroke(px(width));
    path.add_polygon(&points, closed);
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// Strokes a line with round caps and joins (SVG's `stroke-linecap: round` and `stroke-linejoin: round`), for
/// opaque colors.
pub(crate) fn stroke_round(window: &mut Window, points: &[P2], width: f32, color: Hsla) {
    stroke(window, points, false, width, color);
    for &p in points {
        fill(window, &ellipse(p, width / 2., width / 2., 0., 16), color);
    }
}

/// `points` (in an SVG's `viewBox` units) scaled by `scale` and moved to `origin`.
pub(crate) fn place(points: &[P2], origin: P2, scale: f32) -> Vec<P2> {
    points
        .iter()
        .map(|&(x, y)| (origin.0 + x * scale, origin.1 + y * scale))
        .collect()
}

/// The standard normal distribution's quantile at `p` (Abramowitz and Stegun 26.2.23, within 4.5e-4).
fn normal_quantile(p: f32) -> f32 {
    let q = p.min(1. - p).clamp(1e-6, 0.5);
    let t = (-2. * q.ln()).sqrt();
    let x = t
        - (2.515517 + 0.802853 * t + 0.010328 * t * t) / (1. + 1.432788 * t + 0.189269 * t * t + 0.001308 * t * t * t);
    if p < 0.5 { -x } else { x }
}

/// The faint copies a CSS `box-shadow` of `blur` and `spread` is drawn as, the largest first: how much each is grown,
/// and its opacity for a shadow of opacity `alpha`. They are grown by the quantiles of the Gaussian CSS blurs with
/// (its standard deviation is half the blur). Where the `k` largest of `n` overlap, the shadow is `alpha · k / n`,
/// as the Gaussian has it, so the `k`-th is `alpha / (n - alpha · (k - 1))`.
pub(crate) fn shadow_layers(blur: f32, spread: f32, alpha: f32) -> Vec<(f32, f32)> {
    let alpha = alpha.clamp(0., 1.);
    if blur <= 0.5 {
        return vec![(spread, alpha)];
    }
    // On a light page, fewer show as rings.
    let n = 32;
    (0..n)
        .map(|i| {
            let grow = spread - blur / 2. * normal_quantile((i as f32 + 0.5) / n as f32);
            (grow, alpha / (n as f32 - alpha * i as f32))
        })
        .collect()
}

/// A CSS `box-shadow` (`offset`, `blur`, `spread`) of any shape, which `shape(inflate)` gives grown by `inflate`, as
/// [`shadow_layers`] lays it out. With `outside`, only what lies outside that convex outline is painted, as CSS
/// paints a box's shadow only outside its border box.
pub(crate) fn soft_shadow(
    window: &mut Window,
    shape: impl Fn(f32) -> Vec<P2>,
    offset: P2,
    (blur, spread): (f32, f32),
    color: Hsla,
    outside: Option<&[P2]>,
) {
    for (inflate, alpha) in shadow_layers(blur, spread, color.a) {
        let points: Vec<P2> = shape(inflate)
            .into_iter()
            .map(|(x, y)| (x + offset.0, y + offset.1))
            .collect();
        let color = Hsla { a: alpha, ..color };
        match outside {
            Some(hole) => fill_outside(window, &points, hole, color),
            None => fill(window, &points, color),
        }
    }
}

/// The part of `subject` on the inner side of the line from `a` to `b` (`inner`), or on its outer side: for a
/// clockwise outline, its inside is on the inner side of each edge.
fn clip_half(subject: &[P2], a: P2, b: P2, inner: bool) -> Vec<P2> {
    let side = |p: P2| {
        let cross = (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
        if inner { cross } else { -cross }
    };
    let mut out = Vec::with_capacity(subject.len() + 2);
    for i in 0..subject.len() {
        let (p, q) = (subject[i], subject[(i + 1) % subject.len()]);
        let (sp, sq) = (side(p), side(q));
        if sp >= 0. {
            out.push(p);
        }
        if (sp >= 0.) != (sq >= 0.) {
            let t = sp / (sp - sq);
            out.push((p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t));
        }
    }
    out
}

/// Fills the part of the convex `shape` outside the convex, clockwise `hole`, in pieces that do not overlap, as CSS
/// paints a `box-shadow` only outside its box.
pub(crate) fn fill_outside(window: &mut Window, shape: &[P2], hole: &[P2], color: Hsla) {
    let mut rest = shape.to_vec();
    for i in 0..hole.len() {
        if rest.len() < 3 {
            return;
        }
        let (a, b) = (hole[i], hole[(i + 1) % hole.len()]);
        if degenerate(a, b) {
            continue;
        }
        let outside = clip_half(&rest, a, b, false);
        if outside.len() >= 3 {
            fill(window, &outside, color);
        }
        rest = clip_half(&rest, a, b, true);
    }
}

/// The band of CSS's `linear-gradient(angle, …)` from `t0` to `t1` along the gradient line (0 at its start, 1 at its
/// end) over a `w` × `h` box with corner `radii`, clipped to the box; `None` if it misses the box.
pub(crate) fn gradient_band(w: f32, h: f32, radii: [f32; 4], angle: f32, t0: f32, t1: f32) -> Option<Vec<P2>> {
    let outline = rounded_rect(0., 0., w, h, radii);
    let (sin, cos) = angle.to_radians().sin_cos();
    let (direction, across) = ((sin, -cos), (cos, sin));
    let length = (w * sin).abs() + (h * cos).abs();
    let (center, big) = ((w / 2., h / 2.), w + h);
    let along = |t: f32| {
        let d = (t - 0.5) * length;
        (center.0 + direction.0 * d, center.1 + direction.1 * d)
    };
    let (a, b) = (along(t0), along(t1));
    let quad = [
        (a.0 - across.0 * big, a.1 - across.1 * big),
        (a.0 + across.0 * big, a.1 + across.1 * big),
        (b.0 + across.0 * big, b.1 + across.1 * big),
        (b.0 - across.0 * big, b.1 - across.1 * big),
    ];
    let clipped = clip_convex(&quad, &outline);
    (clipped.len() >= 3).then_some(clipped)
}

/// CSS's `linear-gradient(angle, stops)` over a `w` × `h` box with corner `radii`, as `strips` bands of one color
/// each, a little wider than their share so that no seam shows between them.
pub(crate) fn gradient_strips(
    w: f32,
    h: f32,
    radii: [f32; 4],
    angle: f32,
    stops: &[(f32, Hsla)],
    strips: usize,
) -> Vec<(Vec<P2>, Hsla)> {
    let (sin, cos) = angle.to_radians().sin_cos();
    let length = ((w * sin).abs() + (h * cos).abs()).max(1.);
    let pad = 0.3 / length;
    (0..strips)
        .filter_map(|i| {
            let (t0, t1) = (i as f32 / strips as f32, (i + 1) as f32 / strips as f32);
            let from = if i == 0 { -1. } else { t0 - pad };
            let to = if i + 1 == strips { 2. } else { t1 + pad };
            let band = gradient_band(w, h, radii, angle, from, to)?;
            Some((band, gradient_at(stops, (t0 + t1) / 2., Mix::Premultiplied).into()))
        })
        .collect()
}

/// GPUI's two-color `linear_gradient` that, on a path whose bounding box is `bounds` (`x`, `y`, `w`, `h`), runs along
/// the unit direction `d` from `from` to `to`: the distances along `d` of its two stops from the box's centre. Gives
/// the angle and the two stops' percentages to pass.
///
/// GPUI turns its angle into a direction, squeezes it by the box's aspect ratio, and counts its percentages across
/// the box's long side when the direction is nearer that axis, and across its short side otherwise.
fn gpui_gradient((_, _, w, h): (f32, f32, f32, f32), d: P2, from: f32, to: f32) -> (f32, f32, f32) {
    let unsqueezed = if w > h { (d.0, d.1 * w / h) } else { (d.0 * h / w, d.1) };
    let angle = (unsqueezed.1.atan2(unsqueezed.0).to_degrees() + 90.).rem_euclid(360.);
    let side = if d.0.abs() > d.1.abs() { w } else { h };
    (angle, (from + side / 2.) / side, (to + side / 2.) / side)
}

/// CSS's `linear-gradient(angle, stops)` over the box `bounds`, painted where it lies inside the convex `outline`:
/// one path for each two neighbouring stops, filled with GPUI's two-color gradient.
///
/// Each path also holds two specks too small to cover a sample at the box's corners, so that all of them have the
/// box as their bounding box. Each is then drawn right after the one before it, with nothing GPUI orders between
/// them, into one multisampled texture, where the edge two of them share shows no seam.
pub(crate) fn paint_linear_gradient(
    window: &mut Window,
    outline: &[P2],
    bounds: (f32, f32, f32, f32),
    angle: f32,
    stops: &[(f32, Hsla)],
) {
    let (x, y, w, h) = bounds;
    if w <= 0. || h <= 0. || stops.is_empty() {
        return;
    }
    let (sin, cos) = angle.to_radians().sin_cos();
    let mut d = (sin, -cos);
    // At 45° GPUI's choice of side is a tie; turn the line a twentieth of a degree to settle it.
    if (d.0.abs() - d.1.abs()).abs() < 1e-3 {
        let turn = 0.05_f32.to_radians() * d.0.signum() * d.1.signum();
        let (s, c) = turn.sin_cos();
        d = (d.0 * c - d.1 * s, d.0 * s + d.1 * c);
    }
    let length = (w * d.0).abs() + (h * d.1).abs();
    let center = (x + w / 2., y + h / 2.);
    let along = |t: f32| (t - 0.5) * length;
    let at = |t: f32| (center.0 + d.0 * along(t), center.1 + d.1 * along(t));
    let across = (-d.1, d.0);
    let rect = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
    let area = clip_convex(outline, &rect);
    let speck = 0.02;
    let specks = [
        [(x, y), (x + speck, y), (x, y + speck)],
        [(x + w, y + h), (x + w - speck, y + h), (x + w, y + h - speck)],
    ];
    let mut pairs: Vec<((f32, Hsla), (f32, Hsla))> = stops.windows(2).map(|p| (p[0], p[1])).collect();
    if pairs.is_empty() {
        pairs.push((stops[0], (stops[0].0 + 1., stops[0].1)));
    }
    let last = pairs.len() - 1;
    for (i, ((t0, c0), (t1, c1))) in pairs.into_iter().enumerate() {
        let mut piece = area.clone();
        if i > 0 {
            let a = at(t0);
            piece = clip_half(&piece, a, (a.0 + across.0, a.1 + across.1), false);
        }
        if i < last {
            let b = at(t1);
            piece = clip_half(&piece, b, (b.0 + across.0, b.1 + across.1), true);
        }
        if piece.len() < 3 {
            continue;
        }
        let (angle, p0, p1) = gpui_gradient(bounds, d, along(t0), along(t1.max(t0 + 1e-4)));
        let mut path = PathBuilder::fill();
        for polygon in std::iter::once(&piece[..]).chain(specks.iter().map(|s| &s[..])) {
            let points: Vec<Point<Pixels>> = polygon.iter().map(|&(x, y)| point(px(x), px(y))).collect();
            path.add_polygon(&points, true);
        }
        if let Ok(path) = path.build() {
            window.paint_path(
                path,
                gpui::linear_gradient(angle, gpui::linear_color_stop(c0, p0), gpui::linear_color_stop(c1, p1)),
            );
        }
    }
}

/// CSS's `repeating-linear-gradient(angle, a 0 split, b split period)`: the bands of `b`, over a `w` × `h` box
/// whose base is filled with `a`.
pub(crate) fn repeating_bands(w: f32, h: f32, radii: [f32; 4], angle: f32, split: f32, period: f32) -> Vec<Vec<P2>> {
    let (sin, cos) = angle.to_radians().sin_cos();
    let length = ((w * sin).abs() + (h * cos).abs()).max(1.);
    let mut bands = Vec::new();
    let mut d = 0.;
    while d < length {
        if let Some(band) = gradient_band(
            w,
            h,
            radii,
            angle,
            (d + split) / length,
            ((d + period) / length).min(1.),
        ) {
            bands.push(band);
        }
        d += period;
    }
    bands
}

/* ------------------------------ Radial gradients ----------------------------- */

/// CSS's `radial-gradient(<r>px circle at <center>, <color>, transparent <fade>%)`.
pub(crate) fn paint_glow(window: &mut Window, center: P2, radius: f32, color: Hsla, fade: f32, clips: &[&[P2]]) {
    let stops = [(0., color), (fade, color.alpha(0.))];
    let shape = rounded_rect(center.0 - radius, center.1 - radius, radius * 2., radius * 2., [0.; 4]);
    Radial {
        center,
        rx: radius,
        ry: radius,
        rotation: 0.,
        stops: &stops,
    }
    .paint(window, &shape, clips, 28);
}

/* ------------------------------------ Text ----------------------------------- */

/// Where a line of text is placed against its origin.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Align {
    /// The origin is the start of the line.
    Start,
    /// The origin is the middle of the line.
    Center,
    /// The origin is the end of the line.
    End,
}

/// A line of text for [`paint_text`].
#[derive(Clone)]
pub(crate) struct Text {
    pub text: SharedString,
    pub family: SharedString,
    pub weight: FontWeight,
    pub size: f32,
    pub color: Hsla,
    pub align: Align,
}

/// Paints one line of text with the middle of its height at `origin.1`. Returns its width.
pub(crate) fn paint_text(window: &mut Window, cx: &mut App, text: &Text, origin: P2) -> f32 {
    if text.text.is_empty() || text.size < 0.5 || text.color.a <= 0.002 {
        return 0.;
    }
    let font = Font {
        weight: text.weight,
        ..gpui::font(text.family.clone())
    };
    let run = TextRun {
        len: text.text.len(),
        font,
        color: text.color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(text.text.clone(), px(text.size), &[run], None);
    let width = f32::from(line.width);
    let line_height = text.size * 1.25;
    let x = match text.align {
        Align::Start => origin.0,
        Align::Center => origin.0 - width / 2.,
        Align::End => origin.0 - width,
    };
    let _ = line.paint(
        point(px(x), px(origin.1 - line_height / 2.)),
        px(line_height),
        gpui::TextAlign::Left,
        None,
        window,
        cx,
    );
    width
}

/// How [`paint_spaced`] and [`text_picture`] set a line of text, which GPUI's own text cannot space out or turn.
#[derive(Clone, Copy)]
pub(crate) struct Lettering {
    /// CSS's `letter-spacing`, in em.
    pub spacing: f32,
    /// CSS's `line-height`, as a ratio of the size.
    pub line_height: f32,
}

impl Lettering {
    /// No `letter-spacing`, at CSS's `line-height: normal` of about 1.25.
    pub(crate) const PLAIN: Self = Self {
        spacing: 0.,
        line_height: 1.25,
    };
}

/// The length `text` takes with `lettering`'s spacing, as CSS adds `letter-spacing` after each letter.
pub(crate) fn lettered_width(window: &mut Window, text: &Text, lettering: Lettering) -> f32 {
    text_width(window, text) + lettering.spacing * text.size * text.text.chars().count() as f32
}

/// `text` cut short with an ellipsis to fit in `max` with `lettering`'s spacing (CSS's `text-overflow: ellipsis`).
pub(crate) fn truncate_lettered(window: &mut Window, mut text: Text, lettering: Lettering, max: f32) -> Text {
    if lettered_width(window, &text, lettering) <= max {
        return text;
    }
    let full: Vec<char> = text.text.chars().collect();
    for keep in (0..full.len()).rev() {
        // CSS's ellipsis takes the place of the letters it hides, without trimming a space before it.
        let cut: String = full[..keep].iter().collect::<String>() + "…";
        text.text = cut.into();
        if lettered_width(window, &text, lettering) <= max {
            break;
        }
    }
    text
}

/// The picture at `source` (a web address or a path of the app's assets), as `img` loads it: `None` while it loads.
pub(crate) fn load_picture(
    source: &SharedString,
    window: &mut Window,
    cx: &mut App,
) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
    match ImageSource::from(source.clone()) {
        ImageSource::Resource(resource) => window.use_asset::<ImgResourceLoader>(&resource, cx),
        _ => None,
    }
}

/// `picture` filling its box as CSS's `object-fit: cover` does, with the box's corners rounded to `radii` (top-left,
/// top-right, bottom-right, bottom-left). GPUI's `img` rounds the corners of the whole scaled picture, which reach
/// past the box. Here the scaled picture is painted in bands that leave out a square at each round corner, and each
/// square is a small picture cut from it, painted with its round corner.
///
/// The cut squares are dropped from GPUI's atlas a second after they were last painted, so the element must not be in
/// a view whose last frame GPUI paints again without painting it (`AnyView::cached`).
pub(crate) fn cover_picture(picture: Arc<RenderImage>, radii: [f32; 4]) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| paint_cover(window, &picture, bounds, radii),
    )
    .absolute()
    .inset_0()
}

fn paint_cover(window: &mut Window, picture: &Arc<RenderImage>, bounds: Bounds<Pixels>, radii: [f32; 4]) {
    let picture_size = picture.size(0);
    let (pw, ph) = (u32::from(picture_size.width), u32::from(picture_size.height));
    let (x, y) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    if pw == 0 || ph == 0 || w <= 0. || h <= 0. {
        return;
    }
    let k = (w / pw as f32).max(h / ph as f32);
    let cover = (x + (w - pw as f32 * k) / 2., y + (h - ph as f32 * k) / 2.);
    let cover_bounds = Bounds::new(
        point(px(cover.0), px(cover.1)),
        size(px(pw as f32 * k), px(ph as f32 * k)),
    );
    let [tl, tr, br, bl] = radii.map(|r| r.clamp(0., w.min(h) / 2.));

    let mut edges = vec![y, y + tl, y + tr, y + h - bl, y + h - br, y + h];
    edges.sort_by(f32::total_cmp);
    edges.dedup();
    for band in edges.windows(2) {
        let (top, bottom) = (band[0], band[1]);
        let middle = (top + bottom) / 2.;
        let side = |upper: f32, lower: f32| {
            if middle < y + upper {
                upper
            } else if middle > y + h - lower {
                lower
            } else {
                0.
            }
        };
        let (left, right) = (side(tl, bl), side(tr, br));
        let band = Bounds::new(
            point(px(x + left), px(top)),
            size(px(w - left - right), px(bottom - top)),
        );
        window.with_content_mask(Some(ContentMask { bounds: band }), |window| {
            window
                .paint_image(
                    cover_bounds,
                    cover_bounds,
                    Corners::default(),
                    picture.clone(),
                    0,
                    false,
                )
                .ok();
        });
    }

    // Each square is painted bigger on its two inner sides and clipped to its place, so that its inner edges are cut
    // as the bands' are, with no blended pixels between them. GPUI rounds an image's corner only in the quarter of
    // the image around it, so the painted square is twice the radius, as far as the box goes.
    let squares = [
        (tl, (x, y), (false, false)),
        (tr, (x + w - tr, y), (true, false)),
        (br, (x + w - br, y + h - br), (true, true)),
        (bl, (x, y + h - bl), (false, true)),
    ];
    for (corner, (r, (sx, sy), (right, bottom))) in squares.into_iter().enumerate() {
        if r <= 0. {
            continue;
        }
        let place = Bounds::new(point(px(sx), px(sy)), size(px(r), px(r)));
        let (pw_, ph_) = ((2. * r + 2.).min(w), (2. * r + 2.).min(h));
        let painted = (
            if right { sx + r - pw_ } else { sx },
            if bottom { sy + r - ph_ } else { sy },
            pw_,
            ph_,
        );
        let from = |at: f32, start: f32, length: u32| ((at - start) / k).round().clamp(0., length as f32) as u32;
        let (x0, y0) = (from(painted.0, cover.0, pw), from(painted.1, cover.1, ph));
        let (x1, y1) = (
            from(painted.0 + painted.2, cover.0, pw).max(x0 + 1).min(pw),
            from(painted.1 + painted.3, cover.1, ph).max(y0 + 1).min(ph),
        );
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let Some(cut) = corner_cut(picture, [x0, y0, x1 - x0, y1 - y0], window) else {
            continue;
        };
        let mut corners = Corners::default();
        *[
            &mut corners.top_left,
            &mut corners.top_right,
            &mut corners.bottom_right,
            &mut corners.bottom_left,
        ][corner] = px(r);
        let painted = Bounds::new(point(px(painted.0), px(painted.1)), size(px(painted.2), px(painted.3)));
        window.with_content_mask(Some(ContentMask { bounds: place }), |window| {
            window.paint_image(painted, painted, corners, cut, 0, false).ok();
        });
    }
}

/// Cut squares by their picture and their place in it, with when each was last painted.
type CornerCuts = HashMap<(ImageId, [u32; 4]), (Arc<RenderImage>, Instant)>;

thread_local! {
    static CORNER_CUTS: RefCell<CornerCuts> = RefCell::new(HashMap::new());
}

/// The part of `picture` at `[x, y, width, height]` (its own pixels), as a picture of its own. A cut that was not
/// painted for a second is in no frame on screen, and is dropped from GPUI's atlas when another is made.
fn corner_cut(picture: &Arc<RenderImage>, rect: [u32; 4], window: &mut Window) -> Option<Arc<RenderImage>> {
    CORNER_CUTS.with(|cuts| {
        let mut cuts = cuts.borrow_mut();
        let now = Instant::now();
        if let Some((cut, painted)) = cuts.get_mut(&(picture.id, rect)) {
            *painted = now;
            return Some(cut.clone());
        }
        let stale: Vec<_> = cuts
            .iter()
            .filter(|(_, (_, painted))| now.duration_since(*painted) > Duration::from_secs(1))
            .map(|(key, _)| *key)
            .collect();
        for key in stale {
            if let Some((cut, _)) = cuts.remove(&key) {
                window.drop_image(cut).ok();
            }
        }
        let cut = crate::photo::cut(picture, rect)?;
        cuts.insert((picture.id, rect), (cut.clone(), now));
        Some(cut)
    })
}

thread_local! {
    static PICTURES: RefCell<HashMap<String, Arc<RenderImage>>> = RefCell::new(HashMap::new());
}

/// The `font-family` resvg is given for `text` in `family`, `sans` being the theme's sans. resvg finds a font among
/// the system's only, so a family the app brought (Geist, JetBrains Mono, an app's own sans) falls back to the system's,
/// with names Linux has too. A text with Chinese or Japanese in it asks first for a family that has all of it in one
/// weight: resvg sets a letter missing from the font in the first face that has it, of any weight.
fn svg_families(text: &str, family: &str, sans: &str) -> String {
    const SANS: &str = "'Helvetica Neue', Helvetica, Arial, 'Noto Sans', 'Liberation Sans', sans-serif";
    const CJK: &str = "'Hiragino Sans', 'Noto Sans JP', 'Noto Sans CJK JP', 'Yu Gothic UI'";
    if family == "JetBrains Mono" {
        return "'JetBrains Mono', Menlo, monospace".to_string();
    }
    if family != "Geist" && family != sans && !family.contains("Sans") {
        return format!("'{family}', serif");
    }
    if text.chars().any(|ch| ch as u32 >= 0x2e80) {
        format!("'{family}', {CJK}, {SANS}")
    } else {
        format!("'{family}', {SANS}")
    }
}

/// `text` drawn by resvg, centred in its line box `length` × `line_height`, turned `turn` degrees clockwise about its
/// centre: a picture of the turned box's bounding box, `scale` pixels to the px, with that box's size. resvg finds the
/// font among the system's, so the crate's own fonts (Geist, JetBrains Mono) fall back to the system's sans and mono.
/// The pictures are kept for the next frame.
pub(crate) fn text_picture(
    text: &Text,
    lettering: Lettering,
    length: f32,
    turn: f32,
    scale: f32,
    cx: &App,
) -> Option<(Arc<RenderImage>, (f32, f32))> {
    if text.text.is_empty() || length <= 0. {
        return None;
    }
    let thickness = text.size * lettering.line_height;
    // Quantized, so that a moving or fading line reuses a few pictures.
    let turn = (turn * 4.).round() / 4.;
    let alpha = (text.color.a * 32.).round() / 32.;
    if alpha <= 0. {
        return None;
    }
    let (sin, cos) = turn.to_radians().sin_cos();
    let (w, h) = (
        (length * cos).abs() + (thickness * sin).abs(),
        (length * sin).abs() + (thickness * cos).abs(),
    );
    let family = svg_families(&text.text, &text.family, &cx.theme().font_sans);
    let color: Rgba = text.color.opacity(1.).into();
    let escaped = text
        .text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let spacing = lettering.spacing * text.size;
    // CSS puts the spacing after each letter, the last one too, so its centred line sits half a space to the left.
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {w} {h}\">\
         <text transform=\"translate({} {}) rotate({turn})\" x=\"{}\" text-anchor=\"middle\" \
         font-family=\"{family}\" font-weight=\"{}\" font-size=\"{}\" letter-spacing=\"{spacing}\" \
         fill=\"#{:02x}{:02x}{:02x}\" fill-opacity=\"{alpha}\" dominant-baseline=\"central\">{escaped}</text></svg>",
        (w * scale).ceil(),
        (h * scale).ceil(),
        w / 2.,
        h / 2.,
        -spacing / 2.,
        text.weight.0,
        text.size,
        (color.r * 255.).round() as u8,
        (color.g * 255.).round() as u8,
        (color.b * 255.).round() as u8,
    );
    PICTURES.with(|pictures| {
        let mut pictures = pictures.borrow_mut();
        if let Some(picture) = pictures.get(&svg) {
            return Some((picture.clone(), (w, h)));
        }
        if pictures.len() > 512 {
            pictures.clear();
        }
        let picture = crate::canvas_2d::svg_image(&svg, cx)?;
        pictures.insert(svg, picture.clone());
        Some((picture, (w, h)))
    })
}

/// Paints `text` on one line whose box is centred on `center`, with `lettering`'s spacing, as
/// [`crate::text::TrackedText`] paints it. `text.align` is not used.
pub(crate) fn paint_spaced(window: &mut Window, text: &Text, lettering: Lettering, center: P2) {
    if text.text.is_empty() || text.size < 0.5 || text.color.a <= 0.002 {
        return;
    }
    let font = Font {
        weight: text.weight,
        ..gpui::font(text.family.clone())
    };
    let run = TextRun {
        len: text.text.len(),
        font,
        color: text.color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = TrackedLine::shape(
        window,
        text.text.clone(),
        px(text.size),
        run,
        px(lettering.spacing * text.size),
    );
    let (x, baseline) = (
        px(center.0) - line.width / 2.,
        px(center.1) + (line.ascent - line.descent) / 2.,
    );
    line.paint_on_baseline(point(x, baseline), text.color, window);
}

/// A line of `text` with `lettering`'s spacing, as wide as its parent and as tall as its line, centred.
pub(crate) fn lettered_line(text: Text, lettering: Lettering) -> impl IntoElement {
    let height = text.size * lettering.line_height;
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let center = (
                f32::from(bounds.origin.x) + f32::from(bounds.size.width) / 2.,
                f32::from(bounds.origin.y) + f32::from(bounds.size.height) / 2.,
            );
            paint_spaced(window, &text, lettering, center);
        },
    )
    .w_full()
    .h(px(height))
}

/// Paints `text` with `lettering`, its line box centred on `center` and turned `turn` degrees clockwise, as a
/// [`text_picture`].
pub(crate) fn paint_turned(window: &mut Window, cx: &App, text: &Text, lettering: Lettering, center: P2, turn: f32) {
    let length = lettered_width(window, text, lettering);
    let scale = window.scale_factor();
    if let Some((picture, (w, h))) = text_picture(text, lettering, length, turn, scale, cx) {
        let bounds = Bounds::new(
            point(px(center.0 - w / 2.), px(center.1 - h / 2.)),
            gpui::size(px(w), px(h)),
        );
        let _ = window.paint_image(bounds, bounds, Corners::default(), picture, 0, false);
    }
}

/// The width `text` takes.
pub(crate) fn text_width(window: &mut Window, text: &Text) -> f32 {
    if text.text.is_empty() {
        return 0.;
    }
    let font = Font {
        weight: text.weight,
        ..gpui::font(text.family.clone())
    };
    let run = TextRun {
        len: text.text.len(),
        font,
        color: text.color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(text.text.clone(), px(text.size), &[run], None);
    f32::from(line.width)
}

/// `text` cut short with an ellipsis to fit in `max` (CSS's `truncate`).
pub(crate) fn truncate(window: &mut Window, mut text: Text, max: f32) -> Text {
    if text_width(window, &text) <= max {
        return text;
    }
    let full: Vec<char> = text.text.chars().collect();
    for keep in (0..full.len()).rev() {
        let cut: String = full[..keep].iter().collect::<String>().trim_end().to_string() + "…";
        text.text = cut.into();
        if text_width(window, &text) <= max {
            break;
        }
    }
    text
}

/// Paints one of Lucide's icons `size` px square centered on `center`, turned `rotation` radians clockwise.
pub(crate) fn paint_icon(
    window: &mut Window,
    cx: &App,
    name: crate::IconName,
    center: P2,
    size: f32,
    rotation: f32,
    color: Hsla,
) {
    let bounds = Bounds::new(
        point(px(center.0 - size / 2.), px(center.1 - size / 2.)),
        gpui::size(px(size), px(size)),
    );
    let middle = point(px(center.0), px(center.1)).scale(window.scale_factor());
    let transformation = gpui::TransformationMatrix::unit()
        .translate(middle)
        .rotate(gpui::Radians(rotation))
        .translate(-middle);
    let path: SharedString = format!("{}icons/{}.svg", crate::assets::PREFIX, name.file_name()).into();
    let _ = window.paint_svg(bounds, path, None, transformation, color, cx);
}

/* ------------------------------------- 3D ------------------------------------- */

/// A point in 3D: x to the right, y down and z toward the viewer, as CSS's 3D transforms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct V3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub(crate) const fn v3(x: f32, y: f32, z: f32) -> V3 {
    V3 { x, y, z }
}

/// An affine 3D transform, as a CSS `transform`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Transform3 {
    m: [[f32; 4]; 3],
}

impl Transform3 {
    /// No change.
    pub const IDENTITY: Self = Self {
        m: [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]],
    };

    fn mul(self, o: Self) -> Self {
        let a = self.m;
        let b = o.m;
        let mut m = [[0.; 4]; 3];
        for (i, row) in m.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j] + if j == 3 { a[i][3] } else { 0. };
            }
        }
        Self { m }
    }

    /// This, then `child` inside it: CSS's transform of an element inside one transformed by this, or the next
    /// function of a `transform` list.
    pub fn then(self, child: Self) -> Self {
        self.mul(child)
    }

    /// `translate3d(x, y, z)`
    pub fn translate(self, x: f32, y: f32, z: f32) -> Self {
        self.mul(Self {
            m: [[1., 0., 0., x], [0., 1., 0., y], [0., 0., 1., z]],
        })
    }

    /// `rotateX(degrees)`
    pub fn rotate_x(self, degrees: f32) -> Self {
        let (s, c) = degrees.to_radians().sin_cos();
        self.mul(Self {
            m: [[1., 0., 0., 0.], [0., c, -s, 0.], [0., s, c, 0.]],
        })
    }

    /// `rotateY(degrees)`
    pub fn rotate_y(self, degrees: f32) -> Self {
        let (s, c) = degrees.to_radians().sin_cos();
        self.mul(Self {
            m: [[c, 0., s, 0.], [0., 1., 0., 0.], [-s, 0., c, 0.]],
        })
    }

    /// `scale(s)`
    pub fn scale(self, s: f32) -> Self {
        self.mul(Self {
            m: [[s, 0., 0., 0.], [0., s, 0., 0.], [0., 0., s, 0.]],
        })
    }

    /// Where this puts `p`.
    pub fn apply(&self, p: V3) -> V3 {
        let m = &self.m;
        v3(
            m[0][0] * p.x + m[0][1] * p.y + m[0][2] * p.z + m[0][3],
            m[1][0] * p.x + m[1][1] * p.y + m[1][2] * p.z + m[1][3],
            m[2][0] * p.x + m[2][1] * p.y + m[2][2] * p.z + m[2][3],
        )
    }
}

/// CSS's `perspective` of an element at `offset` on the screen, with its `perspective-origin` at `origin` (in its
/// own coordinates): what is drawn inside it is seen from `distance` in front of that point.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Camera {
    pub offset: P2,
    pub origin: P2,
    pub distance: f32,
}

impl Camera {
    /// Where `p` (in the perspective element's coordinates) is drawn on the screen.
    pub fn project(&self, p: V3) -> P2 {
        let w = self.distance / (self.distance - p.z).max(1.);
        (
            self.offset.0 + self.origin.0 + (p.x - self.origin.0) * w,
            self.offset.1 + self.origin.1 + (p.y - self.origin.1) * w,
        )
    }

    /// How much larger a length at `p` is drawn than it is.
    pub fn scale_at(&self, p: V3) -> f32 {
        self.distance / (self.distance - p.z).max(1.)
    }
}

/// A shape drawn in 3D.
enum Shape {
    Polygon(Vec<P2>, Background),
    /// Outlines filled together with the even-odd rule, so that one inside another is a hole.
    Polygons(Vec<Vec<P2>>, Background),
    Line(Vec<P2>, f32, Hsla, bool),
    /// A line of text, with its letters spaced out when it has a [`Lettering`].
    Text(Text, P2, Option<Lettering>),
    /// A picture drawn upright in the box around the points.
    Picture(Arc<RenderImage>, Vec<P2>),
}

/// The faces drawn at one depth, in the order they were added, and the corners of the plane they lie in.
struct Group {
    depth: f32,
    corners: Vec<V3>,
    shapes: Vec<Shape>,
}

/// Faces of 3D objects, drawn farthest first (CSS's `preserve-3d` in the order of depth).
pub(crate) struct Scene3 {
    pub camera: Camera,
    groups: Vec<Group>,
}

/// A rectangle laid out in 3D: `w` × `h` with its top-left corner where `transform` puts (0, 0, 0).
#[derive(Clone, Copy)]
pub(crate) struct Face {
    pub transform: Transform3,
    pub w: f32,
    pub h: f32,
    pub radii: [f32; 4],
}

impl Face {
    pub fn new(transform: Transform3, w: f32, h: f32) -> Self {
        Self {
            transform,
            w,
            h,
            radii: [0.; 4],
        }
    }

    pub fn radius(mut self, radius: f32) -> Self {
        self.radii = [radius; 4];
        self
    }

    pub fn radii(mut self, radii: [f32; 4]) -> Self {
        self.radii = radii;
        self
    }

    fn corners(&self) -> [V3; 4] {
        let t = &self.transform;
        [
            t.apply(v3(0., 0., 0.)),
            t.apply(v3(self.w, 0., 0.)),
            t.apply(v3(self.w, self.h, 0.)),
            t.apply(v3(0., self.h, 0.)),
        ]
    }
}

impl Scene3 {
    pub fn new(camera: Camera) -> Self {
        Self {
            camera,
            groups: Vec::new(),
        }
    }

    /// Whether `face` shows its front to the viewer.
    pub fn faces_viewer(&self, face: &Face) -> bool {
        let projected = face.corners().map(|c| self.camera.project(c));
        signed_area(&projected) > 0.
    }

    /// The face's outline on the screen.
    pub fn outline(&self, face: &Face) -> Vec<P2> {
        let local = rounded_rect(0., 0., face.w, face.h, face.radii);
        local
            .into_iter()
            .map(|(x, y)| self.camera.project(face.transform.apply(v3(x, y, 0.))))
            .collect()
    }

    /// Adds `face` filled with `background`: at its own depth, and only while it shows its front unless
    /// `double_sided`. Returns the group to add its decals to, if it is drawn.
    pub fn face(&mut self, face: &Face, background: impl Into<Background>, double_sided: bool) -> Option<usize> {
        let group = self.group(face, double_sided)?;
        let outline = self.outline(face);
        self.groups[group]
            .shapes
            .push(Shape::Polygon(outline, background.into()));
        Some(group)
    }

    /// Adds an empty group in the plane of `face`, at its depth, while `face` shows its front unless
    /// `double_sided`.
    pub fn group(&mut self, face: &Face, double_sided: bool) -> Option<usize> {
        if !double_sided && !self.faces_viewer(face) {
            return None;
        }
        let corners = face.corners();
        let depth = corners.iter().map(|c| c.z).sum::<f32>() / 4.;
        self.groups.push(Group {
            depth,
            corners: corners.to_vec(),
            shapes: Vec::new(),
        });
        Some(self.groups.len() - 1)
    }

    /// Where the points of `face`'s own coordinates are drawn on the screen.
    pub fn project_on(&self, face: &Face, points: &[P2]) -> Vec<P2> {
        points
            .iter()
            .map(|&(x, y)| self.camera.project(face.transform.apply(v3(x, y, 0.))))
            .collect()
    }

    /// Adds a polygon in `face`'s own coordinates on top of the faces of `group`.
    pub fn decal_local(&mut self, group: usize, face: &Face, points: &[P2], background: impl Into<Background>) {
        let outline = self.project_on(face, points);
        self.groups[group]
            .shapes
            .push(Shape::Polygon(outline, background.into()));
    }

    /// Adds `radial` (in `face`'s own coordinates) inside the convex `shape` and `clips` there, on top of the faces of
    /// `group`, as [`Radial::rings`] of it: each pixel is painted once.
    pub fn radial_local(
        &mut self,
        group: usize,
        face: &Face,
        radial: &Radial,
        shape: &[P2],
        clips: &[&[P2]],
        bands: usize,
    ) {
        for (outlines, color) in radial.rings(shape, clips, bands) {
            let outlines = outlines.iter().map(|outline| self.project_on(face, outline)).collect();
            self.groups[group].shapes.push(Shape::Polygons(outlines, color.into()));
        }
    }

    /// Adds a line through points in `face`'s own coordinates, `width` wide there, on top of the faces of `group`.
    pub fn line_local(&mut self, group: usize, face: &Face, points: &[P2], width: f32, color: Hsla, round: bool) {
        let drawn = self.project_on(face, points);
        let Some(&start) = points.first() else { return };
        let origin = self.camera.project(face.transform.apply(v3(start.0, start.1, 0.)));
        let along = |dx: f32, dy: f32| {
            let q = self
                .camera
                .project(face.transform.apply(v3(start.0 + dx, start.1 + dy, 0.)));
            ((q.0 - origin.0).powi(2) + (q.1 - origin.1).powi(2)).sqrt()
        };
        let scale = (along(1., 0.) + along(0., 1.)) / 2.;
        self.groups[group]
            .shapes
            .push(Shape::Line(drawn, width * scale, color, round));
    }

    /// Adds a polygon already on the screen on top of the faces of `group`.
    pub fn decal_screen(&mut self, group: usize, outline: Vec<P2>, background: impl Into<Background>) {
        self.groups[group]
            .shapes
            .push(Shape::Polygon(outline, background.into()));
    }

    /// Adds a line of text on top of the faces of `group`, centered on the point `at` of `face` and sized as the
    /// face is drawn there (never larger than the face's narrower drawn side allows).
    pub fn text(&mut self, group: usize, face: &Face, at: (f32, f32), text: Text) {
        self.lettered_text(group, face, at, text, None);
    }

    /// [`Scene::text`] with `lettering`'s spacing, which is sized as the text is.
    pub fn lettered_text(
        &mut self,
        group: usize,
        face: &Face,
        at: (f32, f32),
        mut text: Text,
        lettering: Option<Lettering>,
    ) {
        let p = face.transform.apply(v3(at.0, at.1, 0.));
        let origin = self.camera.project(p);
        let along = |dx: f32, dy: f32| {
            let q = self.camera.project(face.transform.apply(v3(at.0 + dx, at.1 + dy, 0.)));
            ((q.0 - origin.0).powi(2) + (q.1 - origin.1).powi(2)).sqrt()
        };
        let scale = along(1., 0.).min(along(0., 1.));
        text.size *= scale;
        self.groups[group].shapes.push(Shape::Text(text, origin, lettering));
    }

    /// Adds `picture` over the rectangle `(x, y, w, h)` of `face`'s own coordinates on top of the faces of `group`,
    /// in the box around where that rectangle is drawn: GPUI draws pictures upright, so a face turned out of the
    /// screen's plane squeezes the picture instead of slanting it.
    pub fn picture_local(
        &mut self,
        group: usize,
        face: &Face,
        (x, y, w, h): (f32, f32, f32, f32),
        picture: Arc<RenderImage>,
    ) {
        let corners = self.project_on(face, &[(x, y), (x + w, y), (x + w, y + h), (x, y + h)]);
        self.groups[group].shapes.push(Shape::Picture(picture, corners));
    }

    /// Paints every face, farthest first.
    pub fn paint(mut self, window: &mut Window, cx: &mut App) {
        self.groups
            .sort_by(|a, b| a.depth.partial_cmp(&b.depth).unwrap_or(std::cmp::Ordering::Equal));
        for group in self.groups {
            paint_shapes(window, cx, group.shapes);
        }
    }

    /// The order [`Scene3::paint_ordered`] paints the groups in.
    pub fn order(&self) -> Vec<usize> {
        let eye = v3(self.camera.origin.0, self.camera.origin.1, self.camera.distance);
        draw_order(&self.groups, eye, |group| {
            let points = group.shapes.iter().flat_map(|shape| match shape {
                Shape::Polygon(points, _) | Shape::Line(points, ..) | Shape::Picture(_, points) => points.as_slice(),
                // The outer outline holds the others.
                Shape::Polygons(outlines, _) => outlines.first().map_or(&[][..], Vec::as_slice),
                Shape::Text(..) => &[],
            });
            bounds_of(points)
        })
    }

    /// Paints every face so that a face lying wholly behind another's plane is painted first, as CSS's
    /// `preserve-3d` hides it; faces that cut through each other's planes go farthest first.
    pub fn paint_ordered(self, window: &mut Window, cx: &mut App) {
        let order = self.order();
        let mut groups: Vec<Option<Group>> = self.groups.into_iter().map(Some).collect();
        for i in order {
            if let Some(group) = groups[i].take() {
                paint_shapes(window, cx, group.shapes);
            }
        }
    }
}

fn paint_shapes(window: &mut Window, cx: &mut App, shapes: Vec<Shape>) {
    for shape in shapes {
        match shape {
            Shape::Polygon(outline, background) => fill(window, &outline, background),
            Shape::Polygons(outlines, background) => fill_even_odd(window, &outlines, background),
            Shape::Line(points, width, color, round) => {
                if round {
                    stroke_round(window, &points, width, color);
                } else {
                    stroke(window, &points, false, width, color);
                }
            }
            Shape::Text(text, origin, None) => {
                paint_text(window, cx, &text, origin);
            }
            Shape::Text(text, origin, Some(lettering)) => {
                let width = lettered_width(window, &text, lettering);
                let x = match text.align {
                    Align::Start => origin.0 + width / 2.,
                    Align::Center => origin.0,
                    Align::End => origin.0 - width / 2.,
                };
                paint_spaced(window, &text, lettering, (x, origin.1));
            }
            Shape::Picture(picture, corners) => {
                if let Some([l, t, r, b]) = bounds_of(corners.iter()) {
                    let bounds = Bounds::from_corners(point(px(l), px(t)), point(px(r), px(b)));
                    let _ = window.paint_image(bounds, bounds, Corners::default(), picture, 0, false);
                }
            }
        }
    }
}

/// The smallest box around `points`: left, top, right, bottom.
fn bounds_of<'a>(points: impl Iterator<Item = &'a P2>) -> Option<[f32; 4]> {
    points.fold(None, |bounds, &(x, y)| {
        Some(match bounds {
            None => [x, y, x, y],
            Some([l, t, r, b]) => [l.min(x), t.min(y), r.max(x), b.max(y)],
        })
    })
}

/// How far `p` is from the plane through `corners`, counted positive on the side of `eye`.
fn toward_eye(corners: &[V3], eye: V3, p: V3) -> f32 {
    let (a, b, c) = (corners[0], corners[1], corners[corners.len() - 1]);
    let (u, v) = (v3(b.x - a.x, b.y - a.y, b.z - a.z), v3(c.x - a.x, c.y - a.y, c.z - a.z));
    let n = v3(u.y * v.z - u.z * v.y, u.z * v.x - u.x * v.z, u.x * v.y - u.y * v.x);
    let length = (n.x * n.x + n.y * n.y + n.z * n.z).sqrt();
    if length < 1e-6 {
        return 0.;
    }
    let side = |q: V3| (n.x * (q.x - a.x) + n.y * (q.y - a.y) + n.z * (q.z - a.z)) / length;
    side(p) * side(eye).signum()
}

/// The order to paint `groups` in: Newell's test of each overlapping pair's planes, then the farthest first.
fn draw_order(groups: &[Group], eye: V3, bounds: impl Fn(&Group) -> Option<[f32; 4]>) -> Vec<usize> {
    const EPS: f32 = 0.05;
    let n = groups.len();
    let boxes: Vec<_> = groups.iter().map(bounds).collect();
    // `after[i]` lists the groups to paint after group i.
    let mut after = vec![Vec::new(); n];
    let mut waiting = vec![0usize; n];
    let all = |of: &Group, plane: &Group, behind: bool| {
        of.corners.iter().all(|&p| {
            let d = toward_eye(&plane.corners, eye, p);
            if behind { d <= EPS } else { d >= -EPS }
        })
    };
    for i in 0..n {
        for j in i + 1..n {
            let (a, b) = (&groups[i], &groups[j]);
            if a.corners.len() < 3 || b.corners.len() < 3 {
                continue;
            }
            let overlap = match (boxes[i], boxes[j]) {
                (Some(p), Some(q)) => p[0] < q[2] && q[0] < p[2] && p[1] < q[3] && q[1] < p[3],
                _ => false,
            };
            if !overlap {
                continue;
            }
            let a_first = all(a, b, true) || all(b, a, false);
            let b_first = all(b, a, true) || all(a, b, false);
            match (a_first, b_first) {
                (true, false) => {
                    after[i].push(j);
                    waiting[j] += 1;
                }
                (false, true) => {
                    after[j].push(i);
                    waiting[i] += 1;
                }
                _ => {}
            }
        }
    }
    let mut done = vec![false; n];
    let mut order = Vec::with_capacity(n);
    while order.len() < n {
        let farthest = |ready: bool| {
            (0..n)
                .filter(|&i| !done[i] && (!ready || waiting[i] == 0))
                .min_by(|&a, &b| groups[a].depth.total_cmp(&groups[b].depth))
        };
        // A cycle of faces that each hide part of the next leaves none ready: paint the farthest of them.
        let Some(next) = farthest(true).or_else(|| farthest(false)) else {
            break;
        };
        done[next] = true;
        order.push(next);
        for &j in &after[next] {
            waiting[j] = waiting[j].saturating_sub(1);
        }
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    // Signs of the rotation matrices decide which way every 3D part turns; CSS's are easy to get backwards.
    #[test]
    fn rotations_turn_as_css_does() {
        // rotateY(90deg) turns +x toward the viewer's back (-z), as CSS draws it.
        let p = Transform3::IDENTITY.rotate_y(90.).apply(v3(1., 0., 0.));
        assert!((p.z + 1.).abs() < 1e-5 && p.x.abs() < 1e-5, "{p:?}");
        // rotateX(90deg) turns +y (down) toward the viewer (+z).
        let p = Transform3::IDENTITY.rotate_x(90.).apply(v3(0., 1., 0.));
        assert!((p.z - 1.).abs() < 1e-5, "{p:?}");
        // `a.then(b)` applies b first, as in `transform: a b`.
        let t = Transform3::IDENTITY.translate(10., 0., 0.).rotate_y(90.);
        let p = t.apply(v3(1., 0., 0.));
        assert!((p.x - 10.).abs() < 1e-4 && (p.z + 1.).abs() < 1e-4, "{p:?}");
    }

    #[test]
    fn a_turned_text_in_japanese_asks_first_for_a_family_that_has_japanese() {
        let japanese = svg_families("データがありません", "Gen Interface JP", "Gen Interface JP");
        assert!(
            japanese.starts_with("'Gen Interface JP', 'Hiragino Sans'"),
            "{japanese}"
        );
        let english = svg_families("February", "Gen Interface JP", "Gen Interface JP");
        assert!(english.starts_with("'Gen Interface JP', 'Helvetica Neue'"), "{english}");
        assert!(!english.contains("Hiragino"), "{english}");
        assert!(svg_families("Total", "Geist", "Geist").ends_with("sans-serif"));
        assert_eq!(svg_families("a", "Lora", "Geist"), "'Lora', serif");
        assert_eq!(
            svg_families("a", "JetBrains Mono", "Geist"),
            "'JetBrains Mono', Menlo, monospace"
        );
    }

    #[test]
    fn a_turned_face_shows_its_back() {
        let camera = Camera {
            offset: (0., 0.),
            origin: (50., 50.),
            distance: 1000.,
        };
        let scene = Scene3::new(camera);
        let front = Face::new(Transform3::IDENTITY, 100., 100.);
        let back = Face::new(Transform3::IDENTITY.translate(100., 0., 0.).rotate_y(180.), 100., 100.);
        assert!(scene.faces_viewer(&front));
        assert!(!scene.faces_viewer(&back));
    }

    #[test]
    fn a_face_under_another_plane_is_painted_first() {
        // A box's closed flaps seen from above: the minor flap lies 1.5 below the major one, though its middle is
        // nearer to the viewer.
        let group = |corners: [V3; 4]| Group {
            depth: corners.iter().map(|c| c.z).sum::<f32>() / 4.,
            corners: corners.to_vec(),
            shapes: Vec::new(),
        };
        let major = group([
            v3(-100., -100., -100.),
            v3(100., -100., -100.),
            v3(100., -100., 0.),
            v3(-100., -100., 0.),
        ]);
        let minor = group([
            v3(0., -98.5, -100.),
            v3(100., -98.5, -100.),
            v3(100., -98.5, 100.),
            v3(0., -98.5, 100.),
        ]);
        assert!(minor.depth > major.depth);
        let eye = v3(0., -1000., 1000.);
        let order = draw_order(&[major, minor], eye, |_| Some([0., 0., 10., 10.]));
        assert_eq!(order, vec![1, 0]);
    }

    #[test]
    fn halves_split_a_shape_along_an_edge() {
        let square = rounded_rect(0., 0., 10., 10., [0.; 4]);
        let inner = clip_half(&square, (0., 5.), (10., 5.), true);
        let outer = clip_half(&square, (0., 5.), (10., 5.), false);
        // `signed_area` is twice the area.
        assert!((signed_area(&inner).abs() - 100.).abs() < 1e-3);
        assert!((signed_area(&outer).abs() - 100.).abs() < 1e-3);
        // The inner side of a clockwise outline's top edge is below it.
        assert!(inner.iter().all(|&(_, y)| y >= 5.));
    }

    #[test]
    fn clipping_by_a_pill_keeps_what_is_inside() {
        for rotation in [0., 0.3, -1.2] {
            let pill = turned_rounded_rect((368., 230.), 520., 240., 120., rotation);
            let disc = ellipse((368., 230.), 50., 50., 0., 72);
            let cut = clip_convex(&disc, &pill);
            assert!((signed_area(&cut) - signed_area(&disc)).abs() < 1e-2, "{rotation}");
        }
    }

    #[test]
    fn shadow_layers_build_up_in_proportion() {
        let layers = shadow_layers(30., -14., 0.5);
        assert!(layers.windows(2).all(|w| w[0].0 > w[1].0));
        let mut clear = 1.;
        for (k, &(_, a)) in layers.iter().enumerate() {
            clear *= 1. - a;
            assert!((1. - clear - 0.5 * (k + 1) as f32 / layers.len() as f32).abs() < 1e-5);
        }
    }

    #[test]
    fn gpui_gradient_runs_along_the_css_line() {
        // GPUI's shader for a linear gradient on a path's bounding box, as `shaders.metal` computes it.
        let shade = |(x, y, w, h): (f32, f32, f32, f32), angle: f32, p0: f32, p1: f32, p: P2| {
            let r = (angle.rem_euclid(360.) - 90.).to_radians();
            let mut dir = (r.cos(), r.sin());
            if w > h {
                dir.1 *= h / w;
            } else {
                dir.0 *= w / h;
            }
            let len = (dir.0 * dir.0 + dir.1 * dir.1).sqrt();
            let t = ((p.0 - x - w / 2.) * dir.0 + (p.1 - y - h / 2.) * dir.1) / len;
            let t = if dir.0.abs() > dir.1.abs() {
                (t + w / 2.) / w
            } else {
                (t + h / 2.) / h
            };
            ((t - p0) / (p1 - p0)).clamp(0., 1.)
        };
        for (bounds, d) in [
            ((10., 20., 314., 198.), (0.7076, 0.7066)),
            ((0., 0., 80., 200.), (0.6, -0.8)),
            ((5., 5., 120., 40.), (1., 0.)),
        ] {
            let (angle, p0, p1) = gpui_gradient(bounds, d, -30., 50.);
            let center = (bounds.0 + bounds.2 / 2., bounds.1 + bounds.3 / 2.);
            for s in [-30., -10., 0., 25., 50.] {
                // A point at distance `s` along `d` from the centre, moved sideways, where the CSS gradient is
                // `(s + 30) / 80` of the way.
                let p = (center.0 + d.0 * s - d.1 * 7., center.1 + d.1 * s + d.0 * 7.);
                let t = shade(bounds, angle, p0, p1, p);
                assert!((t - (s + 30.) / 80.).abs() < 2e-3, "{bounds:?} {d:?} {s}: {t}");
            }
        }
    }

    #[test]
    fn gradients_mix_premultiplied() {
        let red = hex(0xff0000);
        let stops = [(0., red), (1., red.alpha(0.))];
        let mid = gradient_at(&stops, 0.5, Mix::Premultiplied);
        // Fading to transparent keeps the hue and halves the alpha.
        assert!((mid.r - 1.).abs() < 1e-3 && (mid.a - 0.5).abs() < 1e-3);
    }
}
