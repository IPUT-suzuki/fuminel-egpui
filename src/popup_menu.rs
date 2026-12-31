//! A small menu that opens at a point of the window: where the right button went down, or under a button. It is not
//! one of EasyUI's components; it was drawn for Fuminel's writing screen. [`crate::OriginDropdown`] is a menu with a
//! trigger of its own.
//!
//! The caller draws it while it is open, and stops when [`PopupMenu::on_close`] is called. It takes the focus and
//! gives it back. ↑ and ↓ move along it, Enter and Space choose, and Escape or a press outside closes it.
//!
//! [`PopupMenuItem::submenu`] makes an entry open a second menu beside it, under the pointer or when it is pressed. →
//! goes into it and ← comes back.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Anchor, AnyElement, App, Bounds, Context, Div, ElementId, FocusHandle, FontWeight, IntoElement, KeyDownEvent,
    MouseButton, Pixels, Point, RenderOnce, ScrollHandle, SharedString, Stateful, Window, anchored, canvas, deferred,
    div, prelude::*, px,
};

use crate::focus;
use crate::icon::{Icon, IconName};
use crate::motion::{Spring, animate_from};
use crate::overlay::{child_id, overlay};
use crate::theme::{ActiveTheme, Theme};

/// How near the window's edges the menu comes.
const MARGIN: Pixels = px(8.);
/// How long the pointer may be on another entry on its way into the open submenu.
const LINGER: Duration = Duration::from_millis(250);
/// Taller than this, it scrolls.
pub(crate) const MAX_HEIGHT: Pixels = px(320.);

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// An action in a [`PopupMenu`].
pub struct PopupMenuItem {
    label: SharedString,
    icon: Option<Icon>,
    icon_color: Option<gpui::Hsla>,
    checked: bool,
    disabled: bool,
    on_select: Option<Handler>,
    submenu: Vec<PopupMenuItem>,
}

