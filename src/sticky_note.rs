//! Sticky notes: the paper ([`StickyNote`]), a pile of blank ones that peeks out of an edge ([`StickyNotePile`]), a
//! note put away at the side of the window ([`StickyNoteTab`]), and a small mark of a note's color
//! ([`StickyNoteSwatch`]). They are not EasyUI's components; they were drawn for Fuminel's writing screen.
//!
//! These only draw and hear the pointer. The caller keeps the notes, moves them, and decides where they may go.

use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Div, ElementId, HitboxBehavior, Hsla, InteractiveElement, Interactivity, IntoElement,
    MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, ParentElement, Pixels, Point, RenderOnce,
    SharedString, Size, Stateful, StatefulInteractiveElement, StyleRefinement, Styled, TouchDragEvent, TouchPhase,
    Window, canvas, div, point, prelude::*, px, rgb, size,
};

use crate::motion::{Spring, Transition, animate, animate_from};
use crate::overlay::child_id;

/// How the pile and the tabs jump out: a little too far, then back.
const POP: Spring = Spring::new(420., 20., 0.7);

type PressHandler = Rc<dyn Fn(&Point<Pixels>, &mut Window, &mut App)>;
type PilePressHandler = Rc<dyn Fn(&usize, Point<Pixels>, &mut Window, &mut App)>;

/// The color of a sticky note's paper. It is pale in both the light and the dark theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum StickyNoteTone {
    /// Yellow.
    #[default]
    Yellow,
    /// Pink.
    Pink,
    /// Blue.
    Blue,
    /// Green.
    Green,
    /// Purple.
    Purple,
}

impl StickyNoteTone {
    /// Every color, in the order a pile shows them.
    pub const ALL: [Self; 5] = [Self::Yellow, Self::Pink, Self::Blue, Self::Green, Self::Purple];

    /// The paper.
    pub fn face(self) -> Hsla {
        rgb(match self {
            Self::Yellow => 0xfdeeb0,
            Self::Pink => 0xffdce6,
            Self::Blue => 0xd9e8ff,
            Self::Green => 0xd9f2dc,
            Self::Purple => 0xe8dcff,
        })
        .into()
    }

    /// The line around the paper.
    pub fn line(self) -> Hsla {
        rgb(match self {
            Self::Yellow => 0xe6cf78,
            Self::Pink => 0xeba3b9,
            Self::Blue => 0x9dbcea,
            Self::Green => 0x9bcfa1,
            Self::Purple => 0xb8a1e6,
        })
        .into()
    }

    /// What is written on the paper: dark in both themes, as the paper is pale.
    pub fn ink() -> Hsla {
        rgb(0x3b3212).into()
    }
}

fn paper<E: Styled>(element: E, tone: StickyNoteTone) -> E {
    element
        .bg(tone.face())
        .border_1()
        .border_color(tone.line())
        .text_color(StickyNoteTone::ink())
}

/// The paper of a sticky note, laid out as a column. [`Styled`] gives it a size, a place and a shadow, and it hears
/// the pointer as a `div` does.
#[derive(IntoElement)]
pub struct StickyNote {
    base: Stateful<Div>,
}

impl StickyNote {
    /// An empty note of this color.
    pub fn new(id: impl Into<ElementId>, tone: StickyNoteTone) -> Self {
        Self {
            base: paper(div().id(id), tone).flex().flex_col().rounded(px(8.)),
        }
    }
}

impl Styled for StickyNote {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl ParentElement for StickyNote {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.base.extend(elements);
    }
}

impl InteractiveElement for StickyNote {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }
}

impl StatefulInteractiveElement for StickyNote {}

impl RenderOnce for StickyNote {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.base
    }
}

/// A small square of a note's paper, to mark it in a list.
#[derive(IntoElement)]
pub struct StickyNoteSwatch {
    tone: StickyNoteTone,
}

