//! A folder with three sheets of paper in it, behind a front of dark frosted glass: under the pointer the sheets fan
//! out of it. It stands for a work on a shelf. It is not one of EasyUI's components; it was drawn for Fuminel's
//! library.
//!
//! GPUI has no `backdrop-filter`. What lies behind the glass is only the folder's back and its sheets, so the blurred
//! picture of them is drawn once by resvg, for the sheets at rest and for the sheets fanned out, and the two are mixed
//! as the sheets move.

use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc};

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Corners, ElementId, Hsla, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, PathBuilder, Pixels, Point, RenderImage, RenderOnce, Rgba, SharedString, Styled, Window, canvas,
    div, linear_color_stop, linear_gradient, point, prelude::*, px, rgb,
};

use crate::canvas_2d::svg_image;
use crate::focus::{accepts_click, focus_ring, is_focus_visible, keyed_focus};
use crate::motion::{Easing, Tween, animate, lerp};
use crate::overlay::child_id;
use crate::theme::{ActiveTheme, shadow};

/// The folder is drawn on a sheet of this size, and scaled to the width it is given.
const WIDTH: f32 = 232.;
const HEIGHT: f32 = 204.;
/// The top of the glass, and its outline from there.
const GLASS_TOP: f32 = 76.;
const GLASS: &str = "M0 22Q0 0 22 0H92C112 0 116 26 136 26H210Q232 26 232 48V104Q232 128 208 128H24Q0 128 0 104Z";
/// A sheet of paper before it is turned: its left, top, width and height.
const SHEET: [f32; 4] = [34., 22., 164., 150.];
const SHEET_RADIUS: f32 = 12.;
/// The sheets go a little too far, then come back.
const FAN: Tween = Tween::new(0.45, Easing::CubicBezier(0.3, 1.35, 0.5, 1.));

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MenuHandler = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;

/// The colors of the back of a [`PaperFolder`], which the glass lets through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PaperFolderTone {
    /// Pink through sea blue to indigo.
    #[default]
    Indigo,
    /// Young leaves to deep green.
    Green,
    /// Crimson to orange.
    Crimson,
    /// Silver to ink.
    Ink,
    /// Yellow through orange to black.
    Amber,
    /// Night purple to pink.
    Cherry,
    /// Pale blue to navy.
    Slate,
    /// Sand to wine.
    Sand,
}

impl PaperFolderTone {
    /// Every tone.
    pub const ALL: [Self; 8] = [
        Self::Indigo,
        Self::Green,
        Self::Crimson,
        Self::Ink,
        Self::Amber,
        Self::Cherry,
        Self::Slate,
        Self::Sand,
    ];

    /// The angle of the gradient as CSS counts it, and its colors with their places.
    fn gradient(self) -> (f32, &'static [(&'static str, f32)]) {
        match self {
            Self::Indigo => (
                160.,
                &[("#f3c6de", 0.), ("#5cc3d4", 0.35), ("#27408c", 0.65), ("#1b1546", 1.)],
            ),
            Self::Green => (130., &[("#b9c98e", 0.), ("#5f8a2f", 0.4), ("#12280f", 1.)]),
            Self::Crimson => (
                115.,
                &[("#4d0a14", 0.), ("#d92f25", 0.4), ("#ff9a35", 0.7), ("#23305c", 1.)],
            ),
            Self::Ink => (140., &[("#d9dade", 0.), ("#6b6e76", 0.4), ("#17181b", 1.)]),
            Self::Amber => (100., &[("#f2cd5c", 0.), ("#ff7a30", 0.35), ("#15161a", 0.7)]),
            Self::Cherry => (150., &[("#1b1b3a", 0.), ("#5b2a86", 0.45), ("#e0567a", 1.)]),
            Self::Slate => (140., &[("#dfe6f5", 0.), ("#7c8fd6", 0.4), ("#1a1f4d", 1.)]),
            Self::Sand => (120., &[("#f7efe6", 0.), ("#d8a48f", 0.4), ("#5a2a3a", 1.)]),
        }
    }

    /// An SVG gradient of the tone over the box at `x`, `y`, as CSS's `linear-gradient` fills one.
    fn definition(self, [x, y, w, h]: [f32; 4]) -> String {
        let (angle, stops) = self.gradient();
        let (sin, cos) = angle.to_radians().sin_cos();
        let half = ((w * sin).abs() + (h * cos).abs()) / 2.;
        let (cx, cy) = (x + w / 2., y + h / 2.);
        let stops: String = stops
            .iter()
            .map(|(color, at)| format!("<stop offset=\"{at}\" stop-color=\"{color}\"/>"))
            .collect();
        format!(
            "<linearGradient id=\"tone\" gradientUnits=\"userSpaceOnUse\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\">{stops}\
             </linearGradient>",
            cx - sin * half,
            cy + cos * half,
            cx + sin * half,
            cy - cos * half,
        )
    }
}

