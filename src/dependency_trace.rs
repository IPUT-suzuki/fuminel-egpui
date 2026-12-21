//! EasyUI's Dependency Trace (<https://easyui.site/components/dependency-trace>).
//!
//! ## EasyUI との違い
//!
//! - The graph is drawn on a `canvas` in the same 400 × 280 units as EasyUI's `<svg viewBox>`, fitted and centered
//!   as `preserveAspectRatio="xMidYMid meet"` does.
//! - A dashed line's dashes have square ends 1 unit longer than EasyUI's 4-unit round-ended dashes, which they look
//!   alike.
//! - A label's weight changes from medium to bold at once, where framer-motion moves `fontWeight` through the
//!   weights between.
//! - `backdrop-blur` of the status bar is drawn as its 90% opaque ground.

use std::f32::consts::PI;
use std::rc::Rc;
use web_time::{Duration, Instant};

use gpui::{
    App, Bounds, CursorStyle, DispatchPhase, ElementId, FontWeight, Hitbox, HitboxBehavior, Hsla, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PathBuilder, Pixels, Point, RenderOnce,
    SharedString, Styled, TextRun, Window, canvas, div, font, point, px, quad, rgb, rgba, size,
};

use crate::motion::{self, Easing, Spring, Tween};
use crate::showcase::child_id;
use crate::theme::ActiveTheme;

/// What a [`TraceNode`] stands for. EasyUI draws every kind alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TraceNodeType {
    /// A service.
    Service,
    /// A database.
    Database,
    /// An API.
    Api,
    /// A client.
    Client,
}

/// A node of the graph.
#[derive(Clone, Debug)]
pub struct TraceNode {
    id: SharedString,
    label: SharedString,
    node_type: Option<TraceNodeType>,
    position: Option<(f32, f32)>,
}

impl TraceNode {
    /// A node known by `id`, labeled `label` (cut to 7 characters and `…` past 8).
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            node_type: None,
            position: None,
        }
    }

    /// What the node stands for.
    pub fn node_type(mut self, node_type: TraceNodeType) -> Self {
        self.node_type = Some(node_type);
        self
    }

    /// Places the node at `x`, `y` of the 400 × 280 graph. Nodes not placed are spread on an ellipse.
    pub fn at(mut self, x: f32, y: f32) -> Self {
        self.position = Some((x, y));
        self
    }
}

/// A line from one node to another.
#[derive(Clone, Debug)]
pub struct TraceConnection {
    from: SharedString,
    to: SharedString,
    label: Option<SharedString>,
    connection_type: Option<SharedString>,
}

impl TraceConnection {
    /// A line from the node `from` to the node `to`.
    pub fn new(from: impl Into<SharedString>, to: impl Into<SharedString>) -> Self {
        Self {
            from: from.into(),
            to: to.into(),
            label: None,
            connection_type: None,
        }
    }

    /// A label of the line. EasyUI does not draw it.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// A kind of the line. EasyUI does not draw it.
    pub fn connection_type(mut self, connection_type: impl Into<SharedString>) -> Self {
        self.connection_type = Some(connection_type.into());
        self
    }
}

type NodeHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App) + 'static>;
type HoverHandler = Rc<dyn Fn(Option<&SharedString>, &mut Window, &mut App) + 'static>;

/// A graph of services: hovering or clicking a node lights the lines to its neighbors and dims the rest.
///
/// ```no_run
/// use egpui::{DependencyTrace, TraceConnection, TraceNode};
/// # fn view() -> impl gpui::IntoElement {
/// DependencyTrace::new("graph")
///     .nodes([TraceNode::new("api", "API"), TraceNode::new("db", "Postgres")])
///     .connections([TraceConnection::new("api", "db")])
/// # }
/// ```
#[derive(IntoElement)]
pub struct DependencyTrace {
    id: ElementId,
    nodes: Vec<TraceNode>,
    connections: Vec<TraceConnection>,
    on_node_select: Option<NodeHandler>,
    on_node_hover: Option<HoverHandler>,
    node_size: f32,
}

