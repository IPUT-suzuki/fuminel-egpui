//! Money Card's `Sheet`: a bottom sheet in a narrow window (dragged down by its top to close), a centered dialog in a
//! wide one (640px and more).

use std::collections::VecDeque;
use web_time::Instant;

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, KeyDownEvent, MouseButton, ParentElement, Point, ScrollHandle,
    Styled, Window, div, prelude::*, px,
};

use crate::focus;
use crate::layout::Measured;
use crate::motion::{self, Spring, Tween};
use crate::overlay::{self, child_id};
use crate::pointer;
use crate::pressable::{self};
use crate::scrollbar::{self, Scrollbar};
use crate::tailwind::{BREAKPOINT_SM, NEUTRAL_100, NEUTRAL_200, NEUTRAL_500, NEUTRAL_900, TailwindShadow};
use crate::text::TrackedText;
use crate::theme::ActiveTheme;

use super::art::{CLOSE, ico_scaled};
use super::{EASE_OUT, FULL, MoneyCard, SheetConfig, blue_ring, button_focus, focus_marks, hex, pressed_scale};

/// framer-motion's `dragElastic` toward closing (the other way is 0).
const ELASTIC: f32 = 0.6;
/// The spring back to the top after a drag that does not close: the bounce of `dragElastic`'s constraints.
const BOUNCE: Spring = Spring::new(200., 40., 1.);

/// A drag of the bottom sheet.
#[derive(Default)]
pub(super) struct Drag {
    start: Option<Point<gpui::Pixels>>,
    /// The pointer's way down since the drag started (`info.offset.y`).
    offset: f32,
    samples: VecDeque<(Instant, f32)>,
    /// Where the sheet was let go, its speed, and when: it springs back from there.
    released: Option<(Instant, f32, f32)>,
    /// The sheet's way down when a drag closed it: it goes from there.
    closed_at: f32,
}

impl Drag {
    /// How far down the sheet is drawn, and whether it still moves.
    fn displacement(&self, now: Instant) -> (f32, bool) {
        if self.start.is_some() {
            return (self.offset.max(0.) * ELASTIC, false);
        }
        if self.closed_at != 0. {
            return (self.closed_at, false);
        }
        match self.released {
            Some((at, from, velocity)) => {
                let t = now.saturating_duration_since(at).as_secs_f32();
                let (value, speed) = BOUNCE.at(from, 0., velocity, t);
                if value.abs() < 0.5 && speed.abs() < 10. {
                    (0., false)
                } else {
                    (value, true)
                }
            }
            None => (0., false),
        }
    }

    /// The pointer's speed down, in px a second, over the last 100ms.
    fn velocity(&self) -> f32 {
        match (self.samples.front(), self.samples.back()) {
            (Some((t0, y0)), Some((t1, y1))) if t1 > t0 => (y1 - y0) / t1.duration_since(*t0).as_secs_f32(),
            _ => 0.,
        }
    }
}

impl MoneyCard {
    /// The sheet over the window while it is open or going.
    pub(super) fn sheet_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let key = self.key(cx, "sheet");
        let viewport = window.viewport_size();
        let desktop = viewport.width >= BREAKPOINT_SM;
        let focus = overlay::modal_focus(window, cx, child_id(&key, "focus"), self.open);
        if self.open && std::mem::take(&mut self.opened_from_key) {
            // After `modal_focus` moves the focus to the sheet: as the key's, it shows the outline.
            let focus = focus.clone();
            window.defer(cx, move |window, cx| focus::focus_from_key(&focus, window, cx));
        }
        let panel_focus_shown = focus::is_focus_visible(&focus, window, cx);
        let layer = motion::presence(
            window,
            cx,
            child_id(&key, "layer"),
            self.open,
            Tween::new(0.2, EASE_OUT),
        );
        let panel = motion::presence(
            window,
            cx,
            child_id(&key, "panel"),
            self.open,
            Spring::from_duration(0.45, 0.1),
        );
        let drag = window.use_keyed_state(child_id(&key, "drag"), cx, |_, _| Drag::default());
        let scroll = window.use_keyed_state(child_id(&key, "scroll"), cx, |_, _| ScrollHandle::new());
        if layer.is_none() && panel.is_none() {
            // `onExited`
            if !self.open && self.sheet.is_some() {
                self.sheet = None;
                self.transfer = None;
            }
            drag.update(cx, |drag, _| *drag = Drag::default());
            // The next sheet starts at its top, as EasyUI's mounts again.
            scroll.update(cx, |scroll, _| *scroll = ScrollHandle::new());
            return None;
        }
        let config = self.sheet.clone()?;
        let (layer, progress) = (layer.unwrap_or(0.), panel.unwrap_or(0.));