impl StickyNoteSwatch {
    /// A mark of this color.
    pub fn new(tone: StickyNoteTone) -> Self {
        Self { tone }
    }
}

impl RenderOnce for StickyNoteSwatch {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        paper(div(), self.tone).flex_none().size(px(14.)).rounded(px(3.))
    }
}

/// The side of the window a [`StickyNoteTab`] is at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StickyNoteSide {
    /// The left side.
    Left,
    /// The right side.
    Right,
}

/// A note put away at the side of the window: only a tab shows, which widens to show its first line. [`Styled`] places
/// it: `absolute()`, with a `top`.
#[derive(IntoElement)]
pub struct StickyNoteTab {
    id: ElementId,
    base: Div,
    tone: StickyNoteTone,
    side: StickyNoteSide,
    label: SharedString,
    open: bool,
    on_press: Option<PressHandler>,
}

impl StickyNoteTab {
    /// The size of a closed tab.
    pub const SIZE: Size<Pixels> = size(px(20.), px(34.));
    /// The width of an open one.
    pub const OPEN_WIDTH: Pixels = px(150.);

    /// A closed tab for the note with this first line.
    pub fn new(
        id: impl Into<ElementId>,
        tone: StickyNoteTone,
        side: StickyNoteSide,
        label: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            base: div(),
            tone,
            side,
            label: label.into(),
            open: false,
            on_press: None,
        }
    }

    /// Whether the tab is wide, to show the label.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Called with the pointer's place in the window when the mouse goes down on the tab, to begin a drag.
    pub fn on_press(mut self, handler: impl Fn(&Point<Pixels>, &mut Window, &mut App) + 'static) -> Self {
        self.on_press = Some(Rc::new(handler));
        self
    }
}

impl Styled for StickyNoteTab {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl RenderOnce for StickyNoteTab {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let closed = Self::SIZE.width;
        // A note just put away narrows from the open width.
        let width = px(animate_from(
            window,
            cx,
            child_id(&self.id, "width"),
            Self::OPEN_WIDTH.into(),
            if self.open { Self::OPEN_WIDTH } else { closed }.into(),
            POP,
        ));
        let shown = (width - closed) / (Self::OPEN_WIDTH - closed);
        paper(self.base, self.tone)
            .id(self.id)
            .map(|tab| match self.side {
                StickyNoteSide::Left => tab.left_0().rounded_r(px(6.)).border_l_0(),
                StickyNoteSide::Right => tab.right_0().rounded_l(px(6.)).border_r_0(),
            })
            .w(width)
            .h(Self::SIZE.height)
            .occlude()
            .overflow_hidden()
            .flex()
            .items_center()
            .px(px(10.))
            .shadow_sm()
            .text_size(px(12.))
            .cursor_grab()
            .when_some(self.on_press, |tab, on_press| {
                tab.on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, window, cx| {
                    on_press(&event.position, window, cx)
                })
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .opacity(shown.clamp(0., 1.))
                    .child(self.label),
            )
    }
}

/// The edge a [`StickyNotePile`] peeks out of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StickyNotePileEdge {
    /// The right edge: the notes are one under another.
    Right,
    /// The bottom edge: the notes are side by side.
    Bottom,
}

/// How far the notes of a pile are out of the edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StickyNotePileReach {
    /// At rest.
    pub rest: Pixels,
    /// With the pointer near the pile.
    pub near: Pixels,
    /// The one under the pointer. The pile is this large across.
    pub full: Pixels,
}

/// Where the pointer is on a pile.
#[derive(Clone, Copy, Default, PartialEq)]
struct Hover {
    near: bool,
    note: Option<usize>,
}

/// A pile of blank notes, one of each [`StickyNoteTone`], that peeks out of an edge and jumps out when the pointer
/// comes near. [`Styled`] places it with its side on the edge. What is beyond the edge is not cut off: put it at the
/// window's edge, or in a box with `overflow_hidden()`.
#[derive(IntoElement)]
pub struct StickyNotePile {
    id: ElementId,
    base: Div,
    edge: StickyNotePileEdge,
    reach: StickyNotePileReach,
    length: Pixels,
    step: Pixels,
    margin: Pixels,
    still: bool,
    on_press: Option<PilePressHandler>,
}

