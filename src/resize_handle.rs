//! The seam between two panes side by side, dragged to change their widths with the mouse or a finger. It is not one
//! of EasyUI's components; it was drawn for Fuminel's writing screen.
//!
//! It draws no line: the panes have their own. Put it last in a `relative()` box that holds both panes, and tell it
//! where the seam is from the box's left or right edge. The caller keeps the widths, and sets their limits when
//! [`ResizeHandle::on_drag`] gives the pointer's place.

use std::rc::Rc;

use gpui::{
    App, DefiniteLength, ElementId, IntoElement, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, RenderOnce,
    TouchDragEvent, TouchPhase, Window, canvas, div, prelude::*, px,
};

/// Half the width the mouse can take hold of.
const GRIP: Pixels = px(4.);
/// How far from the seam a finger can take hold of it.
const TOUCH_GRIP: Pixels = px(14.);

type DragHandler = Rc<dyn Fn(&Pixels, &mut Window, &mut App)>;

enum Seam {
    Left(DefiniteLength),
    Right(DefiniteLength),
}

/// The seam between two panes, dragged to change their widths.
#[derive(IntoElement)]
pub struct ResizeHandle {
    id: ElementId,
    seam: Seam,
    on_drag: Option<DragHandler>,
}

impl ResizeHandle {
    /// A handle for the seam this far from the left edge of the box.
    pub fn from_left(id: impl Into<ElementId>, seam: impl Into<DefiniteLength>) -> Self {
        Self {
            id: id.into(),
            seam: Seam::Left(seam.into()),
            on_drag: None,
        }
    }

    /// A handle for the seam this far from the right edge of the box.
    pub fn from_right(id: impl Into<ElementId>, seam: impl Into<DefiniteLength>) -> Self {
        Self {
            id: id.into(),
            seam: Seam::Right(seam.into()),
            on_drag: None,
        }
    }

    /// Called as the seam is dragged, with the pointer's place from the left edge of the window.
    pub fn on_drag(mut self, handler: impl Fn(&Pixels, &mut Window, &mut App) + 'static) -> Self {
        self.on_drag = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ResizeHandle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let held = window.use_keyed_state(self.id.clone(), cx, |_, _| false);
        let dragging = *held.read(cx);
        let hold = |held: &gpui::Entity<bool>, on: bool, cx: &mut App| {
            held.update(cx, |held, cx| {
                if *held != on {
                    *held = on;
                    cx.notify();
                }
            });
        };
        let grip = div()
            .id(self.id)
            .absolute()
            .top_0()
            .bottom_0()
            .map(|grip| match self.seam {
                // The whole box while it is held, so that a quick move does not leave it.
                _ if dragging => grip.left_0().right_0(),
                Seam::Left(seam) => grip.left(seam).ml(-GRIP).w(GRIP * 2.),
                Seam::Right(seam) => grip.right(seam).mr(-GRIP).w(GRIP * 2.),
            })
            .occlude()
            .cursor_col_resize()
            .on_mouse_down(MouseButton::Left, {
                let held = held.clone();
                move |_, _, cx| hold(&held, true, cx)
            });
        let on_drag = self.on_drag;
        let watch = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let seam = match self.seam {
                    Seam::Left(seam) => bounds.left() + seam.to_pixels(bounds.size.width.into(), window.rem_size()),
                    Seam::Right(seam) => bounds.right() - seam.to_pixels(bounds.size.width.into(), window.rem_size()),
                };
                let (touched, drag) = (held.clone(), on_drag.clone());
                window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                    // What lies over the panes hears a touch first, and may take it.
                    if !phase.bubble() {
                        return;
                    }
                    match event.phase {
                        TouchPhase::Started => {
                            if !window.default_prevented()
                                && bounds.contains(&event.position)
                                && (event.position.x - seam).abs() < TOUCH_GRIP
                            {
                                hold(&touched, true, cx);
                                window.prevent_default();
                            }
                        }
                        TouchPhase::Moved if *touched.read(cx) => {
                            if let Some(drag) = &drag {
                                drag(&event.position.x, window, cx);
                            }
                        }
                        TouchPhase::Moved => {}
                        TouchPhase::Ended | TouchPhase::Cancelled => hold(&touched, false, cx),
                    }
                });
                let (moved, drag) = (held.clone(), on_drag);
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if !phase.capture() || !*moved.read(cx) {
                        return;
                    }
                    // A button let go outside the window may not be heard of.
                    if event.pressed_button != Some(MouseButton::Left) {
                        hold(&moved, false, cx);
                    } else if let Some(drag) = &drag {
                        drag(&event.position.x, window, cx);
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() {
                        hold(&held, false, cx);
                    }
                });
            },
        )
        .absolute()
        .size_full();
        div().absolute().inset_0().child(grip).child(watch)
    }
}
