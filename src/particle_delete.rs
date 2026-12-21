//! EasyUI's Particle Delete (<https://easyui.site/components/particle-delete>): a list of resources whose rows
//! dissolve into drifting dust when deleted, while the list closes the gap; and [`ParticleDeleteContainer`], which
//! dissolves any element the same way.
//!
//! # EasyUI との違い
//!
//! - 元は消える要素に CSS の `mask-image`（線形グラデーション）を掛けて、端から透明にする。GPUI にはマスクが無いので、
//!   要素の上に、後ろの色（`ParticleDelete` ではカードの `#0b0b0c`、`ParticleDeleteContainer` では `ground`）を、
//!   同じグラデーションの不透明度で重ねる。マスクは要素の外に出る影も切るので、消える行の `ring` は、消し始めから描かない
//! - 消えるときの `filter: blur()`（最大 1.4px）は無い
//! - 粒は、元は `document.body` に足した `<canvas>` に描く。ここでは GPUI の `deferred` で、ほかの要素より後に描く。
//!   元は粒の canvas がページと一緒に動くが、ここでは消し始めたときの画面の場所に残る
//! - 粒の色は CSS の文字列の代わりに `Hsla` で受ける。`maxParticles` の既定は、元と同じく CPU のコアが 4 つ以下なら 700、
//!   ほかは 1400（GPUI にはタッチの画面かどうかを調べる働きが無いので、`pointer: coarse` は見ない）
//! - 行が動くときの `layout="position"` は、行の高さと間から行の場所を計算し、前の場所からばねで動かす
//! - アイコンは元と同じ path を、線の端と角を丸くして描く（lucide のアイコンではないので `Icon` を使わない）
//! - 行の上に重ねたポインターの横に出る説明（HTML の `title`）は、GPUI の tooltip で出す
//! - 見出しの `tracking-[0.01em]` と、行の題の `truncate tracking-[-0.01em]` は、`text::TrackedText` で付ける（題は
//!   `TrackedText::truncate` で「…」を付けて切る）
//! - カードの内側の影（`inset 0 1px 0`）は、カードの上の縁に沿った 1px の線にする
//! - 行とアイコンの箱の `ring-1` は、要素の外に 1px の枠を重ねて描く。GPUI の影は要素の下にも描かれ、半透明の地を
//!   明るくするため
//! - 読み上げ用の文（`sr-only`・`aria-live`）、押している間の `active:scale-[0.92]`、hover の色の変化の時間
//!   （`transition`）と、下線の位置（`underline-offset-4`）は無い
//! - 元の `useParticleDelete`・`particleDelete()`・`restoreParticleDelete()` の働きは `ParticleDeleteContainer` で使う。
//!   中身を作る関数に [`ParticleDeleteHandle`] を渡すので、そこから消し始める
//! - `prefers-reduced-motion` で、粒の代わりに 160ms で薄くする働きは無い

use std::{collections::HashMap, f32::consts::PI, rc::Rc, sync::OnceLock};
use web_time::Instant;

use gpui::{
    AnyElement, App, Bounds, ContentMask, ElementId, Entity, FocusHandle, FontWeight, Hsla, IntoElement, ParentElement,
    Pixels, RenderOnce, SharedString, Styled, Window, canvas, deferred, div, fill, point, prelude::*, px, rgb, size,
};

use crate::canvas_2d::{Rng, rgba};
use crate::focus::{self, focus_visible, is_focus_visible, outline};
use crate::html_title;
use crate::layout;
use crate::motion::{self, Easing, Spring, Tween};
use crate::svg_path::{self, Contour, Flatness};
use crate::tailwind::{
    EMERALD_400, NEUTRAL_100, NEUTRAL_200, NEUTRAL_300, NEUTRAL_400, NEUTRAL_500, NEUTRAL_600, ROSE_300, ROSE_500,
};
use crate::text::TrackedText;
use crate::theme::{self, ActiveTheme};
use crate::truncate::TruncatedText;

/// framer-motion's `{ type: "spring", duration: 0.45, bounce: 0 }`.
fn spring() -> Spring {
    Spring::from_duration(0.45, 0.)
}

/// The soft edge of the mask, in % of the sweep.
const SOFT: f32 = 14.;

/// The card's color, which the dissolving rows fade into.
const CARD: u32 = 0x0b0b0c;

/// The height of a row and the gap between two rows.
const ROW_STEP: f32 = 56. + 6.;

/// Which way the dissolve sweeps and the dust drifts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum DissolveDirection {
    /// From the left edge to the right.
    #[default]
    Right,
    /// From the right edge to the left.
    Left,
    /// From the bottom edge up.
    Up,
    /// From the top edge down.
    Down,
}

/// How an element dissolves: EasyUI's `ParticleDeleteOptions`.
#[derive(Clone, Debug, PartialEq)]
pub struct ParticleDeleteOptions {
    /// How long (ms) the element takes to erode.
    pub duration: f32,
    /// How many particles to each 1,000 px² of the element.
    pub density: f32,
    /// The most particles; `None` is 700 with 4 CPU cores or fewer, 1400 otherwise.
    pub max_particles: Option<usize>,
    /// Which way the dissolve sweeps.
    pub direction: DissolveDirection,
    /// The colors of the particles; empty is EasyUI's neutral greys.
    pub colors: Vec<Hsla>,
}

impl Default for ParticleDeleteOptions {
    fn default() -> Self {
        Self {
            duration: 1100.,
            density: 14.,
            max_particles: None,
            direction: DissolveDirection::Right,
            colors: Vec::new(),
        }
    }
}

const DEFAULT_PARTICLE_COLORS: [u32; 5] = [0x8a8a8e, 0x71717a, 0x9ca3af, 0x6b7280, 0x78716c];

