//! EasyUI's Notification Bell (<https://easyui.site/components/notification-bell>): a bell with a count of the unread
//! notifications that opens a panel listing them, and that shakes when the count grows.
//!
//! # EasyUI との違い
//!
//! - Only the bell's icon shakes, not the button around it: GPUI turns only an `svg`.
//! - The button does not grow when hovered or shrink when pressed (`whileHover`, `whileTap`), and the panel does not
//!   scale (0.95) as it opens and closes: GPUI cannot scale a `div`. The panel still fades and moves 8px.
//! - The count's badge pops in and out by its size, its text and its border growing about its middle.
//! - The panel behind is not blurred (`backdrop-blur-xl`). It moves to stay in the window.
//! - The button has no `aria-expanded` or `aria-label`.
//! - The panel is drawn over the window (`deferred`), which puts its buttons at the end of GPUI's tab order: Tab on
//!   the bell moves to them, and on from the last of them to what follows the bell, as in EasyUI's DOM. Shift+Tab
//!   from what follows the bell moves to the bell, where a browser moves to the panel's last button.
//! - The panel's shadow also darkens the panel a little through its 95% background: GPUI draws a `BoxShadow` under the
//!   element too, where CSS draws it only outside.

use std::rc::Rc;
use std::sync::Arc;
use web_time::Instant;

use gpui::{
    Anchor, Animation, AnimationExt, App, Bounds, ElementId, FocusHandle, FontWeight, Hsla, IntoElement, ParentElement,
    Pixels, Radians, Refineable, RenderOnce, SharedString, StyleRefinement, Styled, Window, div, point, prelude::*, px,
    relative, rgb, rgba,
};

use crate::focus::{is_focus_visible, keyed_focus, popover_tab};
use crate::icon::{Icon, IconName};
use crate::layout;
use crate::motion::Tween;
use crate::motion::{self, Easing, Spring};
use crate::overlay::{Ring, child_id, focus_rings, popover, pulse};
use crate::tailwind::TailwindText;
use crate::tailwind::{BREAKPOINT_SM, ROSE_400, ROSE_500, WHITE};
use crate::theme::{ActiveTheme, Theme, shadow};

/// A notification of a [`NotificationBell`].
#[derive(Clone, Debug, PartialEq)]
pub struct Notification {
    /// Tells it apart from the others; [`NotificationBell::on_mark_as_read`] gets it.
    pub id: SharedString,
    /// What it says.
    pub message: SharedString,
    /// When it came ("12m ago", or a date as you write it).
    pub timestamp: SharedString,
    /// Whether it has been read.
    pub read: bool,
}

impl Notification {
    /// An unread notification.
    pub fn new(
        id: impl Into<SharedString>,
        message: impl Into<SharedString>,
        timestamp: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            message: message.into(),
            timestamp: timestamp.into(),
            read: false,
        }
    }

    /// Whether it has been read.
    pub fn read(mut self, read: bool) -> Self {
        self.read = read;
        self
    }
}

type IdHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App) + 'static>;
type Handler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;
type OpenChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App) + 'static>;

/// A bell that opens a panel of notifications. See the [module](self).
///
/// ```no_run
/// use egpui::NotificationBell;
/// use egpui::notification_bell::Notification;
/// # fn view() -> impl gpui::IntoElement {
/// NotificationBell::new("bell")
///     .notifications(vec![Notification::new("1", "Edge worker deployed.", "Just now")])
///     .on_mark_as_read(|id, _, _| { /* mark `id` read */ })
/// # }
/// ```
#[derive(IntoElement)]
pub struct NotificationBell {
    id: ElementId,
    notifications: Vec<Notification>,
    on_mark_as_read: Option<IdHandler>,
    on_mark_all_as_read: Option<Handler>,
    is_open: Option<bool>,
    on_open_change: Option<OpenChangeHandler>,
    show_count: bool,
    style: StyleRefinement,
}

