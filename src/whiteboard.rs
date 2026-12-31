//! A pannable, zoomable workspace for notes, figures and their connections.
//! The owner supplies stable keys and content. Only a completed drag emits a move.
//! Camera and selection stay local to the view.
//!
//! ## EasyUI との違い
//! Fuminel 用の部品。座標は画面の中心を基準にし、見えるカードだけを GPUI で組み立てる。

mod drawing;
mod elbow;
mod transform;
use elbow::Bend;
use transform::Transform;
mod geometry;
mod paint;
pub use paint::ink_color;
mod slicer;
pub use drawing::{Anchor, Brush, Drawing, Route, Stroke, Tip, Wire, WireStyle};

use crate::text_input::InputFrame;
use crate::{ActiveTheme, Icon, IconName, motion::mix};
use gpui::{
    AnyElement, App, Bounds, Context, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, ScrollEvent, SharedString, Window,
    canvas, div, fill, point, prelude::*, px, size,
};
use std::collections::{BTreeMap, BTreeSet};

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
    /// Text without a frame.
    Text,
    /// A loose note.
    Sticky,
    /// A labelled box.
    Box,
    /// A labelled pill.
    Round,
    /// Computed frame of a stroke with its clockwise angle in degrees.
    Ink(u16),
    /// Computed bounds of a connector.
    Wire,
    /// Computed bounds of grouped items.
    Group,
}

/// An item of a whiteboard.
#[derive(Clone, PartialEq)]
pub struct BoardCard {
    /// Stable within this board.
    pub id: u64,
    /// World position of the centre.
    pub center: BoardPoint,
    /// Width and height in world coordinates.
    pub extent: BoardPoint,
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

/// The active pointer tool.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum BoardTool {
    /// Select and move cards.
    #[default]
    Select,
    /// Move the viewport.
    Pan,
    /// Create a note.
    Note,
    /// Type on the canvas.
    Text,
    /// Draw a rectangle.
    Box,
    /// Draw a rounded shape.
    Round,
    /// Draw opaque ink.
    Pen,
    /// Draw translucent ink.
    Highlighter,
    /// Drag across objects to remove them together.
    Eraser,
    /// Drag a line from one card to another.
    Connector,
}

/// An editor supplied by the owner. The board only positions it.
#[non_exhaustive]
pub enum BoardEditor {
    /// A shape label or free text.
    Text(gpui::Entity<crate::TextInput>),
    /// The same blocks as in a document.
    Blocks(gpui::Entity<crate::PageEditor>),
}

impl BoardCard {
    fn intersects(&self, a: BoardPoint, b: BoardPoint) -> bool {
        let extent = self.outer_extent();
        (0..2).all(|i| {
            self.center[i] + extent[i] * 0.5 >= a[i].min(b[i]) && self.center[i] - extent[i] * 0.5 <= a[i].max(b[i])
        })
    }
}

