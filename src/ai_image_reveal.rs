//! EasyUI's AI Image Reveal (<https://easyui.site/components/ai-image-reveal>): the moment an image is generated.
//! While there is no image, a soft cloud of particles drifts and breathes; when the image arrives, every particle
//! flies to a cell of it wearing that cell's color, a noisy mosaic that cleans up as it lands, and the image
//! resolves out of the mosaic.
//!
//! # EasyUI との違い
//!
//! - 粒は、元と同じく画素の配列に上書きで描き（`putImageData`）、それを 32 bit の BMP にして、GPUI の画像として描く。
//!   画面の 1 画素に配列の 1 画素が当たるように、配列は画面の倍率（Retina では 2 倍）の大きさで作る。release の build で
//!   1 回 3ms ほど、debug の build では BMP の読み込み（`image` crate）が遅く、1 回 150ms ほどかかる
//! - 角の丸い箱は、元は中身を角の丸みで切る。GPUI は四角にしか切れないので、粒の画像と完成した画像を、それぞれ角を
//!   丸めて描く。完成した画像を大きく描いている間（`scale` 1.05 から 1）は、画像の角の丸みが箱の角の外に出るので、
//!   箱の角が四角く見える
//! - 画像の `object-fit: cover` は、画像を箱の縦横の比に切り抜いてから描く。GPUI の `ObjectFit::Cover` は、箱から
//!   はみ出した画像の大きさで角を丸めるので、そのままでは箱の角が四角くなるため
//! - 画像の `filter: blur(22px)` から `blur(0)` への変化は無い。不透明度と大きさだけを動かす
//! - 画像の色を読むところ（`averageCells`）は、元はブラウザーが縮めて描いた画像から読む。ここでは、箱の画素ごとに、画像の
//!   いちばん近い画素の色を読んで平均する（`object-fit: cover` と同じ当てはめ）
//! - `src` は URL の文字列の代わりに GPUI の `ImageSource` で受ける。`crossOrigin` は無い（画素はいつも読める）
//! - 待っている間の印の `ring-1` は、要素の外に 1px の枠を重ねて描く（GPUI の影は要素の下にも描かれ、半透明の地を
//!   明るくするため）。`backdrop-blur` は無い。`generating_label` と、読み上げ用の文（`sr-only`・`aria-live`）は、
//!   受け取るが出さない（元も画面には出さない）
//! - ref で呼ぶ `replay` は無い。読み込めなかったときの「Try again」は、元と同じく読み込み直す
//! - 画面の外に出たとき・タブが隠れたときに止める働きと、`prefers-reduced-motion` で粒の代わりに明滅させる働きは無い

use std::{f32::consts::TAU, rc::Rc, sync::Arc};
use web_time::Instant;

use gpui::{
    Animation, AnimationExt, App, Corners, ElementId, FocusHandle, FontWeight, Hsla, ImageSource, ImgResourceLoader,
    IntoElement, ObjectFit, ParentElement, RenderImage, RenderOnce, Rgba, SharedString, Styled, StyledImage, Window,
    canvas, div, img, prelude::*, px, rgb,
};

use crate::canvas_2d::{self, Ellipse, Gradient, Mix, radial_gradient, rgba};
use crate::focus::{is_focus_visible, outline};
use crate::motion::{self, Easing, Tween};
use crate::tailwind::TailwindShadow;
use crate::tailwind::{NEUTRAL_200, NEUTRAL_300, NEUTRAL_400, NEUTRAL_500, NEUTRAL_600, NEUTRAL_700, NEUTRAL_900};
use crate::theme::ActiveTheme;

const DARK_COLORS: [u32; 6] = [0x8ea2ff, 0x7ee8d6, 0xffd28a, 0xff9bb8, 0xc4b0ff, 0xf4f4f5];
const LIGHT_COLORS: [u32; 6] = [0x5b6cf0, 0x0f9d8f, 0xd99a1f, 0xe5546f, 0x8a63e8, 0x27272a];
/// framer-motion's `ease: [0.22, 1, 0.36, 1]`.
const EASE_OUT: Easing = Easing::CubicBezier(0.22, 1., 0.36, 1.);
/// The image starts resolving when the particles are 90% landed.
const REFINE_AT: f32 = 0.9;
const RADIUS: f32 = 20.;

fn ease_in_out(u: f32) -> f32 {
    if u < 0.5 {
        4. * u * u * u
    } else {
        1. - (-2. * u + 2.).powi(3) / 2.
    }
}

/// EasyUI's `createParticleField`: a particle for each cell of the image.
pub(crate) struct Field {
    width: f32,
    height: f32,
    pub(crate) cols: usize,
    pub(crate) cell: f32,
    px: Vec<f32>,
    py: Vec<f32>,
    sx: Vec<f32>,
    sy: Vec<f32>,
    tx: Vec<f32>,
    ty: Vec<f32>,
    delay: Vec<f32>,
    arc: Vec<f32>,
    nz: Vec<f32>,
    ph: Vec<f32>,
    size: Vec<f32>,
    from: Vec<[u8; 3]>,
    to: Vec<[u8; 3]>,
    perm: Vec<usize>,
    palette: Vec<[u8; 3]>,
}