/// A speck of dust, from the element's top left corner.
struct Speck {
    t0: f32,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    life: f32,
    age: f32,
    size: f32,
    ph: f32,
    a0: f32,
    color: usize,
}

/// An element dissolving: EasyUI's `particleDelete()`.
pub(crate) struct Dissolve {
    /// Where the element was in the window when it started.
    rect: Bounds<Pixels>,
    pad: f32,
    start: Instant,
    last: Instant,
    queue: Vec<Speck>,
    next: usize,
    active: Vec<Speck>,
    palette: Vec<Hsla>,
    duration: f32,
    direction: DissolveDirection,
    done: bool,
}

impl Dissolve {
    pub(crate) fn new(rect: Bounds<Pixels>, options: &ParticleDeleteOptions, rng: &mut Rng) -> Self {
        let (width, height) = (f32::from(rect.size.width), f32::from(rect.size.height));
        let pad = (width.max(height) * 0.35).clamp(60., 140.).round();
        let max_particles = options.max_particles.unwrap_or_else(|| {
            let cores = std::thread::available_parallelism().map_or(8, |cores| cores.get());
            if cores <= 4 { 700 } else { 1400 }
        });
        let palette: Vec<Hsla> = if options.colors.is_empty() {
            DEFAULT_PARTICLE_COLORS.map(|color| rgba(color, 1.).into()).to_vec()
        } else {
            options.colors.clone()
        };
        let horizontal = matches!(options.direction, DissolveDirection::Right | DissolveDirection::Left);
        let sign = if matches!(options.direction, DissolveDirection::Right | DissolveDirection::Down) {
            1.
        } else {
            -1.
        };
        let (along_length, cross_length) = if horizontal { (width, height) } else { (height, width) };
        let count = (width * height * options.density / 1000.)
            .max(80.)
            .min(max_particles as f32)
            .round() as usize;
        let duration = options.duration;
        let mut queue: Vec<Speck> = (0..count)
            .map(|_| {
                let u = rng.next();
                let f = (u * 100. + SOFT) / (100. + SOFT);
                // The inverse of the sine ease of the mask: when the edge passes this speck.
                let t0 = (1. - 2. * f).clamp(-1., 1.).acos() / PI * duration;
                let a = u * along_length + (rng.next() - 0.5) * 3.;
                let c = rng.next() * cross_length;
                let along = sign * (24. + rng.next().powi(2) * 210.);
                let cross = if horizontal {
                    -(10. + rng.next() * 80.) + (rng.next() - 0.5) * 40.
                } else {
                    (rng.next() - 0.5) * 100.
                };
                let big = rng.next() < 0.06;
                let at = if sign > 0. { a } else { along_length - a };
                let (x, y, vx, vy) = if horizontal {
                    (at, c, along, cross)
                } else {
                    (c, at, cross, along)
                };
                Speck {
                    t0,
                    x,
                    y,
                    vx,
                    vy,
                    life: 520. + rng.next() * 620.,
                    age: 0.,
                    size: if big {
                        2.4 + rng.next() * 1.2
                    } else {
                        0.7 + rng.next() * 1.5
                    },
                    ph: rng.next() * PI * 2.,
                    a0: 0.55 + rng.next() * 0.45,
                    color: ((rng.next() * palette.len() as f32) as usize).min(palette.len() - 1),
                }
            })
            .collect();
        queue.sort_by(|p, q| p.t0.total_cmp(&q.t0));
        let now = Instant::now();
        Self {
            rect,
            pad,
            start: now,
            last: now,
            queue,
            next: 0,
            active: Vec::new(),
            palette,
            duration,
            direction: options.direction,
            done: false,
        }
    }

    /// How far (0 to 1, eased) the element has eroded at `now`.
    fn eroded(&self, now: Instant) -> f32 {
        let t = now.saturating_duration_since(self.start).as_secs_f32() * 1000.;
        let p = (t / self.duration).clamp(0., 1.);
        0.5 * (1. - (PI * p).cos())
    }

    /// One frame of the dissolve; it is done once the element has eroded and the last speck has faded.
    fn advance(&mut self, now: Instant) {
        let t = now.saturating_duration_since(self.start).as_secs_f32() * 1000.;
        let dt = (now.saturating_duration_since(self.last).as_secs_f32()).min(0.033);
        self.last = now;
        let sec = t / 1000.;
        while self.next < self.queue.len() && self.queue[self.next].t0 <= t {
            let speck = std::mem::replace(
                &mut self.queue[self.next],
                Speck {
                    t0: 0.,
                    x: 0.,
                    y: 0.,
                    vx: 0.,
                    vy: 0.,
                    life: 0.,
                    age: 0.,
                    size: 0.,
                    ph: 0.,
                    a0: 0.,
                    color: 0,
                },
            );
            self.active.push(speck);
            self.next += 1;
        }
        self.active.retain_mut(|q| {
            q.age += dt * 1000.;
            if q.age >= q.life {
                return false;
            }
            // Gentle curl noise gives the dust an organic drift.
            q.vx += (q.y * 0.021 + sec * 3.1 + q.ph).sin() * 70. * dt;
            q.vy += ((q.x * 0.019 + sec * 2.4 + q.ph).cos() * 70. - 20.) * dt;
            let damp = 1. - 0.6 * dt;
            q.vx *= damp;
            q.vy *= damp;
            q.x += q.vx * dt;
            q.y += q.vy * dt;
            true
        });
        let eroded = t >= self.duration;
        self.done = (eroded && self.next >= self.queue.len() && self.active.is_empty()) || t > self.duration + 2600.;
    }

