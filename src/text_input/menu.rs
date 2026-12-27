//! The menu the right button opens on a field in a box ([`super::InputFrame`]), and on the fields an app draws itself.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClipboardItem, ClipboardKind, Context, EntityInputHandler, Font, FontWeight, Global,
    MouseDownEvent, Pixels, Point, SharedString, Window, div, prelude::*, relative,
};

use super::TextInput;
use crate::icon::{Icon, IconName};
use crate::popup_menu::{PopupMenu, PopupMenuItem};

/// How the menu of every text field is worded and drawn. Set one as GPUI's global (`cx.set_global(menu)`) to use it; the
/// default is English.
#[derive(Clone, Debug, PartialEq)]
pub struct TextMenu {
    /// Takes the selected text out to the clipboard.
    pub cut: SharedString,
    /// Copies the selected text to the clipboard.
    pub copy: SharedString,
    /// Puts in the text on the clipboard.
    pub paste: SharedString,
    /// Selects all the text.
    pub select_all: SharedString,
    /// The font of the names. Without one, it is that of what the field is in.
    pub font: Option<Font>,
}

impl Default for TextMenu {
    fn default() -> Self {
        Self {
            cut: "Cut".into(),
            copy: "Copy".into(),
            paste: "Paste".into(),
            select_all: "Select all".into(),
            font: None,
        }
    }
}

impl Global for TextMenu {}

/// An action of the menu of a text field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextMenuAction {
    /// Take the selected text out to the clipboard.
    Cut,
    /// Copy the selected text to the clipboard.
    Copy,
    /// Put in the text on the clipboard.
    Paste,
    /// Select all the text.
    SelectAll,
}

/// The menu of a text field, open at `position`: that of [`TextInput`], for a field an app draws itself. The actions
/// that `enabled` refuses are dim. `more` comes above them, apart from them. `on_close` comes before `on_select`, as in [`PopupMenu`].
pub fn text_menu(
    position: Point<Pixels>,
    more: Vec<PopupMenuItem>,
    enabled: impl Fn(TextMenuAction) -> bool,
    on_select: impl Fn(TextMenuAction, &mut Window, &mut App) + Clone + 'static,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let look = cx.try_global::<TextMenu>().cloned().unwrap_or_default();
    let items = [
        (TextMenuAction::Cut, look.cut, IconName::Scissors),
        (TextMenuAction::Copy, look.copy, IconName::Copy),
        (TextMenuAction::Paste, look.paste, IconName::ClipboardPaste),
        (TextMenuAction::SelectAll, look.select_all, IconName::TextSelect),
    ];
    let items = items.map(|(action, label, icon)| {
        let on_select = on_select.clone();
        PopupMenuItem::new(label)
            .icon(Icon::new(icon))
            .disabled(!enabled(action))
            .on_select(move |window, cx| on_select(action, window, cx))
    });
    // The menu looks the same whatever the field's text looks like.
    div()
        .absolute()
        .when_some(look.font, |menu, font| menu.font(font))
        .font_weight(FontWeight::NORMAL)
        .line_height(relative(1.5))
        .child(
            PopupMenu::new("text-menu", position)
                .when(!more.is_empty(), |menu| menu.items(more).separator())
                .items(items)
                .on_close(on_close),
        )
        .into_any_element()
}

/// What [`TextInput::menu_items`] is given.
pub(super) type MenuItems = Rc<dyn Fn(&TextInput, &App) -> Vec<PopupMenuItem>>;

impl TextInput {
    /// Adds items to the top of the menu of the right button. They are asked for while the menu is open, and may depend
    /// on where the cursor is and on what is selected.
    pub fn menu_items(mut self, items: impl Fn(&Self, &App) -> Vec<PopupMenuItem> + 'static) -> Self {
        self.menu_items = Some(Rc::new(items));
        self
    }

    /// Opens the menu where the right button went down. The cursor goes there too, unless that is on the selection.
    /// [`super::InputFrame::input_frame`] calls it; call it from the right button of a larger area that is not one.
    pub fn open_menu(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        window.focus(&self.focus, cx);
        self.ensure_layout(window);
        let selected = self.buffer.selected_range();
        let on_selection = !selected.is_empty()
            && self
                .offset_at(event.position)
                .is_some_and(|(at, _)| (selected.start..=selected.end).contains(&at));
        if !on_selection {
            self.history.end_step();
            self.mouse_to(event.position, false, cx);
        }
        self.menu = Some(event.position);
        // A parent would take the focus, or open a menu of its own.
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn render_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let position = self.menu?;
        let selected = !self.masked() && self.buffer.selected_text().is_some();
        let enabled = |action| match action {
            TextMenuAction::Cut => selected && !self.read_only,
            TextMenuAction::Copy => selected,
            TextMenuAction::Paste => !self.read_only,
            TextMenuAction::SelectAll => !self.buffer.text().is_empty(),
        };
        let (chosen, closed) = (cx.weak_entity(), cx.weak_entity());
        let on_select = move |action, window: &mut Window, cx: &mut App| {
            chosen
                .update(cx, |this, cx| match action {
                    TextMenuAction::Cut => this.cut(cx),
                    TextMenuAction::Copy => this.copy(cx),
                    TextMenuAction::Paste => this.paste_clipboard(window, cx),
                    TextMenuAction::SelectAll => this.select_all(cx),
                })
                .ok();
        };
        let on_close = move |_: &mut Window, cx: &mut App| {
            closed
                .update(cx, |this, cx| {
                    this.menu = None;
                    cx.notify();
                })
                .ok();
        };
        let more = self.menu_items.as_ref().map(|items| items(self, cx));
        Some(text_menu(
            position,
            more.unwrap_or_default(),
            enabled,
            on_select,
            on_close,
            cx,
        ))
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.buffer.selected_text() {
            cx.write_clipboard(ClipboardKind::Standard, ClipboardItem::new_string(text.to_owned()));
        }
    }

    fn cut(&mut self, cx: &mut Context<Self>) {
        self.copy(cx);
        self.apply_edit(cx, |buffer| {
            buffer.cut();
        });
    }

    fn paste_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(item) = cx.read_clipboard(ClipboardKind::Standard) {
            return self.paste(item, window, cx);
        }
        // A browser gives the clipboard later, and may ask the user first. It must be asked now, while the press lasts.
        let read = cx.read_clipboard_async(ClipboardKind::Standard);
        self.pasting = true;
        cx.spawn_in(window, async move |this, cx| {
            let item = read.await;
            this.update_in(cx, |this, window, cx| {
                this.pasting = false;
                if let Ok(Some(item)) = item {
                    this.paste(item, window, cx);
                }
                if this.blur_held && !this.focus.is_focused(window) {
                    this.blur_held = false;
                    cx.emit(super::TextInputEvent::Blur);
                }
            })
            .ok();
        })
        .detach();
    }
}