/// A particle as drawn: whole pixels from the field's top left corner, and its color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Block {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color: [u8; 4],
}

impl Field {
    pub(crate) fn new(width: f32, height: f32, cell: f32, palette: Vec<[u8; 3]>) -> Self {
        let mut rnd = canvas_2d::mulberry32(7);
        let cols = (width / cell).ceil() as usize;
        let rows = (height / cell).ceil() as usize;
        let n = cols * rows;
        let palette = if palette.is_empty() { vec![[0x88; 3]] } else { palette };
        let (cx, cy) = (width / 2., height / 2.);
        let sigma = width.min(height) * 0.2;
        let gauss = |rnd: &mut dyn FnMut() -> f64| {
            let radius = (-2. * (1. - (rnd() as f32)).ln()).sqrt();
            radius * (TAU * (rnd() as f32)).cos()
        };
        let mut field = Self {
            width,
            height,
            cols,
            cell,
            px: Vec::with_capacity(n),
            py: Vec::with_capacity(n),
            sx: vec![0.; n],
            sy: vec![0.; n],
            tx: vec![0.; n],
            ty: vec![0.; n],
            delay: Vec::with_capacity(n),
            arc: Vec::with_capacity(n),
            nz: Vec::with_capacity(n),
            ph: Vec::with_capacity(n),
            size: Vec::with_capacity(n),
            from: Vec::with_capacity(n),
            to: vec![[0; 3]; n],
            perm: (0..n).collect(),
            palette: palette.clone(),
        };
        for _ in 0..n {
            field.px.push(cx + gauss(&mut rnd) * sigma * 1.15);
            field.py.push(cy + gauss(&mut rnd) * sigma);
            field.ph.push((rnd() as f32) * TAU);
            field.size.push(1. + (rnd() as f32) * 1.6);
            field.delay.push(rnd() as f32);
            field.arc.push((rnd() as f32) * 2. - 1.);
            field.nz.push((rnd() as f32) * 2. - 1.);
            let color = palette[(((rnd() as f32) * palette.len() as f32) as usize).min(palette.len() - 1)];
            field.from.push(color);
        }
        for i in (1..n).rev() {
            let j = (((rnd() as f32) * (i + 1) as f32) as usize).min(i);
            field.perm.swap(i, j);
        }
        field
    }

    /// Advances the waiting cloud: it turns about its center, drifts, and is pulled back in.
    fn step_idle(&mut self, dt: f32, t: f32) {
        let (cx, cy) = (self.width / 2., self.height / 2.);
        let (omega, k) = (0.16, 0.2);
        for i in 0..self.px.len() {
            let (dx, dy) = (self.px[i] - cx, self.py[i] - cy);
            let vx = -dy * omega + (self.py[i] * 0.021 + t * 0.55 + self.ph[i]).sin() * 30. - dx * k;
            let vy = dx * omega + (self.px[i] * 0.018 - t * 0.47 + self.ph[i]).cos() * 30. - dy * k;
            self.px[i] += vx * dt;
            self.py[i] += vy * dt;
        }
    }

    /// Aims every particle at a cell of the image, `rgb` holding each cell's color.
    pub(crate) fn set_targets(&mut self, rgb: Option<&[[u8; 3]]>) {
        for i in 0..self.px.len() {
            let c = self.perm[i];
            let (col, row) = (c % self.cols, c / self.cols);
            self.tx[i] = (col as f32 + 0.5) * self.cell;
            self.ty[i] = (row as f32 + 0.5) * self.cell;
            self.sx[i] = self.px[i];
            self.sy[i] = self.py[i];
            self.to[i] = match rgb {
                Some(rgb) => rgb[c],
                None => self.palette[(col + row) % self.palette.len()],
            };
        }
    }

    /// A particle of `s` px at (`x`, `y`), as whole pixels inside the field.
    fn block(&self, x: f32, y: f32, s: f32, color: [u8; 4]) -> Option<Block> {
        let ps = if s < 1.5 { 1. } else { s.round() };
        let (x0, y0) = ((x - ps / 2.).round(), (y - ps / 2.).round());
        let (xa, ya) = (x0.max(0.), y0.max(0.));
        let (xb, yb) = ((x0 + ps).min(self.width), (y0 + ps).min(self.height));
        (xb > xa && yb > ya).then_some(Block {
            x: xa,
            y: ya,
            w: xb - xa,
            h: yb - ya,
            color,
        })
    }