/// The back of the folder.
const BACK: [f32; 4] = [6., 18., 220., 178.];

/// Where a sheet is moved, and how many degrees it is turned about a point below it.
#[derive(Clone, Copy)]
struct Turn {
    x: f32,
    y: f32,
    degrees: f32,
}

impl Turn {
    /// The left sheet, the right one and the one in front, `along` of the way from rest to fanned out.
    fn all(along: f32) -> [Self; 3] {
        let turn = |x: f32, y: f32, from: f32, to: f32| Self {
            x: x * along,
            y: y * along,
            degrees: lerp(from, to, along),
        };
        [
            turn(-30., -18., -2., -11.),
            turn(30., -18., 2., 11.),
            turn(0., -26., 0., 0.),
        ]
    }

    const PIVOT: (f32, f32) = (SHEET[0] + SHEET[2] / 2., SHEET[1] + SHEET[3] * 1.2);

    fn apply(self, (x, y): (f32, f32)) -> (f32, f32) {
        let (sin, cos) = self.degrees.to_radians().sin_cos();
        let (dx, dy) = (x - Self::PIVOT.0, y - Self::PIVOT.1);
        (
            Self::PIVOT.0 + dx * cos - dy * sin + self.x,
            Self::PIVOT.1 + dx * sin + dy * cos + self.y,
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Picture {
    Back,
    /// The glass, with the sheets fanned out behind it or not.
    Glass {
        fanned: bool,
        /// The ground around the folder, which shows a little at the glass's sides.
        ground: u32,
    },
    Swatch,
}

type PictureKey = (PaperFolderTone, Picture, u32, u32);

thread_local! {
    static PICTURES: RefCell<HashMap<PictureKey, Arc<RenderImage>>> = RefCell::new(HashMap::new());
}

/// The picture at `width` × `height` pixels of the screen. It is kept for the next frame.
fn picture(tone: PaperFolderTone, picture: Picture, (width, height): (f32, f32), cx: &App) -> Option<Arc<RenderImage>> {
    let key = (tone, picture, width.ceil() as u32, height.ceil() as u32);
    PICTURES.with_borrow_mut(|pictures| {
        if let Some(picture) = pictures.get(&key) {
            return Some(picture.clone());
        }
        if pictures.len() > 128 {
            pictures.clear();
        }
        let drawn = svg_image(&svg(key), cx)?;
        pictures.insert(key, drawn.clone());
        Some(drawn)
    })
}

fn svg((tone, picture, width, height): PictureKey) -> String {
    let [x, y, w, h] = BACK;
    let back = format!("<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" rx=\"22\" fill=\"url(#tone)\"/>");
    let (view, body) = match picture {
        Picture::Back => (
            format!("0 0 {WIDTH} {HEIGHT}"),
            format!("<defs>{}</defs>{back}", tone.definition(BACK)),
        ),
        Picture::Swatch => (
            "0 0 16 12".to_owned(),
            format!(
                "<defs>{}</defs><rect width=\"16\" height=\"12\" rx=\"3\" fill=\"url(#tone)\"/>",
                tone.definition([0., 0., 16., 12.])
            ),
        ),
        Picture::Glass { fanned, ground } => {
            let [left, top, w, h] = SHEET;
            let (px, py) = Turn::PIVOT;
            let sheets: String = Turn::all(if fanned { 1. } else { 0. })
                .iter()
                .map(|turn| {
                    format!(
                        "<rect x=\"{left}\" y=\"{top}\" width=\"{w}\" height=\"{h}\" rx=\"{SHEET_RADIUS}\" fill=\"#eceef2\" \
                         transform=\"translate({} {}) rotate({} {px} {py})\"/>",
                        turn.x, turn.y, turn.degrees
                    )
                })
                .collect();
            (
                format!("0 {GLASS_TOP} {WIDTH} {}", HEIGHT - GLASS_TOP),
                format!(
                    "<defs>{}\
                     <linearGradient id=\"tint\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\">\
                     <stop offset=\"0\" stop-color=\"#14161c\" stop-opacity=\"0.62\"/>\
                     <stop offset=\"1\" stop-color=\"#14161c\" stop-opacity=\"0.84\"/></linearGradient>\
                     <linearGradient id=\"edge\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\">\
                     <stop offset=\"0\" stop-color=\"#fff\" stop-opacity=\"0.34\"/>\
                     <stop offset=\"1\" stop-color=\"#fff\" stop-opacity=\"0.06\"/></linearGradient>\
                     <clipPath id=\"glass\"><path transform=\"translate(0 {GLASS_TOP})\" d=\"{GLASS}\"/></clipPath>\
                     <filter id=\"frost\" filterUnits=\"userSpaceOnUse\" x=\"-40\" y=\"20\" width=\"312\" height=\"240\" \
                     color-interpolation-filters=\"sRGB\"><feGaussianBlur stdDeviation=\"12\"/>\
                     <feColorMatrix type=\"saturate\" values=\"1.6\"/></filter></defs>\
                     <g clip-path=\"url(#glass)\"><g filter=\"url(#frost)\">\
                     <rect x=\"-80\" y=\"-20\" width=\"400\" height=\"320\" fill=\"#{ground:06x}\"/>{back}{sheets}</g>\
                     <rect y=\"{GLASS_TOP}\" width=\"{WIDTH}\" height=\"128\" fill=\"url(#tint)\"/>\
                     <path transform=\"translate(0 {GLASS_TOP})\" d=\"{GLASS}\" fill=\"none\" stroke=\"url(#edge)\" \
                     stroke-width=\"2\"/></g>",
                    tone.definition(BACK)
                ),
            )
        }
    };
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"{view}\" \
         preserveAspectRatio=\"none\">{body}</svg>"
    )
}

/// `picture` filling `bounds`.
fn paint_picture(tone: PaperFolderTone, kind: Picture, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) {
    let scale = window.scale_factor();
    let pixels = (
        f32::from(bounds.size.width) * scale,
        f32::from(bounds.size.height) * scale,
    );
    if let Some(picture) = picture(tone, kind, pixels, cx) {
        window
            .paint_image(bounds, bounds, Corners::default(), picture, 0, false)
            .ok();
    }
}

fn picture_layer(tone: PaperFolderTone, kind: Picture) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| paint_picture(tone, kind, bounds, window, cx),
    )
    .size_full()
}

