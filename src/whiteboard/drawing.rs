//! Tools, selection and movement share world coordinates with the notes.
use super::*;
use geometry::{along, bounds, distance, hits};

/// A pen or translucent highlighter. Zero is the theme foreground, one the highlight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Brush {
    /// Palette index.
    pub color: u8,
    /// Diameter in board units.
    pub width: u8,
    /// Draw translucent ink.
    pub marker: bool,
}

/// The centreline of one gesture, in board units.
#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    /// Includes a single point for a dot.
    pub points: Vec<BoardPoint>,
    /// Clockwise degrees about the centre of the unrotated samples.
    pub rotation: u16,
    /// Stroke appearance.
    pub brush: Brush,
}

/// The route between two endpoints.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Route {
    /// Cubic curve.
    #[default]
    Curve,
    /// Right angle bends.
    Elbow,
    /// Straight segment.
    Straight,
}

/// Decoration at either end of a connector.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Tip {
    /// No decoration.
    #[default]
    None,
    /// Open arrow.
    Arrow,
    /// Filled arrow.
    Triangle,
    /// Filled circle.
    Circle,
    /// Filled diamond.
    Diamond,
}

/// A connector can have zero, one or two bound ends.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Anchor {
    /// An absolute board position.
    Free(BoardPoint),
    /// A card, and optionally a position relative to its bounds.
    Bound(u64, Option<BoardPoint>),
}

/// Options for the next connector, or a selected connector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WireStyle {
    /// Shape of the line.
    pub route: Route,
    /// Source and destination markers.
    pub tips: [Tip; 2],
    /// Palette index.
    pub color: u8,
    /// Line width in board units.
    pub width: u8,
    /// Draw alternating dashes and gaps.
    pub dashed: bool,
}
impl Default for WireStyle {
    fn default() -> Self {
        Self {
            route: Route::Curve,
            tips: [Tip::None, Tip::Arrow],
            color: 0,
            width: 2,
            dashed: false,
        }
    }
}
/// One independent, directed connector.
#[derive(Clone, Debug, PartialEq)]
pub struct Wire {
    /// Source and destination.
    pub ends: [Anchor; 2],
    /// Last edited orthogonal route including both ends. Empty for automatic routing.
    pub manual_path: Vec<BoardPoint>,
    /// Appearance of the line and both tips.
    pub style: WireStyle,
    /// Text displayed at the midpoint.
    pub label: SharedString,
    /// Relative distance of the label along the path.
    pub fraction: f64,
}

/// Non-card items use the same key space as cards.
#[derive(Clone, Default, PartialEq)]
pub struct Drawing {
    /// Oldest first.
    pub strokes: Vec<(u64, Stroke)>,
    /// Connectors keyed independently of their endpoints.
    pub wires: BTreeMap<u64, Wire>,
    /// Group names keyed by the group id.
    pub titles: BTreeMap<u64, SharedString>,
    /// Direct child to group, including groups within groups.
    pub parents: BTreeMap<u64, u64>,
}

impl Drawing {
    // Walk up only as far as the caller needs. Bound the walk even for malformed input.
    fn ancestors(&self, id: u64) -> impl Iterator<Item = u64> + '_ {
        std::iter::successors(Some(id), |id| self.parents.get(id).copied()).take(self.parents.len() + 1)
    }

    fn groups(&self, cards: &[BoardCard]) -> Vec<BoardCard> {
        let mut outlines = BTreeMap::<u64, Vec<BoardPoint>>::new();
        for c in cards {
            for id in self.ancestors(c.id).skip(1) {
                outlines.entry(id).or_default().extend(c.corners());
            }
        }
        outlines
            .into_iter()
            .map(|(id, points)| bounds(id, CardStyle::Group, &points, 8.))
            .collect()
    }

    pub(super) fn extend(&self, cards: &mut Vec<BoardCard>) {
        for (id, s) in &self.strokes {
            if !s.points.is_empty() {
                cards.push(s.card(*id));
            }
        }
        self.extend_connections(cards);
    }

    pub(super) fn extend_connections(&self, cards: &mut Vec<BoardCard>) {
        // Group anchors are resolved from their contents before attached wires are added.
        let n = cards.len();
        cards.extend(self.groups(cards));
        let lines: Vec<_> = self
            .wires
            .iter()
            .filter_map(|(&id, line)| {
                Some(bounds(
                    id,
                    CardStyle::Wire,
                    &line.path(cards)?,
                    f64::from(line.style.width) / 2.,
                ))
            })
            .collect();
        cards.truncate(n);
        cards.extend(lines);
        cards.extend(self.groups(cards));
    }
}

