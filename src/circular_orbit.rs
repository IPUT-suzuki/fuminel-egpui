//! EasyUI's Circular Orbit (<https://easyui.site/components/circular-orbit>).
//!
//! ## EasyUI との違い
//!
//! - `scale` は、タイルの幅・高さ・角丸・影を掛けて代えた
//! - タイルの `rotate`（±4°）と、遠いタイルの `filter: blur` は無い（GPUI の div と画像は回せず、ぼかせない）
//! - 見出しの `tracking-[-0.065em]` は、`text::TrackedText` で、行を字の形にしてから、字を 1 つごとに 0.065em ずつ左へずらして描いて代えた
//! - 見出しの大きさ（`text-5xl sm:text-7xl md:text-8xl`）は、画面の幅の代わりに窓の幅で選ぶ
//! - `className`・`containerClassName`・`titleClassName` は無い
//! - 画像は GPUI の `img` で読む。アプリが http client を渡していないと読めず、タイルの地の色だけが出る
//! - `prefers-reduced-motion` で止まる動きは無い

use web_time::Instant;

use gpui::{
    App, ElementId, FontWeight, IntoElement, ObjectFit, ParentElement, RenderOnce, SharedString, Window, div, hsla,
    img, prelude::*, px, relative,
};

use crate::layout;
use crate::tailwind::{self, BREAKPOINT_MD, BREAKPOINT_SM};
use crate::text::TrackedText;
use crate::theme::{self, ActiveTheme};

const TILE_RADIUS: f32 = 6.;
const TILE_SIZE: f32 = 92.;
const FRONT_SCALE: f32 = 1.;
const BACK_SCALE: f32 = 0.42;
const FRONT_OPACITY: f32 = 1.;
const BACK_OPACITY: f32 = 0.42;

/// A tile of a [`CircularOrbit`].
#[derive(Clone, Debug)]
pub struct OrbitItem {
    id: SharedString,
    src: SharedString,
    alt: Option<SharedString>,
    size: Option<f32>,
}

impl OrbitItem {
    /// A 92px tile showing the image at `src` (a URL or a path).
    pub fn new(id: impl Into<SharedString>, src: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            src: src.into(),
            alt: None,
            size: None,
        }
    }

    /// What the image shows.
    pub fn alt(mut self, alt: impl Into<SharedString>) -> Self {
        self.alt = Some(alt.into());
        self
    }

    /// The side of the square tile, in pixels.
    pub fn size(mut self, size: f32) -> Self {
        self.size = Some(size);
        self
    }
}

const DEFAULT_ITEMS: [(&str, &str, &str); 14] = [
    (
        "01",
        "https://images.unsplash.com/photo-1535713875002-d1d0cf377fde?w=500&q=90",
        "Portrait",
    ),
    (
        "02",
        "https://images.unsplash.com/photo-1519608487953-e999c86e7455?w=500&q=90",
        "Landscape",
    ),
    (
        "03",
        "https://images.unsplash.com/photo-1557682250-33bd709cbe85?w=500&q=90",
        "Abstract artwork",
    ),
    (
        "04",
        "https://images.unsplash.com/photo-1513364776144-60967b0f800f?w=500&q=90",
        "Artwork",
    ),
    (
        "05",
        "https://images.unsplash.com/photo-1518709268805-4e9042af9f23?w=500&q=90",
        "Abstract artwork",
    ),
    (
        "06",
        "https://images.unsplash.com/photo-1550745165-9bc0b252726f?w=500&q=90",
        "Abstract artwork",
    ),
    (
        "07",
        "https://images.unsplash.com/photo-1549490349-8643362247b5?w=500&q=90",
        "Abstract artwork",
    ),
    (
        "08",
        "https://images.unsplash.com/photo-1541701494587-cb58502866ab?w=500&q=90",
        "Abstract artwork",
    ),
    (
        "09",
        "https://images.unsplash.com/photo-1552083375-1447ce886485?w=500&q=90",
        "Nature",
    ),
    (
        "10",
        "https://images.unsplash.com/photo-1515405295579-ba7b45403062?w=500&q=90",
        "Artwork",
    ),
    (
        "11",
        "https://images.unsplash.com/photo-1531058020387-3be344556be6?w=500&q=90",
        "Artwork",
    ),
    (
        "12",
        "https://images.unsplash.com/photo-1531058020387-3be344556be6?w=500&q=90",
        "Creative artwork",
    ),
    (
        "13",
        "https://images.unsplash.com/photo-1549490349-8643362247b5?w=500&q=90",
        "Abstract artwork",
    ),
    (
        "14",
        "https://images.unsplash.com/photo-1579783902614-a3fb3927b6a5?w=500&q=90",
        "Artwork",
    ),
];