impl PopupMenuItem {
    /// An action named `label`.
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            icon: None,
            icon_color: None,
            checked: false,
            disabled: false,
            on_select: None,
            submenu: Vec::new(),
        }
    }

    /// The icon before the label.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Use a swatch color for this icon. The label and trailing check keep the theme colors.
    pub fn icon_color(mut self, color: gpui::Hsla) -> Self {
        self.icon_color = Some(color);
        self
    }

    /// Whether it is the one in use among several: a check mark is drawn at its right end.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    /// Dims the action and stops it from being chosen.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Called when the action is chosen, after the menu is closed.
    pub fn on_select(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    /// Opens a menu of these actions beside it, in place of being chosen. They have no submenus of their own.
    pub fn submenu(mut self, items: impl IntoIterator<Item = PopupMenuItem>) -> Self {
        self.submenu = items.into_iter().collect();
        self
    }

    pub(crate) fn row(&self, id: (&'static str, usize), current: bool, theme: &Theme) -> Stateful<Div> {
        div()
            .id(id)
            .relative()
            .flex_none()
            .h(px(30.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(6.))
            .children(self.icon.clone().map(|icon| {
                icon.size(px(14.))
                    .color(self.icon_color.unwrap_or(theme.text_secondary))
            }))
            .child(div().flex_1().min_w_0().truncate().child(self.label.clone()))
            .when(self.checked, |row| {
                row.child(Icon::new(IconName::Check).size(px(14.)).color(theme.text_secondary))
            })
            .when(!self.submenu.is_empty(), |row| {
                row.child(Icon::new(IconName::ChevronRight).size(px(14.)).color(theme.text_muted))
            })
            .map(|row| match (self.disabled, current) {
                (true, _) => row.opacity(0.4),
                (_, true) => row.cursor_pointer().bg(theme.surface_hover),
                _ => row.cursor_pointer(),
            })
    }
}

enum Entry {
    Heading(SharedString),
    Separator,
    Item(PopupMenuItem),
}

/// A menu that opens at a point of the window.
#[derive(IntoElement)]
pub struct PopupMenu {
    id: ElementId,
    position: Point<Pixels>,
    entries: Vec<Entry>,
    max_height: Pixels,
    on_close: Option<Handler>,
}

/// Kept while the menu is drawn.
struct State {
    focus: FocusHandle,
    /// What had the focus before the menu.
    before: Option<FocusHandle>,
    /// The entry that Enter chooses: the one under the pointer, or the one the arrow keys came to.
    current: Option<usize>,
    /// The entry whose submenu is open, and the entry of the submenu that Enter chooses.
    submenu: Option<(usize, Option<usize>)>,
    /// Where the entry whose submenu is open was drawn.
    beside: Rc<Cell<Bounds<Pixels>>>,
    scroll: ScrollHandle,
}

impl State {
    /// The pointer came to the entry `index`, or left it.
    fn point(&mut self, index: usize, on: bool, opens: bool, cx: &mut Context<Self>) {
        if !on {
            if self.current == Some(index) {
                self.current = None;
            }
        } else {
            self.current = Some(index);
            if opens {
                self.open(index);
            } else if self.submenu.is_some() {
                cx.spawn(async move |state, cx| {
                    cx.background_executor().timer(LINGER).await;
                    state
                        .update(cx, |state, cx| {
                            if state.current == Some(index) {
                                state.submenu = None;
                                cx.notify();
                            }
                        })
                        .ok();
                })
                .detach();
            }
        }
        cx.notify();
    }

    fn open(&mut self, index: usize) {
        if self.submenu.is_none_or(|(open, _)| open != index) {
            self.submenu = Some((index, None));
        }
    }
}

/// An entry that can be chosen, for the keys.
struct Choice {
    index: usize,
    choose: Handler,
    /// The entries of its submenu that can be chosen.
    submenu: Vec<(usize, Handler)>,
}

impl PopupMenu {
    /// An empty menu whose top left corner is at `position` in the window. It moves to stay in the window.
    pub fn new(id: impl Into<ElementId>, position: Point<Pixels>) -> Self {
        Self {
            id: id.into(),
            position,
            entries: Vec::new(),
            max_height: MAX_HEIGHT,
            on_close: None,
        }
    }

    /// How tall the menu may be before it scrolls, within the available window height.
    pub(crate) fn max_height(mut self, height: Pixels) -> Self {
        self.max_height = height;
        self
    }

    /// Adds a line of small text, over the actions it is about.
    pub fn heading(mut self, text: impl Into<SharedString>) -> Self {
        self.entries.push(Entry::Heading(text.into()));
        self
    }

    /// Adds a line between two groups of actions.
    pub fn separator(mut self) -> Self {
        self.entries.push(Entry::Separator);
        self
    }

    /// Adds an action.
    pub fn item(mut self, item: PopupMenuItem) -> Self {
        self.entries.push(Entry::Item(item));
        self
    }

    /// Adds these actions.
    pub fn items(mut self, items: impl IntoIterator<Item = PopupMenuItem>) -> Self {
        self.entries.extend(items.into_iter().map(Entry::Item));
        self
    }

    /// Called when the menu is to be closed: an action was chosen, Escape was pressed, or the pointer went down
    /// outside.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }
}

/// The entry after `current` (or before it, `backwards`) among those that can be chosen, coming round at the ends.
fn step(choosable: &[usize], current: Option<usize>, backwards: bool) -> Option<usize> {
    let next = if backwards {
        choosable
            .iter()
            .rev()
            .find(|index| current.is_none_or(|current| **index < current))
            .or(choosable.last())
    } else {
        choosable
            .iter()
            .find(|index| current.is_none_or(|current| **index > current))
            .or(choosable.first())
    };
    next.copied()
}

/// The box a menu is drawn in.
pub(crate) fn card(theme: &Theme) -> Div {
    div()
        .occlude()
        .max_w(px(280.))
        .p(px(4.))
        .flex()
        .flex_col()
        .rounded(px(8.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.bg)
        .shadow_lg()
        .text_size(px(13.))
        .text_color(theme.text_primary)
}

impl RenderOnce for PopupMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let state = window.use_keyed_state(child_id(&self.id, "state"), cx, |window, cx| {
            let focus = cx.focus_handle();
            let before = window.focused(cx);
            let to = focus.clone();
            // Focusing while the frame is drawn would not reach this frame's key dispatch.
            window.defer(cx, move |window, cx| window.focus(&to, cx));
            State {
                focus,
                before,
                current: None,
                submenu: None,
                beside: Rc::default(),
                scroll: ScrollHandle::new(),
            }
        });
        let (handle, current, open, beside, scroll) = {
            let state = state.read(cx);
            (
                state.focus.clone(),
                state.current,
                state.submenu,
                state.beside.clone(),
                state.scroll.clone(),
            )
        };
        let on_close = self.on_close;
        let close: Handler = {
            let state = state.clone();
            Rc::new(move |window, cx| {
                match state.read(cx).before.clone() {
                    Some(before) => window.focus(&before, cx),
                    None => focus::leave(window, cx),
                }
                if let Some(on_close) = &on_close {
                    on_close(window, cx);
                }
            })
        };
        // Closes the menu before what was chosen is done.
        let chooser = |on_select: Option<Handler>| -> Handler {
            let close = close.clone();
            Rc::new(move |window, cx| {
                close(window, cx);
                if let Some(on_select) = &on_select {
                    on_select(window, cx);
                }
            })
        };
        let mut choices: Vec<Choice> = Vec::new();
        let mut submenu: Vec<AnyElement> = Vec::new();
        let entries: Vec<AnyElement> = self
            .entries
            .into_iter()
            .enumerate()
            .map(|(index, entry)| match entry {
                Entry::Heading(text) => div()
                    .flex_none()
                    .px(px(8.))
                    .py(px(4.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_secondary)
                    .child(text)
                    .into_any_element(),
                Entry::Separator => div()
                    .flex_none()
                    .h(px(1.))
                    .mx(px(4.))
                    .my(px(4.))
                    .bg(theme.border)
                    .into_any_element(),
                Entry::Item(item) => {
                    let is_open = open.is_some_and(|(open, _)| open == index);
                    let row = item.row(("item", index), is_open || current == Some(index), &theme);
                    if item.disabled {
                        return row.into_any_element();
                    }
                    let opens = !item.submenu.is_empty();
                    let mut below = Vec::new();
                    for (at, item) in item.submenu.into_iter().enumerate() {
                        let current = open == Some((index, Some(at)));
                        let row = item.row(("submenu-item", at), current, &theme);
                        let choose = chooser(item.on_select);
                        if !item.disabled {
                            below.push((at, choose.clone()));
                        }
                        if !is_open {
                            continue;
                        }
                        let state = state.clone();
                        submenu.push(if item.disabled {
                            row.into_any_element()
                        } else {
                            row.on_hover(move |on, _, cx| {
                                state.update(cx, |state, cx| {
                                    if *on {
                                        state.current = Some(index);
                                        state.submenu = Some((index, Some(at)));
                                    } else if state.submenu == Some((index, Some(at))) {
                                        state.submenu = Some((index, None));
                                    }
                                    cx.notify();
                                })
                            })
                            .on_click(move |_, window, cx| choose(window, cx))
                            .into_any_element()
                        });
                    }
                    let choose: Handler = if opens {
                        let state = state.clone();
                        Rc::new(move |_, cx| {
                            state.update(cx, |state, cx| {
                                state.open(index);
                                cx.notify();
                            })
                        })
                    } else {
                        chooser(item.on_select)
                    };
                    choices.push(Choice {
                        index,
                        choose: choose.clone(),
                        submenu: below,
                    });
                    let state = state.clone();
                    row.on_hover(move |on, _, cx| state.update(cx, |state, cx| state.point(index, *on, opens, cx)))
                        .when(opens, |row| {
                            let (choose, beside) = (choose.clone(), beside.clone());
                            row.on_mouse_down(MouseButton::Left, move |_, window, cx| choose(window, cx))
                                .child(
                                    canvas(move |bounds, _, _| beside.set(bounds), |_, _, _, _| ())
                                        .absolute()
                                        .inset_0(),
                                )
                        })
                        .on_click(move |_, window, cx| choose(window, cx))
                        .into_any_element()
                }
            })
            .collect();
        let on_key = {
            let (state, close) = (state.clone(), close.clone());
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                // Nothing under the menu hears a key while it is open.
                cx.stop_propagation();
                let keystroke = &event.keystroke;
                let (current, open) = {
                    let state = state.read(cx);
                    (state.current, state.submenu)
                };
                let choice = choices.iter().find(|choice| Some(choice.index) == current);
                let inside = open.and_then(|(_, at)| at);
                let backwards = match keystroke.key.as_str() {
                    "escape" => return close(window, cx),
                    "left" => {
                        return state.update(cx, |state, cx| {
                            state.submenu = None;
                            cx.notify();
                        });
                    }
                    "enter" | "space" | "right" => {
                        let Some(choice) = choice else { return };
                        let forward = keystroke.key == "right";
                        match (inside, choice.submenu.first()) {
                            (Some(at), _) if !forward => {
                                if let Some((_, choose)) = choice.submenu.iter().find(|(index, _)| *index == at) {
                                    choose(window, cx);
                                }
                            }
                            (None, Some((first, _))) => state.update(cx, |state, cx| {
                                state.submenu = Some((choice.index, Some(*first)));
                                cx.notify();
                            }),
                            (None, None) if !forward => (choice.choose)(window, cx),
                            _ => {}
                        }
                        return;
                    }
                    "up" => true,
                    "down" => false,
                    "tab" => keystroke.modifiers.shift,
                    _ => return,
                };
                if let (Some(_), Some(choice)) = (inside, choice) {
                    let choosable: Vec<_> = choice.submenu.iter().map(|(index, _)| *index).collect();
                    return state.update(cx, |state, cx| {
                        state.submenu = Some((choice.index, step(&choosable, inside, backwards)));
                        cx.notify();
                    });
                }
                let choosable: Vec<_> = choices.iter().map(|choice| choice.index).collect();
                state.update(cx, |state, cx| {
                    state.current = step(&choosable, state.current, backwards);
                    state.submenu = None;
                    if let Some(current) = state.current {
                        state.scroll.scroll_to_item(current);
                    }
                    cx.notify();
                });
            }
        };
        let shown = animate_from(window, cx, child_id(&self.id, "shown"), 0., 1., Spring::SNAPPY).clamp(0., 1.);
        let submenu = (!submenu.is_empty()).then(|| {
            let entry = beside.get();
            // Its first entry is in line with the entry it opens from: the padding and the border are 5px.
            let top = entry.top() - px(5.);
            let place = anchored().snap_to_window_with_margin(MARGIN);
            let place = if entry.right() + px(140.) + MARGIN > window.viewport_size().width {
                place
                    .anchor(Anchor::TopRight)
                    .position(gpui::point(entry.left() - px(4.), top))
            } else {
                place.position(gpui::point(entry.right() + px(4.), top))
            };
            let list = card(&theme)
                .id(child_id(&self.id, "submenu"))
                .min_w(px(120.))
                .children(submenu);
            deferred(place.child(list)).with_priority(3)
        });
        let list = card(&theme)
            .id(self.id)
            .track_focus(&handle)
            .on_key_down(on_key)
            .min_w(px(180.))
            .max_h(self.max_height.min(window.viewport_size().height - MARGIN * 2.))
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .opacity(shown)
            .children(entries);
        let outside = overlay(
            window,
            div()
                .absolute()
                .inset_0()
                .occlude()
                .on_any_mouse_down(move |_, window, cx| close(window, cx)),
        );
        // It comes down to its place as it appears.
        let position = self.position - gpui::point(px(0.), px(4.) * (1. - shown));
        div()
            .absolute()
            .child(outside)
            .child(
                deferred(
                    anchored()
                        .position(position)
                        .snap_to_window_with_margin(MARGIN)
                        .child(list),
                )
                .with_priority(2),
            )
            .children(submenu)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrow_keys_pass_over_what_cannot_be_chosen_and_come_round() {
        let choosable = [1, 2, 4];
        assert_eq!(step(&choosable, None, false), Some(1));
        assert_eq!(step(&choosable, Some(2), false), Some(4));
        assert_eq!(step(&choosable, Some(4), false), Some(1));
        assert_eq!(step(&choosable, None, true), Some(4));
        assert_eq!(step(&choosable, Some(1), true), Some(4));
        assert_eq!(step(&[], None, false), None);
    }
}