/// A sheet that may be turned, with lines ruled across it.
fn paint_sheet(turn: Turn, origin: Point<Pixels>, scale: f32, window: &mut Window) {
    let at = |p: (f32, f32)| {
        let (x, y) = turn.apply(p);
        point(origin.x + px(x * scale), origin.y + px(y * scale))
    };
    let [x, y, w, h] = SHEET;
    let outline = |grow: f32, drop: f32| {
        let (x, y, w, h) = (x - grow, y - grow + drop, w + grow * 2., h + grow * 2.);
        let r = SHEET_RADIUS + grow;
        let mut path = PathBuilder::fill();
        let corners = [
            (x + w - r, y + r, -90.),
            (x + w - r, y + h - r, 0.),
            (x + r, y + h - r, 90.),
            (x + r, y + r, 180.),
        ];
        let mut first = true;
        for (cx, cy, from) in corners {
            for step in 0..=6 {
                let (sin, cos) = (from + step as f32 * 15_f32).to_radians().sin_cos();
                let p = at((cx + r * cos, cy + r * sin));
                if first {
                    path.move_to(p);
                    first = false;
                } else {
                    path.line_to(p);
                }
            }
        }
        path.close();
        path.build()
    };
    let ink = |alpha: f32| Hsla::from(rgb(0x000000)).opacity(alpha);
    // A turned sheet has no box shadow: a few faint edges, one around another, are its shadow.
    for (grow, alpha) in [(3., 0.025), (2., 0.035), (1., 0.05)] {
        if let Ok(path) = outline(grow, 1.) {
            window.paint_path(path, ink(alpha));
        }
    }
    if let Ok(path) = outline(0., 0.) {
        window.paint_path(path, rgb(0xf7f8fa));
    }
    for line in 1..5 {
        let y = y + 11. + line as f32 * 15.;
        let mut path = PathBuilder::stroke(px(scale));
        path.move_to(at((x + 14., y)));
        path.line_to(at((x + w - 14., y)));
        if let Ok(path) = path.build() {
            window.paint_path(path, rgb(0xd8dbe2));
        }
    }
}