    fn paint_specks(&self, window: &mut Window) {
        let pad = px(self.pad);
        let room = Bounds::new(
            point(self.rect.origin.x - pad, self.rect.origin.y - pad),
            size(self.rect.size.width + pad * 2., self.rect.size.height + pad * 2.),
        );
        let origin = self.rect.origin;
        window.with_content_mask(Some(ContentMask { bounds: room }), |window| {
            for q in &self.active {
                let k = q.age / q.life;
                let s = q.size * (1. - 0.5 * k);
                let alpha = q.a0 * (1. - k).powf(1.6);
                let color = self.palette[q.color];
                window.paint_quad(fill(
                    Bounds::new(
                        point(origin.x + px(q.x - s / 2.), origin.y + px(q.y - s / 2.)),
                        size(px(s), px(s)),
                    ),
                    color.opacity(alpha),
                ));
            }
        });
    }
}

/// Paints `ground` over the part of `bounds` that the mask of a dissolve `eroded` this far has made see-through.
fn paint_mask(window: &mut Window, bounds: Bounds<Pixels>, eroded: f32, direction: DissolveDirection, ground: Hsla) {
    let pos = eroded * (100. + SOFT);
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let length = match direction {
        DissolveDirection::Right | DissolveDirection::Left => width,
        _ => height,
    };
    // A span of the sweep (in %) as a rectangle of `bounds`.
    let span = |from: f32, to: f32| {
        let (a, b) = (from.clamp(0., 100.) / 100. * length, to.clamp(0., 100.) / 100. * length);
        let (x, y, w, h) = match direction {
            DissolveDirection::Right => (a, 0., b - a, height),
            DissolveDirection::Left => (width - b, 0., b - a, height),
            DissolveDirection::Down => (0., a, width, b - a),
            DissolveDirection::Up => (0., height - b, width, b - a),
        };
        Bounds::new(
            point(bounds.origin.x + px(x), bounds.origin.y + px(y)),
            size(px(w.max(0.)), px(h.max(0.))),
        )
    };
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        if pos - SOFT > 0. {
            window.paint_quad(fill(span(0., pos - SOFT), ground));
        }
        const BANDS: usize = 16;
        for band in 0..BANDS {
            let from = pos - SOFT + SOFT * band as f32 / BANDS as f32;
            let to = from + SOFT / BANDS as f32;
            if to <= 0. || from >= 100. {
                continue;
            }
            // The mask goes from transparent at `pos - SOFT` to opaque at `pos`: the ground shows by the rest.
            let shown = 1. - (band as f32 + 0.5) / BANDS as f32;
            window.paint_quad(fill(span(from, to), ground.opacity(shown)));
        }
    });
}

/// One of the pictures of a resource.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ParticleDeleteIcon {
    /// A shield.
    Shield,
    /// A stack of discs.
    Database,
    /// A chip with pins.
    Cpu,
    /// Two stacked sheets.
    #[default]
    Layers,
}

/// How finely the icons' curves are made into lines: 12 lines a curve, and one every 11.25° of an arc.
const ICON_FLATNESS: Flatness = Flatness {
    curve_steps: 12,
    arc_step: std::f32::consts::PI / 16.,
};

#[derive(Clone, Copy)]
enum Glyph {
    Item(ParticleDeleteIcon),
    Trash,
    Restore,
}

impl Glyph {
    fn paths(self) -> &'static [Contour] {
        static PATHS: OnceLock<Vec<Vec<Contour>>> = OnceLock::new();
        let paths = PATHS.get_or_init(|| {
            [
                "M12 3 4.5 6v5.5c0 4.4 3.2 8.2 7.5 9.5 4.3-1.3 7.5-5.1 7.5-9.5V6Z",
                "M4 6c0-1.7 3.6-3 8-3s8 1.3 8 3-3.6 3-8 3-8-1.3-8-3ZM4 6v6c0 1.7 3.6 3 8 3s8-1.3 8-3V6M4 12v6c0 \
                 1.7 3.6 3 8 3s8-1.3 8-3v-6",
                "M7 7h10v10H7ZM10 10h4v4h-4ZM10 3v4M14 3v4M10 17v4M14 17v4M3 10h4M3 14h4M17 10h4M17 14h4",
                "m12 3 9 5-9 5-9-5ZM3 12.5l9 5 9-5",
                "M4 7h16M10 11v6M14 11v6M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12M9 7V4h6v3",
                "M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5",
            ]
            .map(|data| svg_path::flatten(&svg_path::parse(data), ICON_FLATNESS))
            .to_vec()
        });
        let index = match self {
            Glyph::Item(ParticleDeleteIcon::Shield) => 0,
            Glyph::Item(ParticleDeleteIcon::Database) => 1,
            Glyph::Item(ParticleDeleteIcon::Cpu) => 2,
            Glyph::Item(ParticleDeleteIcon::Layers) => 3,
            Glyph::Trash => 4,
            Glyph::Restore => 5,
        };
        &paths[index]
    }
}

/// The original's `<Icon>`: a 24×24 path stroked 1.6 wide in `color`, drawn `size` px large.
fn icon(glyph: Glyph, size: f32, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let scale = f32::from(bounds.size.width) / 24.;
            let origin = bounds.origin;
            svg_path::stroke(
                window,
                glyph.paths(),
                |(x, y)| point(origin.x + px(x * scale), origin.y + px(y * scale)),
                1.6 * scale,
                color,
            );
        },
    )
    .flex_none()
    .size(px(size))
}

/// A resource in [`ParticleDelete`]'s list.
#[derive(Clone, Debug, PartialEq)]
pub struct ParticleDeleteItem {
    /// What tells the rows apart.
    pub id: SharedString,
    /// The first line.
    pub title: SharedString,
    /// Shown next to the pointer resting over the row, before `meta`.
    pub category: SharedString,
    /// The second line.
    pub description: SharedString,
    /// The picture on the left.
    pub icon: ParticleDeleteIcon,
    /// The status, shown with a green dot.
    pub tag: SharedString,
    /// Shown next to the pointer resting over the row, after `category`.
    pub meta: SharedString,
}