impl StickyNotePile {
    /// The [`StickyNotePile::reach`] of a pile that is given none.
    pub const REACH: StickyNotePileReach = StickyNotePileReach {
        rest: px(10.),
        near: px(40.),
        full: px(56.),
    };
    /// The length and the step of a pile that is given no [`StickyNotePile::spacing`].
    pub const SPACING: (Pixels, Pixels) = (px(38.), px(34.));

    /// A pile at `edge`.
    pub fn new(id: impl Into<ElementId>, edge: StickyNotePileEdge) -> Self {
        Self {
            id: id.into(),
            base: div(),
            edge,
            reach: Self::REACH,
            length: Self::SPACING.0,
            step: Self::SPACING.1,
            margin: px(12.),
            still: false,
            on_press: None,
        }
    }

    /// How far the notes are out of the edge.
    pub fn reach(mut self, reach: StickyNotePileReach) -> Self {
        self.reach = reach;
        self
    }

    /// The length of a note along the edge, and how far the next one is from it: less, and they overlap.
    pub fn spacing(mut self, length: Pixels, step: Pixels) -> Self {
        self.length = length;
        self.step = step;
        self
    }

    /// How near the pointer comes before the pile jumps out. It goes back in at three times as far, so that it does
    /// not flicker.
    pub fn margin(mut self, margin: Pixels) -> Self {
        self.margin = margin;
        self
    }

    /// Keeps the pile in whatever the pointer does, such as while something else is dragged past it.
    pub fn still(mut self, still: bool) -> Self {
        self.still = still;
        self
    }

    /// Called with the index in [`StickyNoteTone::ALL`] and the pointer's place in the window when the mouse or a
    /// finger goes down on a note, to begin a drag.
    pub fn on_press(mut self, handler: impl Fn(&usize, Point<Pixels>, &mut Window, &mut App) + 'static) -> Self {
        self.on_press = Some(Rc::new(handler));
        self
    }

    /// How long a pile with this [`StickyNotePile::spacing`] is along its edge.
    pub fn extent(length: Pixels, step: Pixels) -> Pixels {
        step * (StickyNoteTone::ALL.len() - 1) as f32 + length
    }
}

/// The note of a pile in `bounds` that is `along` its edge.
fn note_at(at: Point<Pixels>, bounds: Bounds<Pixels>, edge: StickyNotePileEdge, step: Pixels) -> Option<usize> {
    let along = match edge {
        StickyNotePileEdge::Right => at.y - bounds.top(),
        StickyNotePileEdge::Bottom => at.x - bounds.left(),
    };
    bounds
        .contains(&at)
        .then(|| ((along / step) as usize).min(StickyNoteTone::ALL.len() - 1))
}