/// A folder of a work. Its children are laid out as a column at the bottom of the glass, in white.
#[derive(IntoElement)]
pub struct PaperFolder {
    id: ElementId,
    tone: PaperFolderTone,
    width: Pixels,
    text: SharedString,
    open: bool,
    children: Vec<AnyElement>,
    action: Option<AnyElement>,
    on_click: Option<ClickHandler>,
    on_menu: Option<MenuHandler>,
}

impl PaperFolder {
    /// The width of a folder that is given none.
    pub const WIDTH: Pixels = px(WIDTH);

    /// An empty folder.
    pub fn new(id: impl Into<ElementId>, tone: PaperFolderTone) -> Self {
        Self {
            id: id.into(),
            tone,
            width: Self::WIDTH,
            text: SharedString::default(),
            open: false,
            children: Vec::new(),
            action: None,
            on_click: None,
            on_menu: None,
        }
    }

    /// How wide the folder is. Its height follows, as [`PaperFolder::height`] tells.
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }

    /// The height of a folder this wide.
    pub fn height(width: Pixels) -> Pixels {
        width * (HEIGHT / WIDTH)
    }

    /// How far below the top of a folder this wide its back begins. Above it is room for the sheets to rise.
    pub fn back_top(width: Pixels) -> Pixels {
        width * (BACK[1] / WIDTH)
    }

    /// What is written on the sheet in front. Only its first lines are seen.
    pub fn text(mut self, text: impl Into<SharedString>) -> Self {
        self.text = text.into();
        self
    }

    /// Whether the sheets stay fanned out, and not only under the pointer.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// An element in the corner of the glass, such as an [`crate::IconButton`]. A press on it does not press the
    /// folder.
    pub fn action(mut self, element: impl IntoElement) -> Self {
        self.action = Some(element.into_any_element());
        self
    }

    /// Called when the folder is clicked.
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// Called when the right button of the mouse goes down on the folder, to open a [`crate::PopupMenu`].
    pub fn on_menu(mut self, handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_menu = Some(Rc::new(handler));
        self
    }
}