    /// The particles to draw: the cloud when `elapsed` is `None`, or `elapsed` seconds into a gather of
    /// `duration` seconds. The `bool` tells whether every particle has landed.
    pub(crate) fn draw(&self, t: f32, elapsed: Option<f32>, duration: f32) -> (Vec<Block>, bool) {
        let n = self.px.len();
        let mut blocks = Vec::with_capacity(n);
        let Some(elapsed) = elapsed else {
            for i in 0..n {
                let tw = 0.5 + 0.5 * (t * 1.4 + self.ph[i] * 3.).sin();
                let [r, g, b] = self.from[i];
                let alpha = (90. + 150. * tw) as u8;
                blocks.extend(self.block(self.px[i], self.py[i], self.size[i], [r, g, b, alpha]));
            }
            return (blocks, false);
        };
        let travel = duration * 0.72;
        let max_delay = duration * 0.28;
        let mut done = true;
        for i in 0..n {
            let u = ((elapsed - self.delay[i] * max_delay) / travel).clamp(0., 1.);
            if u < 1. {
                done = false;
            }
            let e = ease_in_out(u);
            let (dx, dy) = (self.tx[i] - self.sx[i], self.ty[i] - self.sy[i]);
            let mut x = self.sx[i] + dx * e;
            let mut y = self.sy[i] + dy * e;
            // A curved flight: a sideways bow that vanishes on arrival.
            let len = dx.hypot(dy);
            let len = if len == 0. { 1. } else { len };
            let bow = self.arc[i] * (std::f32::consts::PI * e).sin() * len * 0.22;
            x += -dy / len * bow;
            y += dx / len * bow;
            let s = self.size[i] + (self.cell - self.size[i]) * e * e;
            // The color starts as the cloud's and ends as the pixel's, its noise melting away as it lands.
            let noise = self.nz[i] * 80. * (1. - e);
            let channel =
                |from: u8, to: u8| (from as f32 + (to as f32 - from as f32) * e + noise).clamp(0., 255.) as u8;
            let (from, to) = (self.from[i], self.to[i]);
            let color = [
                channel(from[0], to[0]),
                channel(from[1], to[1]),
                channel(from[2], to[2]),
                (150. + 105. * e) as u8,
            ];
            let (x, y) = if e >= 1. { (self.tx[i], self.ty[i]) } else { (x, y) };
            blocks.extend(self.block(x, y, s, color));
        }
        (blocks, done)
    }
}

/// Writes `blocks` into `out` as a 32-bit BMP of `size` CSS px, each px `scale` × `scale` pixels so that the
/// picture stays sharp on the screen: EasyUI's `putImageData`, where a block replaces the pixels under it.
pub(crate) fn bitmap(blocks: &[Block], size: (usize, usize), scale: usize, out: &mut Vec<u8>) {
    let (width, height) = (size.0 * scale, size.1 * scale);
    let pixels = canvas_2d::bmp(out, width, height);
    for block in blocks {
        let [r, g, b, a] = block.color;
        let (x0, y0) = (block.x as usize * scale, block.y as usize * scale);
        let x1 = ((block.x + block.w) as usize * scale).min(width);
        let y1 = ((block.y + block.h) as usize * scale).min(height);
        for y in y0..y1 {
            let row = &mut pixels[(y * width + x0) * 4..(y * width + x1) * 4];
            for pixel in row.as_chunks_mut::<4>().0 {
                pixel.copy_from_slice(&[b, g, r, a]);
            }
        }
    }
}

/// EasyUI's `averageCells`: the average color of each `cell` × `cell` block of a `width` × `height` box that
/// `image` covers (`object-fit: cover`).
/// The middle of `image` with the box's `aspect` (width over height), as `object-fit: cover` shows it: GPUI's `img`
/// rounds the corners of the whole scaled image, which `cover` puts outside the box, so the box would get square
/// corners.
fn cover_crop(image: &RenderImage, aspect: f32, cx: &App) -> Option<Arc<RenderImage>> {
    let bytes = image.as_bytes(0)?;
    let size = image.size(0);
    let (iw, ih) = (size.width.0 as usize, size.height.0 as usize);
    if iw == 0 || ih == 0 || aspect <= 0. {
        return None;
    }
    let (w, h) = if iw as f32 / ih as f32 > aspect {
        (((ih as f32 * aspect).round() as usize).clamp(1, iw), ih)
    } else {
        (iw, ((iw as f32 / aspect).round() as usize).clamp(1, ih))
    };
    let (left, top) = ((iw - w) / 2, (ih - h) / 2);
    let mut out = Vec::new();
    let pixels = canvas_2d::bmp(&mut out, w, h);
    // Both hold straight BGRA, row by row from the top.
    for (y, row) in pixels.chunks_exact_mut(w * 4).enumerate() {
        let at = ((top + y) * iw + left) * 4;
        row.copy_from_slice(&bytes[at..at + w * 4]);
    }
    canvas_2d::bmp_image(out, cx)
}