/// An interaction with the whiteboard.
#[derive(Clone)]
#[non_exhaustive]
pub enum BoardEvent {
    /// The sole selection, or None for an empty or multiple selection.
    Select(Option<u64>),
    /// Start editing.
    Open(u64, Option<Point<Pixels>>),
    /// Create at the press point, optionally dragged to a second point.
    Create(BoardTool, BoardPoint, Option<BoardPoint>),
    /// Move these cards together in one undo step.
    Move(Vec<(u64, BoardPoint)>),
    /// Split a note before this block. The distance from the top is in board units.
    Slice(u64, usize, f64),
    /// Remove the selection.
    Remove(Vec<u64>),
    /// A completed pen gesture.
    Draw(Stroke),
    /// A single stroke was resized or rotated.
    Transform(u64, Stroke),
    /// A new connector, an edited elbow, or a reattached endpoint.
    Connect(Option<u64>, Wire),
    /// A label was dragged along its connector.
    Label(u64, f64),
    /// Group siblings.
    Group(Vec<u64>),
    /// Replace a group with its direct children.
    Ungroup(u64),
    /// Update the active tool indicator.
    Tool,
    /// Update the zoom indicator.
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
            let extent = card.outer_extent();
            for i in 0..2 {
                lo[i] = lo[i].min(card.center[i] - extent[i] * 0.5);
                hi[i] = hi[i].max(card.center[i] + extent[i] * 0.5);
            }
        }
        let scale = |i: usize, margin: f64| (room[i] - margin).max(64.) / (hi[i] - lo[i]);
        Self {
            center: offset(lo, hi, 1.).map(|x| x * 0.5),
            zoom: scale(0, 64.).min(scale(1, 202.)).clamp(0.001, 1.),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Grip {
    Ink(Transform),
    End(usize),
    Bend(Bend),
}
impl Grip {
    fn cursor(self) -> gpui::CursorStyle {
        match self {
            Self::Ink(h) => h.cursor(),
            Self::End(_) => gpui::CursorStyle::OpenHand,
            Self::Bend(h) => h.cursor(),
        }
    }
}

enum Gesture {
    Transform(u64, Transform, Stroke),
    Bend(u64, Bend, Wire),
    Move(Option<u64>),
    Pan(BoardPoint),
    Marquee(BTreeSet<u64>),
    Connect { key: Option<u64>, wire: Wire, end: usize },
    Label(u64),
    Ink(Stroke, Option<usize>),
    Erase(BTreeSet<u64>),
    Create(BoardTool),
}
struct Drag {
    mode: Gesture,
    down: Point<Pixels>,
    cursor: Point<Pixels>,
    shift: bool,
}
impl Drag {
    fn delta(&self, zoom: f64) -> BoardPoint {
        coords(self.cursor - self.down).map(|v| v / zoom)
    }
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
    drawing: Drawing,
    brushes: [Brush; 2],
    wire_style: WireStyle,
    pointer: Option<BoardPoint>,
    quick: Option<u64>,
    selected: BTreeSet<u64>,
    editing: Option<(u64, BoardEditor)>,
    documents: BTreeMap<u64, gpui::Entity<crate::PageEditor>>,
    slicing: Option<u64>,
    active_cut: usize,
    refresh_cuts: bool,
    tool: BoardTool,
    space: bool,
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
            drawing: Drawing::default(),
            brushes: [
                Brush {
                    width: 4,
                    color: 0,
                    marker: false,
                },
                Brush {
                    width: 22,
                    color: 1,
                    marker: true,
                },
            ],
            wire_style: WireStyle::default(),
            pointer: None,
            quick: None,
            selected: BTreeSet::new(),
            editing: None,
            documents: BTreeMap::new(),
            slicing: None,
            active_cut: 0,
            refresh_cuts: false,
            tool: BoardTool::Select,
            space: false,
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
    pub fn set_items(&mut self, cards: Vec<BoardCard>, links: Vec<(u64, u64)>, cx: &mut Context<Self>) {
        self.replace_items(cards, links, Drawing::default(), cx);
    }
    fn replace_items(
        &mut self,
        mut cards: Vec<BoardCard>,
        links: Vec<(u64, u64)>,
        drawing: Drawing,
        cx: &mut Context<Self>,
    ) {
        cards.retain(|c| {
            c.extent.iter().all(|n| n.is_finite() && *n > 0. && *n <= 1e6)
                && c.center.iter().all(|n| n.is_finite() && n.abs() <= 1e9)
        });
        if self.cards == cards && self.links == links && self.drawing == drawing {
            return;
        }
        if matches!(
            self.drag.as_ref().map(|d| &d.mode),
            Some(Gesture::Transform(..) | Gesture::Bend(..) | Gesture::Connect { key: Some(_), .. })
        ) {
            // Never commit a stale preview over a newer scene.
            self.drag = None;
        }
        self.drawing = drawing;
        self.cards = cards;
        self.links = links;
        let ids: BTreeSet<_> = self.cards.iter().map(|c| c.id).collect();
        if !self.selected.is_subset(&ids) {
            self.selected.retain(|id| ids.contains(id));
            self.drag = None;
            self.selection_changed(cx);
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
        self.scale_pages(cx);
        if self.slicing.is_some() {
            // Row bounds will follow the new scale at the next layout.
            self.refresh_cuts = true;
        }
        cx.emit(BoardEvent::Zoom);
        cx.notify();
    }
    fn card(&self, id: u64) -> Option<&BoardCard> {
        self.cards.iter().find(|c| c.id == id)
    }
    /// The current tool, independent of the temporary spacebar override.
    pub fn tool(&self) -> BoardTool {
        self.tool
    }

    /// Activate a tool for the next pointer gesture.
    pub fn set_tool(&mut self, tool: BoardTool, cx: &mut Context<Self>) {
        self.drag = None;
        self.slicing = None;
        self.quick = None;
        self.pointer = None;
        if matches!(
            tool,
            BoardTool::Pen | BoardTool::Highlighter | BoardTool::Eraser | BoardTool::Connector
        ) && !self.selected.is_empty()
        {
            self.selected.clear();
            self.selection_changed(cx);
        }
        self.tool = tool;
        self.space = false;
        cx.emit(BoardEvent::Tool);
        cx.notify();
    }

    /// Draw the shared editor under the selection layer so activation keeps the line under the pointer.
    pub fn document(&mut self, id: u64, page: gpui::Entity<crate::PageEditor>, cx: &mut Context<Self>) {
        self.documents([(id, page)], cx)
    }

    /// Bind the editors of all notes. Only on-screen notes participate in layout.
    pub fn documents(
        &mut self,
        pages: impl IntoIterator<Item = (u64, gpui::Entity<crate::PageEditor>)>,
        cx: &mut Context<Self>,
    ) {
        self.documents = pages.into_iter().collect();
        self.slicing = self.slicing.filter(|id| self.documents.contains_key(id));
        self.scale_pages(cx);
        cx.notify();
    }

    fn scale_pages(&self, cx: &mut App) {
        let scale = self.view.zoom.max(0.22) as f32;
        for page in self.documents.values() {
            page.update(cx, |p, cx| p.set_canvas_scale(scale, cx));
        }
        if let Some((id, BoardEditor::Blocks(page))) = &self.editing
            && !self.documents.contains_key(id)
        {
            page.update(cx, |p, cx| p.set_canvas_scale(scale, cx));
        }
    }

    /// Show the owner's input in place of the preview.
    pub fn edit(&mut self, editor: Option<(u64, BoardEditor)>, cx: &mut Context<Self>) {
        self.editing = editor;
        self.scale_pages(cx);
        self.space = false;
        cx.notify();
    }

    /// Select a single card without notifying the owner.
    pub fn select(&mut self, id: Option<u64>, cx: &mut Context<Self>) {
        self.slicing = None;
        self.selected = id.filter(|id| self.card(*id).is_some()).into_iter().collect();
        self.drag = None;
        cx.notify();
    }

    fn selection_changed(&mut self, cx: &mut Context<Self>) {
        self.slicing = None;
        let mut ids = self.selected.iter();
        let id = ids.next().copied().filter(|_| ids.next().is_none());
        cx.emit(BoardEvent::Select(id));
        cx.notify();
    }

    fn at(&self, pos: Point<Pixels>) -> BoardPoint {
        self.view.world(coords(pos - self.area.center()))
    }

    fn down(&mut self, id: Option<u64>, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        w.focus(&self.focus, cx);
        let pos = self.at(e.position);
        let id = if self.tool == BoardTool::Select {
            self.hit_line(pos).or(id)
        } else {
            id
        };
        let mode = if self.space || self.tool == BoardTool::Pan || e.button == MouseButton::Middle {
            Gesture::Pan(self.view.center)
        } else if self.tool == BoardTool::Connector {
            if let Some(source) = self.quick {
                let target = self.anchor(pos, Some(source));
                if target.target().is_some() {
                    cx.emit(BoardEvent::Connect(
                        None,
                        self.new_wire(Anchor::Bound(source, None), target),
                    ));
                }
                self.set_tool(BoardTool::Select, cx);
                return;
            }
            Gesture::Connect {
                key: None,
                wire: self.new_wire(self.anchor(pos, None), Anchor::Free(pos)),
                end: 1,
            }
        } else if matches!(self.tool, BoardTool::Pen | BoardTool::Highlighter) {
            Gesture::Ink(
                Stroke {
                    points: vec![pos],
                    rotation: 0,
                    brush: self.brush(self.tool == BoardTool::Highlighter),
                },
                None,
            )
        } else if self.tool == BoardTool::Eraser {
            Gesture::Erase(BTreeSet::new())
        } else if self.tool != BoardTool::Select {
            Gesture::Create(self.tool)
        } else if e.click_count != 2
            && let Some(handle) = self.handle(pos)
        {
            handle
        } else if e.click_count == 2 {
            if let Some(id) = id {
                self.select(Some(id), cx);
                self.selection_changed(cx);
                if self.card(id).is_some_and(|c| !matches!(c.style, CardStyle::Ink(_))) {
                    cx.emit(BoardEvent::Open(id, Some(e.position)));
                }
            } else {
                cx.emit(BoardEvent::Create(BoardTool::Text, pos, None));
            }
            return;
        } else if let Some(id) = id {
            let (id, inside) = self.target(id);
            if e.modifiers.shift {
                if !self.selected.insert(id) {
                    self.selected.remove(&id);
                }
            } else if !self.selected.contains(&id) {
                self.select(Some(id), cx);
            }
            self.selection_changed(cx);
            if self.single() == Some(id) && self.on_label(id, pos) {
                Gesture::Label(id)
            } else {
                Gesture::Move(inside.filter(|_| !e.modifiers.shift))
            }
        } else {
            if !e.modifiers.shift {
                self.selected.clear();
            }
            self.selection_changed(cx);
            Gesture::Marquee(self.selected.clone())
        };
        self.drag = Some(Drag {
            mode,
            down: e.position,
            cursor: e.position,
            shift: e.modifiers.shift,
        });
        cx.notify();
    }

    fn current_grip(&self) -> Option<Grip> {
        match self.drag.as_ref().map(|d| &d.mode) {
            Some(Gesture::Transform(_, h, _)) => Some(Grip::Ink(*h)),
            Some(Gesture::Bend(_, h, _)) => Some(Grip::Bend(*h)),
            Some(_) => None,
            None => self.pointer.and_then(|p| self.grip(p)),
        }
    }

    fn moved(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let pos = self.at(e.position);
        if !matches!(e.pressed_button, Some(MouseButton::Left | MouseButton::Middle)) {
            self.hover_cut(e.position.y, cx);
            let last = self.pointer.replace(pos);
            if self.drag.take().is_some()
                || (self.single().is_some() && last.and_then(|p| self.grip(p)) != self.grip(pos))
                || matches!(
                    self.tool,
                    BoardTool::Connector | BoardTool::Pen | BoardTool::Highlighter | BoardTool::Eraser
                )
            {
                cx.notify();
            }
            return;
        }
        self.track(e.position, e.modifiers.shift, cx);
    }

    fn track(&mut self, position: Point<Pixels>, shift: bool, cx: &mut Context<Self>) {
        let Some(mut d) = self.drag.take() else { return };
        if (position - d.down).magnitude() < 3. && d.cursor == d.down && !matches!(d.mode, Gesture::Ink(..)) {
            self.drag = Some(d);
            return;
        }
        let previous = self.at(d.cursor);
        let pos = self.at(position);
        self.pointer = Some(pos);
        d.cursor = position;
        d.shift = shift;
        let delta = d.delta(self.view.zoom);
        match &mut d.mode {
            Gesture::Pan(start) => self.view.center = offset(*start, delta, -1.),
            Gesture::Marquee(original) => {
                let start = self.at(d.down);
                let mut selection = original.clone();
                selection.extend(
                    self.cards
                        .iter()
                        .filter(|c| c.style != CardStyle::Group && c.intersects(start, pos))
                        .map(|c| self.root(c.id)),
                );
                if selection != self.selected {
                    self.selected = selection;
                    self.selection_changed(cx);
                }
            }
            Gesture::Ink(stroke, axis) => stroke.push(pos, axis, shift, self.view.zoom),
            Gesture::Erase(gone) => self.erase(previous, pos, gone),
            Gesture::Transform(id, handle, preview) => {
                if let Some(s) = self.stroke(*id) {
                    *preview = s.transformed(*handle, self.at(d.down), pos, shift);
                }
            }
            Gesture::Bend(id, handle, wire) => {
                if let Some(original) = self.drawing.wires.get(id)
                    && let Some(path) = original.path(&self.cards)
                {
                    let next = handle.moved(&path, delta, original.ends.map(|e| e.target().is_some()));
                    if next == path {
                        wire.manual_path.clone_from(&original.manual_path);
                    } else {
                        wire.manual_path = if next.len() >= 3 { next } else { vec![] };
                    }
                }
            }
            Gesture::Connect { wire, end, .. } => {
                let source = wire.ends[1 - *end];
                wire.ends[*end] = if shift {
                    source.snap(&self.cards, pos)
                } else {
                    self.anchor(pos, source.target())
                };
            }
            _ => {}
        }
        self.drag = Some(d);
        cx.notify();
    }

    fn translate(&self, delta: BoardPoint, cx: &mut Context<Self>) {
        let moved = self
            .cards
            .iter()
            .filter(|c| c.style != CardStyle::Group && self.movable(c.id))
            .map(|c| (c.id, offset(c.center, delta, 1.)))
            .collect::<Vec<_>>();
        if !moved.is_empty() {
            cx.emit(BoardEvent::Move(moved));
        }
    }

    fn up(&mut self, e: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.track(e.position, e.modifiers.shift, cx);
        let Some(d) = self.drag.take() else { return };
        match d.mode {
            Gesture::Move(_) if d.cursor != d.down => self.translate(d.delta(self.view.zoom), cx),
            Gesture::Move(Some(id)) => {
                self.select(Some(id), cx);
                self.selection_changed(cx);
            }
            Gesture::Label(id) if d.cursor != d.down => {
                if let Some(f) = self.label_position(id, d.cursor) {
                    cx.emit(BoardEvent::Label(id, f));
                }
            }
            Gesture::Ink(stroke, _) => cx.emit(BoardEvent::Draw(stroke)),
            Gesture::Transform(id, _, s) if d.down != d.cursor && self.stroke(id) != Some(&s) => {
                cx.emit(BoardEvent::Transform(id, s));
            }
            Gesture::Bend(id, _, wire) if d.down != d.cursor && self.drawing.wires.get(&id) != Some(&wire) => {
                cx.emit(BoardEvent::Connect(Some(id), wire));
            }
            Gesture::Erase(gone) if !gone.is_empty() => cx.emit(BoardEvent::Remove(gone.into_iter().collect())),
            Gesture::Connect { key, wire, .. } => {
                if d.down != d.cursor && wire.path(&self.cards).is_some_and(|p| p.len() > 1) {
                    cx.emit(BoardEvent::Connect(key, wire));
                    self.set_tool(BoardTool::Select, cx);
                }
            }
            Gesture::Create(tool) => {
                let start = self.at(d.down);
                let end = (d.down != d.cursor).then(|| self.at(d.cursor));
                self.set_tool(BoardTool::Select, cx);
                cx.emit(BoardEvent::Create(tool, start, end));
            }
            _ => {}
        }
        cx.notify();
    }

    fn scroll(&mut self, e: &ScrollEvent, w: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let delta = e.delta.pixel_delta(px(36.), w.viewport_size());
        if e.modifiers.control {
            let factor = (f32::from(delta.y) as f64 * 0.002).clamp(-0.5, 0.5).exp();
            self.view.zoom_at(coords(e.position - self.area.center()), factor);
            self.changed_zoom(cx);
        } else {
            let [x, y] = coords(point(delta.x, delta.y));
            let by = if e.modifiers.shift && x == 0. { [y, 0.] } else { [x, y] };
            self.view.center = offset(self.view.center, by, -1. / self.view.zoom);
            cx.notify();
        }
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = &e.keystroke;
        if !self.focus.is_focused(w) || self.editing.is_some() {
            if key.key == "escape" && self.editing.is_some() {
                w.focus(&self.focus, cx);
                cx.stop_propagation();
            }
            return;
        }
        let m = key.modifiers;
        let command = m.control || m.platform;
        let step = if m.shift { 10. } else { 1. };
        match key.key.as_str() {
            "z" if command => cx.emit(BoardEvent::Undo(m.shift)),
            "g" if command => self.group(m.shift, cx),
            "a" if command => {
                self.selected = self.cards.iter().map(|c| self.root(c.id)).collect();
                self.selection_changed(cx);
            }
            "+" | "=" if command => self.zoom(1.2, cx),
            "-" if command => self.zoom(1. / 1.2, cx),
            "0" if m.alt => self.zoom(1. / self.view.zoom, cx),
            "1" if m.alt => self.fit(cx),
            "2" if m.alt && !self.selected.is_empty() => {
                let cards = self
                    .cards
                    .iter()
                    .filter(|c| self.selected.contains(&c.id))
                    .cloned()
                    .collect::<Vec<_>>();
                self.view = Camera::fit(&cards, coords(point(self.area.size.width, self.area.size.height)));
                self.changed_zoom(cx);
            }
            _ if command || m.alt => return,
            "k" | "-" if self.selected.len() == 1 => self.toggle_slice(cx),
            "escape" => {
                self.select(None, cx);
                self.set_tool(BoardTool::Select, cx);
                self.selection_changed(cx);
            }
            "space" | " " => {
                self.space = true;
                cx.notify();
            }
            "enter" if self.selected.len() == 1 => {
                if let Some(card) = self.selected.first().and_then(|id| self.card(*id))
                    && matches!(card.style, CardStyle::Text | CardStyle::Wire)
                {
                    cx.emit(BoardEvent::Open(card.id, None));
                }
            }
            "backspace" | "delete" if !self.selected.is_empty() => {
                self.remove_selection(cx);
            }
            "left" => self.translate([-step, 0.], cx),
            "right" => self.translate([step, 0.], cx),
            "up" => self.translate([0., -step], cx),
            "down" => self.translate([0., step], cx),
            "v" => self.set_tool(BoardTool::Select, cx),
            "h" => self.set_tool(BoardTool::Pan, cx),
            "n" => self.set_tool(BoardTool::Note, cx),
            "t" => self.set_tool(BoardTool::Text, cx),
            "p" => self.set_tool(
                if m.shift {
                    BoardTool::Highlighter
                } else {
                    BoardTool::Pen
                },
                cx,
            ),
            "e" => self.set_tool(BoardTool::Eraser, cx),
            "c" => {
                if self.tool == BoardTool::Connector {
                    self.wire_style.route = match self.wire_style.route {
                        Route::Curve => Route::Elbow,
                        Route::Elbow => Route::Straight,
                        Route::Straight => Route::Curve,
                    };
                }
                self.set_tool(BoardTool::Connector, cx);
            }
            "s" => self.set_tool(
                if self.tool == BoardTool::Box {
                    BoardTool::Round
                } else {
                    BoardTool::Box
                },
                cx,
            ),
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }
}

impl Render for Whiteboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.refresh_cuts) {
            let weak = cx.weak_entity();
            window.on_next_frame(move |_, cx| {
                let _ = weak.update(cx, |_, cx| cx.notify());
            });
        }
        let cursor = self.current_grip().map(Grip::cursor);
        let crosshair = matches!(
            self.tool,
            BoardTool::Pen | BoardTool::Highlighter | BoardTool::Eraser | BoardTool::Connector
        ) && !self.space;
        let theme = cx.theme().clone();
        let view = self.view;
        let scale = view.zoom as f32;
        let half = self.area.center() - self.area.origin;
        let mut centers = BTreeMap::new();
        let mut cards = Vec::new();
        for card in &self.cards {
            if card.style.graphic() {
                continue;
            }
            let id = card.id;
            let selected = self.selected.contains(&id);
            let width = px(card.extent[0] as f32 * scale);
            let height = px(card.extent[1] as f32 * scale);
            let center = self
                .drag
                .as_ref()
                .filter(|d| self.picked(id) && matches!(d.mode, Gesture::Move(_)))
                .map_or(card.center, |d| offset(card.center, d.delta(view.zoom), 1.));
            let delta = view.screen(center);
            centers.insert(id, delta);
            if delta.x.abs() > half.x + width || delta.y.abs() > half.y + height {
                continue;
            }
            let ink = theme.chart[card.color % theme.chart.len()];
            let shape = matches!(card.style, CardStyle::Box | CardStyle::Round);
            let page = card.style == CardStyle::Page;
            let text = card.style == CardStyle::Text;
            let back = if text {
                theme.surface.opacity(0.)
            } else if page {
                theme.surface
            } else {
                mix(theme.surface, ink, if shape { 0.1 } else { 0.2 })
            };
            let border = if selected {
                theme.accent
            } else if text {
                theme.border.opacity(0.)
            } else if page {
                theme.border
            } else {
                mix(theme.border, ink, 0.5)
            };
            let mut face = div()
                .id(("card", id))
                .when(self.fading(id), |f| f.opacity(0.3))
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
                .when(!text && scale > 0.4, |face| face.shadow(theme.shadow_subtle.clone()))
                .cursor_grab()
                .when(crosshair, |b| b.cursor(gpui::CursorStyle::Crosshair))
                .when_some(cursor, |b, style| b.cursor(style))
                .hover(|f| f.border_color(theme.accent))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |board, e, w, cx| board.down(Some(id), e, w, cx)),
                );
            if let Some((_, editor)) = self.editing.as_ref().filter(|(key, _)| *key == id) {
                let input = div()
                    .size_full()
                    .min_h_0()
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
                let input = match editor {
                    BoardEditor::Blocks(page) => input.child(page.clone()),
                    BoardEditor::Text(field) => input.p(px(12.)).input_frame(field, cx).child(field.clone()),
                };
                face = face.child(input);
            } else if let Some(page) = self.documents.get(&id).filter(|_| scale >= 0.22) {
                face = face.child(page.clone()).child(
                    div()
                        .absolute()
                        .inset_0()
                        .occlude()
                        .cursor_grab()
                        .when(crosshair, |b| b.cursor(gpui::CursorStyle::Crosshair))
                        .when_some(cursor, |b, style| b.cursor(style))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |board, e, w, cx| board.down(Some(id), e, w, cx)),
                        )
                        .on_mouse_down(
                            MouseButton::Middle,
                            cx.listener(|board, e, w, cx| board.down(None, e, w, cx)),
                        )
                        .on_mouse_move(cx.listener(Self::moved))
                        .on_mouse_up(MouseButton::Left, cx.listener(Self::up))
                        .on_mouse_up(MouseButton::Middle, cx.listener(Self::up))
                        .on_scroll(cx.listener(Self::scroll)),
                );
            } else if scale >= 0.22 {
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
                if text {
                    face = face.child(div().text_size(px(16. * scale)).child(card.title.clone()));
                } else if shape {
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
        let mut marquee = None;
        if let Some(d) = &self.drag {
            match d.mode {
                Gesture::Marquee(_) | Gesture::Create(_) if d.down != d.cursor => {
                    marquee = Some(
                        div()
                            .absolute()
                            .left(d.down.x.min(d.cursor.x) - self.area.left())
                            .top(d.down.y.min(d.cursor.y) - self.area.top())
                            .w((d.down.x - d.cursor.x).abs())
                            .h((d.down.y - d.cursor.y).abs())
                            .border_1()
                            .border_color(theme.accent)
                            .bg(theme.accent.opacity(0.12)),
                    );
                }
                _ => {}
            }
        }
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
            .when(self.space || self.tool == BoardTool::Pan, |b| b.cursor_grab())
            .when(crosshair, |b| b.cursor(gpui::CursorStyle::Crosshair))
            .when_some(cursor, |b, style| b.cursor(style))
            .on_key_up(cx.listener(|this, e: &gpui::KeyUpEvent, _, cx| {
                if matches!(e.keystroke.key.as_str(), " " | "space") {
                    this.space = false;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|board, e, w, cx| board.down(None, e, w, cx)),
            )
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::up))
            .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::up))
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
            .children(self.graphics(cx))
            .children(marquee)
            .children(self.cut_lines(cx))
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
    fn a_marquee_can_cross_a_corner_in_either_direction() {
        let card = BoardCard {
            id: 1,
            extent: [100., 60.],
            center: [-30., 100.],
            title: "".into(),
            text: "".into(),
            color: 0,
            image: None,
            style: CardStyle::Box,
        };
        assert!(card.intersects([-90., 60.], [-77., 73.]));
        assert!(card.intersects([-77., 73.], [-90., 60.]));
        assert!(!card.intersects([-20., 131.], [0., 140.]));
        assert!(!card.intersects([21., 99.], [30., 100.]));
    }

    #[test]
    fn fit_accounts_for_both_card_edges() {
        let cards = [-800., 400.].map(|x| BoardCard {
            id: 1,
            center: [x, 200.],
            title: "Example".into(),
            text: "".into(),
            extent: CARD,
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