impl ParticleDeleteItem {
    fn sample(
        id: &'static str,
        (title, category, description): (&'static str, &'static str, &'static str),
        icon: ParticleDeleteIcon,
        (tag, meta): (&'static str, &'static str),
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            category: category.into(),
            description: description.into(),
            icon,
            tag: tag.into(),
            meta: meta.into(),
        }
    }

    /// EasyUI's three sample resources.
    pub fn samples() -> Vec<Self> {
        vec![
            Self::sample(
                "edge-cluster-iad1",
                ("Edge Cluster", "Infra", "12 workers · 42 ms latency"),
                ParticleDeleteIcon::Cpu,
                ("Healthy", "iad-1 · Primary route"),
            ),
            Self::sample(
                "auth-session-vault",
                ("Session Vault", "Security", "RSA-4096 · Rotation active"),
                ParticleDeleteIcon::Shield,
                ("Active", "Vault #01"),
            ),
            Self::sample(
                "redis-cache-layer",
                ("L2 Memory Cache", "Database", "1.2 GB · 99.8% hit ratio"),
                ParticleDeleteIcon::Database,
                ("Optimal", "Redis v7"),
            ),
        ]
    }
}

type ItemHandler = Rc<dyn Fn(&ParticleDeleteItem, &mut Window, &mut App)>;
type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// A list of resources whose rows dissolve into dust when deleted.
///
/// ```no_run
/// use egpui::ParticleDelete;
/// # fn view() -> impl gpui::IntoElement {
/// ParticleDelete::new("resources")
/// # }
/// ```
#[derive(IntoElement)]
pub struct ParticleDelete {
    id: ElementId,
    initial_items: Vec<ParticleDeleteItem>,
    options: ParticleDeleteOptions,
    on_item_deleted: Option<ItemHandler>,
    on_restore: Option<Handler>,
}

impl ParticleDelete {
    /// EasyUI's three sample resources.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            initial_items: ParticleDeleteItem::samples(),
            options: ParticleDeleteOptions::default(),
            on_item_deleted: None,
            on_restore: None,
        }
    }

    /// The resources listed at first.
    pub fn initial_items(mut self, items: impl IntoIterator<Item = ParticleDeleteItem>) -> Self {
        self.initial_items = items.into_iter().collect();
        self
    }

    /// How the rows dissolve.
    pub fn options(mut self, options: ParticleDeleteOptions) -> Self {
        self.options = options;
        self
    }

    /// Called once a row has dissolved.
    pub fn on_item_deleted(mut self, handler: impl Fn(&ParticleDeleteItem, &mut Window, &mut App) + 'static) -> Self {
        self.on_item_deleted = Some(Rc::new(handler));
        self
    }

    /// Called when the deleted rows are restored.
    pub fn on_restore(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_restore = Some(Rc::new(handler));
        self
    }
}

struct List {
    removed: Vec<SharedString>,
    dissolving: Vec<(SharedString, Dissolve)>,
    /// Where each row was drawn, for a dissolve to start from.
    rows: HashMap<SharedString, Bounds<Pixels>>,
    /// How many times each row has come back, so that it fades in again.
    returns: HashMap<SharedString, usize>,
    inner_height: Option<f32>,
    count: usize,
    /// The count before the last change and when it changed, while it slides out.
    previous_count: Option<(usize, Instant)>,
    rng: Rng,
    /// The `<button>`s, tab stops: the header's "Restore", the empty list's "Restore resources", and each row's delete.
    restore_focus: FocusHandle,
    empty_focus: FocusHandle,
    delete_focus: HashMap<SharedString, FocusHandle>,
    /// For each row dissolving, the row whose delete button gets the focus once it is gone (the one below it, or else
    /// above), and whether a key had moved the focus to its own button.
    focus_next: HashMap<SharedString, (Option<SharedString>, bool)>,
    /// The same, for the rows gone since the last frame.
    pending_focus: Vec<(Option<SharedString>, bool)>,
}

/// One `<button>`'s focus: its handle, whether it has the focus, and whether it shows `:focus-visible`.
#[derive(Clone)]
struct ButtonFocus {
    handle: FocusHandle,
    focused: bool,
    visible: bool,
}

impl ButtonFocus {
    fn new(handle: FocusHandle, window: &Window, cx: &App) -> Self {
        Self {
            focused: handle.is_focused(window),
            visible: is_focus_visible(&handle, window, cx),
            handle,
        }
    }
}

/// The buttons' `outline-none focus-visible:ring-2 focus-visible:ring-white/40 focus-visible:ring-offset-2
/// focus-visible:ring-offset-[#0b0b0c]`, under `index.css`'s `:focus-visible` outline, which wins over
/// `outline-none` (2px of `--indicator-active`, 2px out): the outline covers the white ring, which lies in the same
/// 2px, and leaves the ring's offset of the card's color.
fn focus_rings(radius: Pixels, indicator: Hsla) -> [gpui::Div; 2] {
    [
        outline(radius, 2., 0., rgb(CARD).into()),
        focus_visible(radius, indicator),
    ]
}

impl RenderOnce for ParticleDelete {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let initial_count = self.initial_items.len();
        let list = window.use_keyed_state(self.id.clone(), cx, |_, cx| List {
            removed: Vec::new(),
            dissolving: Vec::new(),
            rows: HashMap::new(),
            returns: HashMap::new(),
            inner_height: None,
            count: initial_count,
            previous_count: None,
            rng: Rng::new(),
            restore_focus: cx.focus_handle().tab_stop(true),
            empty_focus: cx.focus_handle().tab_stop(true),
            delete_focus: HashMap::new(),
            focus_next: HashMap::new(),
            pending_focus: Vec::new(),
        });
        let indicator = cx.theme().indicator_active;
        let now = Instant::now();
        let id = self.id.clone();
        let key = |name: String| ElementId::from((id.clone(), name));

