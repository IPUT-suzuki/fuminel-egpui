//! Keep the preview and the committed path on the same transform.
use super::*;
use geometry::along;
use gpui::{Hsla, LineCap, LineJoin, PathStyle, StrokeOptions};

/// Resolve a pen or connector palette index using the current theme.
pub fn ink_color(theme: &crate::Theme, index: u8) -> Hsla {
    match index {
        0 => theme.text_primary,
        1 => gpui::rgb(crate::tailwind::AMBER_400).into(),
        n => theme.chart[usize::from(n - 2) % theme.chart.len()],
    }
}

struct Line {
    path: Vec<BoardPoint>,
    width: f64,
    color: Hsla,
    dashed: bool,
    tips: [Tip; 2],
    smooth: bool,
}
fn dot(w: &mut Window, p: Point<Pixels>, diameter: Pixels, color: Hsla) {
    let side = size(diameter, diameter);
    w.paint_quad(fill(Bounds::new(p - point(diameter, diameter) * 0.5, side), color).corner_radii(diameter * 0.5));
}
fn builder(width: f32) -> PathBuilder {
    PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(StrokeOptions {
        line_width: width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    }))
}

impl Line {
    fn paint(&self, view: Camera, center: Point<Pixels>, w: &mut Window) {
        let width = (self.width * view.zoom).max(0.65) as f32;
        let screen = |p| center + view.screen(p);
        let mut points = self.path.iter().copied().map(screen);
        let Some(first) = points.next() else { return };
        let Some(mut last) = points.next() else {
            dot(w, first, px(width), self.color);
            return;
        };
        let mut line = builder(width);
        if self.dashed {
            line = line.dash_array(&[px(width * 2.5), px(width * 2.)]);
        }
        line.move_to(first);
        for p in points {
            if self.smooth {
                line.curve_to((p + last) * 0.5, last);
            } else {
                line.line_to(last);
            }
            last = p;
        }
        line.line_to(last);
        if let Ok(path) = line.build() {
            w.paint_path(path, self.color);
        }
        for (i, tip) in self.tips.iter().enumerate() {
            if *tip == Tip::None {
                continue;
            }
            let (p, q) = if i == 0 {
                (first, screen(self.path[1]))
            } else {
                (last, screen(self.path[self.path.len() - 2]))
            };
            let [dx, dy] = coords(q - p);
            let len = dx.hypot(dy);
            if len < 1e-6 {
                continue;
            }
            let reach = width * 3.5;
            let along = point(px((dx / len) as f32 * reach), px((dy / len) as f32 * reach));
            let across = point(-along.y, along.x) * 0.48;
            if *tip == Tip::Circle {
                dot(w, p + along * 0.35, px(reach * 0.8), self.color);
                continue;
            }
            let mut end = if *tip == Tip::Arrow {
                builder(width)
            } else {
                PathBuilder::fill()
            };
            end.move_to(p + along + across);
            end.line_to(p);
            end.line_to(p + along - across);
            if *tip == Tip::Diamond {
                end.line_to(p + along * 2.);
            }
            if *tip != Tip::Arrow {
                end.close();
            }
            if let Ok(path) = end.build() {
                w.paint_path(path, self.color);
            }
        }
    }
}

