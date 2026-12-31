//! A picture opens without moving the caret. Changing its layout is an ordinary undoable row edit.

use super::*;
use crate::{
    Dialog, IconButton,
    page_editor::{CropArea, PageImage, PictureView},
};

impl PageEditor {
    pub(super) fn render_picture(
        &self,
        block: usize,
        key: &str,
        image: PageImage,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let preview = key.to_owned();
        let width = image.width;
        let picture = div()
            .id(("picture", block))
            .w(width)
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, window, cx| keep_press(window, cx))
            .on_click(cx.listener(move |editor, _, _, cx| {
                editor.preview = Some(preview.clone());
                cx.notify();
            }))
            .child(image.content);
        self.picture_frame(block, key, width, picture.into_any_element(), image.crop, cx)
    }

    pub(super) fn picture_frame(
        &self,
        block: usize,
        key: &str,
        width: Pixels,
        picture: AnyElement,
        crop: Option<CropArea>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = key.to_owned();
        let mut row = div().relative().w(width).group("page-picture").child(picture);
        if !self.read_only
            && let Some(sizing) = self.picture_sizing
            && (sizing.percent)(&key).is_some()
        {
            let held = self.picture_drag.as_ref().is_some_and(|drag| drag.block == block);
            let shown = self
                .picture_drag
                .as_ref()
                .filter(|drag| drag.block == block)
                .map_or(key.as_str(), |drag| drag.preview.as_str());
            let percent = (sizing.percent)(shown).unwrap_or_default();
            let crop = crop.filter(|_| self.apply_crop.is_some() && !held);
            let replace = !held && !self.page.is_empty_image(block);
            let compact = replace && width < px(96.);
            let mut tools = div()
                .absolute()
                .top(px(6.))
                // Keep the buttons reachable on a small thumbnail without covering its edges.
                .map(|bar| if compact { bar.left(width) } else { bar.right(px(20.)) })
                .flex()
                .items_center()
                .rounded(px(6.))
                .bg(gpui::black().opacity(0.68))
                .when(!held, |bar| {
                    bar.opacity(0.)
                        .group_hover("page-picture", |bar| bar.opacity(1.))
                        .when(compact, |bar| bar.hover(|bar| bar.opacity(1.)))
                });
            if !replace || width >= px(140.) {
                tools = tools.child(
                    div()
                        .px(px(6.))
                        .py(px(3.))
                        .text_color(gpui::white())
                        .text_size(px(12.))
                        .child(format!("{percent}%")),
                );
            }
            if replace {
                let words = PageWords::get(cx);
                // Occluding the hitbox would also hide the hover controls under the pointer.
                tools = tools
                    .on_mouse_down(MouseButton::Left, |_, window, cx| keep_press(window, cx))
                    .child(
                        IconButton::new(
                            ("replace-image", block),
                            Icon::new(IconName::RefreshCw),
                            words.replace_image,
                        )
                        .keep_focus(true)
                        .color(gpui::white())
                        .on_click(cx.listener(move |editor, _, window, cx| {
                            cx.stop_propagation();
                            editor.ask_for_image(block, window, cx);
                        })),
                    );
                if let Some(area) = crop {
                    let key = key.clone();
                    tools = tools.child(
                        IconButton::new(("crop-image", block), Icon::new(IconName::Scissors), words.crop_image)
                            .keep_focus(true)
                            .color(gpui::white())
                            .on_click(cx.listener(move |editor, _, _, cx| {
                                cx.stop_propagation();
                                editor.start_crop(block, key.clone(), area, cx);
                            })),
                    );
                }
            }
            row = row.child(tools);
            for left in [true, false] {
                let key = key.clone();
                let grip = div()
                    .id((if left { "picture-left" } else { "picture-right" }, block))
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .w(px(20.))
                    .map(|grip| if left { grip.left_0() } else { grip.right_0() })
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_col_resize()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .w(px(6.))
                            .h(px(36.))
                            .rounded_full()
                            .border_1()
                            .border_color(gpui::white().opacity(0.88))
                            .bg(gpui::black().opacity(0.55))
                            .when(!held, |bar| {
                                bar.opacity(0.).group_hover("page-picture", |bar| bar.opacity(1.))
                            }),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |editor, event: &MouseDownEvent, window, cx| {
                            keep_press(window, cx);
                            if editor.page.is_composing() {
                                return;
                            }
                            editor.focus(window, cx);
                            editor.picture_drag = Some(super::super::PictureDrag {
                                block,
                                key: key.clone(),
                                resize: sizing.resize,
                                start: event.position.x,
                                width,
                                direction: if left { -2. } else { 2. },
                                preview: key.clone(),
                            });
                            cx.notify();
                        }),
                    );
                row = row.child(grip);
            }
        }
        div().w_full().flex().justify_center().child(row).into_any_element()
    }

    // Pictures are centered, so dragging one edge moves the other by the same amount.
    pub(in crate::page_editor) fn drag_picture(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = &self.picture_drag else { return };
        let block = drag.block;
        let Some(frame) = self.block_frame(block) else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.picture_drag = None;
        } else if let Some(drag) = &mut self.picture_drag {
            let width = drag.width + (event.position.x - drag.start) * drag.direction;
            let next = (drag.resize)(&drag.key, Some(picture_percent(width, frame.width)));
            if next == drag.preview {
                return;
            }
            drag.preview = next;
        }
        let row = self.grid.row(block);
        self.list.remeasure_items(row..row + 1);
        cx.notify();
    }

    pub(in crate::page_editor) fn resize_picture_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let block = self.page.head().block;
        if self.read_only || self.page.is_composing() || !self.page.selection().is_empty() {
            return false;
        }
        let BlockKind::Image { key: current } = &self.page.blocks()[block].kind else {
            return false;
        };
        let Some(sizing) = self.picture_sizing else {
            return false;
        };
        let Some(current_percent) = (sizing.percent)(current) else {
            return false;
        };
        let current_percent = current_percent.clamp(20, 100);
        let percent = match key {
            "0" => None,
            "-" => Some((current_percent - 5).max(20)),
            _ => Some((current_percent + 5).min(100)),
        };
        let next = (sizing.resize)(current, percent);
        let current = current.clone();
        self.change(cx, |page| page.replace_image(block, &current, next));
        true
    }

    pub(super) fn render_preview(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Dialog> {
        let draw = self.picture.as_ref()?;
        let picture = self.preview.as_ref().map(|key| {
            let image = draw(key, PictureView::Preview, window, cx);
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

/// Snap to five percentage points so both handles and the keyboard reach the same sizes.
fn picture_percent(width: Pixels, room: Pixels) -> u8 {
    ((width / room.max(px(1.)) * 20.).round().clamp(4., 20.) as u8) * 5
}

#[test]
fn picture_percentage_is_relative_to_the_current_column() {
    assert_eq!(picture_percent(px(360.), px(720.)), 50);
    assert_eq!(picture_percent(px(360.), px(480.)), 75);
    assert_eq!(picture_percent(px(490.), px(480.)), 100);
    assert_eq!(picture_percent(px(-20.), px(480.)), 20);
}
