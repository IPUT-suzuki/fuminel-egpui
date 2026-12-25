//! The menu the right button opens on a field in a box ([`super::InputFrame`]).

use gpui::{
    AnyElement, App, ClipboardItem, ClipboardKind, Context, EntityInputHandler, FontWeight, Global, MouseDownEvent,
    SharedString, Window, div, prelude::*, relative,
};

use super::TextInput;
use crate::icon::{Icon, IconName};
use crate::popup_menu::{PopupMenu, PopupMenuItem};

/// The names of the actions in the menu of every [`TextInput`]. Set one as GPUI's global (`cx.set_global(labels)`) to
/// use it; the default is English.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextMenuLabels {
    /// Takes the selected text out to the clipboard.
    pub cut: SharedString,
    /// Copies the selected text to the clipboard.
    pub copy: SharedString,
    /// Puts in the text on the clipboard.
    pub paste: SharedString,
    /// Selects all the text.
    pub select_all: SharedString,
}

impl Default for TextMenuLabels {
    fn default() -> Self {
        Self {
            cut: "Cut".into(),
            copy: "Copy".into(),
            paste: "Paste".into(),
            select_all: "Select all".into(),
        }
    }
}

impl Global for TextMenuLabels {}

type Action = fn(&mut TextInput, &mut Window, &mut Context<TextInput>);

impl TextInput {
    /// Opens the menu where the right button went down. The cursor goes there too, unless that is on the selection.
    pub(crate) fn open_menu(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A button in the box took the press, or it has a menu of its own.
        if self.disabled || window.default_prevented() {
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
        let labels = cx.try_global::<TextMenuLabels>().cloned().unwrap_or_default();
        let selected = !self.masked() && self.buffer.selected_text().is_some();
        let writable = !self.read_only;
        let item = |label: SharedString, icon: IconName, enabled: bool, action: Action| {
            let this = cx.weak_entity();
            PopupMenuItem::new(label)
                .icon(Icon::new(icon))
                .disabled(!enabled)
                .on_select(move |window, cx| {
                    this.update(cx, |this, cx| action(this, window, cx)).ok();
                })
        };
        let menu = PopupMenu::new("text-menu", position)
            .item(item(labels.cut, IconName::Scissors, selected && writable, Self::cut))
            .item(item(labels.copy, IconName::Copy, selected, Self::copy))
            .item(item(
                labels.paste,
                IconName::ClipboardPaste,
                writable,
                Self::paste_clipboard,
            ))
            .item(item(
                labels.select_all,
                IconName::TextSelect,
                !self.buffer.text().is_empty(),
                |this, _, cx| this.select_all(cx),
            ))
            .on_close({
                let this = cx.weak_entity();
                move |_, cx: &mut App| {
                    this.update(cx, |this, cx| {
                        this.menu = None;
                        cx.notify();
                    })
                    .ok();
                }
            });
        // The menu looks the same whatever the field's text looks like.
        let menu = div()
            .absolute()
            .font_weight(FontWeight::NORMAL)
            .line_height(relative(1.5))
            .child(menu);
        Some(menu.into_any_element())
    }

    fn copy(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.buffer.selected_text() {
            cx.write_clipboard(ClipboardKind::Standard, ClipboardItem::new_string(text.to_owned()));
        }
    }

    fn cut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.copy(window, cx);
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