pub(crate) fn average_cells(image: &RenderImage, width: usize, height: usize, cell: usize) -> Vec<[u8; 3]> {
    let (cols, rows) = (width.div_ceil(cell), height.div_ceil(cell));
    let mut out = vec![[0u8; 3]; cols * rows];
    let Some(bytes) = image.as_bytes(0) else { return out };
    let source = image.size(0);
    let (iw, ih) = (source.width.0 as f32, source.height.0 as f32);
    if iw <= 0. || ih <= 0. {
        return out;
    }
    let scale = (width as f32 / iw).max(height as f32 / ih);
    let (dw, dh) = (iw * scale, ih * scale);
    let (left, top) = ((width as f32 - dw) / 2., (height as f32 - dh) / 2.);
    let stride = source.width.0 as usize * 4;
    let step = (cell / 4).max(1);
    for cy in 0..rows {
        for cx in 0..cols {
            let (mut r, mut g, mut b, mut count) = (0u32, 0u32, 0u32, 0u32);
            let (x1, y1) = (((cx + 1) * cell).min(width), ((cy + 1) * cell).min(height));
            for y in (cy * cell..y1).step_by(step) {
                let sy = (((y as f32 + 0.5 - top) / scale) as usize).min(source.height.0 as usize - 1);
                for x in (cx * cell..x1).step_by(step) {
                    let sx = (((x as f32 + 0.5 - left) / scale) as usize).min(source.width.0 as usize - 1);
                    let at = sy * stride + sx * 4;
                    // The render image holds BGRA.
                    b += bytes[at] as u32;
                    g += bytes[at + 1] as u32;
                    r += bytes[at + 2] as u32;
                    count += 1;
                }
            }
            let count = count.max(1);
            out[cy * cols + cx] = [(r / count) as u8, (g / count) as u8, (b / count) as u8];
        }
    }
    out
}

/// What tells two sources apart, for knowing when `src` has changed.
#[derive(Clone, PartialEq)]
enum SourceKey {
    Resource(gpui::Resource),
    Image(u64),
    Render(usize),
    Custom(usize),
}

fn source_key(source: &ImageSource) -> SourceKey {
    match source {
        ImageSource::Resource(resource) => SourceKey::Resource(resource.clone()),
        ImageSource::Image(image) => SourceKey::Image(image.id()),
        ImageSource::Render(image) => SourceKey::Render(image.id.0),
        ImageSource::Custom(load) => SourceKey::Custom(Arc::as_ptr(load) as *const () as usize),
    }
}

/// The image of `source`, once it has loaded.
fn load(source: &ImageSource, window: &mut Window, cx: &mut App) -> Option<Result<Arc<RenderImage>, ()>> {
    match source {
        ImageSource::Resource(resource) => window
            .use_asset::<ImgResourceLoader>(resource, cx)
            .map(|result| result.map_err(|_| ())),
        ImageSource::Image(image) => image.clone().use_render_image(window, cx).map(Ok),
        ImageSource::Render(image) => Some(Ok(image.clone())),
        ImageSource::Custom(load) => load(window, cx).map(|result| result.map_err(|_| ())),
    }
}

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// The moment an image is generated: a cloud of particles until `src` arrives, then the image out of them.
///
/// ```no_run
/// use egpui::AIImageReveal;
/// # fn view(image: gpui::ImageSource) -> impl gpui::IntoElement {
/// AIImageReveal::new("reveal").src(Some(image)).alt("A lake at dusk")
/// # }
/// ```
#[derive(IntoElement)]
pub struct AIImageReveal {
    id: ElementId,
    src: Option<ImageSource>,
    alt: SharedString,
    generating: Option<bool>,
    aspect_ratio: f32,
    prompt: Option<SharedString>,
    generating_label: SharedString,
    colors: Vec<Hsla>,
    density: f32,
    duration: f32,
    on_reveal: Option<Handler>,
    on_image_error: Option<Handler>,
}