/// A circle of image tiles orbiting a centered title: tiles in front are larger and clearer than those behind.
///
/// ```no_run
/// use egpui::CircularOrbit;
/// # fn view() -> impl gpui::IntoElement {
/// CircularOrbit::new("gallery").title("Orbit").radius(240.)
/// # }
/// ```
#[derive(IntoElement)]
pub struct CircularOrbit {
    id: ElementId,
    items: Vec<OrbitItem>,
    title: SharedString,
    speed: f32,
    radius: f32,
    pause_on_hover: bool,
}

impl CircularOrbit {
    /// Fourteen Unsplash images orbiting "Push". `id` keeps the rotation from one frame to the next.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            items: DEFAULT_ITEMS
                .iter()
                .map(|&(id, src, alt)| OrbitItem::new(id, src).alt(alt))
                .collect(),
            title: "Push".into(),
            speed: 0.00022,
            radius: 270.,
            pause_on_hover: true,
        }
    }

    /// The tiles to place around the orbit.
    pub fn items(mut self, items: impl IntoIterator<Item = OrbitItem>) -> Self {
        self.items = items.into_iter().collect();
        self
    }

    /// The centered headline.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = title.into();
        self
    }

    /// Radians per millisecond: smaller is slower.
    pub fn speed(mut self, speed: f32) -> Self {
        self.speed = speed;
        self
    }

    /// The orbit's radius in pixels when there is room for it.
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    /// Whether the orbit eases to a stop while the pointer is over it.
    pub fn pause_on_hover(mut self, pause: bool) -> Self {
        self.pause_on_hover = pause;
        self
    }
}

struct Orbit {
    rotation: f32,
    current_speed: f32,
    hovered: bool,
    last_frame: Option<Instant>,
    width: Option<f32>,
}

/// Where tile `index` of `total` is at `rotation`: its offset from the center, scale, opacity and depth (0 behind,
/// 1 in front).
fn place(rotation: f32, index: usize, total: usize, radius: f32) -> (f32, f32, f32, f32, f32) {
    let angle = rotation + std::f32::consts::TAU * index as f32 / total as f32;
    let depth = (angle.cos() + 1.) / 2.;
    (
        angle.cos() * radius,
        angle.sin() * radius,
        BACK_SCALE + depth * (FRONT_SCALE - BACK_SCALE),
        BACK_OPACITY + depth * (FRONT_OPACITY - BACK_OPACITY),
        depth,
    )
}

fn z_index(depth: f32) -> i32 {
    (10. + depth * 100.).round() as i32
}

/// The radius that keeps every tile inside a container `width` wide.
fn fitted_radius(radius: f32, width: Option<f32>) -> f32 {
    match width {
        Some(width) => radius.min(width / 2. - TILE_SIZE / 2. - 8.).max(40.),
        None => radius,
    }
}

impl RenderOnce for CircularOrbit {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let speed = self.speed;
        let state = window.with_id(self.id.clone(), |window| {
            window.use_keyed_state("orbit", cx, |_, _| Orbit {
                rotation: 0.,
                current_speed: speed,
                hovered: false,
                last_frame: None,
                width: None,
            })
        });
        let pause_on_hover = self.pause_on_hover;
        let (rotation, width) = state.update(cx, |orbit, _| {
            let now = Instant::now();
            let delta = orbit
                .last_frame
                .map_or(0., |last| now.duration_since(last).as_secs_f32() * 1000.);
            orbit.last_frame = Some(now);
            let target = if pause_on_hover && orbit.hovered { 0. } else { speed };
            orbit.current_speed += (target - orbit.current_speed) * 0.08;
            orbit.rotation += delta * orbit.current_speed;
            (orbit.rotation, orbit.width)
        });
        window.request_animation_frame();