impl ParentElement for PaperFolder {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for PaperFolder {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let folder = child_id(&self.id, "folder");
        let focus = keyed_focus(window, cx, child_id(&self.id, "focus"), true);
        let focused = is_focus_visible(&focus, window, cx);
        let hovered = window.use_keyed_state(child_id(&self.id, "hovered"), cx, |_, _| false);
        let open = self.open || focused || *hovered.read(cx);
        let along = animate(window, cx, child_id(&self.id, "fan"), if open { 1. } else { 0. }, FAN);
        let (tone, width) = (self.tone, self.width);
        let k = f32::from(width) / WIDTH;
        let scaled = move |value: f32| px(value * k);
        let [left, right, front] = Turn::all(along);
        let ground = {
            let ground = Rgba::from(theme.bg);
            let byte = |value: f32| (value.clamp(0., 1.) * 255.).round() as u32;
            byte(ground.r) << 16 | byte(ground.g) << 8 | byte(ground.b)
        };
        let glass = |fanned: bool| {
            div()
                .absolute()
                .left_0()
                .top(scaled(GLASS_TOP))
                .w_full()
                .h(scaled(HEIGHT - GLASS_TOP))
                .child(picture_layer(tone, Picture::Glass { fanned, ground }))
        };
        // The sheet's text and the lines under it, small as they are, keep to whole lines.
        let line = scaled(15.).max(px(11.));
        let sheet = div()
            .absolute()
            .left(scaled(SHEET[0]))
            .top(scaled(SHEET[1] + front.y))
            .w(scaled(SHEET[2]))
            .h(scaled(SHEET[3]))
            .rounded(scaled(SHEET_RADIUS))
            .bg(linear_gradient(
                180.,
                linear_color_stop(rgb(0xffffff), 0.),
                linear_color_stop(rgb(0xeceef2), 1.),
            ))
            .shadow(vec![shadow(0., 2., 8., 0., Hsla::from(rgb(0x000000)).opacity(0.2))])
            .px(scaled(14.))
            .pt(scaled(11.))
            .child(
                div()
                    .h(line * 5.)
                    .overflow_hidden()
                    .text_size(line * 0.6)
                    .line_height(line)
                    .text_color(rgb(0x45474f))
                    .child(self.text),
            );
        let body = div()
            .id(self.id)
            .relative()
            .size_full()
            .when_some(self.on_click, |body, on_click| {
                body.track_focus(&focus)
                    .cursor_pointer()
                    .on_click(move |event, window, cx| {
                        if accepts_click(&focus, event, cx) {
                            on_click(event, window, cx);
                        }
                    })
            })
            // The shadow the folder casts.
            .child(
                div()
                    .absolute()
                    .left(scaled(8.))
                    .right(scaled(8.))
                    .top(scaled(HEIGHT / 2.))
                    .bottom(scaled(4.))
                    .rounded(scaled(24.))
                    .shadow(vec![shadow(
                        0.,
                        10. * k,
                        22. * k,
                        0.,
                        Hsla::from(rgb(0x000000)).opacity(0.22),
                    )]),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        paint_picture(tone, Picture::Back, bounds, window, cx);
                        paint_sheet(left, bounds.origin, k, window);
                        paint_sheet(right, bounds.origin, k, window);
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .child(sheet)
            .child(glass(false))
            .when(along > 0., |body| body.child(glass(true).opacity(along.min(1.))))
            .child(
                div()
                    .absolute()
                    .left(scaled(18.))
                    .right(scaled(18.))
                    .bottom(scaled(14.))
                    .flex()
                    .flex_col()
                    .text_color(rgb(0xffffff))
                    .children(self.children),
            );
        div()
            .id(folder)
            .relative()
            .flex_none()
            .w(width)
            .h(Self::height(width))
            .on_hover(move |&over, _, cx| {
                hovered.update(cx, |hovered, cx| {
                    *hovered = over;
                    cx.notify();
                })
            })
            .when_some(self.on_menu, |folder, on_menu| {
                folder
                    .capture_any_mouse_down(|event, window, _| {
                        // The focus stays where it is, for the menu to give it back there.
                        if event.button == MouseButton::Right {
                            window.prevent_default();
                        }
                    })
                    .on_mouse_down(MouseButton::Right, move |event, window, cx| on_menu(event, window, cx))
            })
            .child(body)
            .children(
                self.action
                    .map(|action| div().absolute().right(scaled(6.)).bottom(scaled(6.)).child(action)),
            )
            .when(focused, |folder| {
                folder.child(focus_ring(scaled(22.), theme.indicator_active))
            })
    }
}

/// A small mark of a folder's tone, to stand for it in a list.
#[derive(IntoElement)]
pub struct PaperFolderSwatch {
    tone: PaperFolderTone,
}

impl PaperFolderSwatch {
    /// A mark of this tone.
    pub fn new(tone: PaperFolderTone) -> Self {
        Self { tone }
    }
}

impl RenderOnce for PaperFolderSwatch {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .flex_none()
            .w(px(16.))
            .h(px(12.))
            .child(picture_layer(self.tone, Picture::Swatch))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_front_sheet_rises_without_turning() {
        let [_, _, front] = Turn::all(1.);
        assert_eq!(front.apply((34., 22.)), (34., -4.));
    }

    #[test]
    fn the_side_sheets_mirror_each_other() {
        let [left, right, _] = Turn::all(1.);
        let (x, y) = left.apply((SHEET[0], SHEET[1]));
        let (mx, my) = right.apply((SHEET[0] + SHEET[2], SHEET[1]));
        assert!((WIDTH - x - mx).abs() < 1e-3 && (y - my).abs() < 1e-3);
    }
}