impl AIImageReveal {
    /// A square that waits for an image.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            src: None,
            alt: SharedString::default(),
            generating: None,
            aspect_ratio: 1.,
            prompt: None,
            generating_label: "Generating…".into(),
            colors: Vec::new(),
            density: 1.,
            duration: 3.2,
            on_reveal: None,
            on_image_error: None,
        }
    }

    /// The finished image; `None` while the model is still working.
    pub fn src(mut self, src: Option<impl Into<ImageSource>>) -> Self {
        self.src = src.map(Into::into);
        self
    }

    /// What the image shows, for those who cannot see it.
    pub fn alt(mut self, alt: impl Into<SharedString>) -> Self {
        self.alt = alt.into();
        self
    }

    /// Keeps waiting even with an image (by default it waits while there is none).
    pub fn generating(mut self, generating: bool) -> Self {
        self.generating = Some(generating);
        self
    }

    /// The width divided by the height.
    pub fn aspect_ratio(mut self, ratio: f32) -> Self {
        self.aspect_ratio = ratio;
        self
    }

    /// Shown under the image.
    pub fn prompt(mut self, prompt: impl Into<SharedString>) -> Self {
        self.prompt = Some(prompt.into());
        self
    }

    /// EasyUI's text for screen readers while waiting, kept but not shown.
    pub fn generating_label(mut self, label: impl Into<SharedString>) -> Self {
        self.generating_label = label.into();
        self
    }

    /// The colors of the waiting cloud (by default, ones that suit the theme).
    pub fn colors(mut self, colors: impl IntoIterator<Item = impl Into<Hsla>>) -> Self {
        self.colors = colors.into_iter().map(Into::into).collect();
        self
    }

    /// 0.4 to 2: more particles make a finer mosaic.
    pub fn density(mut self, density: f32) -> Self {
        self.density = density;
        self
    }

    /// The seconds the whole reveal takes.
    pub fn duration(mut self, duration: f32) -> Self {
        self.duration = duration;
        self
    }

    /// Called once the image has resolved.
    pub fn on_reveal(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_reveal = Some(Rc::new(handler));
        self
    }

    /// Called when the image cannot be loaded.
    pub fn on_image_error(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_image_error = Some(Rc::new(handler));
        self
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Idle,
    Gather,
    Refine,
    Done,
    Error,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Idle,
    Gather,
    Hold,
}

type FieldKey = ((u32, u32), u32, Vec<[u8; 3]>);
type LoadKey = (Option<SourceKey>, bool, u32, Option<(u32, u32)>);

struct Reveal {
    size: Option<(u32, u32)>,
    field: Option<Field>,
    field_for: Option<FieldKey>,
    mode: Mode,
    gather_start: Option<Instant>,
    refined: bool,
    t: f32,
    last: Option<Instant>,
    phase: Phase,
    /// The image shown, and how many images have been shown, so that each fades in from the start.
    loaded: bool,
    loads: usize,
    load_for: Option<LoadKey>,
    loading: bool,
    refine_at: Option<Instant>,
    run: u32,
    /// The particles of the last frame as a BMP, and as the picture drawn.
    bitmap: Vec<u8>,
    picture: Option<Arc<RenderImage>>,
    picture_scale: usize,
    /// The image cut to the box's shape, and that shape (width over height).
    cover: Option<(Arc<RenderImage>, f32)>,
    /// The "Try again" `<button>`: a tab stop while it is shown.
    try_again: FocusHandle,
}

impl Reveal {
    /// One frame of EasyUI's render loop; returns the particles to draw.
    fn frame(&mut self, now: Instant, duration: f32) -> Vec<Block> {
        let dt = self
            .last
            .map_or(0., |last| now.saturating_duration_since(last).as_secs_f32())
            .min(0.05);
        self.last = Some(now);
        self.t += dt;
        let t = self.t;
        let Some(field) = &mut self.field else {
            return Vec::new();
        };
        match self.mode {
            Mode::Idle => {
                field.step_idle(dt, t);
                field.draw(t, None, 0.).0
            }
            Mode::Gather | Mode::Hold => {
                let start = *self.gather_start.get_or_insert(now);
                let gather = duration * 0.55;
                let elapsed = if self.mode == Mode::Hold {
                    f32::MAX / 4.
                } else {
                    now.saturating_duration_since(start).as_secs_f32()
                };
                let (blocks, done) = field.draw(t, Some(elapsed), gather);
                if self.mode == Mode::Gather {
                    if !self.refined && (elapsed >= gather * REFINE_AT || done) {
                        self.refined = true;
                        self.phase = Phase::Refine;
                        self.refine_at = Some(now);
                    }
                    if done {
                        self.mode = Mode::Hold;
                    }
                }
                blocks
            }
        }
    }
}

impl RenderOnce for AIImageReveal {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let reveal = window.use_keyed_state(self.id.clone(), cx, |_, cx| Reveal {
            size: None,
            field: None,
            field_for: None,
            mode: Mode::Idle,
            gather_start: None,
            refined: false,
            t: 0.,
            last: None,
            phase: Phase::Idle,
            loaded: false,
            loads: 0,
            load_for: None,
            loading: false,
            refine_at: None,
            run: 0,
            bitmap: Vec::new(),
            picture: None,
            picture_scale: 0,
            cover: None,
            try_again: cx.focus_handle().tab_stop(true),
        });
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let waiting = self.generating.unwrap_or(self.src.is_none());
        let duration = self.duration;
        let refine_ms = duration * 0.4;
        let palette: Vec<[u8; 3]> = if self.colors.is_empty() {
            (if dark { DARK_COLORS } else { LIGHT_COLORS })
                .map(|color| [(color >> 16) as u8, (color >> 8) as u8, color as u8])
                .to_vec()
        } else {
            self.colors
                .iter()
                .map(|&color| {
                    let color: Rgba = color.into();
                    [(color.r * 255.) as u8, (color.g * 255.) as u8, (color.b * 255.) as u8]
                })
                .collect()
        };