        let open = self.open;
        let (displacement, springing) = drag.update(cx, |drag, _| {
            if open {
                // Opened again after a drag closed it.
                drag.closed_at = 0.;
            }
            drag.displacement(Instant::now())
        });
        if springing {
            window.request_animation_frame();
        }
        let dragging = drag.read(cx).start.is_some();

        let bounds = Measured::new(window, cx, child_id(&child_id(&key, "panel-bounds"), "bounds"));
        let measured = f32::from(bounds.bounds_or_default(cx).size.height);
        let height = if measured > 0. {
            measured
        } else {
            f32::from(viewport.height) * 0.94
        };

        let content = match &config {
            SheetConfig::Send(_) | SheetConfig::Request => self.transfer_view(&config, window, cx),
            SheetConfig::Activity => self.activity_list(window, cx),
            SheetConfig::Settings => self.settings_view(window, cx),
        };

        let close_id = child_id(&key, "close");
        let (pointer, scale, hovered) = pressed_scale(window, cx, &close_id, 0.94, Tween::tailwind(0.15));
        let (close_focus, close_focus_shown) = button_focus(window, cx, &close_id);
        let hover = motion::animate(
            window,
            cx,
            child_id(&close_id, "hover"),
            if hovered { 1. } else { 0. },
            Tween::tailwind(0.15),
        );
        let close_button = pointer
            .track(div().id(close_id))
            .track_focus(&close_focus)
            .relative()
            .mr(px(-8.))
            .size_11()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            // A press on it starts no drag.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| this.close(cx)))
            .child(
                pressable::scaled(scale)
                    .rounded_full()
                    .bg(hex(NEUTRAL_100).opacity(hover)),
            )
            .child(
                div()
                    .relative()
                    .child(ico_scaled(CLOSE, px(20.), 1.8, hex(NEUTRAL_500), scale)),
            )
            .when(close_focus_shown, |button| {
                button.children(focus_marks(FULL, Some(blue_ring()), false, cx))
            });