impl Styled for StickyNotePile {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl RenderOnce for StickyNotePile {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        /// What a note has beyond the edge, so that no gap opens when it jumps out too far.
        const HIDDEN: Pixels = px(16.);
        /// How far from the edge a finger can take a note.
        const TOUCH: Pixels = px(28.);
        let (edge, step, length, reach) = (self.edge, self.step, self.length, self.reach);
        let hover = window.use_keyed_state(child_id(&self.id, "hover"), cx, |_, _| Hover::default());
        let shown = if self.still { Hover::default() } else { *hover.read(cx) };
        let notes: Vec<_> = StickyNoteTone::ALL
            .into_iter()
            .enumerate()
            .map(|(index, tone)| {
                let hovered = shown.note == Some(index);
                let out = if hovered {
                    reach.full
                } else if shown.near {
                    reach.near
                } else {
                    reach.rest
                };
                // One after another.
                let delay = if hovered { 0. } else { index as f32 * 0.025 };
                let out = px(animate(
                    window,
                    cx,
                    ElementId::from((child_id(&self.id, "out"), index.to_string())),
                    out.into(),
                    Transition::from(POP).delay(delay),
                ));
                let (across, along) = (reach.full + HIDDEN, step * index as f32);
                paper(div(), tone)
                    .id(("note", index))
                    .absolute()
                    .map(|note| match edge {
                        StickyNotePileEdge::Right => note.right(out - across).top(along).w(across).h(length),
                        StickyNotePileEdge::Bottom => note.bottom(out - across).left(along).w(length).h(across),
                    })
                    .occlude()
                    .rounded(px(6.))
                    .shadow_sm()
                    .cursor_grab()
                    .when_some(self.on_press.clone(), |note, on_press| {
                        note.on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, window, cx| {
                            on_press(&index, event.position, window, cx)
                        })
                    })
            })
            .collect();
        let (margin, on_press) = (self.margin, self.on_press);
        // Over the notes, but it lets the pointer through to them.
        let watch = canvas(
            move |bounds, window, _| {
                let touch = match edge {
                    StickyNotePileEdge::Right => Bounds::from_corners(
                        point(bounds.right() - TOUCH.min(bounds.size.width), bounds.top()),
                        bounds.bottom_right(),
                    ),
                    StickyNotePileEdge::Bottom => Bounds::from_corners(
                        point(bounds.left(), bounds.bottom() - TOUCH.min(bounds.size.height)),
                        bounds.bottom_right(),
                    ),
                };
                let around = window.insert_hitbox(bounds.dilate(margin * 3.), HitboxBehavior::Normal);
                (around, window.insert_hitbox(touch, HitboxBehavior::Normal))
            },
            move |bounds, (around, touch), window, _| {
                let set = |hover: &gpui::Entity<Hover>, next: Hover, cx: &mut App| {
                    hover.update(cx, |hover, cx| {
                        if *hover != next {
                            *hover = next;
                            cx.notify();
                        }
                    });
                };
                let left = hover.clone();
                window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                    if phase.capture() {
                        set(&left, Hover::default(), cx);
                    }
                });
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if !phase.capture() {
                        return;
                    }
                    let margin = if hover.read(cx).near { margin * 3. } else { margin };
                    // A note being pulled out is under the pointer, and must not send the pile back in.
                    let open = event.pressed_button.is_some() || around.is_hovered(window);
                    let near = open && bounds.dilate(margin).contains(&event.position);
                    let next = Hover {
                        near,
                        note: note_at(event.position, bounds, edge, step).filter(|_| near),
                    };
                    set(&hover, next, cx);
                });
                if let Some(on_press) = on_press {
                    window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                        if phase.capture()
                            && event.phase == TouchPhase::Started
                            && !window.default_prevented()
                            && touch.is_hovered(window)
                            && let Some(index) = note_at(event.position, bounds, edge, step)
                        {
                            on_press(&index, event.position, window, cx);
                            window.prevent_default();
                        }
                    });
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let extent = Self::extent(length, step);
        self.base
            .map(|pile| match edge {
                StickyNotePileEdge::Right => pile.w(reach.full).h(extent),
                StickyNotePileEdge::Bottom => pile.w(extent).h(reach.full),
            })
            .child(div().relative().size_full().children(notes).child(watch))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_notes_are_told_apart_along_the_edge() {
        let bounds = Bounds::new(point(px(100.), px(200.)), size(px(56.), px(174.)));
        let at = |y: f32| note_at(point(px(120.), px(y)), bounds, StickyNotePileEdge::Right, px(34.));
        assert_eq!(at(199.), None);
        assert_eq!(at(201.), Some(0));
        assert_eq!(at(235.), Some(1));
        // The last one is seen whole, longer than a step.
        assert_eq!(at(373.), Some(4));
    }
}