        // The field is made for the box's size, the density and the colors.
        let src_key = self.src.as_ref().map(source_key);
        reveal.update(cx, |reveal, _| {
            if let Some((width, height)) = reveal.size {
                let key: FieldKey = ((width, height), self.density.to_bits(), palette.clone());
                if reveal.field_for.as_ref() != Some(&key) {
                    let (w, h) = (width as f32, height as f32);
                    let max_particles = (9000. * self.density).clamp(1500., 24000.);
                    let cell = (((w * h) / max_particles).sqrt().round()).clamp(3., 16.);
                    reveal.field = Some(Field::new(w, h, cell, palette.clone()));
                    reveal.field_for = Some(key);
                    // A resize mid-gather lands at once rather than restart.
                    if reveal.mode == Mode::Gather {
                        reveal.mode = Mode::Idle;
                    }
                }
            }
            let key: LoadKey = (src_key.clone(), waiting, reveal.run, reveal.size);
            if reveal.load_for.as_ref() != Some(&key) {
                reveal.loaded = false;
                reveal.loading = false;
                if src_key.is_none() || waiting {
                    reveal.load_for = Some(key);
                    reveal.mode = Mode::Idle;
                    reveal.refined = false;
                    reveal.phase = Phase::Idle;
                } else if reveal.size.is_some() {
                    reveal.load_for = Some(key);
                    // Back to the waiting cloud while the image loads.
                    reveal.mode = Mode::Idle;
                    reveal.refined = false;
                    reveal.phase = Phase::Idle;
                    reveal.loading = true;
                }
            }
        });

        let mut stale_images = Vec::new();
        if reveal.read(cx).loading
            && let Some(src) = &self.src
            && let Some(result) = load(src, window, cx)
        {
            match result {
                Ok(image) => reveal.update(cx, |reveal, cx| {
                    reveal.loading = false;
                    reveal.loaded = true;
                    reveal.loads += 1;
                    let aspect = reveal.size.map_or(1., |(w, h)| w as f32 / h.max(1) as f32);
                    let cover = cover_crop(&image, aspect, cx).map(|cover| (cover, aspect));
                    if let Some((stale, _)) = std::mem::replace(&mut reveal.cover, cover) {
                        stale_images.push(stale);
                    }
                    let Some(field) = &mut reveal.field else {
                        reveal.phase = Phase::Refine;
                        reveal.refine_at = Some(Instant::now());
                        return;
                    };
                    let (width, height) = reveal.size.unwrap_or((1, 1));
                    let rgb = average_cells(&image, width as usize, height as usize, field.cell as usize);
                    field.set_targets(Some(&rgb));
                    reveal.gather_start = None;
                    reveal.refined = false;
                    reveal.mode = Mode::Gather;
                    reveal.phase = Phase::Gather;
                }),
                Err(()) => {
                    reveal.update(cx, |reveal, _| {
                        reveal.loading = false;
                        reveal.phase = Phase::Error;
                    });
                    if let Some(on_image_error) = self.on_image_error.clone() {
                        window.defer(cx, move |window, cx| on_image_error(window, cx));
                    }
                }
            }
        }

        for stale in stale_images {
            window.drop_image(stale).ok();
        }

        // Refine → done after the image has had its time to resolve.
        let (phase, refine_at, loaded, loads, box_size) = {
            let reveal = reveal.read(cx);
            (reveal.phase, reveal.refine_at, reveal.loaded, reveal.loads, reveal.size)
        };
        if phase == Phase::Refine
            && let Some(at) = refine_at
        {
            if at.elapsed().as_secs_f32() >= refine_ms {
                reveal.update(cx, |reveal, _| reveal.phase = Phase::Done);
                if let Some(on_reveal) = self.on_reveal.clone() {
                    window.defer(cx, move |window, cx| on_reveal(window, cx));
                }
            }
            window.request_animation_frame();
        }
        let phase = reveal.read(cx).phase;
        if phase == Phase::Done
            && let Some(picture) = reveal.update(cx, |reveal, _| reveal.picture.take())
        {
            window.drop_image(picture).ok();
        }
        let shown = matches!(phase, Phase::Refine | Phase::Done);
        let key = |name: String| ElementId::from((self.id.clone(), name));