        let (items, removed_count, busy_ids, inner_height, count, previous_count, pending_focus) =
            list.update(cx, |list, _| {
                let items: Vec<ParticleDeleteItem> = self
                    .initial_items
                    .iter()
                    .filter(|item| !list.removed.contains(&item.id))
                    .cloned()
                    .collect();
                if items.len() != list.count {
                    list.previous_count = Some((list.count, now));
                    list.count = items.len();
                }
                let busy: Vec<SharedString> = list.dissolving.iter().map(|(id, _)| id.clone()).collect();
                (
                    items,
                    list.removed.len(),
                    busy,
                    list.inner_height,
                    list.count,
                    list.previous_count,
                    std::mem::take(&mut list.pending_focus),
                )
            });

        // "Keep keyboard focus on something sensible after a row disappears": the neighbour's delete button, or else
        // the empty list's "Restore resources", or else the header's "Restore". Focusing a disabled button (the
        // neighbour dissolving too) does nothing.
        for (neighbour, from_key) in pending_focus {
            let target = {
                let list = list.read(cx);
                match neighbour.filter(|id| items.iter().any(|item| item.id == *id)) {
                    Some(id) if busy_ids.contains(&id) => None,
                    Some(id) => list.delete_focus.get(&id).cloned(),
                    None if items.is_empty() => Some(list.empty_focus.clone()),
                    None => Some(list.restore_focus.clone()),
                }
            };
            if let Some(target) = target {
                window.defer(cx, move |window, cx| {
                    if from_key {
                        focus::focus_from_key(&target, window, cx);
                    } else {
                        window.focus(&target, cx);
                    }
                });
            }
        }

        // The card's height follows its content's, after the content has been measured once.
        let height = inner_height.map(|target| motion::animate(window, cx, key("height".into()), target, spring()));

        // The count slides up when it changes: AnimatePresence mode="popLayout".
        let count_ease = Easing::CubicBezier(0.23, 1., 0.32, 1.);
        let count_t = previous_count.map(|(_, at)| (now.saturating_duration_since(at).as_secs_f32() / 0.2).min(1.));
        if count_t.is_some_and(|t| t < 1.) {
            window.request_animation_frame();
        }
        let eased = count_t.map_or(1., |t| count_ease.apply(t));
        let number = |value: usize, y: f32, opacity: f32| {
            div()
                .absolute()
                .left_0()
                .top(px(y))
                .opacity(opacity)
                .child(value.to_string())
        };
        let counter = div()
            .relative()
            .h_4()
            // `items-baseline` puts the 16px box 1px above the bottom of the title's 18px line (measured).
            .mb(px(1.))
            .min_w(px(6.6))
            .overflow_hidden()
            .text_size(px(11.))
            .line_height(px(16.5))
            .text_color(rgb(NEUTRAL_600))
            // The entering number keeps the room, as the exiting one pops out of the layout.
            .child(div().invisible().child(count.to_string()))
            .child(number(count, 8. * (1. - eased), eased))
            .when_some(previous_count.filter(|_| eased < 1.), |counter, (old, _)| {
                counter.child(number(old, -8. * eased, 1. - eased))
            });

        let restore = {
            let list = list.clone();
            let on_restore = self.on_restore.clone();
            Rc::new(move |window: &mut Window, cx: &mut App| {
                list.update(cx, |list, cx| {
                    for id in list.removed.drain(..) {
                        *list.returns.entry(id).or_default() += 1;
                    }
                    cx.notify();
                });
                if let Some(on_restore) = &on_restore {
                    on_restore(window, cx);
                }
            })
        };