impl NotificationBell {
    /// A bell with no notifications yet. `id` tells it apart from the other elements of its parent.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            notifications: Vec::new(),
            on_mark_as_read: None,
            on_mark_all_as_read: None,
            is_open: None,
            on_open_change: None,
            show_count: true,
            style: StyleRefinement::default(),
        }
    }

    /// The notifications, newest first.
    pub fn notifications(mut self, notifications: Vec<Notification>) -> Self {
        self.notifications = notifications;
        self
    }

    /// Runs `handler` with a notification's id when its check is clicked.
    pub fn on_mark_as_read(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_mark_as_read = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` when "Read all" is clicked; without one, there is no "Read all".
    pub fn on_mark_all_as_read(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_mark_all_as_read = Some(Rc::new(handler));
        self
    }

    /// Whether the panel is open, kept by the parent. Without it, the bell keeps it.
    pub fn is_open(mut self, open: bool) -> Self {
        self.is_open = Some(open);
        self
    }

    /// Runs `handler` with whether the panel is to be open: the bell clicked, the close button, or a press outside.
    /// With a handler, the bell no longer opens and closes the panel by itself: give [`NotificationBell::is_open`].
    pub fn on_open_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_open_change = Some(Rc::new(handler));
        self
    }

    /// Whether the badge shows the count (`true`), or is only a dot.
    pub fn show_count(mut self, show: bool) -> Self {
        self.show_count = show;
        self
    }
}

impl Styled for NotificationBell {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

struct BellState {
    open: bool,
    /// The unread count the frame before.
    seen: usize,
    /// The count a growth is measured from: EasyUI does not update it after a growth.
    previous: usize,
    shake_started: Option<Instant>,
    bounds: Bounds<Pixels>,
}

// `rotate: [0, -12, 10, -8, 6, -2, 0]` over 0.5s, each step `easeInOut`.
const SHAKE: [f32; 7] = [0., -12., 10., -8., 6., -2., 0.];
const SHAKE_SECONDS: f32 = 0.5;

fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

impl RenderOnce for NotificationBell {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let unread = self.notifications.iter().filter(|item| !item.read).count();
        let state = window.use_keyed_state(child_id(&id, "state"), cx, |_, _| BellState {
            open: false,
            seen: unread,
            previous: unread,
            shake_started: None,
            bounds: Bounds::default(),
        });
        state.update(cx, |state, _| {
            if unread != state.seen {
                state.seen = unread;
                if unread > state.previous {
                    state.shake_started = Some(Instant::now());
                } else {
                    state.previous = unread;
                }
            }
        });
        let (internal_open, shake_started) = {
            let state = state.read(cx);
            (state.open, state.shake_started)
        };
        let open = self.is_open.unwrap_or(internal_open);

        let set_open: OpenChangeHandler = {
            let state = state.clone();
            let on_open_change = self.on_open_change.clone();
            Rc::new(
                move |open: &bool, window: &mut Window, cx: &mut App| match &on_open_change {
                    Some(handler) => handler(open, window, cx),
                    None => state.update(cx, |state, cx| {
                        state.open = *open;
                        cx.notify();
                    }),
                },
            )
        };

        let rotation = shake_started
            .map(|started| started.elapsed().as_secs_f32() / SHAKE_SECONDS)
            .filter(|t| *t < 1.)
            .map(|t| {
                window.request_animation_frame();
                motion::keyframes(&SHAKE, t, Easing::EASE_IN_OUT)
            })
            .unwrap_or(0.);

        let theme = cx.theme().clone();
        let group: SharedString = format!("notification-bell-{id}").into();
        let bell_color = if open { theme.text_primary } else { theme.text_subtle };

        let badge = motion::presence(window, cx, child_id(&id, "badge"), unread > 0, Spring::SNAPPY).map(|shown| {
            // `scale: 0 → 1` about the badge's middle.
            let scale = shown.max(0.);
            let side = if self.show_count { 18. } else { 10. };
            // `-top-1 -right-1` from inside the button's border, which the badge is drawn outside of (below).
            let shift = -3. + side * (1. - scale) / 2.;
            let count = if unread > 99 {
                "99+".to_string()
            } else {
                unread.to_string()
            };
            div()
                .absolute()
                .top(px(shift))
                .right(px(shift))
                .opacity(shown.clamp(0., 1.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(hex(ROSE_500))
                .text_color(hex(WHITE))
                .font_family(theme.font_mono.clone())
                .font_weight(FontWeight::BOLD)
                .border(px(2. * scale))
                .border_color(hex(0x0e0e0e))
                .map(|badge| {
                    if self.show_count {
                        badge
                            .min_w(px(18. * scale))
                            .h(px(18. * scale))
                            .px(px(4. * scale))
                            .text_size(px(9. * scale))
                            .line_height(px(9. * scale))
                            .when(scale > 0.2, |badge| badge.child(count))
                    } else {
                        badge.size(px(10. * scale))
                    }
                })
        });

        let button_focus = keyed_focus(window, cx, child_id(&id, "button-focus"), true);
        let button = {
            let set_open = set_open.clone();
            div()
                .id(child_id(&id, "button"))
                .track_focus(&button_focus)
                .group(group.clone())
                .relative()
                .p_2p5()
                .rounded(theme.rounded_xl())
                .border_1()
                .cursor_pointer()
                .map(|button| {
                    if open {
                        button.bg(theme.surface_raised).border_color(theme.border_hover)
                    } else {
                        button
                            .bg(theme.surface)
                            .border_color(theme.border)
                            .hover(|style| style.border_color(theme.border_hover))
                    }
                })
                .on_click(move |_, window, cx| set_open(&!open, window, cx))
                .child(
                    Icon::new(IconName::Bell)
                        .size(px(20.))
                        .color(bell_color)
                        .group_hover_color(group.clone(), theme.text_primary)
                        .rotate(Radians(rotation.to_radians())),
                )
                // `focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white`
                .children(focus_rings(
                    is_focus_visible(&button_focus, window, cx),
                    theme.rounded_xl(),
                    1.,
                    &[Ring::tailwind(2., hex(WHITE))],
                ))
        };
        // GPUI draws a border after the children: the badge goes next to the button, so that it covers the button's
        // border as it does in a browser.
        let button = div().relative().flex_none().child(button).children(badge);

        // The panel's tab stops, in EasyUI's order.
        let mut stops = Vec::new();
        let panel = motion::presence(window, cx, child_id(&id, "panel"), open, Spring::SNAPPY).map(|shown| {
            let narrow = window.viewport_size().width < BREAKPOINT_SM;
            let width = if narrow {
                (window.viewport_size().width - px(64.)).min(px(320.))
            } else {
                px(384.)
            };
            let y = 8. + 8. * (1. - shown);
            let content = self.panel(
                &state,
                &set_open,
                unread,
                width,
                (open, shown),
                &mut stops,
                window,
                cx,
                &theme,
            );
            if narrow {
                // `left-1/2 -translate-x-1/2`: centered under the bell.
                div().absolute().top_full().left(relative(0.5)).child(popover(
                    Anchor::TopLeft,
                    point(-width / 2., px(y)),
                    content,
                ))
            } else {
                div()
                    .absolute()
                    .top_full()
                    .right_0()
                    .child(popover(Anchor::TopRight, point(px(0.), px(y)), content))
            }
        });

        // Where the button is, to tell a press on it from a press outside the panel.
        let measure = {
            let state = state.clone();
            layout::on_bounds(move |bounds, _, cx| state.update(cx, |state, _| state.bounds = bounds))
        };

        let mut root = div()
            .relative()
            .flex()
            .on_key_down(move |event, window, cx| {
                popover_tab(event, &button_focus, &stops, window, cx);
            })
            .child(button)
            .child(measure)
            .children(panel);
        root.style().refine(&self.style);
        root
    }
}

impl NotificationBell {
    #[allow(clippy::too_many_arguments)]
    fn panel(
        &self,
        state: &gpui::Entity<BellState>,
        set_open: &OpenChangeHandler,
        unread: usize,
        width: Pixels,
        (open, shown): (bool, f32),
        stops: &mut Vec<FocusHandle>,
        window: &mut Window,
        cx: &mut App,
        theme: &Theme,
    ) -> impl IntoElement + use<> {
        let id = &self.id;
        let header_button = |name: &'static str, focus: &FocusHandle, window: &Window, cx: &App, theme: &Theme| {
            let group: SharedString = format!("notification-bell-{name}").into();
            div()
                .id(child_id(id, name))
                .track_focus(focus)
                .children(focus_rings(
                    is_focus_visible(focus, window, cx),
                    theme.rounded_lg(),
                    0.,
                    &[Ring::page(theme)],
                ))
                .group(group.clone())
                .p_1()
                .rounded(theme.rounded_lg())
                .flex()
                .items_center()
                .gap_1()
                .text_size(px(10.))
                .text_color(theme.text_subtle)
                .cursor_pointer()
                .hover(|style| style.text_color(hex(WHITE)).bg(theme.surface_raised))
                .map(move |button| (button, group))
        };

        let read_all = (unread > 0)
            .then_some(())
            .and(self.on_mark_all_as_read.clone())
            .map(|handler| {
                let focus = keyed_focus(window, cx, child_id(id, "read-all-focus"), true);
                stops.push(focus.clone());
                let (button, group) = header_button("read-all", &focus, window, cx, theme);
                button
                    .on_click(move |_, window, cx| handler(window, cx))
                    .child(
                        Icon::new(IconName::CheckCheck)
                            .size(px(14.))
                            .color(theme.text_subtle)
                            .group_hover_color(group, hex(WHITE)),
                    )
                    .child("Read all")
            });
        let close = {
            let focus = keyed_focus(window, cx, child_id(id, "close-focus"), true);
            stops.push(focus.clone());
            let (button, group) = header_button("close", &focus, window, cx, theme);
            let set_open = set_open.clone();
            button
                .on_click(move |_, window, cx| set_open(&false, window, cx))
                .child(
                    Icon::new(IconName::X)
                        .size(px(14.))
                        .color(theme.text_subtle)
                        .group_hover_color(group, hex(WHITE)),
                )
        };

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.surface_raised)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .tw_text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child("Notifications"),
                    )
                    .when(unread > 0, |title| {
                        title.child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded_full()
                                .bg(hex(ROSE_500).opacity(0.1))
                                .text_color(hex(ROSE_400))
                                .border_1()
                                .border_color(hex(ROSE_500).opacity(0.2))
                                .text_size(px(10.))
                                .font_family(theme.font_mono.clone())
                                .child(format!("{unread} new")),
                        )
                    }),
            )
            .child(div().flex().items_center().gap_1().children(read_all).child(close));

        let items: Vec<_> = self
            .notifications
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let key = ElementId::NamedChild(Arc::new(child_id(id, "item")), item.id.clone());
                let opacity = motion::animate_from(window, cx, key.clone(), 0., 1., Tween::FRAMER_DEFAULT);
                let dot = div()
                    .size_2()
                    .mt_1p5()
                    .flex_none()
                    .rounded_full()
                    .when(!item.read, |dot| dot.bg(hex(ROSE_500)));
                let dot = if item.read {
                    dot.into_any_element()
                } else {
                    dot.with_animation(
                        ElementId::NamedChild(Arc::new(key.clone()), "pulse".into()),
                        Animation::new(std::time::Duration::from_secs(2)).repeat(),
                        |dot, t| dot.opacity(pulse(t)),
                    )
                    .into_any_element()
                };
                let mark = (!item.read).then(|| {
                    let handler = self.on_mark_as_read.clone();
                    let item_id = item.id.clone();
                    let group: SharedString = format!("notification-bell-mark-{}", item.id).into();
                    let focus = keyed_focus(
                        window,
                        cx,
                        ElementId::NamedChild(Arc::new(key.clone()), "mark-focus".into()),
                        true,
                    );
                    stops.push(focus.clone());
                    div()
                        .id(ElementId::NamedChild(Arc::new(key.clone()), "mark".into()))
                        .track_focus(&focus)
                        .group(group.clone())
                        .flex_none()
                        .p_1()
                        .rounded(theme.rounded())
                        .cursor_pointer()
                        .hover(|style| style.bg(theme.surface))
                        .on_click(move |_, window, cx| {
                            if let Some(handler) = &handler {
                                handler(&item_id, window, cx);
                            }
                        })
                        .child(
                            Icon::new(IconName::CheckCheck)
                                .size(px(14.))
                                .color(theme.text_subtle)
                                .group_hover_color(group, hex(WHITE)),
                        )
                        .children(focus_rings(
                            is_focus_visible(&focus, window, cx),
                            theme.rounded(),
                            0.,
                            &[Ring::page(theme)],
                        ))
                });
                div()
                    .id(key)
                    .opacity(opacity)
                    .p_3()
                    .flex()
                    .items_start()
                    .gap_3()
                    .when(index > 0, |row| row.border_t_1().border_color(hex(0x1f1f1f)))
                    .when(!item.read, |row| row.bg(theme.surface_raised))
                    .hover(|style| style.bg(hex(WHITE).opacity(0.02)))
                    .child(dot)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .tw_text_xs()
                                    .line_height(relative(1.625))
                                    .map(|text| {
                                        if item.read {
                                            text.text_color(theme.text_secondary)
                                        } else {
                                            text.font_weight(FontWeight::MEDIUM).text_color(theme.text_primary)
                                        }
                                    })
                                    .child(item.message.clone()),
                            )
                            .child(
                                div()
                                    .mt_1()
                                    .text_size(px(10.))
                                    .font_family(theme.font_mono.clone())
                                    .text_color(theme.text_subtle)
                                    .child(item.timestamp.clone()),
                            ),
                    )
                    .children(mark)
                    .into_any_element()
            })
            .collect();

        let list = div()
            .id(child_id(id, "list"))
            .max_h(px(320.))
            .overflow_y_scroll()
            .map(|list| {
                if items.is_empty() {
                    list.child(
                        div()
                            .py_8()
                            .px_4()
                            .flex()
                            .flex_col()
                            .items_center()
                            .child(Icon::new(IconName::Bell).size(px(24.)).color(theme.text_subtle))
                            .child(
                                div()
                                    .mt_2()
                                    .tw_text_xs()
                                    .text_color(theme.text_subtle)
                                    .child("No notifications right now"),
                            ),
                    )
                } else {
                    list.children(items)
                }
            });

        let outside = {
            let state = state.clone();
            let set_open = set_open.clone();
            move |event: &gpui::MouseDownEvent, window: &mut Window, cx: &mut App| {
                if !state.read(cx).bounds.contains(&event.position) {
                    set_open(&false, window, cx);
                }
            }
        };

        div()
            .id(child_id(id, "panel"))
            .occlude()
            .w(width)
            .opacity(shown.clamp(0., 1.))
            .rounded(theme.rounded_2xl())
            .bg(theme.surface.opacity(0.95))
            .border_1()
            .border_color(theme.border)
            .shadow(vec![shadow(0., 16., 40., 0., rgba(0x00000099).into())])
            .overflow_hidden()
            .text_color(theme.text_primary)
            .font_family(theme.font_sans.clone())
            .when(open, |panel| panel.on_mouse_down_out(outside))
            .child(header)
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::pulse;

    #[test]
    fn pulse_dims_halfway_and_comes_back() {
        assert_eq!(pulse(0.), 1.);
        assert!((pulse(0.5) - 0.5).abs() < 1e-4);
        assert_eq!(pulse(1.), 1.);
    }
}