        let wash = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let color = if dark {
                    rgba(0xa0a0ff, 0.1)
                } else {
                    rgba(0x7878a0, 0.12)
                };
                radial_gradient(
                    window,
                    Ellipse {
                        center: bounds.center(),
                        radius_x: f32::from(bounds.size.width) / 2.,
                        radius_y: f32::from(bounds.size.height) / 2.,
                        angle: 0.,
                    },
                    0.,
                    1.,
                    Gradient {
                        stops: &[(0., color), (1., Rgba { a: 0., ..color })],
                        bands: 32,
                        mix: Mix::Premultiplied,
                        alpha: 1.,
                    },
                );
            },
        )
        .absolute()
        .inset_0();

        let image = (loaded && self.src.is_some()).then(|| {
            let transition = Tween::new(if shown { refine_ms } else { 0.3 }, EASE_OUT);
            let opacity = motion::animate(
                window,
                cx,
                key(format!("image-{loads}")),
                if shown { 1. } else { 0. },
                transition,
            );
            let scale = motion::animate(
                window,
                cx,
                key(format!("image-scale-{loads}")),
                if shown { 1. } else { 1.05 },
                transition,
            );
            let (width, height) = box_size.map_or((0., 0.), |(w, h)| (w as f32, h as f32));
            let cover = reveal
                .read(cx)
                .cover
                .clone()
                .filter(|(_, aspect)| (aspect - width / height.max(1.)).abs() < 0.01);
            let source = match cover {
                Some((cover, _)) => ImageSource::Render(cover),
                None => self
                    .src
                    .clone()
                    .unwrap_or_else(|| ImageSource::Render(Arc::new(RenderImage::new(Vec::new())))),
            };
            img(source)
                .absolute()
                .left(px(width * (1. - scale) / 2.))
                .top(px(height * (1. - scale) / 2.))
                .w(px(width * scale))
                .h(px(height * scale))
                .object_fit(ObjectFit::Cover)
                .rounded(px(RADIUS * scale))
                .opacity(opacity)
        });

        let particles_opacity = motion::animate(
            window,
            cx,
            key("particles".into()),
            if shown { 0. } else { 1. },
            Tween::new(if shown { refine_ms * 0.85 } else { 0.3 }, Easing::EASE_OUT),
        );
        let particles = (phase != Phase::Done).then(|| {
            let reveal = reveal.clone();
            canvas(
                {
                    let reveal = reveal.clone();
                    move |bounds, window, cx| {
                        let size = (
                            f32::from(bounds.size.width).round() as u32,
                            f32::from(bounds.size.height).round() as u32,
                        );
                        let changed = reveal.update(cx, |reveal, _| {
                            let changed = size.0 > 0 && size.1 > 0 && reveal.size != Some(size);
                            if changed {
                                reveal.size = Some(size);
                            }
                            changed
                        });
                        if changed {
                            window.request_animation_frame();
                        }
                    }
                },
                move |bounds, _, window, cx| {
                    let now = Instant::now();
                    let scale = (window.scale_factor().round() as usize).max(1);
                    let (picture, stale, holding) = reveal.update(cx, |reveal, cx| {
                        let mut stale = None;
                        let still = reveal.mode == Mode::Hold && reveal.picture.is_some();
                        if (!still || reveal.picture_scale != scale)
                            && let Some((width, height)) = reveal.size
                        {
                            let blocks = reveal.frame(now, duration);
                            bitmap(&blocks, (width as usize, height as usize), scale, &mut reveal.bitmap);
                            let picture = canvas_2d::bmp_image(reveal.bitmap.clone(), cx);
                            stale = std::mem::replace(&mut reveal.picture, picture);
                            reveal.picture_scale = scale;
                        }
                        (reveal.picture.clone(), stale, reveal.mode == Mode::Hold)
                    });
                    if let Some(stale) = stale {
                        window.drop_image(stale).ok();
                    }
                    if !holding {
                        window.request_animation_frame();
                    }
                    if let Some(picture) = picture {
                        window
                            .paint_image(bounds, bounds, Corners::all(px(RADIUS)), picture, 0, false)
                            .ok();
                    }
                },
            )
            .absolute()
            .inset_0()
            .opacity(particles_opacity)
        });

        // The status pill while waiting: AnimatePresence, in from below and out with a shorter fade.
        let waiting_now = matches!(phase, Phase::Idle | Phase::Gather);
        let pill = motion::presence(
            window,
            cx,
            key("status".into()),
            waiting_now,
            if waiting_now {
                Tween::new(0.3, EASE_OUT)
            } else {
                Tween::ease_in_out(0.2)
            },
        )
        .map(|shown| {
            let rise = if waiting_now { 6. } else { 4. };
            let dot = if dark { NEUTRAL_200 } else { NEUTRAL_700 };
            div()
                .absolute()
                .bottom(px(12. - rise * (1. - shown)))
                .left_3()
                .opacity(shown)
                .flex()
                .h_8()
                .items_center()
                .rounded_full()
                .px_3()
                // `shadow-sm`. GPUI also draws a shadow under the box, where it darkens the see-through background a little.
                .tw_shadow_sm()
                .bg(if dark {
                    gpui::black().opacity(0.55)
                } else {
                    gpui::white().opacity(0.8)
                })
                .child(
                    div()
                        .relative()
                        .size_2()
                        .child(div().absolute().inset_0().with_animation(
                            "ping",
                            Animation::new(std::time::Duration::from_secs(1)).repeat(),
                            |ping, delta| {
                                // `animate-ping`: to twice the size and transparent by 75%, then held.
                                let t = Easing::CubicBezier(0., 0., 0.2, 1.).apply((delta / 0.75).min(1.));
                                let grow = 4. * t;
                                ping.child(
                                    div()
                                        .absolute()
                                        .top(px(-grow))
                                        .left(px(-grow))
                                        .size(px(8. + 2. * grow))
                                        .rounded_full()
                                        .bg(Hsla::from(rgb(NEUTRAL_500)).opacity(0.6 * (1. - t))),
                                )
                            },
                        ))
                        .child(div().relative().size_2().rounded_full().bg(rgb(dot))),
                )
                // `ring-1`, as a line: a GPUI shadow would also fill the see-through box.
                .child(outline(
                    px(16.),
                    1.,
                    0.,
                    if dark {
                        gpui::white().opacity(0.1)
                    } else {
                        gpui::black().opacity(0.06)
                    },
                ))
        });

        let error = (phase == Phase::Error).then(|| {
            let reveal = reveal.clone();
            let focus = reveal.read(cx).try_again.clone();
            let focus_visible = is_focus_visible(&focus, window, cx);
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .px_6()
                .child(
                    div()
                        .text_size(px(13.5))
                        .line_height(px(20.25))
                        .text_color(rgb(if dark { NEUTRAL_300 } else { NEUTRAL_600 }))
                        .child("Couldn’t load the image."),
                )
                .child(
                    div()
                        .id("try-again")
                        .relative()
                        .flex()
                        .h_9()
                        .items_center()
                        .rounded_full()
                        .px_4()
                        .bg(if dark { gpui::white() } else { rgb(NEUTRAL_900).into() })
                        .text_size(px(12.5))
                        .line_height(px(18.75))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if dark { rgb(NEUTRAL_900).into() } else { gpui::white() })
                        .cursor_pointer()
                        .track_focus(&focus)
                        .child("Try again")
                        // `focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-neutral-400`
                        .when(focus_visible, |button| {
                            button.child(outline(px(18.), 2., 0., rgb(NEUTRAL_400).into()))
                        })
                        .on_click(move |_, _, cx| {
                            reveal.update(cx, |reveal, cx| {
                                reveal.run += 1;
                                cx.notify();
                            })
                        }),
                )
        });

        let mut frame = div().relative().w_full().overflow_hidden().rounded(px(RADIUS));
        frame.style().aspect_ratio = Some(self.aspect_ratio);
        let _ = (&self.alt, &self.generating_label);
        div()
            .id(self.id.clone())
            .w_full()
            .child(
                frame
                    .child(wash)
                    .children(image)
                    .children(particles)
                    .children(pill)
                    .children(error),
            )
            .when_some(self.prompt.clone(), |figure, prompt| {
                figure.child(
                    div()
                        .mt_2p5()
                        .px_1()
                        .text_size(px(13.))
                        .line_height(px(17.875))
                        .text_color(rgb(NEUTRAL_500))
                        .child(prompt),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas_2d::BMP_HEADER;

    #[test]
    fn bitmap_covers_the_screen_pixels_of_each_block() {
        let block = Block {
            x: 1.,
            y: 0.,
            w: 1.,
            h: 2.,
            color: [10, 20, 30, 40],
        };
        let mut out = Vec::new();
        bitmap(&[block], (3, 2), 2, &mut out);
        assert_eq!(out.len(), BMP_HEADER + 6 * 4 * 4);
        assert_eq!(u32::from_le_bytes(out[10..14].try_into().unwrap()) as usize, BMP_HEADER);
        let pixels = &out[BMP_HEADER..];
        for y in 0..4 {
            for x in 0..6 {
                let at = (y * 6 + x) * 4;
                let expected: [u8; 4] = if (2..4).contains(&x) { [30, 20, 10, 40] } else { [0; 4] };
                assert_eq!(pixels[at..at + 4], expected, "pixel ({x}, {y})");
            }
        }
    }

    #[test]
    fn landed_particles_tile_the_image() {
        let mut field = Field::new(20., 10., 5., vec![[255, 0, 0]]);
        assert_eq!((field.cols, field.px.len()), (4, 8));
        field.set_targets(None);
        let (blocks, done) = field.draw(0., Some(100.), 1.);
        assert!(done);
        let mut cells: Vec<(f32, f32)> = blocks.iter().map(|block| (block.x, block.y)).collect();
        cells.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let mut expected: Vec<(f32, f32)> = (0..2)
            .flat_map(|row| (0..4).map(move |col| (col as f32 * 5., row as f32 * 5.)))
            .collect();
        expected.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(cells, expected);
        assert!(
            blocks
                .iter()
                .all(|block| block.w == 5. && block.h == 5. && block.color[3] == 255)
        );
    }
}