impl Stroke {
    pub(super) fn push(&mut self, mut p: BoardPoint, axis: &mut Option<usize>, shift: bool, zoom: f64) {
        let Some(&last) = self.points.last() else { return };
        if shift {
            let i = *axis.get_or_insert_with(|| usize::from((p[0] - last[0]).abs() > (p[1] - last[1]).abs()));
            p[i] = last[i];
        } else {
            *axis = None;
        }
        if distance(p, last) * zoom >= 0.65 {
            self.points.push(p);
        }
    }
}

impl Whiteboard {
    /// Supply notes, strokes, groups and editable connectors in one update.
    pub fn set_scene(&mut self, mut cards: Vec<BoardCard>, drawing: Drawing, cx: &mut Context<Self>) {
        drawing.extend(&mut cards);
        self.replace_items(cards, vec![], drawing, cx);
    }
    /// Current pen or highlighter settings.
    pub fn brush(&self, marker: bool) -> Brush {
        self.brushes[usize::from(marker)]
    }
    /// Set the appearance of new strokes of this kind.
    pub fn set_brush(&mut self, brush: Brush, cx: &mut Context<Self>) {
        self.brushes[usize::from(brush.marker)] = brush;
        cx.emit(BoardEvent::Tool);
        cx.notify();
    }
    /// Current connector appearance.
    pub fn wire_style(&self) -> WireStyle {
        self.wire_style
    }
    /// Set the appearance of new connectors.
    pub fn set_wire_style(&mut self, style: WireStyle, cx: &mut Context<Self>) {
        self.wire_style = style;
        cx.emit(BoardEvent::Tool);
        cx.notify();
    }
    /// Centre in board units, also for strokes and connectors.
    pub fn item_center(&self, id: u64) -> Option<BoardPoint> {
        self.card(id).map(|c| c.center)
    }
    /// The selected keys, before expanding groups.
    pub fn selection(&self) -> &BTreeSet<u64> {
        &self.selected
    }
    /// Select several items after ungrouping.
    pub fn select_items(&mut self, keys: &[u64], cx: &mut Context<Self>) {
        self.selected = keys.iter().copied().filter(|&id| self.card(id).is_some()).collect();
        self.drag = None;
        self.selection_changed(cx);
    }
    /// Can these items be grouped without changing their stacking context?
    pub fn can_group(&self) -> bool {
        self.selected.len() > 1
            && self
                .selected
                .iter()
                .map(|i| self.drawing.parents.get(i))
                .all(|p| p == self.selected.first().and_then(|id| self.drawing.parents.get(id)))
    }
    /// The single selected group.
    pub fn selected_group(&self) -> Option<u64> {
        self.single()
            .filter(|&id| self.card(id).is_some_and(|c| c.style == CardStyle::Group))
    }
    pub(super) fn single(&self) -> Option<u64> {
        self.selected.first().copied().filter(|_| self.selected.len() == 1)
    }
    /// Request one group or ungroup operation from the owner.
    pub fn group(&self, ungroup: bool, cx: &mut Context<Self>) {
        if ungroup {
            if let Some(id) = self.selected_group() {
                cx.emit(BoardEvent::Ungroup(id));
            }
        } else if self.can_group() {
            cx.emit(BoardEvent::Group(self.selected.iter().copied().collect()));
        }
    }
    pub(super) fn picked(&self, id: u64) -> bool {
        self.drawing.ancestors(id).any(|p| self.selected.contains(&p))
    }
    pub(super) fn root(&self, id: u64) -> u64 {
        self.drawing.ancestors(id).last().unwrap_or(id)
    }
    pub(super) fn target(&self, id: u64) -> (u64, Option<u64>) {
        // Defer entering a selected group until mouse up so dragging still moves it as a unit.
        for child in self.drawing.ancestors(id) {
            if self.selected.contains(&child) {
                return (child, None);
            }
            let Some(&parent) = self.drawing.parents.get(&child) else {
                return (child, None);
            };
            if self.selected.contains(&parent) {
                return (parent, Some(child));
            }
            if self
                .selected
                .iter()
                .any(|i| self.drawing.parents.get(i) == Some(&parent))
            {
                return (child, None);
            }
        }
        (id, None)
    }
    /// Delete the contents of selected groups in the same undo step.
    pub fn remove_selection(&self, cx: &mut Context<Self>) {
        let ids = self
            .cards
            .iter()
            .filter(|c| c.style != CardStyle::Group && self.picked(c.id))
            .map(|c| c.id)
            .collect();
        cx.emit(BoardEvent::Remove(ids));
    }
    pub(super) fn movable(&self, id: u64) -> bool {
        self.picked(id)
            && self
                .drawing
                .wires
                .get(&id)
                .is_none_or(|w| w.ends.iter().filter_map(|a| a.target()).all(|k| self.picked(k)))
    }
    /// Locate a label on the path from a window position.
    pub fn label_position(&self, id: u64, at: Point<Pixels>) -> Option<f64> {
        let path = self.drawing.wires.get(&id)?.path(&self.cards)?;
        Some(geometry::projection(&path, self.at(at)))
    }
    pub(super) fn on_label(&self, id: u64, p: BoardPoint) -> bool {
        let Some(w) = self.drawing.wires.get(&id) else {
            return false;
        };
        !w.label.is_empty()
            && w.path(&self.cards)
                .is_some_and(|path| label_hit(w, along(&path, w.fraction), p, self.view.zoom))
    }
    pub(super) fn title_visible(&self, c: &BoardCard) -> bool {
        c.style == CardStyle::Group
            && (self.selected.contains(&c.id) || !self.drawing.parents.contains_key(&c.id))
            && !self.selected.iter().any(|id| {
                self.drawing
                    .parents
                    .get(id)
                    .is_some_and(|p| *p == c.id && self.drawing.titles.contains_key(id))
            })
    }
    pub(super) fn hit_line(&self, p: BoardPoint) -> Option<u64> {
        for c in self.cards.iter().filter(|c| self.title_visible(c)) {
            let top = c.corners()[0];
            let x = (p[0] - top[0]) * self.view.zoom;
            let y = (p[1] - top[1]) * self.view.zoom;
            let width = self
                .drawing
                .titles
                .get(&c.id)
                .map_or(0., |t| (t.chars().count() as f64 * 13. + 8.).min(220.));
            if (0.0..=width).contains(&x) && (-26.0..=0.).contains(&y) {
                return Some(c.id);
            }
        }
        let r = 5. / self.view.zoom;
        for (id, s) in self.drawing.strokes.iter().rev() {
            if s.intersects(p, p, r) {
                return Some(*id);
            }
        }
        for (&id, w) in self.drawing.wires.iter().rev() {
            let Some(path) = w.path(&self.cards) else { continue };
            if hits(&path, p, p, r + f64::from(w.style.width) / 2.)
                || (!w.label.is_empty() && label_hit(w, along(&path, w.fraction), p, self.view.zoom))
            {
                return Some(id);
            }
        }
        None
    }
    pub(super) fn erase(&self, a: BoardPoint, b: BoardPoint, gone: &mut BTreeSet<u64>) {
        for (id, s) in &self.drawing.strokes {
            if s.intersects(a, b, 2. / self.view.zoom) {
                gone.insert(*id);
            }
        }
        for (&id, w) in &self.drawing.wires {
            if let Some(path) = w.path(&self.cards)
                && hits(&path, a, b, 2. / self.view.zoom + f64::from(w.style.width) / 2.)
            {
                gone.insert(id);
            }
        }
        for c in &self.cards {
            if !c.style.graphic() && hits(&c.corners(), a, b, 0.) {
                gone.insert(c.id);
            }
        }
    }
    pub(super) fn fading(&self, id: u64) -> bool {
        matches!(&self.drag,Some(Drag{mode:Gesture::Erase(ids),..}) if ids.contains(&id))
    }
    pub(super) fn anchor(&self, p: BoardPoint, exclude: Option<u64>) -> Anchor {
        let r = 10.;
        self.cards
            .iter()
            .rev()
            .filter(|c| c.style != CardStyle::Wire && Some(c.id) != exclude)
            .find(|c| {
                if c.style == CardStyle::Group {
                    hits(&c.corners(), p, p, 4. / self.view.zoom)
                } else {
                    c.intersects(offset(p, [r; 2], -1.), offset(p, [r; 2], 1.))
                }
            })
            .map_or(Anchor::Free(p), |c| c.anchor(p, 8. / self.view.zoom))
    }
    pub(super) fn stroke(&self, id: u64) -> Option<&Stroke> {
        self.drawing.strokes.iter().find(|(key, _)| *key == id).map(|(_, s)| s)
    }
    pub(super) fn grip(&self, p: BoardPoint) -> Option<Grip> {
        if self.tool != BoardTool::Select || self.space || self.editing.is_some() {
            return None;
        }
        let id = self.single()?;
        let zoom = self.view.zoom;
        if matches!(self.card(id)?.style, CardStyle::Ink(_)) {
            return self.stroke(id)?.grip(p, zoom).map(Grip::Ink);
        }
        let wire = self.drawing.wires.get(&id)?;
        let path = wire.path(&self.cards)?;
        if let Some(end) = [*path.first()?, *path.last()?]
            .iter()
            .position(|&point| distance(point, p) * zoom < 10.)
        {
            return Some(Grip::End(end));
        }
        wire.grips(&path, zoom)
            .into_iter()
            .map(|(bend, at)| (bend, distance(at, p) * zoom))
            .filter(|(_, gap)| *gap < 8.)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(bend, _)| Grip::Bend(bend))
    }
    pub(super) fn handle(&self, p: BoardPoint) -> Option<Gesture> {
        let id = self.single()?;
        match self.grip(p)? {
            Grip::Ink(h) => Some(Gesture::Transform(id, h, self.stroke(id)?.clone())),
            Grip::End(end) => Some(Gesture::Connect {
                key: Some(id),
                wire: self.drawing.wires.get(&id)?.clone(),
                end,
            }),
            Grip::Bend(h) => Some(Gesture::Bend(id, h, self.drawing.wires.get(&id)?.clone())),
        }
    }
    /// Start a connector which follows the pointer until the next click or Escape.
    pub fn quick_connect(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(c) = self.card(id)
            && c.style != CardStyle::Wire
        {
            let center = c.center;
            self.set_tool(BoardTool::Connector, cx);
            self.pointer = Some(center);
            self.quick = Some(id);
        }
    }
    pub(super) fn new_wire(&self, source: Anchor, target: Anchor) -> Wire {
        Wire {
            ends: [source, target],
            manual_path: vec![],
            style: self.wire_style,
            label: "".into(),
            fraction: 0.5,
        }
    }
}
pub(super) fn label_hit(w: &Wire, m: BoardPoint, p: BoardPoint, scale: f64) -> bool {
    ((p[0] - m[0]) * scale).abs() < (w.label.chars().count() as f64 * 7. + 8.).min(140.)
        && ((p[1] - m[1]) * scale).abs() < 14.
}
impl CardStyle {
    pub(super) fn graphic(self) -> bool {
        matches!(self, Self::Wire | Self::Ink(_) | Self::Group)
    }
}
