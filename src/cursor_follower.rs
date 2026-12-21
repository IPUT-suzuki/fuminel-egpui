//! EasyUI's Cursor Follower (<https://easyui.site/components/cursor-follower>).
//!
//! ## EasyUI との違い
//!
//! - `position: fixed` は、`deferred` の中の `anchored` で代えた。`anchored` は窓からはみ出す位置を窓の内側へ寄せるので、
//!   窓の端では、元のように半分はみ出さずに端で止まる
//! - 動いている間の拡大（`scale: 1.15`）は、枠の大きさと既定の中の点の大きさを変えて代えた。`children` の文字や
//!   アイコンは大きくならない
//! - 窓からポインターが出たとき（`mouseleave`）と、窓が前面でなくなったとき（`blur`）に隠し、次にポインターが動くとまた
//!   出す。GPUI の macOS では、ポインターが窓を出たことは窓が前面にある間だけ分かる
//! - `prefers-reduced-motion` でばねを省く動きは無い

use web_time::{Duration, Instant};

use gpui::{
    AnyElement, App, ElementId, IntoElement, MouseExitEvent, MouseMoveEvent, ParentElement, Refineable, RenderOnce,
    StyleRefinement, Styled, Window, anchored, canvas, deferred, div, point, px,
};

use crate::motion::{self, Spring, Tween};
use crate::theme::ActiveTheme;

/// A disc that trails the pointer anywhere in the window on a spring, drawn above everything else.
///
/// Put it anywhere in the view: it takes no room where it is placed. It shows once the pointer first moves.
///
/// ```no_run
/// use egpui::CursorFollower;
/// # fn view() -> impl gpui::IntoElement {
/// CursorFollower::new("cursor").size(44.)
/// # }
/// ```
#[derive(IntoElement)]
pub struct CursorFollower {
    id: ElementId,
    size: f32,
    offset_x: f32,
    offset_y: f32,
    stiffness: f32,
    damping: f32,
    mass: f32,
    hide_on_leave: bool,
    scale_on_move: bool,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl CursorFollower {
    /// A 32px follower with a ring and a dot. `id` keeps its springs from one frame to the next.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            size: 32.,
            offset_x: 0.,
            offset_y: 0.,
            stiffness: 450.,
            damping: 32.,
            mass: 0.5,
            hide_on_leave: true,
            scale_on_move: true,
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// The width and the height, in pixels.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// How far right of the pointer it follows, in pixels.
    pub fn offset_x(mut self, offset: f32) -> Self {
        self.offset_x = offset;
        self
    }

    /// How far below the pointer it follows, in pixels.
    pub fn offset_y(mut self, offset: f32) -> Self {
        self.offset_y = offset;
        self
    }

    /// The spring's stiffness: how fast it catches up.
    pub fn stiffness(mut self, stiffness: f32) -> Self {
        self.stiffness = stiffness;
        self
    }

    /// The spring's damping: how little it overshoots.
    pub fn damping(mut self, damping: f32) -> Self {
        self.damping = damping;
        self
    }

    /// The spring's mass: how heavy it feels.
    pub fn mass(mut self, mass: f32) -> Self {
        self.mass = mass;
        self
    }

    /// Hides it while the pointer is outside the window.
    pub fn hide_on_leave(mut self, hide: bool) -> Self {
        self.hide_on_leave = hide;
        self
    }

    /// Grows it a little while the pointer moves.
    pub fn scale_on_move(mut self, scale: bool) -> Self {
        self.scale_on_move = scale;
        self
    }
}

impl ParentElement for CursorFollower {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for CursorFollower {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

struct Pointer {
    target: (f32, f32),
    visible: bool,
    moved: Option<Instant>,
    /// Whether the window was active when it was last drawn, to see it lose the focus (`blur`).
    active: bool,
}

const MOVING: Duration = Duration::from_millis(120);

impl RenderOnce for CursorFollower {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let pointer = window.with_id(id.clone(), |window| {
            window.use_keyed_state("pointer", cx, |window, _| Pointer {
                target: (-100., -100.),
                visible: false,
                moved: None,
                active: window.is_window_active(),
            })
        });
        // `blur` hides it once; the next move shows it again, as browsers send moves to a window in the background.
        let active = window.is_window_active();
        let hide_on_leave = self.hide_on_leave;
        let (target, visible, moved) = pointer.update(cx, |pointer, _| {
            if pointer.active && !active && hide_on_leave {
                pointer.visible = false;
                pointer.moved = None;
            }
            pointer.active = active;
            (pointer.target, pointer.visible, pointer.moved)
        });
        let moving = self.scale_on_move && moved.is_some_and(|moved| moved.elapsed() < MOVING);
        if moving {
            // Draw again once the pointer has rested for 120ms.
            window.request_animation_frame();
        }

        let spring = Spring::new(self.stiffness, self.damping, self.mass);
        let (x, y, scale, opacity) = window.with_id(id, |window| {
            (
                motion::animate_from(window, cx, "x", -100., target.0, spring),
                motion::animate_from(window, cx, "y", -100., target.1, spring),
                motion::animate(
                    window,
                    cx,
                    "scale",
                    if moving { 1.15 } else { 1. },
                    Spring::new(350., 22., 1.),
                ),
                motion::animate(
                    window,
                    cx,
                    "opacity",
                    if visible { 1. } else { 0. },
                    Tween::ease_in_out(0.15),
                ),
            )
        });

        let (offset_x, offset_y) = (self.offset_x, self.offset_y);
        let scale_on_move = self.scale_on_move;
        let listener = {
            let pointer = pointer.clone();
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    let on_move = pointer.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                        let position = (
                            f32::from(event.position.x) + offset_x,
                            f32::from(event.position.y) + offset_y,
                        );
                        on_move.update(cx, |pointer, cx| {
                            pointer.target = position;
                            pointer.visible = true;
                            if scale_on_move {
                                pointer.moved = Some(Instant::now());
                            }
                            cx.notify();
                        });
                    });
                    let on_exit = pointer.clone();
                    window.on_mouse_event(move |_: &MouseExitEvent, _, _, cx| {
                        if hide_on_leave {
                            on_exit.update(cx, |pointer, cx| {
                                pointer.visible = false;
                                pointer.moved = None;
                                cx.notify();
                            });
                        }
                    });
                },
            )
            .size_0()
        };

        let side = self.size * scale;
        let follower = (opacity > 0.).then(|| {
            let mut disc = div()
                .size(px(side))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .opacity(opacity);
            disc.style().refine(&self.style);
            let disc = if self.children.is_empty() {
                disc.child(
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .border_1()
                        .border_color(theme.text_primary.opacity(0.3))
                        .bg(theme.text_primary.opacity(0.1))
                        .child(div().size(px(4. * scale)).rounded_full().bg(theme.text_primary)),
                )
            } else {
                disc.children(self.children)
            };
            deferred(
                anchored()
                    .position(point(px(x - side / 2.), px(y - side / 2.)))
                    .snap_to_window()
                    .child(disc),
            )
            .priority(1)
        });

        // `position: fixed` takes the follower out of its parent's layout, so no `gap` is left for it.
        div().absolute().size_0().child(listener).children(follower)
    }
}