        let restore_shown = motion::presence(
            window,
            cx,
            key("restore".into()),
            removed_count > 0,
            Tween::ease_in_out(0.18),
        );
        let restore_focus = ButtonFocus::new(list.read(cx).restore_focus.clone(), window, cx);
        let empty_focus = ButtonFocus::new(list.read(cx).empty_focus.clone(), window, cx);
        let header = div()
            .flex()
            .h_9()
            .items_center()
            .justify_between()
            .px_2p5()
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(18.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(NEUTRAL_300))
                            // `tracking-[0.01em]`
                            .child(TrackedText::new("Resources", 0.01)),
                    )
                    .child(counter),
            )
            .when_some(restore_shown, |header, shown| {
                let entering = removed_count > 0;
                let restore = restore.clone();
                let label = if removed_count > 1 {
                    format!("Restore {removed_count}")
                } else {
                    "Restore".into()
                };
                header.child(
                    div()
                        .id("restore")
                        .relative()
                        .left(px(if entering { 6. * (1. - shown) } else { 0. }))
                        .opacity(shown)
                        .mr(px(-4.))
                        .flex()
                        .h_7()
                        .items_center()
                        .gap_1p5()
                        .rounded(px(14.))
                        .px_2()
                        .text_size(px(11.5))
                        .line_height(px(17.25))
                        .text_color(rgb(NEUTRAL_500))
                        .cursor_pointer()
                        .hover(|button| button.text_color(rgb(NEUTRAL_200)))
                        .child(icon(Glyph::Restore, 12., rgb(NEUTRAL_500).into()))
                        .child(label)
                        .when(entering, |button| {
                            button
                                .track_focus(&restore_focus.handle)
                                .on_click(move |_, window, cx| restore(window, cx))
                        })
                        .when(restore_focus.visible, |button| {
                            button.children(focus_rings(px(14.), indicator))
                        }),
                )
            });

        let body = if items.is_empty() {
            let restore = restore.clone();
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_3()
                .py_10()
                .child(
                    div()
                        .size_6()
                        .rounded_full()
                        .border_1()
                        .border_dashed()
                        .border_color(gpui::white().opacity(0.15)),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .line_height(px(18.75))
                        .text_color(rgb(NEUTRAL_500))
                        .child("Nothing left. All dissolved."),
                )
                .child(
                    div()
                        .id("restore-resources")
                        .relative()
                        .rounded(px(14.))
                        .px_2p5()
                        .py_1p5()
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .text_color(rgb(NEUTRAL_300))
                        .underline()
                        .text_decoration_color(gpui::white().opacity(0.2))
                        .cursor_pointer()
                        .hover(|button| button.text_color(gpui::white()))
                        .track_focus(&empty_focus.handle)
                        .on_click(move |_, window, cx| restore(window, cx))
                        .child("Restore resources")
                        .when(empty_focus.visible, |button| {
                            button.children(focus_rings(px(14.), indicator))
                        }),
                )
                .into_any_element()
        } else {
            let returns: Vec<usize> = {
                let list = list.read(cx);
                items
                    .iter()
                    .map(|item| list.returns.get(&item.id).copied().unwrap_or(0))
                    .collect()
            };
            let rows: Vec<AnyElement> = items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    let busy = busy_ids.contains(&item.id);
                    let target = index as f32 * ROW_STEP;
                    let position = motion::animate(window, cx, key(format!("row-{}", item.id)), target, spring());
                    let comeback = returns[index];
                    let entering = Tween::ease_in_out(0.25);
                    let shown = motion::animate_from(
                        window,
                        cx,
                        key(format!("enter-{}-{comeback}", item.id)),
                        if comeback == 0 { 1. } else { 0. },
                        1.,
                        entering,
                    );
                    let handle = list.update(cx, |list, cx| {
                        list.delete_focus
                            .entry(item.id.clone())
                            .or_insert_with(|| cx.focus_handle().tab_stop(true))
                            .clone()
                    });
                    // Disabled while its row dissolves, the button leaves the tab order, but keeps the focus and its
                    // outline, as in Chrome (measured on easyui.site), under the row's mask.
                    let button_focus = ButtonFocus::new(handle, window, cx);
                    let neighbour = items.get(index + 1).or(index.checked_sub(1).and_then(|i| items.get(i)));
                    let delete = {
                        let (list, item, options) = (list.clone(), item.clone(), self.options.clone());
                        let neighbour = neighbour.map(|item| item.id.clone());
                        let handle = button_focus.handle.clone();
                        move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                            let from_key = is_focus_visible(&handle, window, cx);
                            list.update(cx, |list, cx| {
                                if list.dissolving.iter().any(|(id, _)| *id == item.id) {
                                    return;
                                }
                                list.focus_next.insert(item.id.clone(), (neighbour.clone(), from_key));
                                match list.rows.get(&item.id).copied() {
                                    Some(rect) if rect.size.width > px(0.) && rect.size.height > px(0.) => {
                                        let dissolve = Dissolve::new(rect, &options, &mut list.rng);
                                        list.dissolving.push((item.id.clone(), dissolve));
                                    }
                                    _ => list.removed.push(item.id.clone()),
                                }
                                cx.notify();
                            });
                        }
                    };
                    row(&list, item, busy, &button_focus, indicator, delete)
                        .relative()
                        .top(px(position - target + 8. * (1. - shown)))
                        .opacity(shown)
                        .into_any_element()
                })
                .collect();
            div()
                .mt_1()
                .flex()
                .flex_col()
                .gap_1p5()
                .children(rows)
                .into_any_element()
        };

        let measure = layout::write_bounds(&list, |list, bounds| {
            layout::set(&mut list.inner_height, Some(f32::from(bounds.size.height)))
        });

        let specks = {
            let (list, on_item_deleted, items) =
                (list.clone(), self.on_item_deleted.clone(), self.initial_items.clone());
            canvas(
                |_, _, _| {},
                move |_, _, window, cx| {
                    let now = Instant::now();
                    let (finished, busy) = list.update(cx, |list, cx| {
                        for (_, dissolve) in &mut list.dissolving {
                            dissolve.advance(now);
                        }
                        let mut finished = Vec::new();
                        list.dissolving.retain(|(id, dissolve)| {
                            if dissolve.done {
                                finished.push(id.clone());
                            }
                            !dissolve.done
                        });
                        for (_, dissolve) in &list.dissolving {
                            dissolve.paint_specks(window);
                        }
                        if !finished.is_empty() {
                            list.removed.extend(finished.iter().cloned());
                            cx.notify();
                        }
                        (finished, !list.dissolving.is_empty())
                    });
                    // A notify while painting does not draw the window again: without the frame asked for here, the
                    // card would keep the dissolved row's room until something else (the pointer) drew it.
                    if busy || !finished.is_empty() {
                        window.request_animation_frame();
                    }
                    list.update(cx, |list, _| {
                        for id in &finished {
                            if let Some(next) = list.focus_next.remove(id) {
                                list.pending_focus.push(next);
                            }
                        }
                    });
                    if let Some(on_item_deleted) = &on_item_deleted {
                        for id in finished {
                            if let Some(item) = items.iter().find(|item| item.id == id).cloned() {
                                let on_item_deleted = on_item_deleted.clone();
                                window.on_next_frame(move |window, cx| on_item_deleted(&item, window, cx));
                            }
                        }
                    }
                },
            )
            .absolute()
            .inset_0()
        };

        let white = gpui::white();
        div()
            .id(self.id.clone())
            .relative()
            .mx_auto()
            .w_full()
            .max_w(px(512.))
            .child(
                div()
                    .w_full()
                    .overflow_hidden()
                    .rounded(px(25.2))
                    .bg(rgb(CARD))
                    .text_color(rgb(NEUTRAL_100))
                    .when_some(height, |card, height| card.h(px(height)))
                    // `inset 0 1px 0 rgba(255,255,255,0.05)`: a line along the top edge, inside, thinning on the corners.
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(25.2))
                            .border_t_1()
                            .border_color(white.opacity(0.05)),
                    )
                    .shadow(vec![
                        theme::shadow(0., 0., 0., 1., white.opacity(0.07)),
                        theme::shadow(0., 1., 2., 0., gpui::black().opacity(0.4)),
                        theme::shadow(0., 28., 56., -28., gpui::black().opacity(0.85)),
                    ])
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .p_2()
                            .child(header)
                            .child(body)
                            .child(measure),
                    ),
            )
            .child(deferred(specks))
    }
}