fn input_at(pos: Point<Pixels>, input: &gpui::Entity<crate::TextInput>, cx: &App) -> AnyElement {
    let theme = cx.theme();
    div()
        .absolute()
        .left(pos.x - px(110.))
        .top(pos.y - px(19.))
        .w(px(220.))
        .h(px(38.))
        .bg(theme.surface)
        .border_1()
        .border_color(theme.accent)
        .rounded(theme.rounded_sm())
        .p(px(7.))
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .input_frame(input, cx)
        .child(input.clone())
        .into_any_element()
}
impl Whiteboard {
    pub(super) fn graphics(&self, cx: &App) -> Vec<AnyElement> {
        let view = self.view;
        let theme = cx.theme().clone();
        let mut elements = vec![];
        let mut paths = vec![];
        let mut handles = vec![];
        let mut ports = vec![];
        let mut bends = vec![];
        let mut corners = vec![];
        let mut frames = vec![];
        let ink_frame = |c: &BoardCard| Line {
            path: c.corners().to_vec(),
            width: 1. / view.zoom,
            color: theme.accent.opacity(0.8),
            dashed: false,
            tips: [Tip::None; 2],
            smooth: false,
        };
        let mut cards = std::borrow::Cow::Borrowed(self.cards.as_slice());
        let drag = self.drag.as_ref();
        let transforming = match drag.map(|d| &d.mode) {
            Some(Gesture::Transform(id, _, s)) => {
                let cards = cards.to_mut();
                cards.retain(|c| !matches!(c.style, CardStyle::Wire | CardStyle::Group));
                if let Some(card) = cards.iter_mut().find(|c| c.id == *id) {
                    *card = s.card(*id);
                }
                self.drawing.extend_connections(cards);
                Some((*id, s))
            }
            _ => None,
        };
        let delta = drag
            .filter(|d| matches!(d.mode, Gesture::Move(_)))
            .map(|d| d.delta(view.zoom));
        if let Some(by) = delta {
            for c in cards.to_mut() {
                if self.movable(c.id) {
                    c.center = offset(c.center, by, 1.);
                }
            }
        }
        let half = self.area.center() - self.area.origin;
        let local = |p| half + view.screen(p);
        let outline = |card: &BoardCard, active: bool| {
            let extent = card.extent.map(|n| px((n * view.zoom) as f32));
            let pos = local(card.center) - point(extent[0], extent[1]) * 0.5;
            div()
                .absolute()
                .left(pos.x - px(3.))
                .top(pos.y - px(3.))
                .w(extent[0] + px(6.))
                .h(extent[1] + px(6.))
                .border_1()
                .rounded(px(5.))
                .border_color(theme.accent.opacity(if active { 1. } else { 0.45 }))
                .into_any_element()
        };
        for c in cards.iter() {
            if matches!(c.style, CardStyle::Ink(_)) && self.selected.contains(&c.id) {
                frames.push(ink_frame(c));
                if self.single() == Some(c.id) {
                    if let Some(Drag {
                        mode: Gesture::Transform(_, Transform::Resize(side, angle), _),
                        shift: true,
                        ..
                    }) = drag
                        && !side.contains(&0.)
                        && let Some(original) = self.card(c.id)
                    {
                        let rotate = transform::rotate((*angle).into());
                        let dir = rotate(*side);
                        let corner = rotate(std::array::from_fn(|i| side[i] * c.extent[i] * 0.5));
                        let p = local(offset(c.center, corner, 1.));
                        let percent = 100. * c.extent[0] / original.extent[0];
                        elements.push(
                            div()
                                .absolute()
                                .left(p.x + px(if dir[0] < 0. { -68. } else { 20. }))
                                .top(p.y + px(if dir[1] < 0. { -44. } else { 20. }))
                                .w(px(48.))
                                .line_height(px(24.))
                                .text_size(px(12.))
                                .text_color(theme.text_secondary)
                                .child(format!("{percent:.0}%"))
                                .into_any_element(),
                        );
                    }
                    let [a, b, d, e, _] = c.corners();
                    let mid = |x, y| offset(x, y, 1.).map(|v| v / 2.);
                    // Adjacent handles overlap on very thin pen strokes.
                    match c.extent.map(|v| v * view.zoom < 12.) {
                        [true, true] => corners.push(c.center),
                        [true, false] => corners.extend([mid(a, b), mid(d, e)]),
                        [false, true] => corners.extend([mid(a, e), mid(b, d)]),
                        [false, false] => corners.extend([a, b, d, e]),
                    }
                }
            }
            if c.style == CardStyle::Group
                && (self.selected.contains(&c.id)
                    || self.selected.iter().any(|k| self.drawing.parents.get(k) == Some(&c.id)))
            {
                elements.push(outline(c, self.selected.contains(&c.id)));
            }
        }
        for c in cards.iter().filter(|c| self.title_visible(c)) {
            let pos = local(c.corners()[0]);
            if let Some((_, BoardEditor::Text(input))) = self.editing.as_ref().filter(|(k, _)| *k == c.id) {
                elements.push(input_at(pos + point(px(110.), px(-23.)), input, cx));
            } else if let Some(title) = self.drawing.titles.get(&c.id) {
                elements.push(
                    div()
                        .absolute()
                        .left(pos.x)
                        .top(pos.y - px(25.))
                        .max_w(px(220.))
                        .truncate()
                        .text_size(px(13.))
                        .text_color(theme.text_secondary)
                        .line_height(px(21.))
                        .child(title.clone())
                        .into_any_element(),
                );
            }
        }
        let pending = match drag.map(|d| &d.mode) {
            Some(Gesture::Bend(id, _, wire)) => Some((Some(*id), wire.clone())),
            Some(Gesture::Connect { key, wire, .. }) => Some((*key, wire.clone())),
            _ => self
                .quick
                .zip(self.pointer)
                .map(|(id, p)| (None, self.new_wire(Anchor::Bound(id, None), self.anchor(p, Some(id))))),
        };
        if (self.tool == BoardTool::Connector || matches!(drag.map(|d| &d.mode), Some(Gesture::Connect { .. })))
            && let Some(p) = self.pointer
        {
            let anchor = match drag.map(|d| &d.mode) {
                Some(Gesture::Connect { wire, end, .. }) => wire.ends[*end],
                _ => self.anchor(p, self.quick),
            };
            if let Some(id) = anchor.target()
                && let Some(c) = cards.iter().find(|c| c.id == id)
            {
                if matches!(c.style, CardStyle::Ink(_)) {
                    frames.push(ink_frame(c));
                } else {
                    elements.push(outline(c, true));
                }
                ports.extend((0..4).map(|i| c.port(i)));
            }
        }
        let replacing = pending.as_ref().and_then(|(id, _)| *id);
        for (key, wire) in self
            .drawing
            .wires
            .iter()
            .filter(|(id, _)| Some(**id) != replacing)
            .map(|(&id, w)| (Some(id), w.clone()))
            .chain(pending)
        {
            let mut wire = wire;
            if let Some(by) = delta
                && key.is_some_and(|id| self.movable(id))
            {
                for p in &mut wire.manual_path {
                    *p = offset(*p, by, 1.);
                }
                for end in &mut wire.ends {
                    if let Anchor::Free(p) = end {
                        *p = offset(*p, by, 1.);
                    }
                }
            }
            let Some(path) = wire.path(&cards) else { continue };
            let selected = key.is_none_or(|id| self.selected.contains(&id));
            let opacity = if key.is_some_and(|id| self.fading(id)) { 0.3 } else { 1. };
            let width = f64::from(wire.style.width);
            if selected {
                handles.extend([path[0], path[path.len() - 1]]);
                if key.is_some() && key == self.single() && self.editing.is_none() {
                    bends.extend(wire.grips(&path, view.zoom));
                }
                paths.push(Line {
                    path: path.clone(),
                    width: width + 5. / view.zoom,
                    color: theme.accent.opacity(0.22),
                    dashed: false,
                    tips: [Tip::None; 2],
                    smooth: false,
                });
            }
            let fraction = drag
                .and_then(|d| match d.mode {
                    Gesture::Label(id) if Some(id) == key && d.down != d.cursor => self.label_position(id, d.cursor),
                    _ => None,
                })
                .unwrap_or(wire.fraction);
            let pos = local(along(&path, fraction));
            if let Some((_, BoardEditor::Text(input))) = self.editing.as_ref().filter(|(k, _)| Some(*k) == key) {
                elements.push(input_at(pos, input, cx));
            } else if !wire.label.is_empty() {
                elements.push(
                    div()
                        .absolute()
                        .left(pos.x - px(140.))
                        .top(pos.y - px(13.))
                        .w(px(280.))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .px(px(6.))
                                .rounded(theme.rounded())
                                .bg(theme.bg)
                                .text_color(theme.text_primary)
                                .opacity(opacity)
                                .truncate()
                                .text_size(px(14.))
                                .line_height(px(26.))
                                .child(wire.label),
                        )
                        .into_any_element(),
                );
            }
            paths.push(Line {
                path,
                width,
                color: ink_color(&theme, wire.style.color).opacity(opacity),
                dashed: wire.style.dashed,
                tips: wire.style.tips,
                smooth: false,
            });
        }
        // Skip whole off-screen strokes before projecting or tessellating their samples.
        let min = self.at(self.area.origin);
        let max = self.at(self.area.bottom_right());
        let visible: BTreeSet<_> = cards
            .iter()
            .filter(|c| matches!(c.style, CardStyle::Ink(_)) && c.intersects(min, max))
            .map(|c| c.id)
            .collect();
        let preview = drag.and_then(|d| {
            if let Gesture::Ink(stroke, _) = &d.mode {
                Some((None, stroke))
            } else {
                None
            }
        });
        for (key, s) in self.drawing.strokes.iter().map(|(id, s)| (Some(*id), s)).chain(preview) {
            if key.is_some_and(|id| !visible.contains(&id)) {
                continue;
            }
            let by = delta
                .filter(|_| key.is_some_and(|id| self.picked(id)))
                .unwrap_or_default();
            let s = transforming.filter(|(id, _)| Some(*id) == key).map_or(s, |(_, s)| s);
            let mut color = ink_color(&theme, s.brush.color);
            if s.brush.marker {
                color = color.opacity(0.4);
            }
            if key.is_some_and(|id| self.fading(id)) {
                color = color.opacity(0.3);
            }
            paths.push(Line {
                path: s.projected(by),
                width: s.brush.width.into(),
                color,
                dashed: false,
                tips: [Tip::None; 2],
                smooth: true,
            });
        }
        paths.extend(frames);
        if self.current_grip() == Some(Grip::Ink(Transform::Rotate))
            && let Some(pos) = self.pointer.map(local)
        {
            elements.push(
                div()
                    .absolute()
                    .left(pos.x + px(10.))
                    .top(pos.y - px(25.))
                    .rounded_full()
                    .bg(theme.surface)
                    .child(Icon::new(IconName::RotateCw).size(px(16.)).color(theme.accent))
                    .into_any_element(),
            );
        }
        let cursor = self.pointer.and_then(|p| match self.tool {
            BoardTool::Eraser => Some((p, px(12.), theme.text_muted)),
            BoardTool::Pen | BoardTool::Highlighter => {
                let brush = self.brush(self.tool == BoardTool::Highlighter);
                Some((
                    p,
                    px((brush.width as f64 * view.zoom).max(3.) as f32),
                    ink_color(&theme, brush.color),
                ))
            }
            _ => None,
        });
        elements.insert(
            0,
            canvas(
                |_, _, _| (),
                move |area, (), w, _| {
                    let center = area.center();
                    for path in paths {
                        path.paint(view, center, w);
                    }
                    for p in ports {
                        dot(w, center + view.screen(p), px(7.), theme.accent);
                    }
                    for (bend, at) in bends {
                        let p = center + view.screen(at);
                        match bend {
                            Bend::Corner(_) => {
                                dot(w, p, px(10.), theme.accent);
                                dot(w, p, px(6.), theme.surface);
                            }
                            Bend::Segment(_, axis) => {
                                let (x, y) = if axis == 0 { (3., 7.) } else { (7., 3.) };
                                for (extra, color) in [(1.5, theme.accent), (0., theme.surface)] {
                                    let d = point(px(x + extra), px(y + extra));
                                    w.paint_quad(
                                        fill(Bounds::new(p - d, size(d.x * 2., d.y * 2.)), color)
                                            .corner_radii(px(3. + extra)),
                                    );
                                }
                            }
                        }
                    }
                    for p in corners {
                        dot(w, center + view.screen(p), px(12.), theme.accent);
                        dot(w, center + view.screen(p), px(8.), theme.surface);
                    }
                    for p in handles {
                        dot(w, center + view.screen(p), px(11.), theme.accent);
                        dot(w, center + view.screen(p), px(7.), theme.surface);
                    }
                    if let Some((p, width, color)) = cursor {
                        dot(w, center + view.screen(p), width, color.opacity(0.45));
                    }
                },
            )
            .absolute()
            .inset_0()
            .size_full()
            .into_any_element(),
        );
        elements
    }
}