        let header = div()
            .id(child_id(&key, "header"))
            .flex()
            .flex_col()
            .items_center()
            .px_5()
            .pt(px(if desktop { 16. } else { 10. }))
            .when(!desktop, |header| {
                let drag = drag.clone();
                header
                    .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                        drag.update(cx, |drag, cx| {
                            *drag = Drag {
                                start: Some(event.position),
                                ..Drag::default()
                            };
                            drag.samples.push_back((Instant::now(), 0.));
                            cx.notify();
                        });
                    })
                    .child(div().h_1().w_9().rounded_full().bg(hex(NEUTRAL_200)))
            })
            .child(
                div()
                    .mt_1()
                    .h_12()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(18.))
                            .line_height(px(27.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(hex(NEUTRAL_900))
                            .flex()
                            .child(TrackedText::new(config.title(), -0.01)),
                    )
                    .child(close_button),
            );

        let follow = dragging.then(|| {
            let (on_move, on_up) = (drag.clone(), drag.clone());
            let this = cx.entity().downgrade();
            pointer::follow(
                move |event, _, cx| {
                    on_move.update(cx, |drag, cx| {
                        let Some(start) = drag.start else { return };
                        drag.offset = f32::from(event.position.y - start.y);
                        let now = Instant::now();
                        drag.samples.push_back((now, drag.offset));
                        while drag
                            .samples
                            .front()
                            .is_some_and(|(at, _)| now.duration_since(*at).as_secs_f32() > 0.1)
                        {
                            drag.samples.pop_front();
                        }
                        cx.notify();
                    });
                },
                move |_, _, cx| {
                    let velocity = on_up.read(cx).velocity();
                    let offset = on_up.read(cx).offset;
                    let shown = offset.max(0.) * ELASTIC;
                    let closes = offset > 110. || velocity > 600.;
                    let locked = this
                        .read_with(cx, |this, _| {
                            this.transfer.as_ref().is_some_and(|transfer| transfer.pending)
                        })
                        .unwrap_or(false);
                    on_up.update(cx, |drag, cx| {
                        drag.start = None;
                        if closes && !locked {
                            drag.closed_at = shown;
                        } else {
                            drag.released = Some((Instant::now(), shown, velocity * ELASTIC));
                        }
                        cx.notify();
                    });
                    if closes {
                        this.update(cx, |this, cx| this.close(cx)).ok();
                    }
                },
            )
        });

        // Chrome gives the overflowing body easyui.site's 6px scrollbar (its content 6px narrower), which the
        // panel's rounded corner cuts at its bottom right.
        let scroll = scroll.read(cx).clone();
        let bar_shown = Scrollbar::shown(&scroll, true);
        let bar_id = child_id(&key, "scrollbar");
        let body = div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .when(bar_shown, |wrapper| wrapper.pr(px(scrollbar::WIDTH)))
            .child(
                div()
                    .id(child_id(&key, "body"))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .px_5()
                    .pb_5()
                    .child(content),
            )
            .when(bar_shown, |wrapper| {
                wrapper.child(Scrollbar::new(bar_id.clone(), &scroll, true).end_corner(px(if desktop {
                    28.
                } else {
                    0.
                })))
            })
            .child(scrollbar::watch_overflow(bar_id, &scroll, true, bar_shown, window, cx));

        let max_height = if desktop {
            (f32::from(viewport.height) * 0.88).min(740.)
        } else {
            f32::from(viewport.height) * 0.94
        };
        let shown = progress.clamp(0., 1.);
        let panel = div()
            .id(child_id(&key, "panel"))
            .track_focus(&focus)
            .on_key_down(cx.listener({
                let focus = focus.clone();
                move |this, event: &KeyDownEvent, window, cx| match event.keystroke.key.as_str() {
                    "escape" => {
                        cx.stop_propagation();
                        this.close(cx);
                    }
                    "tab" => {
                        // `trap_tab` moves the focus with `focus::tab`, so the stop it reaches shows its outline.
                        overlay::trap_tab(&focus, event.keystroke.modifiers.shift, window, cx);
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
            .occlude()
            .relative()
            .flex()
            .flex_col()
            .w_full()
            .max_h(px(max_height))
            .overflow_hidden()
            .bg(gpui::white())
            .text_color(hex(NEUTRAL_900))
            .font_family(cx.theme().font_sans.clone())
            .tw_shadow_2xl()
            .map(|panel| {
                if desktop {
                    panel.rounded(px(28.))
                } else {
                    panel.rounded_t(px(28.))
                }
            })
            .child(bounds.probe())
            .child(header)
            .child(body)
            .children(follow);
        // The page's `:focus-visible` outline (`tabIndex={-1}`, focused when it opens), outside the panel, which
        // clips what it holds.
        let outline = panel_focus_shown.then(|| {
            let color = cx.theme().indicator_active;
            let out = px(-4.);
            let line = div()
                .absolute()
                .top(out)
                .left(out)
                .right(out)
                .bottom(out)
                .border_2()
                .border_color(color);
            if desktop {
                line.rounded(px(32.))
            } else {
                line.rounded_t(px(32.))
            }
        });
        let panel = div()
            .relative()
            .flex()
            .flex_col()
            .w_full()
            .map(|wrapper| {
                if desktop {
                    wrapper.max_w(px(420.)).top(px(12. * (1. - progress))).opacity(shown)
                } else {
                    wrapper.top(px(height * (1. - progress) + displacement))
                }
            })
            .child(panel)
            .children(outline);

        let backdrop = div()
            .id(child_id(&key, "backdrop"))
            .absolute()
            .inset_0()
            .bg(gpui::black().opacity(0.35))
            .on_click(cx.listener(|this, _, _, cx| this.close(cx)));
        let layer = div()
            .absolute()
            .inset_0()
            .opacity(layer.clamp(0., 1.))
            .child(backdrop)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .justify_center()
                    .map(|container| {
                        if desktop {
                            container.items_center().p_4()
                        } else {
                            container.items_end()
                        }
                    })
                    .child(panel),
            );
        Some(overlay::overlay(window, layer).with_priority(2).into_any_element())
    }
}