/// A resource's row: `group flex items-center gap-3 rounded-xl px-3 py-2.5`.
fn row(
    list: &Entity<List>,
    item: &ParticleDeleteItem,
    busy: bool,
    focus: &ButtonFocus,
    indicator: Hsla,
    delete: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let white = gpui::white();
    // `ring-1`: a line right outside the box. A GPUI shadow would also fill the box, under its see-through `bg-white/*`.
    let ring = |radius: f32, opacity: f32| outline(px(radius), 1., 0., white.opacity(opacity));
    let group: SharedString = format!("row-{}", item.id).into();
    let delete_group: SharedString = format!("delete-{}", item.id).into();
    let overlay = {
        let (list, id) = (list.clone(), item.id.clone());
        canvas(
            {
                let (list, id) = (list.clone(), id.clone());
                move |bounds, _, cx| {
                    list.update(cx, |list, _| list.rows.insert(id.clone(), bounds));
                }
            },
            move |bounds, _, window, cx| {
                let list = list.read(cx);
                if let Some((_, dissolve)) = list.dissolving.iter().find(|(row, _)| *row == id) {
                    let eroded = if dissolve.done {
                        1.
                    } else {
                        dissolve.eroded(Instant::now())
                    };
                    paint_mask(window, bounds, eroded, dissolve.direction, rgba(CARD, 1.).into());
                }
            },
        )
        .absolute()
        .inset_0()
    };

    div()
        .id(ElementId::from(group.clone()))
        .group(group.clone())
        .flex()
        .items_center()
        .gap_3()
        .rounded(px(19.6))
        .bg(white.opacity(0.025))
        .px_3()
        .py_2p5()
        // `focus-within:bg-white/[0.045]`
        .when(focus.focused, |row| row.bg(white.opacity(0.045)))
        .relative()
        .when(!busy, |row| {
            row.hover(|row| row.bg(white.opacity(0.045)))
                .tooltip(html_title::tooltip(format!("{} · {}", item.category, item.meta).into()))
        })
        .child(
            div()
                .flex()
                .size_8()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(14.))
                .bg(white.opacity(0.04))
                .relative()
                .child(ring(14., 0.06))
                .child(icon(Glyph::Item(item.icon), 15., rgb(NEUTRAL_400).into())),
        )
        .child(
            div()
                .min_w_0()
                .flex_1()
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(16.25))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(NEUTRAL_100))
                        // `truncate tracking-[-0.01em]`
                        .child(TrackedText::new(item.title.clone(), -0.01).truncate()),
                )
                .child(
                    div()
                        .mt_0p5()
                        .truncate()
                        .text_size(px(12.))
                        .line_height(px(15.))
                        .text_color(rgb(NEUTRAL_500))
                        .child(TruncatedText::new(item.description.clone())),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_1p5()
                .text_size(px(11.))
                .line_height(px(16.5))
                .text_color(rgb(NEUTRAL_500))
                .child(
                    div()
                        .size_1p5()
                        .rounded_full()
                        .bg(rgb(EMERALD_400))
                        .shadow(vec![theme::shadow(0., 0., 8., 0., Hsla::from(rgba(0x34d399, 0.55)))]),
                )
                .child(item.tag.clone()),
        )
        .child(
            div()
                .id("delete")
                .relative()
                .group(delete_group.clone())
                .mr(px(-4.))
                .flex()
                .size_9()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(14.))
                // `opacity-0`, and `group-focus-within:opacity-100`, `focus-visible:opacity-100`
                .opacity(if focus.focused { 1. } else { 0. })
                .when(!busy, |button| {
                    button
                        .cursor_pointer()
                        .group_hover(group.clone(), |button| button.opacity(1.))
                        .hover(|button| button.bg(Hsla::from(rgb(ROSE_500)).opacity(0.1)))
                        .track_focus(&focus.handle)
                        .on_click(delete)
                })
                .when(focus.visible, |button| button.children(focus_rings(px(14.), indicator)))
                .child(
                    div()
                        .relative()
                        .size(px(15.))
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .group_hover(delete_group.clone(), |icon| icon.opacity(0.))
                                .child(icon(Glyph::Trash, 15., rgb(NEUTRAL_600).into())),
                        )
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .opacity(0.)
                                .group_hover(delete_group.clone(), |icon| icon.opacity(1.))
                                .child(icon(Glyph::Trash, 15., rgb(ROSE_300).into())),
                        ),
                ),
        )
        .when(!busy, |row| {
            row.child(ring(19.6, 0.06).group_hover(group.clone(), |ring| ring.border_color(white.opacity(0.11))))
        })
        .child(overlay)
}

/// What [`ParticleDeleteContainer`] gives the function that makes its content.
#[derive(Clone)]
pub struct ParticleDeleteHandle {
    deleting: bool,
    delete: Handler,
}

impl ParticleDeleteHandle {
    /// Whether the content is dissolving.
    pub fn is_deleting(&self) -> bool {
        self.deleting
    }

    /// Starts the dissolve: EasyUI's `handleDelete`.
    pub fn delete(&self, window: &mut Window, cx: &mut App) {
        (self.delete)(window, cx);
    }
}

