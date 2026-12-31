//! A pannable, zoomable workspace for notes, figures and their connections.
//! The owner supplies stable keys and content. Only a completed drag emits a move.
//! Camera and selection stay local to the view.
//!
//! ## EasyUI との違い
//! Fuminel 用の部品。座標は画面の中心を基準にし、見えるカードだけを GPUI で組み立てる。

use crate::{ActiveTheme, Icon, IconName, motion::mix};
use gpui::{
    AnyElement, App, Bounds, Context, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, ScrollEvent, SharedString, Window,
    canvas, div, fill, point, prelude::*, px, size,
};
use std::collections::BTreeMap;

/// Coordinates in the board, independent of the window and zoom.
pub type BoardPoint = [f64; 2];
/// Width and height of a note at its natural size.
pub const CARD: BoardPoint = [244., 152.];

/// How to draw a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CardStyle {
    /// A section of a document.
    Page,
    /// A loose note.
    Sticky,
    /// A labelled box.
    Box,
    /// A labelled pill.
    Round,
}

/// An item of a whiteboard.
#[derive(Clone, PartialEq)]
pub struct BoardCard {
    /// Stable within this board.
    pub id: u64,
    /// World position of the centre.
    pub center: BoardPoint,
    /// Appearance and layout.
    pub style: CardStyle,
    /// Index into the theme's chart palette.
    pub color: usize,
    /// Heading, or label of a figure.
    pub title: SharedString,
    /// A short preview.
    pub text: SharedString,
    /// Optional key for the preview renderer.
    pub image: Option<SharedString>,
}

/// An interaction with the whiteboard.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum BoardEvent {
    /// Click on a card or on the background.
    Select(Option<u64>),
    /// Open the card at the selection.
    Open(u64),
    /// Add here, on a double click on empty space.
    Create(BoardPoint),
    /// The new centre of a moved card.
    Move(u64, BoardPoint),
    /// The user pressed Delete or Backspace.
    Remove(u64),
    /// The zoom indicator should update.
    Zoom,
    /// Undo, or redo if true.
    Undo(bool),
}

#[derive(Clone, Copy)]
struct Camera {
    center: BoardPoint,
    zoom: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            center: [0.; 2],
            zoom: 1.,
        }
    }
}

fn offset(p: BoardPoint, by: BoardPoint, scale: f64) -> BoardPoint {
    [p[0] + by[0] * scale, p[1] + by[1] * scale]
}
fn coords(p: Point<Pixels>) -> BoardPoint {
    [f32::from(p.x) as f64, f32::from(p.y) as f64]
}
impl Camera {
    fn world(self, at: BoardPoint) -> BoardPoint {
        offset(self.center, at, 1. / self.zoom)
    }
    fn screen(self, [x, y]: BoardPoint) -> Point<Pixels> {
        point(
            px(((x - self.center[0]) * self.zoom) as f32),
            px(((y - self.center[1]) * self.zoom) as f32),
        )
    }
    fn zoom_at(&mut self, at: BoardPoint, factor: f64) {
        if factor.is_finite() && factor > 0. {
            let fixed = self.world(at);
            self.zoom = (self.zoom * factor).clamp(0.001, 3.);
            self.center = offset(fixed, at, -1. / self.zoom);
        }
    }
    fn fit(cards: &[BoardCard], room: BoardPoint) -> Self {
        let Some(first) = cards.first() else {
            return Self::default();
        };
        let mut lo = first.center;
        let mut hi = lo;
        for card in cards {
            for i in 0..2 {
                lo[i] = lo[i].min(card.center[i]);
                hi[i] = hi[i].max(card.center[i]);
            }
        }
        let scale = |i: usize, margin: f64| (room[i] - margin).max(64.) / (hi[i] - lo[i] + CARD[i]);
        Self {
            center: offset(lo, hi, 1.).map(|x| x * 0.5),
            zoom: scale(0, 64.).min(scale(1, 202.)).clamp(0.001, 1.),
        }
    }
}

struct Drag {
    id: Option<u64>,
    down: Point<Pixels>,
    start: BoardPoint,
    current: BoardPoint,
}

type Preview = Box<dyn Fn(&str, Pixels, &mut Window, &mut App) -> AnyElement>;

