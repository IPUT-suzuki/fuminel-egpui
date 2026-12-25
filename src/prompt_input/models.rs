//! The list of models under (or over) the composer's model button: rows with a name, a pill after it, a line under it
//! and a check by the one picked; it comes in from a few pixels away as it fades in.
//!
//! [`PromptModelList`] draws what the caller gives ([`PromptModelRow`]) and takes no key of its own: the keys that move
//! the highlight and pick (the arrows, Home, End, Enter, Space, Escape, typing a name), the focus the list has while it
//! is open, and what a click on a row does are the caller's ([`PromptModelList::on_key_down`],
//! [`PromptModelList::focus_handle`], [`PromptModelList::on_click`]). It keeps the rows it last showed while it goes.

use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, ClickEvent, ElementId, FocusHandle, FontWeight, HoverListenerMode, Hsla,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, Pixels, RenderOnce,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window, deferred, div, prelude::*, px, relative,
};

use crate::focus::{focus_visible, is_focus_visible, outline};
use crate::motion::{self, Easing, Tween};
use crate::overlay::overlay;
use crate::path_icon::PathIcon;
use crate::pressable::child_id;
use crate::scrollbar::{self, Scrollbar};
use crate::tailwind::{NEUTRAL_100, NEUTRAL_500, NEUTRAL_900, TailwindShadow};
use crate::theme::ActiveTheme;
use crate::truncate::TruncatedText;

use super::{CHECK, hex, tone};

/// A model of a [`PromptModelList`].
#[derive(Clone, Debug, PartialEq)]
pub struct PromptModelRow {
    name: SharedString,
    description: Option<SharedString>,
    badge: Option<SharedString>,
    picked: bool,
}

impl PromptModelRow {
    /// A row for the model `name`.
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            description: None,
            badge: None,
            picked: false,
        }
    }

    /// A line under the name.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// A small pill after the name.
    pub fn badge(mut self, badge: impl Into<SharedString>) -> Self {
        self.badge = Some(badge.into());
        self
    }

    /// Whether this is the model picked: it has a check.
    pub fn picked(mut self, picked: bool) -> Self {
        self.picked = picked;
        self
    }
}

/// Where a [`PromptModelList`] is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PromptModelListPlacement {
    /// Over everything in the window, below the button, or above it where there is more room, kept inside the window.
    /// Give the button's bounds with [`PromptModelList::anchor`].
    Window,
    /// Over its parent (which must be `relative`, and as large as the button), its left edge at the button's, above it.
    Above,
}

/// The colors of a [`PromptModelList`].
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct PromptModelListColors {
    /// The list's ground.
    pub background: Hsla,
    /// The ring round the list, outside it; none draws no ring.
    pub ring: Option<Hsla>,
    /// A border round the list, inside it; none draws no border.
    pub border: Option<Hsla>,
    /// The ground of the row that is lit.
    pub highlight: Hsla,
    /// A model's name, and the check.
    pub name: Hsla,
    /// A model's line under its name.
    pub description: Hsla,
    /// The pill after the name: its ground and its text.
    pub badge_background: Hsla,
    /// The text of the pill.
    pub badge: Hsla,
    /// The ring of a focus a key moved to.
    pub focus_outline: Hsla,
}

/// The sizes and motions of a [`PromptModelList`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct PromptModelListMetrics {
    /// Where it is drawn.
    pub placement: PromptModelListPlacement,
    /// Its width (320px), kept inside the window where it is drawn over the window.
    pub width: f32,
    /// The corners of the list; none is the theme's `rounded_2xl`.
    pub radius: Option<f32>,
    /// The corners of a row; none is the theme's `rounded_xl`.
    pub row_radius: Option<f32>,
    /// The room between the list and the button.
    pub offset: f32,
    /// The room round the rows.
    pub padding: f32,
    /// A row's least height.
    pub row_min_height: Option<f32>,
    /// A row's name size and weight.
    pub name_size: f32,
    /// The weight of the name.
    pub name_weight: FontWeight,
    /// The line height of a row's second line, as a multiple of its size.
    pub description_line_height: f32,
    /// How far a row's ground is lit as it is picked; none lights it at once.
    pub highlight_transition: Option<Tween>,
    /// How far from its place the list is as it comes in.
    pub rise: f32,
    /// What the face of the list is drawn at as it comes in, about its edge nearer the button: its ground, border and
    /// shadow are drawn at the size, the rows keep their own. None draws no such face (the list has its ground).
    pub enter_scale: Option<f32>,
    /// The face's size as it goes.
    pub exit_scale: f32,
    /// How the list comes in.
    pub enter: Tween,
    /// How the list goes.
    pub exit: Tween,
    /// Whether the list has a scroll bar where it scrolls.
    pub scrollbar: bool,
    /// The room between the list's edge and its rows, besides their padding.
    pub inset: f32,
}

