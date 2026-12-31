//! A picture opens without moving the caret. Changing its layout is an ordinary undoable row edit.

use super::*;
use crate::{Dialog, page_editor::PageImage};

impl PageEditor {
    pub(super) fn render_picture(
        &self,
        block: usize,
        key: &str,
        image: PageImage,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let current = image
            .layouts
            .iter()
            .find(|(_, value)| value == key)
            .map(|(label, _)| label.clone());
        let preview = key.to_owned();
        let picture = div()
            .id(("picture", block))
            .w(image.width)
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, window, cx| keep_press(window, cx))
            .on_click(cx.listener(move |editor, _, _, cx| {
                editor.preview = Some(preview.clone());
                cx.notify();
            }))
            .child(image.content);
        let show = window.viewport_size().width < px(640.)
            || self.page.head().block == block
            || matches!(&self.menu, Some((_, Menu::Image(row, ..))) if *row == block);
        let editable = !self.read_only && !image.layouts.is_empty();
        // Keep the control off small thumbnails when there is room beside them.
        let beside = editable
            && image.width < px(200.)
            && self
                .block_frame(block)
                .is_some_and(|frame| frame.width >= image.width + px(86.));
        let key = key.to_owned();
        div()
            .relative()
            .w(if beside { image.width + px(86.) } else { image.width })
            .group("page-picture")
            .child(picture)
            .when(editable, |row| {
                row.child(
                    div()
                        .id(("picture-layout", block))
                        .absolute()
                        .top(px(6.))
                        .map(|button| {
                            if beside {
                                button.left(image.width + px(6.))
                            } else {
                                button.right(px(6.))
                            }
                        })
                        .when(!show, |button| {
                            button
                                .opacity(0.)
                                .group_hover("page-picture", |button| button.opacity(1.))
                        })
                        .rounded(px(6.))
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.bg.opacity(0.94))
                        .text_size(px(12.))
                        .text_color(theme.text_secondary)
                        .flex()
                        .gap(px(4.))
                        .items_center()
                        .h(px(26.))
                        .px(px(7.))
                        .cursor_pointer()
                        .hover(|button| button.bg(theme.surface_hover))
                        .when(beside || image.width > px(88.), |button| button.children(current))
                        .child(
                            Icon::new(IconName::ChevronDown)
                                .size(px(13.))
                                .color(theme.text_secondary),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |editor, event: &MouseDownEvent, window, cx| {
                                keep_press(window, cx);
                                if editor.page.is_composing() {
                                    return;
                                }
                                editor.focus(window, cx);
                                editor.menu =
                                    Some((event.position, Menu::Image(block, key.clone(), image.layouts.clone())));
                                cx.notify();
                            }),
                        ),
                )
            })
            .into_any_element()
    }

    pub(super) fn render_preview(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Dialog> {
        let draw = self.picture.as_ref()?;
        let picture = self.preview.as_ref().map(|key| {
            let image = draw(key, None, window, cx);
            div()
                .id("full-picture")
                .relative()
                .w(image.width)
                .cursor_pointer()
                .on_click(cx.listener(|editor, _, _, cx| {
                    editor.preview = None;
                    cx.notify();
                }))
                .child(image.content)
                .child(
                    div()
                        .absolute()
                        .top(px(8.))
                        .right(px(8.))
                        .size(px(28.))
                        .rounded_full()
                        .bg(gpui::black().opacity(0.55))
                        .flex()
                        .justify_center()
                        .items_center()
                        .child(Icon::new(IconName::X).size(px(16.)).color(gpui::white())),
                )
        });
        Some(
            Dialog::new(("picture-viewer", cx.entity_id()))
                .open(picture.is_some())
                .on_open_change(cx.listener(|editor, open: &bool, _, cx| {
                    if !open {
                        editor.preview = None;
                        cx.notify();
                    }
                }))
                .children(picture),
        )
    }
}