        let radius = fitted_radius(self.radius, width);
        let total = self.items.len().max(1);
        let dark = theme.is_dark();
        let mut tiles: Vec<_> = self
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| (place(rotation, index, total, radius), item))
            .collect();
        // The closest tile paints on top; the title's z-index is 90, so the closest tiles cover it.
        tiles.sort_by_key(|((.., depth), _)| z_index(*depth));
        let behind_title = tiles
            .iter()
            .take_while(|((.., depth), _)| z_index(*depth) <= 90)
            .count();

        let tile_bg = if dark {
            tailwind::NEUTRAL_800
        } else {
            tailwind::NEUTRAL_200
        };
        let hairline = if dark {
            hsla(0., 0., 1., 0.06)
        } else {
            hsla(0., 0., 0., 0.04)
        };
        let mut tiles: Vec<_> = tiles
            .into_iter()
            .map(|((x, y, scale, opacity, _), item)| {
                let side = item.size.unwrap_or(TILE_SIZE) * scale;
                let rounding = px(TILE_RADIUS * scale);
                div()
                    .absolute()
                    .left(relative(0.5))
                    .top(relative(0.5))
                    .ml(px(x - side / 2.))
                    .mt(px(y - side / 2.))
                    .size(px(side))
                    .opacity(opacity)
                    .rounded(rounding)
                    .overflow_hidden()
                    .bg(gpui::rgb(tile_bg))
                    .shadow(vec![theme::shadow(
                        0.,
                        12. * scale,
                        40. * scale,
                        0.,
                        hsla(0., 0., 0., 0.1),
                    )])
                    .child(
                        img(item.src.clone())
                            .id(SharedString::from(format!("orbit-tile-{}", item.id)))
                            .size_full()
                            .rounded(rounding)
                            .object_fit(ObjectFit::Cover),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(rounding)
                            .border_1()
                            .border_color(hairline),
                    )
            })
            .collect();
        let in_front = tiles.split_off(behind_title);

        let viewport = window.viewport_size().width;
        let title_color = if dark {
            theme.text_primary
        } else {
            gpui::rgb(0x050505).into()
        };
        // `text-5xl sm:text-7xl md:text-8xl leading-none`: their line height is 1 already.
        let title_size = if viewport >= BREAKPOINT_MD {
            96.
        } else if viewport >= BREAKPOINT_SM {
            72.
        } else {
            48.
        };
        let font_size = window.rem_size() * (title_size / 16.);
        let title = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .font_family(theme.font_sans.clone())
            .font_weight(FontWeight::NORMAL)
            .text_size(font_size)
            .line_height(font_size)
            .text_color(title_color)
            // `tracking-[-0.065em]`
            .child(TrackedText::new(self.title.clone(), -0.065));

        let measure = {
            let state = state.clone();
            layout::on_bounds(move |bounds, _, cx| {
                let width = f32::from(bounds.size.width);
                state.update(cx, |orbit, _| orbit.width = Some(width));
            })
        };

        let mut orbit = div().relative().w_full().max_w(px(760.)).max_h(px(760.));
        orbit.style().aspect_ratio = Some(1.);
        let orbit = orbit.child(measure).children(tiles).child(title).children(in_front);

        let mut section = div()
            .id(self.id)
            .relative()
            .flex()
            .w_full()
            .min_h((viewport * 0.9).min(px(600.)))
            .items_center()
            .justify_center()
            .overflow_hidden();
        if pause_on_hover {
            section = section.on_hover(move |hovered, _, cx| {
                state.update(cx, |orbit, _| orbit.hovered = *hovered);
            });
        }
        section.child(orbit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_tile_starts_in_front_on_the_right() {
        let (x, y, scale, opacity, depth) = place(0., 0, 4, 100.);
        assert!((x - 100.).abs() < 1e-4 && y.abs() < 1e-4);
        assert_eq!((scale, opacity, depth), (1., 1., 1.));
        let (x, _, scale, ..) = place(0., 2, 4, 100.);
        assert!((x + 100.).abs() < 1e-3 && (scale - BACK_SCALE).abs() < 1e-5);
    }

    #[test]
    fn the_radius_shrinks_to_fit_a_narrow_container() {
        assert_eq!(fitted_radius(270., None), 270.);
        assert_eq!(fitted_radius(270., Some(760.)), 270.);
        assert_eq!(fitted_radius(270., Some(400.)), 146.);
        assert_eq!(fitted_radius(270., Some(100.)), 40.);
    }
}