/// The names a window test finds the parts of a [`PromptModelList`] by. None has a name by default.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct PromptModelListSelectors {
    /// The list.
    pub list: Option<SharedString>,
    /// The rows, named `<row>-<place>` (the first is `<row>-0`).
    pub row: Option<SharedString>,
}

type Edit<T> = Box<dyn Fn(&mut T)>;
type RowClick = Rc<dyn Fn(usize, &ClickEvent, &mut Window, &mut App) + 'static>;
type RowHover = Rc<dyn Fn(usize, &bool, &mut Window, &mut App) + 'static>;
type KeyHandler = Rc<dyn Fn(&KeyDownEvent, &mut Window, &mut App) + 'static>;
type OutHandler = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;
type CheckBuilder = Rc<dyn Fn(Hsla) -> AnyElement>;

#[derive(Default)]
struct Memory {
    rows: Vec<PromptModelRow>,
    lit: Option<usize>,
}

/// The list of models. See the [module](self).
#[derive(IntoElement)]
pub struct PromptModelList {
    id: ElementId,
    rows: Vec<PromptModelRow>,
    shown: bool,
    lit: Option<usize>,
    anchor: Option<Bounds<Pixels>>,
    scroll: Option<ScrollHandle>,
    focus: Option<FocusHandle>,
    on_click: Option<RowClick>,
    on_hover: Option<RowHover>,
    on_key_down: Option<KeyHandler>,
    on_mouse_down_out: Option<OutHandler>,
    check: Option<CheckBuilder>,
    colors: Option<Edit<PromptModelListColors>>,
    metrics: Option<Edit<PromptModelListMetrics>>,
    selectors: Option<Edit<PromptModelListSelectors>>,
}