type Content = Box<dyn FnOnce(&ParticleDeleteHandle, &mut Window, &mut App) -> AnyElement>;

/// Dissolves its content into dust: EasyUI's `ParticleDeleteContainer`. The content stays hidden once it has
/// dissolved; remove it in [`ParticleDeleteContainer::on_delete`].
///
/// ```no_run
/// use egpui::ParticleDeleteContainer;
/// use gpui::{IntoElement, InteractiveElement, ParentElement, StatefulInteractiveElement, div};
/// # fn view() -> impl gpui::IntoElement {
/// ParticleDeleteContainer::new("card", |handle, _, _| {
///     let handle = handle.clone();
///     div()
///         .id("delete")
///         .child("Delete")
///         .on_click(move |_, window, cx| handle.delete(window, cx))
///         .into_any_element()
/// })
/// # }
/// ```
#[derive(IntoElement)]
pub struct ParticleDeleteContainer {
    id: ElementId,
    options: ParticleDeleteOptions,
    ground: Option<Hsla>,
    on_delete: Option<Handler>,
    content: Content,
}

impl ParticleDeleteContainer {
    /// A container whose content `content` makes, given the handle to start the dissolve.
    pub fn new(
        id: impl Into<ElementId>,
        content: impl FnOnce(&ParticleDeleteHandle, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            options: ParticleDeleteOptions::default(),
            ground: None,
            on_delete: None,
            content: Box::new(content),
        }
    }

    /// How the content dissolves.
    pub fn options(mut self, options: ParticleDeleteOptions) -> Self {
        self.options = options;
        self
    }

    /// The color behind the content, which it fades into (the theme's background by default).
    pub fn ground(mut self, color: impl Into<Hsla>) -> Self {
        self.ground = Some(color.into());
        self
    }

    /// Called once the content has dissolved.
    pub fn on_delete(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_delete = Some(Rc::new(handler));
        self
    }
}

struct Container {
    dissolve: Option<Dissolve>,
    /// Whether the content has dissolved, and stays hidden.
    gone: bool,
    bounds: Bounds<Pixels>,
    rng: Rng,
}

impl RenderOnce for ParticleDeleteContainer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| Container {
            dissolve: None,
            gone: false,
            bounds: Bounds::default(),
            rng: Rng::new(),
        });
        let ground = self.ground.unwrap_or(cx.theme().bg);
        let deleting = state.read(cx).dissolve.is_some();
        let handle = ParticleDeleteHandle {
            deleting,
            delete: {
                let (state, options, on_delete) = (state.clone(), self.options.clone(), self.on_delete.clone());
                Rc::new(move |window: &mut Window, cx: &mut App| {
                    let started = state.update(cx, |state, cx| {
                        if state.dissolve.is_some() || state.gone {
                            return true;
                        }
                        let rect = state.bounds;
                        if rect.size.width <= px(0.) || rect.size.height <= px(0.) {
                            return false;
                        }
                        state.dissolve = Some(Dissolve::new(rect, &options, &mut state.rng));
                        cx.notify();
                        true
                    });
                    if !started && let Some(on_delete) = &on_delete {
                        on_delete(window, cx);
                    }
                })
            },
        };
        let content = (self.content)(&handle, window, cx);
        let on_delete = self.on_delete.clone();

        let overlay = {
            let state = state.clone();
            canvas(
                {
                    let state = state.clone();
                    move |bounds, _, cx| state.update(cx, |state, _| state.bounds = bounds)
                },
                move |bounds, _, window, cx| {
                    let state = state.read(cx);
                    if state.gone {
                        window.paint_quad(fill(bounds, ground));
                    } else if let Some(dissolve) = &state.dissolve {
                        paint_mask(
                            window,
                            bounds,
                            dissolve.eroded(Instant::now()),
                            dissolve.direction,
                            ground,
                        );
                    }
                },
            )
            .absolute()
            .inset_0()
        };
        let specks = canvas(
            |_, _, _| {},
            move |_, _, window, cx| {
                let finished = state.update(cx, |state, cx| {
                    let Some(dissolve) = &mut state.dissolve else {
                        return false;
                    };
                    dissolve.advance(Instant::now());
                    if dissolve.done {
                        state.dissolve = None;
                        state.gone = true;
                        cx.notify();
                        return true;
                    }
                    dissolve.paint_specks(window);
                    false
                });
                // Also on the frame it finishes: a notify while painting does not draw the window again, and
                // `on_delete` waits for the next frame.
                if finished || state.read(cx).dissolve.is_some() {
                    window.request_animation_frame();
                }
                if finished && let Some(on_delete) = on_delete.clone() {
                    window.on_next_frame(move |window, cx| on_delete(window, cx));
                }
            },
        )
        .absolute()
        .inset_0();

        div()
            .id(self.id)
            .relative()
            .child(content)
            .child(overlay)
            .child(deferred(specks))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specks_leave_as_the_edge_passes_them() {
        let rect = Bounds::new(point(px(0.), px(0.)), size(px(200.), px(50.)));
        let dissolve = Dissolve::new(rect, &ParticleDeleteOptions::default(), &mut Rng::new());
        // 200 × 50 × 14 / 1000 = 140 specks.
        assert_eq!(dissolve.queue.len(), 140);
        for speck in &dissolve.queue {
            // The mask passes a point at `u` when f = (u·100 + SOFT) / (100 + SOFT), f = (1 - cos(πp)) / 2.
            let p = speck.t0 / 1100.;
            let f = 0.5 * (1. - (PI * p).cos());
            let u = (f * (100. + SOFT) - SOFT) / 100.;
            assert!((u * 200. - speck.x).abs() <= 1.5 + 1e-3);
        }
        assert!(dissolve.queue.windows(2).all(|pair| pair[0].t0 <= pair[1].t0));
    }
}