/// A workspace that fills the available rectangle. Subscribe to [BoardEvent] and call
/// [Whiteboard::set_items] with the owner's changes.
pub struct Whiteboard {
    focus: FocusHandle,
    area: Bounds<Pixels>,
    view: Camera,
    cards: Vec<BoardCard>,
    links: Vec<(u64, u64)>,
    selected: Option<u64>,
    drag: Option<Drag>,
    preview: Option<Preview>,
    fit_next: bool,
}

impl EventEmitter<BoardEvent> for Whiteboard {}
impl Focusable for Whiteboard {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Whiteboard {
    /// An empty view. The first set of items is fitted to the viewport.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            area: Bounds::default(),
            view: Camera::default(),
            cards: vec![],
            links: vec![],
            selected: None,
            drag: None,
            preview: None,
            fit_next: true,
        }
    }

    /// Draw an image preview at up to the given width.
    pub fn preview(mut self, draw: impl Fn(&str, Pixels, &mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.preview = Some(Box::new(draw));
        self
    }

    /// Replace content without resetting the camera.
    pub fn set_items(&mut self, mut cards: Vec<BoardCard>, links: Vec<(u64, u64)>, cx: &mut Context<Self>) {
        cards.retain(|c| c.center.iter().all(|n| n.is_finite() && n.abs() <= 1e9));
        if self.cards == cards && self.links == links {
            return;
        }
        self.cards = cards;
        self.links = links;
        if let Some(id) = self.selected
            && self.card(id).is_none()
        {
            self.selected = None;
            self.drag = None;
        }
        cx.notify();
    }

    /// The available width, for sizing overlaid controls.
    pub fn width(&self) -> Pixels {
        self.area.size.width
    }
    /// World point under the centre of the view.
    pub fn center(&self) -> BoardPoint {
        self.view.center
    }
    /// Zoom factor, 1 for natural size.
    pub fn scale(&self) -> f64 {
        self.view.zoom
    }
    /// Zoom around the centre.
    pub fn zoom(&mut self, factor: f64, cx: &mut Context<Self>) {
        self.view.zoom_at([0.; 2], factor);
        self.changed_zoom(cx)
    }
    /// Bring all the cards into view.
    pub fn fit(&mut self, cx: &mut Context<Self>) {
        self.view = Camera::fit(&self.cards, coords(point(self.area.size.width, self.area.size.height)));
        self.changed_zoom(cx)
    }
    fn changed_zoom(&mut self, cx: &mut Context<Self>) {
        self.drag = None;
        cx.emit(BoardEvent::Zoom);
        cx.notify();
    }
    fn card(&self, id: u64) -> Option<&BoardCard> {
        self.cards.iter().find(|c| c.id == id)
    }
    /// Highlight a card without emitting an event.
    pub fn select(&mut self, id: Option<u64>, cx: &mut Context<Self>) {
        self.selected = id.filter(|id| self.card(*id).is_some());
        self.drag = None;
        cx.notify();
    }
    fn down(&mut self, id: Option<u64>, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        w.focus(&self.focus, cx);
        self.select(id, cx);
        cx.emit(BoardEvent::Select(id));
        if e.click_count == 2 {
            let at = self.view.world(coords(e.position - self.area.center()));
            cx.emit(id.map_or(BoardEvent::Create(at), BoardEvent::Open));
            return;
        }
        let start = id
            .and_then(|id| self.card(id))
            .map_or(self.view.center, |card| card.center);
        self.drag = Some(Drag {
            id,
            down: e.position,
            start,
            current: start,
        });
    }
    fn moved(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if e.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        if let Some(d) = &mut self.drag {
            if (e.position - d.down).magnitude() < 3. && d.start == d.current {
                return;
            }
            let scale = if d.id.is_some() { 1. } else { -1. };
            d.current = offset(d.start, coords(e.position - d.down), scale / self.view.zoom);
            if d.id.is_none() {
                self.view.center = d.current
            }
            cx.notify();
        }
    }
    fn up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.drag.take()
            && let Some(id) = d.id
            && d.current != d.start
        {
            cx.emit(BoardEvent::Move(id, d.current));
            cx.notify();
        }
    }
    fn scroll(&mut self, e: &ScrollEvent, w: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let delta = e.delta.pixel_delta(px(36.), w.viewport_size());
        let factor = (f32::from(delta.y) as f64 * 0.002).clamp(-0.5, 0.5).exp();
        self.view.zoom_at(coords(e.position - self.area.center()), factor);
        self.changed_zoom(cx);
    }
    fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = &e.keystroke;
        match key.key.as_str() {
            "z" if key.modifiers.control || key.modifiers.platform => cx.emit(BoardEvent::Undo(key.modifiers.shift)),
            "escape" => {
                self.select(None, cx);
                cx.emit(BoardEvent::Select(None));
            }
            "enter" => cx.emit(
                self.selected
                    .map_or(BoardEvent::Create(self.center()), BoardEvent::Open),
            ),
            "backspace" | "delete" => {
                if let Some(id) = self.selected {
                    cx.emit(BoardEvent::Remove(id));
                }
            }
            "tab" if !self.cards.is_empty() => {
                let n = self.cards.len();
                let index = self.cards.iter().position(|c| Some(c.id) == self.selected);
                let at = if key.modifiers.shift {
                    (index.unwrap_or(0) + n - 1) % n
                } else {
                    index.map_or(0, |i| (i + 1) % n)
                };
                self.view.center = self.cards[at].center;
                self.select(Some(self.cards[at].id), cx);
                cx.emit(BoardEvent::Select(self.selected));
            }
            "+" | "=" => self.zoom(1.2, cx),
            "-" => self.zoom(1. / 1.2, cx),
            "0" => self.fit(cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for Whiteboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let view = self.view;
        let scale = view.zoom as f32;
        let half = self.area.center() - self.area.origin;
        let width = px(CARD[0] as f32 * scale);
        let height = px(CARD[1] as f32 * scale);
        let mut centers = BTreeMap::new();
        let mut cards = Vec::new();
        for card in &self.cards {
            let id = card.id;
            let selected = self.selected == Some(id);
            let center = self
                .drag
                .as_ref()
                .filter(|d| d.id == Some(id))
                .map_or(card.center, |d| d.current);
            let delta = view.screen(center);
            centers.insert(id, delta);
            if delta.x.abs() > half.x + width || delta.y.abs() > half.y + height {
                continue;
            }
            let ink = theme.chart[card.color % theme.chart.len()];
            let shape = matches!(card.style, CardStyle::Box | CardStyle::Round);
            let page = card.style == CardStyle::Page;
            let back = if page {
                theme.surface
            } else {
                mix(theme.surface, ink, if shape { 0.1 } else { 0.2 })
            };
            let border = if selected {
                theme.accent
            } else if page {
                theme.border
            } else {
                mix(theme.border, ink, 0.5)
            };
            let mut face = div()
                .id(("card", id))
                .absolute()
                .left(half.x + delta.x - width * 0.5)
                .top(half.y + delta.y - height * 0.5)
                .w(width)
                .h(height)
                .flex()
                .flex_col()
                .overflow_hidden()
                .bg(back)
                .rounded(if card.style == CardStyle::Round {
                    height * 0.5
                } else {
                    theme.rounded_md() * scale
                })
                .border(px(if selected { 2. } else { 1. }))
                .border_color(border)
                .when(scale > 0.4, |face| face.shadow(theme.shadow_subtle.clone()))
                .cursor_grab()
                .hover(|f| f.border_color(theme.accent))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |board, e, w, cx| board.down(Some(id), e, w, cx)),
                );
            if scale >= 0.22 {
                let title = div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(16. * scale))
                    .line_height(px(24. * scale))
                    .child(card.title.clone());
                face = face
                    .p(px(16. * scale))
                    .gap(px(10. * scale))
                    .text_color(theme.text_primary);
                if shape {
                    face = face
                        .items_center()
                        .justify_center()
                        .child(title)
                        .when(!card.text.is_empty(), |face| {
                            face.child(
                                div()
                                    .text_size(px(13. * scale))
                                    .text_color(theme.text_secondary)
                                    .child(card.text.clone()),
                            )
                        });
                } else {
                    let icon = if page { IconName::FileText } else { IconName::StickyNote };
                    let head = div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(8. * scale))
                        .child(Icon::new(icon).size(px(16. * scale)).color(if page {
                            theme.text_muted
                        } else {
                            theme.text_secondary
                        }))
                        .child(title);
                    face = face.child(head);
                    if let (Some(key), Some(preview)) = (&card.image, &self.preview) {
                        face = face.child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .overflow_hidden()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(preview(key, px(208. * scale), window, cx)),
                        );
                    } else {
                        face = face.child(
                            div()
                                .text_size(px(13. * scale))
                                .line_height(px(21. * scale))
                                .text_color(theme.text_secondary)
                                .overflow_hidden()
                                .child(card.text.clone()),
                        );
                    }
                }
            }
            cards.push((selected, face));
        }
        cards.sort_by_key(|(selected, _)| *selected);
        let links: Vec<_> = self
            .links
            .iter()
            .filter_map(|(a, b)| Some((*centers.get(a)?, *centers.get(b)?)))
            .collect();
        let weak = cx.weak_entity();
        let background = canvas(
            move |area, _, cx| {
                let _ = weak.update(cx, |board, cx| {
                    if board.area != area {
                        board.area = area;
                        if board.fit_next && area.size.width > px(0.) && area.size.height > px(0.) {
                            board.fit_next = false;
                            board.fit(cx);
                        } else {
                            cx.emit(BoardEvent::Zoom);
                        }
                        cx.notify();
                    }
                });
            },
            move |area, (), window, _| {
                let center = area.center();
                let step = 20. * 2_f64.powf((view.zoom * 1.2).log2().rem_euclid(1.));
                let gap = px(step as f32);
                let start = |axis: Pixels, world: f64| {
                    px(((f32::from(axis) as f64 - world * view.zoom).rem_euclid(step)) as f32)
                };
                let mut x = area.left() + start(area.size.width * 0.5, view.center[0]);
                let top = area.top() + start(area.size.height * 0.5, view.center[1]);
                while x < area.right() {
                    let mut y = top;
                    while y < area.bottom() {
                        window.paint_quad(
                            fill(
                                Bounds::new(point(x, y), size(px(1.6), px(1.6))),
                                theme.text_muted.opacity(0.32),
                            )
                            .corner_radii(px(0.8)),
                        );
                        y += gap;
                    }
                    x += gap;
                }
                for (a, b) in links {
                    let a = center + a;
                    let b = center + b;
                    let mid = (a + b) * 0.5;
                    let (c, d) = if (a.x - b.x).abs() > (a.y - b.y).abs() {
                        (point(mid.x, a.y), point(mid.x, b.y))
                    } else {
                        (point(a.x, mid.y), point(b.x, mid.y))
                    };
                    let mut path = PathBuilder::stroke(px(2.));
                    path.move_to(a);
                    path.cubic_bezier_to(b, c, d);
                    if let Ok(path) = path.build() {
                        window.paint_path(path, theme.text_secondary);
                    }
                }
            },
        );
        div()
            .id("whiteboard")
            .relative()
            .size_full()
            .overflow_hidden()
            .track_focus(&self.focus)
            .bg(theme.bg)
            .cursor_grab()
            .on_key_down(cx.listener(Self::key))
            .on_scroll(cx.listener(Self::scroll))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|board, e, w, cx| board.down(None, e, w, cx)),
            )
            .on_mouse_move(cx.listener(Self::moved))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::up))
            .child(background.absolute().inset_0().size_full())
            .children(cards.into_iter().map(|(_, card)| card))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_pointer_stays_over_the_same_place() {
        let mut camera = Camera {
            center: [-85_000., 49_000.],
            zoom: 1.,
        };
        let pointer = [113., -78.];
        let fixed = camera.world(pointer);
        for factor in [1.2, 0.3, 90., 0.0001, 1.5] {
            camera.zoom_at(pointer, factor);
            assert_eq!(coords(camera.screen(fixed)), pointer);
        }
    }
    #[test]
    fn fit_accounts_for_both_card_edges() {
        let cards = [-800., 400.].map(|x| BoardCard {
            id: 1,
            center: [x, 200.],
            title: "Example".into(),
            text: "".into(),
            style: CardStyle::Page,
            color: 0,
            image: None,
        });
        let camera = Camera::fit(&cards, [660., 500.]);
        assert_eq!(camera.center, [-200., 200.]);
        assert!((camera.zoom * (1200. + CARD[0]) - 596.).abs() < 1e-6);
        assert_eq!(Camera::fit(&[], [100., 100.]).zoom, 1.);
    }
}