impl PromptModelList {
    /// A list `id` tells apart from the others.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            rows: Vec::new(),
            shown: false,
            lit: None,
            anchor: None,
            scroll: None,
            focus: None,
            on_click: None,
            on_hover: None,
            on_key_down: None,
            on_mouse_down_out: None,
            check: None,
            colors: None,
            metrics: None,
            selectors: None,
        }
    }

    /// Whether the list is open. It goes, with the rows it showed, when it is not.
    pub fn shown(mut self, shown: bool) -> Self {
        self.shown = shown;
        self
    }

    /// The models. They are kept for the list to go with.
    pub fn rows(mut self, rows: impl IntoIterator<Item = PromptModelRow>) -> Self {
        self.rows = rows.into_iter().collect();
        self
    }

    /// The row that is lit, by its place: the one the keys or the pointer are on.
    pub fn lit(mut self, lit: Option<usize>) -> Self {
        self.lit = lit;
        self
    }

    /// The bounds of the button, to place a list drawn over the window by.
    pub fn anchor(mut self, bounds: Bounds<Pixels>) -> Self {
        self.anchor = Some(bounds);
        self
    }

    /// The scroll handle of the list, kept by the caller (its own otherwise).
    pub fn scroll(mut self, scroll: &ScrollHandle) -> Self {
        self.scroll = Some(scroll.clone());
        self
    }

    /// The focus handle of the list, kept by the caller, which moves the focus to it as it opens and gives it back to
    /// the button as it closes. The keys that go down while it has the focus are [`PromptModelList::on_key_down`]'s.
    pub fn focus_handle(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    /// Runs `handler` with the place of the row clicked.
    pub fn on_click(mut self, handler: impl Fn(usize, &ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` with the place of a row, as the pointer comes on it and as it leaves.
    pub fn on_hover(mut self, handler: impl Fn(usize, &bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` for the keys that go down while the list has the focus.
    pub fn on_key_down(mut self, handler: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_key_down = Some(Rc::new(handler));
        self
    }

    /// Runs `handler` for a press outside the list.
    pub fn on_mouse_down_out(mut self, handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_mouse_down_out = Some(Rc::new(handler));
        self
    }

    /// The check by the model picked, built from its color. The default is EasyUI's.
    pub fn check_icon(mut self, build: impl Fn(Hsla) -> AnyElement + 'static) -> Self {
        self.check = Some(Rc::new(build));
        self
    }

    /// Changes the theme's colors of the list.
    pub fn colors(mut self, edit: impl Fn(&mut PromptModelListColors) + 'static) -> Self {
        self.colors = Some(Box::new(edit));
        self
    }

    /// Changes the sizes and motions of the list.
    pub fn metrics(mut self, edit: impl Fn(&mut PromptModelListMetrics) + 'static) -> Self {
        self.metrics = Some(Box::new(edit));
        self
    }

    /// Names the parts of the list for a window test.
    pub fn selectors(mut self, edit: impl Fn(&mut PromptModelListSelectors) + 'static) -> Self {
        self.selectors = Some(Box::new(edit));
        self
    }
}

impl RenderOnce for PromptModelList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let dark = theme.is_dark();
        let mut colors = PromptModelListColors {
            background: tone(dark, gpui::white(), hex(0x161617)),
            ring: Some(tone(dark, gpui::black().opacity(0.08), gpui::white().opacity(0.1))),
            border: None,
            highlight: tone(dark, gpui::black().opacity(0.05), gpui::white().opacity(0.07)),
            name: tone(dark, hex(NEUTRAL_900), hex(NEUTRAL_100)),
            description: hex(NEUTRAL_500),
            badge_background: tone(dark, gpui::black().opacity(0.06), gpui::white().opacity(0.08)),
            badge: hex(NEUTRAL_500),
            focus_outline: theme.indicator_active,
        };
        if let Some(edit) = &self.colors {
            edit(&mut colors);
        }
        let mut metrics = PromptModelListMetrics {
            placement: PromptModelListPlacement::Window,
            width: 320.,
            radius: None,
            row_radius: None,
            offset: 8.,
            padding: 6.,
            row_min_height: Some(48.),
            name_size: 13.5,
            name_weight: FontWeight::MEDIUM,
            description_line_height: 1.375,
            highlight_transition: Some(Tween::tailwind(0.1)),
            rise: 6.,
            enter_scale: None,
            exit_scale: 1.,
            enter: Tween::new(0.16, Easing::CubicBezier(0.23, 1., 0.32, 1.)),
            exit: Tween::new(0.12, Easing::EASE_IN_OUT),
            scrollbar: true,
            inset: 0.,
        };
        if let Some(edit) = &self.metrics {
            edit(&mut metrics);
        }
        let mut selectors = PromptModelListSelectors::default();
        if let Some(edit) = &self.selectors {
            edit(&mut selectors);
        }

        let memory = window.use_keyed_state(child_id(&self.id, "memory"), cx, |_, _| Memory::default());
        if self.shown {
            let (rows, lit) = (self.rows.clone(), self.lit);
            memory.update(cx, |memory, _| {
                memory.rows = rows;
                memory.lit = lit;
            });
        }
        let progress = motion::animate_from(
            window,
            cx,
            child_id(&self.id, "progress"),
            0.,
            if self.shown { 1. } else { 0. },
            if self.shown { metrics.enter } else { metrics.exit },
        );
        if !self.shown && progress <= 0. {
            return gpui::Empty.into_any_element();
        }
        let (models, lit) = if self.shown {
            (self.rows.clone(), self.lit)
        } else {
            let memory = memory.read(cx);
            (memory.rows.clone(), memory.lit)
        };
        let radius = px(metrics.radius.unwrap_or_else(|| f32::from(theme.rounded_2xl())));
        let row_radius = px(metrics.row_radius.unwrap_or_else(|| f32::from(theme.rounded_xl())));
        let faded = progress.clamp(0., 1.);

        let check = self.check;
        let on_click = self.on_click;
        let on_hover = self.on_hover;
        let rows: Vec<AnyElement> = models
            .into_iter()
            .enumerate()
            .map(|(index, model)| {
                let lit_now = Some(index) == lit;
                let along = match metrics.highlight_transition {
                    Some(tween) => motion::animate(
                        window,
                        cx,
                        ElementId::NamedChild(
                            std::sync::Arc::new(child_id(&self.id, "row")),
                            format!("{index}").into(),
                        ),
                        if lit_now { 1. } else { 0. },
                        tween,
                    ),
                    None => {
                        if lit_now {
                            1.
                        } else {
                            0.
                        }
                    }
                };
                let on_click = on_click.clone();
                let on_hover = on_hover.clone();
                let mut row = div()
                    .id(ElementId::NamedChild(
                        std::sync::Arc::new(child_id(&self.id, "option")),
                        format!("{index}").into(),
                    ))
                    .flex()
                    .when_some(metrics.row_min_height, |row, height| row.min_h(px(height)))
                    .cursor_pointer()
                    .items_center()
                    .gap_3()
                    .rounded(row_radius)
                    .px_3()
                    .py_2()
                    .bg(colors.highlight.opacity(along))
                    .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
                    .when_some(on_hover, |row, handler| {
                        row.on_hover(move |hovered, window, cx| handler(index, hovered, window, cx))
                    })
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .when_some(on_click, |row, handler| {
                        row.on_click(move |event, window, cx| handler(index, event, window, cx))
                    })
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(metrics.name_size))
                                            .font_weight(metrics.name_weight)
                                            .text_color(colors.name)
                                            .child(TruncatedText::new(model.name.clone())),
                                    )
                                    .children(model.badge.clone().map(|badge| {
                                        div()
                                            .flex_none()
                                            .rounded_full()
                                            .bg(colors.badge_background)
                                            .px_1p5()
                                            .py(px(1.))
                                            .text_size(px(10.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(colors.badge)
                                            .child(badge)
                                    })),
                            )
                            .children(model.description.clone().map(|description| {
                                div()
                                    .mt_0p5()
                                    .text_size(px(12.))
                                    .line_height(relative(metrics.description_line_height))
                                    .text_color(colors.description)
                                    .child(description)
                            })),
                    )
                    .when(model.picked, |row| {
                        row.child(match &check {
                            Some(build) => build(colors.name),
                            None => PathIcon::stroked(CHECK, 2.2, px(16.), colors.name).into_any_element(),
                        })
                    });
                if let Some(prefix) = selectors.row.clone() {
                    let name = format!("{prefix}-{index}");
                    row = row.debug_selector(move || name.clone());
                }
                row.into_any_element()
            })
            .collect();

        let scroll = self.scroll.unwrap_or_else(|| {
            window
                .use_keyed_state(child_id(&self.id, "scroll"), cx, |_, _| ScrollHandle::new())
                .read(cx)
                .clone()
        });
        let list_handle = self.focus.clone();
        let focus_ring = list_handle
            .as_ref()
            .is_some_and(|handle| is_focus_visible(handle, window, cx));
        let key_down = self.on_key_down;
        let mouse_out = self.on_mouse_down_out;
        let bar_id = child_id(&self.id, "scrollbar");
        let bar_shown = metrics.scrollbar && Scrollbar::shown(&scroll, true);
        let faced = metrics.enter_scale.is_some();

        // Where the list is.
        let viewport = window.viewport_size();
        let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
        let above = metrics.placement == PromptModelListPlacement::Above;
        let anchor = self.anchor.unwrap_or_default();
        let margin = 8.;
        let width = if above {
            metrics.width
        } else {
            metrics.width.min(vw - margin * 2.)
        };
        let below_room = vh - f32::from(anchor.bottom()) - margin * 2.;
        let above_room = f32::from(anchor.top()) - margin * 2.;
        let up = above || !(below_room >= 300. || below_room > above_room);
        let max_h = 120f32.max(360f32.min(if up { above_room } else { below_room }));
        let y = if self.shown {
            (1. - progress) * if up { metrics.rise } else { -metrics.rise }
        } else {
            0.
        };

        let listbox = div()
            .id(child_id(&self.id, "listbox"))
            .min_h_0()
            .flex_shrink_1()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .rounded(radius)
            .p(px(metrics.padding))
            .when(!faced, |listbox| listbox.bg(colors.background).tw_shadow_xl())
            // Chrome takes the scrollbar's width from the list's content.
            .when(bar_shown, |listbox| listbox.pr(px(metrics.padding + scrollbar::WIDTH)))
            .when_some(list_handle.clone(), |listbox, handle| {
                listbox.track_focus(&handle.tab_stop(false))
            })
            .when_some(key_down, |listbox, handler| {
                listbox.on_key_down(move |event, window, cx| handler(event, window, cx))
            })
            .children(rows);

        let mut list = div()
            .absolute()
            .flex()
            .flex_col()
            .opacity(faded)
            .p(px(metrics.inset))
            .line_height(relative(1.5))
            .occlude()
            .when_some(mouse_out, |list, handler| {
                list.on_mouse_down_out(move |event, window, cx| handler(event, window, cx))
            });
        list = if above {
            list.left_0()
                .bottom_full()
                .mb(px(metrics.offset - (1. - progress) * metrics.rise))
                .w(px(width))
        } else {
            let left = f32::from(anchor.left())
                .max(margin)
                .min((vw - width - margin).max(margin));
            let list = list.left(px(left)).w(px(width)).max_h(px(max_h));
            if up {
                list.bottom(px(vh - f32::from(anchor.top()) + margin - y))
            } else {
                list.top(px(f32::from(anchor.bottom()) + margin + y))
            }
        };
        if let Some(from) = metrics.enter_scale {
            let scale = if self.shown {
                from + (1. - from) * progress.clamp(0., 1.)
            } else {
                metrics.exit_scale + (1. - metrics.exit_scale) * progress.clamp(0., 1.)
            };
            let off = 1. - scale;
            let mut face = div()
                .absolute()
                .left_0()
                .bottom_0()
                .top(relative(off))
                .right(relative(off))
                .rounded(radius * scale)
                .bg(colors.background)
                .tw_shadow_xl();
            if let Some(border) = colors.border {
                face = face.border_1().border_color(border);
            }
            list = list.child(face);
        }
        list = list.child(listbox).when(bar_shown, |list| {
            list.child(
                Scrollbar::new(bar_id.clone(), &scroll, true)
                    .corner(radius)
                    .end_corner(radius),
            )
        });
        list = list.child(scrollbar::watch_overflow(bar_id, &scroll, true, bar_shown, window, cx));
        if !faced && let Some(border) = colors.border {
            list = list.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(radius)
                    .border_1()
                    .border_color(border),
            );
        }
        if let Some(ring) = colors.ring {
            // `ring-1`: outside the box, which the scrolling list would cut.
            list = list.child(outline(radius, 1., 0., ring));
        }
        // The page's `:focus-visible` outline: `outline-none` leaves it on an element with a `tabindex`.
        if focus_ring {
            list = list.child(focus_visible(radius, colors.focus_outline));
        }
        if let Some(selector) = selectors.list.clone() {
            let selector = selector.to_string();
            list = list.debug_selector(move || selector.clone());
        }
        if above {
            deferred(list).with_priority(1).into_any_element()
        } else {
            overlay(window, list).into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::FocusHandle;

    use super::*;
    use crate::focus::Holder;

    // The list takes no key of its own: those that go down while it has the focus are the caller's.
    #[gpui::test]
    fn keys_reach_the_caller_while_the_list_has_the_focus(cx: &mut gpui::TestAppContext) {
        let keys: Rc<RefCell<Vec<String>>> = Default::default();
        let outer: Rc<RefCell<Vec<String>>> = Default::default();
        let handle: Rc<RefCell<Option<FocusHandle>>> = Default::default();
        let (_, mut cx) = cx.add_window_view({
            let (keys, outer, handle) = (keys.clone(), outer.clone(), handle.clone());
            move |_, cx| {
                *handle.borrow_mut() = Some(cx.focus_handle());
                Holder {
                    draw: Rc::new({
                        let keys = keys.clone();
                        let handle = handle.clone();
                        move || {
                            let keys = keys.clone();
                            PromptModelList::new("models")
                                .shown(true)
                                .rows([PromptModelRow::new("Fast"), PromptModelRow::new("Balanced")])
                                .focus_handle(handle.borrow().as_ref().unwrap())
                                .metrics(|m| m.placement = PromptModelListPlacement::Above)
                                .on_key_down(move |event, _, _| keys.borrow_mut().push(event.keystroke.key.clone()))
                                .into_any_element()
                        }
                    }),
                    keys: outer,
                }
            }
        });
        let cx = &mut cx;
        for _ in 0..3 {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked_with_frame();
        }
        let focus = handle.borrow().clone().unwrap();
        cx.update(|window, cx| window.focus(&focus, cx));
        cx.simulate_keystrokes("down enter escape");
        assert_eq!(*keys.borrow(), ["down", "enter", "escape"]);
    }

    #[test]
    fn a_row_tells_what_it_shows() {
        let row = PromptModelRow::new("Fast")
            .description("Quick")
            .badge("いま")
            .picked(true);
        assert_eq!(row.name, "Fast");
        assert_eq!(row.description.as_deref(), Some("Quick"));
        assert_eq!(row.badge.as_deref(), Some("いま"));
        assert!(row.picked);
    }
}