impl DependencyTrace {
    /// An empty graph. `id` keeps the hovered and the selected node between frames.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            nodes: Vec::new(),
            connections: Vec::new(),
            on_node_select: None,
            on_node_hover: None,
            node_size: 36.,
        }
    }

    /// The nodes.
    pub fn nodes(mut self, nodes: impl IntoIterator<Item = TraceNode>) -> Self {
        self.nodes = nodes.into_iter().collect();
        self
    }

    /// The lines between the nodes.
    pub fn connections(mut self, connections: impl IntoIterator<Item = TraceConnection>) -> Self {
        self.connections = connections.into_iter().collect();
        self
    }

    /// Runs `handler` with a node's id when it is clicked.
    pub fn on_node_select(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_node_select = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` with the node the pointer moves onto, or `None` when it leaves the nodes.
    pub fn on_node_hover(mut self, handler: impl Fn(Option<&SharedString>, &mut Window, &mut App) + 'static) -> Self {
        self.on_node_hover = Some(Rc::new(handler));
        self
    }

    /// The diameter of a node, in the graph's units (36 by default).
    pub fn node_size(mut self, node_size: f32) -> Self {
        self.node_size = node_size;
        self
    }
}

/// Where each node is drawn: where it was placed, or EasyUI's default spot on an ellipse around (200, 140).
pub fn node_positions(nodes: &[TraceNode]) -> Vec<(f32, f32)> {
    let total = nodes.len();
    nodes
        .iter()
        .enumerate()
        .map(|(index, node)| match node.position {
            Some(position) => position,
            None if total == 1 => (200., 150.),
            None => {
                let angle = index as f32 / total as f32 * 2. * PI - PI / 2.;
                (200. + 140. * angle.cos(), 140. + 80. * angle.sin())
            }
        })
        .collect()
}

#[derive(Default)]
struct TraceState {
    hovered: Option<SharedString>,
    selected: Option<SharedString>,
    pressed: Option<SharedString>,
}

/// A line as drawn this frame.
struct Line {
    from: (f32, f32),
    to: (f32, f32),
    connected: bool,
    opacity: f32,
    glow: f32,
}

/// A node as drawn this frame.
struct Node {
    id: SharedString,
    center: (f32, f32),
    label: SharedString,
    active: bool,
    connected: bool,
    scale: f32,
    opacity: f32,
    label_opacity: f32,
    weight: f32,
    /// The pulse of the active node's ring: its scale and opacity.
    ring: Option<(f32, f32)>,
}

const VIEW_WIDTH: f32 = 400.;
const VIEW_HEIGHT: f32 = 280.;
const BLUE: u32 = 0x3b82f6;

fn label_of(label: &str) -> SharedString {
    if label.chars().count() > 8 {
        format!("{}…", label.chars().take(7).collect::<String>()).into()
    } else {
        label.to_string().into()
    }
}

/// The scale and the origin that fit the 400 × 280 graph in `bounds`, centered.
fn fit(bounds: Bounds<Pixels>) -> (f32, Point<Pixels>) {
    let scale = (bounds.size.width / px(VIEW_WIDTH)).min(bounds.size.height / px(VIEW_HEIGHT));
    let origin = point(
        bounds.origin.x + (bounds.size.width - px(VIEW_WIDTH * scale)) / 2.,
        bounds.origin.y + (bounds.size.height - px(VIEW_HEIGHT * scale)) / 2.,
    );
    (scale, origin)
}

impl RenderOnce for DependencyTrace {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| TraceState::default());
        let (hovered, selected) = {
            let state = state.read(cx);
            (state.hovered.clone(), state.selected.clone())
        };
        let active = hovered.clone().or(selected);
        let positions = node_positions(&self.nodes);
        let position_of = |id: &SharedString| {
            self.nodes
                .iter()
                .position(|node| &node.id == id)
                .map(|index| positions[index])
        };

        let lines: Vec<Line> = self
            .connections
            .iter()
            .enumerate()
            .filter_map(|(index, connection)| {
                let (from, to) = (position_of(&connection.from)?, position_of(&connection.to)?);
                let connected = active
                    .as_ref()
                    .is_some_and(|active| *active == connection.from || *active == connection.to);
                let dimmed = active.is_some() && !connected;
                let key = child_id(&self.id, format!("line-{index}"));
                let target = if dimmed {
                    0.2
                } else if connected {
                    1.
                } else {
                    0.7
                };
                let opacity = motion::animate(window, cx, child_id(&key, "opacity"), target, Spring::SNAPPY);
                // The glow mounts each time the line lights, fading in.
                let glow = if connected {
                    motion::animate_from(window, cx, child_id(&key, "glow"), 0., 1., Tween::ease_in_out(0.2))
                } else {
                    0.
                };
                Some(Line {
                    from,
                    to,
                    connected,
                    opacity,
                    glow,
                })
            })
            .collect();

        let neighbors: Vec<SharedString> = match &active {
            None => Vec::new(),
            Some(active) => {
                let mut ids = vec![active.clone()];
                for connection in &self.connections {
                    if connection.from == *active {
                        ids.push(connection.to.clone());
                    }
                    if connection.to == *active {
                        ids.push(connection.from.clone());
                    }
                }
                ids
            }
        };

        let nodes: Vec<Node> = self
            .nodes
            .iter()
            .zip(&positions)
            .map(|(node, &center)| {
                let key = child_id(&self.id, format!("node-{}", node.id));
                let is_active = active.as_ref() == Some(&node.id);
                let connected = neighbors.contains(&node.id);
                let dimmed = active.is_some() && !connected;
                let scale = motion::animate(
                    window,
                    cx,
                    child_id(&key, "scale"),
                    if is_active { 1.15 } else { 1. },
                    Spring::SNAPPY,
                );
                let opacity = motion::animate(
                    window,
                    cx,
                    child_id(&key, "opacity"),
                    if dimmed { 0.25 } else { 1. },
                    Spring::SNAPPY,
                );
                let label_opacity = motion::animate(
                    window,
                    cx,
                    child_id(&key, "label-opacity"),
                    if dimmed { 0.25 } else { 1. },
                    Tween::FRAMER_DEFAULT,
                );
                let weight = motion::animate(
                    window,
                    cx,
                    child_id(&key, "weight"),
                    if is_active { 700. } else { 500. },
                    Tween::FRAMER_DEFAULT,
                );
                let ring = is_active.then(|| {
                    let started = *window
                        .use_keyed_state(child_id(&key, "ring"), cx, |_, _| Instant::now())
                        .read(cx);
                    window.request_animation_frame();
                    ring_pulse(started.elapsed())
                });
                Node {
                    id: node.id.clone(),
                    center,
                    label: label_of(&node.label),
                    active: is_active,
                    connected: connected && active.is_some(),
                    scale,
                    opacity,
                    label_opacity,
                    weight,
                    ring,
                }
            })
            .collect();

        let status = match &active {
            Some(active) => format!("Selected: {active}"),
            None => "Hover node to trace dependencies".to_string(),
        };
        let connection_count = self.connections.len();
        let radius = self.node_size / 2.;
        let font_mono = theme.font_mono.clone();
        let on_node_hover = self.on_node_hover.clone();
        let on_node_select = self.on_node_select.clone();

        let graph = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox: Hitbox, window, cx| {
                let (scale, origin) = fit(bounds);
                let at = |(x, y): (f32, f32)| point(origin.x + px(x * scale), origin.y + px(y * scale));
                for line in &lines {
                    paint_line(window, line, scale, at);
                }
                for node in &nodes {
                    paint_node(window, cx, node, radius, scale, &font_mono, at);
                }

                // The node under the pointer: within its circle as drawn.
                let hit: Rc<dyn Fn(Point<Pixels>) -> Option<SharedString>> = {
                    let targets: Vec<(SharedString, Point<Pixels>, Pixels)> = nodes
                        .iter()
                        .map(|node| (node.id.clone(), at(node.center), px(radius * node.scale * scale)))
                        .collect();
                    Rc::new(move |position| {
                        targets
                            .iter()
                            .rev()
                            .find(|(_, center, radius)| {
                                let (dx, dy) = (position.x - center.x, position.y - center.y);
                                (dx / px(1.)).powi(2) + (dy / px(1.)).powi(2) <= (*radius / px(1.)).powi(2)
                            })
                            .map(|(id, _, _)| id.clone())
                    })
                };
                if hitbox.is_hovered(window) && hit(window.mouse_position()).is_some() {
                    window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
                }

                window.on_mouse_event({
                    let (state, hit, hitbox, on_node_hover) =
                        (state.clone(), hit.clone(), hitbox.clone(), on_node_hover.clone());
                    move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble {
                            return;
                        }
                        let over = if hitbox.is_hovered(window) {
                            hit(event.position)
                        } else {
                            None
                        };
                        if state.read(cx).hovered != over {
                            state.update(cx, |state, cx| {
                                state.hovered = over.clone();
                                cx.notify();
                            });
                            if let Some(on_node_hover) = &on_node_hover {
                                on_node_hover(over.as_ref(), window, cx);
                            }
                        }
                    }
                });
                window.on_mouse_event({
                    let (state, hit, hitbox) = (state.clone(), hit.clone(), hitbox.clone());
                    move |event: &MouseDownEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble
                            && event.button == MouseButton::Left
                            && hitbox.is_hovered(window)
                        {
                            let pressed = hit(event.position);
                            state.update(cx, |state, _| state.pressed = pressed);
                        }
                    }
                });
                window.on_mouse_event({
                    let state = state.clone();
                    move |event: &MouseUpEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                            return;
                        }
                        let pressed = state.update(cx, |state, _| state.pressed.take());
                        let Some(pressed) = pressed else { return };
                        if !hitbox.is_hovered(window) || hit(event.position).as_ref() != Some(&pressed) {
                            return;
                        }
                        state.update(cx, |state, cx| {
                            state.selected = if state.selected.as_ref() == Some(&pressed) {
                                None
                            } else {
                                Some(pressed.clone())
                            };
                            cx.notify();
                        });
                        if let Some(on_node_select) = &on_node_select {
                            on_node_select(&pressed, window, cx);
                        }
                    }
                });
            },
        )
        .size_full();

        div()
            .relative()
            .w_full()
            .h_80()
            .rounded(theme.rounded_2xl())
            .bg(theme.bg)
            .border_1()
            .border_color(theme.border)
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .child(graph)
            .child(
                div()
                    .absolute()
                    .bottom_3()
                    .left_4()
                    .right_4()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(10.))
                    .font_family(theme.font_mono.clone())
                    .text_color(theme.text_secondary)
                    .bg(theme.surface.opacity(0.9))
                    .px_3()
                    .py_1p5()
                    .rounded(theme.rounded_lg())
                    .border_1()
                    .border_color(theme.border)
                    .child(status)
                    .child(format!("{connection_count} connections")),
            )
    }
}

/// The active node's ring at `elapsed`: `scale: [1, 1.15, 1]` and `opacity: [0.6, 0.2, 0.6]` over 2s, over and over.
/// The transition names no `ease`, so framer-motion eases out: the scale each half, the opacity the whole run once
/// (measured frame by frame on easyui.site).
fn ring_pulse(elapsed: Duration) -> (f32, f32) {
    let t = elapsed.as_secs_f32() % 2. / 2.;
    (
        motion::keyframes(&[1., 1.15, 1.], t, Easing::EASE_OUT),
        motion::opacity_keyframes(&[0.6, 0.2, 0.6], t, Easing::EASE_OUT),
    )
}

/// The quadratic curve from one node to another, bowed up 15 units at its middle, under its glow when lit.
fn paint_line(window: &mut Window, line: &Line, scale: f32, at: impl Fn((f32, f32)) -> Point<Pixels>) {
    let (from, to) = (line.from, line.to);
    let control = ((from.0 + to.0) / 2., (from.1 + to.1) / 2. - 15.);
    let curve = |builder: &mut PathBuilder| {
        builder.move_to(at(from));
        builder.curve_to(at(to), at(control));
    };
    if line.connected && line.glow > 0. {
        let mut glow = PathBuilder::stroke(px(6. * scale));
        curve(&mut glow);
        if let Ok(path) = glow.build() {
            window.paint_path(path, Hsla::from(rgba((BLUE << 8) | 0x4d)).opacity(line.glow));
        }
    }
    let (width, color) = if line.connected {
        (2.5, Hsla::from(rgb(BLUE)))
    } else {
        (1.5, Hsla::from(rgb(0x1f1f1f)))
    };
    let mut builder = PathBuilder::stroke(px(width * scale));
    if !line.connected {
        // `strokeDasharray="4 4"` with round caps, whose halves lengthen each dash by the line's width.
        builder = builder.dash_array(&[px((4. + width) * scale), px((4. - width) * scale)]);
    }
    curve(&mut builder);
    if let Ok(path) = builder.build() {
        window.paint_path(path, color.opacity(line.opacity));
    }
}

/// A node: its ring when active, its circle, and its label.
fn paint_node(
    window: &mut Window,
    cx: &mut App,
    node: &Node,
    radius: f32,
    scale: f32,
    font_mono: &SharedString,
    at: impl Fn((f32, f32)) -> Point<Pixels>,
) {
    let center = at(node.center);
    // An SVG stroke straddles its circle: the quad's border, inside its bounds, reaches out half a stroke.
    let circle = |radius: f32, stroke: f32| {
        let outer = px((radius + stroke / 2.) * scale);
        Bounds::new(point(center.x - outer, center.y - outer), size(outer * 2., outer * 2.))
    };
    if let Some((ring_scale, ring_opacity)) = node.ring {
        let bounds = circle((radius + 6.) * ring_scale, 2. * ring_scale);
        window.paint_quad(quad(
            bounds,
            bounds.size.width / 2.,
            gpui::transparent_black(),
            px(2. * ring_scale * scale),
            Hsla::from(rgba((BLUE << 8) | 0x66)).opacity(ring_opacity),
            Default::default(),
        ));
    }

    let fill: Hsla = rgb(if node.active { 0x141414 } else { 0x0e0e0e }).into();
    let stroke: Hsla = rgb(if node.active {
        BLUE
    } else if node.connected {
        0xa1a1a1
    } else {
        0x1f1f1f
    })
    .into();
    let bounds = circle(radius * node.scale, 1.5 * node.scale);
    window.paint_quad(quad(
        bounds,
        bounds.size.width / 2.,
        fill.opacity(node.opacity),
        px(1.5 * node.scale * scale),
        stroke.opacity(node.opacity),
        Default::default(),
    ));

    let font_size = px(9. * scale);
    let text = node.label.clone();
    let run = TextRun {
        len: text.len(),
        font: gpui::Font {
            weight: FontWeight(node.weight),
            ..font(font_mono.clone())
        },
        color: Hsla::from(rgb(0xfafafa)).opacity(node.label_opacity),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(text, font_size, &[run], None);
    // `textAnchor="middle"` and `dy="3.5"`: centered on the node, its baseline 3.5 units below the center.
    let baseline = center.y + px(3.5 * scale);
    let origin = point(center.x - line.width / 2., baseline - line.ascent);
    line.paint(
        origin,
        line.ascent + line.descent,
        gpui::TextAlign::Left,
        None,
        window,
        cx,
    )
    .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spreads_unplaced_nodes_on_an_ellipse_from_the_top() {
        let nodes = [
            TraceNode::new("a", "A"),
            TraceNode::new("b", "B").at(10., 20.),
            TraceNode::new("c", "C"),
        ];
        let positions = node_positions(&nodes);
        assert!((positions[0].0 - 200.).abs() < 1e-3 && (positions[0].1 - 60.).abs() < 1e-3);
        assert_eq!(positions[1], (10., 20.));
        let angle = 2. / 3. * 2. * PI - PI / 2.;
        assert!((positions[2].0 - (200. + 140. * angle.cos())).abs() < 1e-3);
        assert_eq!(node_positions(&[TraceNode::new("a", "A")]), vec![(200., 150.)]);
    }

    #[test]
    fn fits_the_graph_in_the_middle() {
        let (scale, origin) = fit(Bounds::new(point(px(0.), px(0.)), size(px(800.), px(280.))));
        assert_eq!(scale, 1.);
        assert_eq!(origin, point(px(200.), px(0.)));
    }

    #[test]
    fn cuts_long_labels() {
        assert_eq!(label_of("API Gateway"), "API Gat…");
        assert_eq!(label_of("Auth Svc"), "Auth Svc");
    }
}
