//! Reversible crop of one occurrence. Keep the draft local until the user applies it.

use super::{PageEditor, PageWords};
use crate::{ActiveTheme, Button, ButtonSize, ButtonVariant, Dialog};
use gpui::{
    AnyElement, Context, CursorStyle, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, Size, Window, div,
    prelude::*, px, size,
};

/// Where to draw a page picture.
#[derive(Clone, Copy)]
pub enum PictureView {
    /// A column with this much room.
    Inline(Pixels),
    /// The full original in the viewer.
    Preview,
    /// The uncropped image, fitted inside this area.
    Crop(Size<Pixels>),
}

/// Edges relative to the original image (0 to 1). Independent of the width of the page.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(missing_docs, reason = "edge names")]
pub struct CropArea {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl CropArea {
    /// Show everything.
    pub const FULL: Self = Self {
        left: 0.,
        top: 0.,
        right: 1.,
        bottom: 1.,
    };

    fn centered(self, width: f32, height: f32) -> Self {
        let left = ((self.left + self.right - width) / 2.).clamp(0., (1. - width).max(0.));
        let top = ((self.top + self.bottom - height) / 2.).clamp(0., (1. - height).max(0.));
        Self {
            left,
            top,
            right: left + width,
            bottom: top + height,
        }
    }

    fn fitted(self, ratio: f32) -> Self {
        self.centered(ratio.min(1.), (1. / ratio).min(1.))
    }

    fn moved(self, dx: f32, dy: f32) -> Self {
        let dx = dx.clamp(-self.left, (1. - self.right).max(0.));
        let dy = dy.clamp(-self.top, (1. - self.bottom).max(0.));
        Self {
            left: self.left + dx,
            top: self.top + dy,
            right: self.right + dx,
            bottom: self.bottom + dy,
        }
    }

    fn resized(self, corner: Corner, dx: f32, dy: f32, ratio: Option<f32>, min: (f32, f32)) -> Self {
        // The diagonally opposite corner is fixed. Work in the direction of the dragged corner.
        let (x, mx, sx) = if corner.left {
            (self.right, self.right, -1.)
        } else {
            (self.left, 1. - self.left, 1.)
        };
        let (y, my, sy) = if corner.top {
            (self.bottom, self.bottom, -1.)
        } else {
            (self.top, 1. - self.top, 1.)
        };
        let w = self.right - self.left + dx * sx;
        let h = self.bottom - self.top + dy * sy;
        let (w, h) = if let Some(ratio) = ratio {
            let limit = mx.min(my * ratio);
            let lower = min.0.max(min.1 * ratio).min(limit);
            let width = ((w + h * ratio) / 2.).clamp(lower, limit);
            (width, width / ratio)
        } else {
            (w.clamp(min.0.min(mx), mx), h.clamp(min.1.min(my), my))
        };
        let u = (x + sx * w).clamp(0., 1.);
        let v = (y + sy * h).clamp(0., 1.);
        Self {
            left: x.min(u),
            top: y.min(v),
            right: x.max(u),
            bottom: y.max(v),
        }
    }
}

#[derive(Clone, Copy)]
struct Corner {
    left: bool,
    top: bool,
}

struct Drag {
    origin: Point<Pixels>,
    size: Size<Pixels>,
    before: CropArea,
    corner: Option<Corner>,
}

pub(super) struct CropEditor {
    pub block: usize,
    key: String,
    area: CropArea,
    ratio: Option<f32>,
    drag: Option<Drag>,
}

impl CropEditor {
    pub fn release(&mut self) {
        self.drag = None;
    }

    pub fn drag_to(&mut self, event: &MouseMoveEvent) -> bool {
        let Some(drag) = &self.drag else { return false };
        if event.pressed_button != Some(MouseButton::Left) {
            self.release();
            return true;
        }
        let delta = event.position - drag.origin;
        let Size { width, height } = drag.size;
        let (dx, dy) = (delta.x / width, delta.y / height);
        self.area = if let Some(corner) = drag.corner {
            let ratio = self.ratio.map(|r| r * (height / width));
            drag.before
                .resized(corner, dx, dy, ratio, (px(32.) / width, px(32.) / height))
        } else {
            drag.before.moved(dx, dy)
        };
        true
    }

    fn selection(&self, pixels: Size<Pixels>, cx: &mut Context<PageEditor>) -> AnyElement {
        let Size { width, height } = pixels;
        let area = self.area;
        let (x, y) = (width * area.left, height * area.top);
        let (w, h) = (width * (area.right - area.left), height * (area.bottom - area.top));
        let start = |corner| {
            cx.listener(move |editor, event: &MouseDownEvent, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                if let Some(crop) = &mut editor.crop {
                    crop.drag = Some(Drag {
                        origin: event.position,
                        size: pixels,
                        before: crop.area,
                        corner,
                    });
                    cx.notify();
                }
            })
        };
        let white = gpui::white();
        let shade = |left, top, width, height| {
            div()
                .absolute()
                .left(left)
                .top(top)
                .w(width)
                .h(height)
                .bg(gpui::black().opacity(0.57))
        };
        let grid = [1. / 3., 2. / 3.].into_iter().flat_map(|p: f32| {
            [
                div()
                    .absolute()
                    .left(w * p)
                    .top_0()
                    .h_full()
                    .w(px(1.))
                    .bg(white.opacity(0.48)),
                div()
                    .absolute()
                    .top(h * p)
                    .left_0()
                    .w_full()
                    .h(px(1.))
                    .bg(white.opacity(0.48)),
            ]
        });
        let corners = (0..4usize).map(|id| {
            let left = id % 2 == 0;
            let top = id < 2;
            div()
                .id(("crop-corner", id))
                .absolute()
                .left(if left { x } else { x + w } - px(13.))
                .top(if top { y } else { y + h } - px(13.))
                .size(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .cursor(if left == top {
                    CursorStyle::ResizeUpLeftDownRight
                } else {
                    CursorStyle::ResizeUpRightDownLeft
                })
                .on_mouse_down(MouseButton::Left, start(Some(Corner { left, top })))
                .child(
                    div()
                        .size(px(12.))
                        .rounded(px(3.))
                        .bg(white)
                        .border_1()
                        .border_color(gpui::black().opacity(0.45)),
                )
        });
        div()
            .absolute()
            .inset_0()
            .child(shade(px(0.), px(0.), width, y))
            .child(shade(px(0.), y + h, width, (height - y - h).max(px(0.))))
            .child(shade(px(0.), y, x, h))
            .child(shade(x + w, y, (width - x - w).max(px(0.)), h))
            .child(
                div()
                    .id("crop-selection")
                    .absolute()
                    .left(x)
                    .top(y)
                    .w(w)
                    .h(h)
                    .cursor(if self.drag.is_some() {
                        CursorStyle::ClosedHand
                    } else {
                        CursorStyle::OpenHand
                    })
                    .on_mouse_down(MouseButton::Left, start(None))
                    .children(grid)
                    .child(div().absolute().inset_0().border_1().border_color(white)),
            )
            .children(corners)
            .into_any_element()
    }
}

impl PageEditor {
    pub(super) fn start_crop(&mut self, block: usize, key: String, area: CropArea, cx: &mut Context<Self>) {
        if self.read_only || self.is_composing() || self.apply_crop.is_none() {
            return;
        }
        self.crop = Some(CropEditor {
            block,
            key,
            area,
            ratio: None,
            drag: None,
        });
        self.slash = None;
        cx.notify();
    }

    fn finish_crop(&mut self, apply: bool, cx: &mut Context<Self>) {
        if let Some(crop) = self.crop.take()
            && apply
            && let Some(store) = self.apply_crop
        {
            let next = store(&crop.key, crop.area);
            self.change(cx, |page| page.replace_image(crop.block, &crop.key, next));
            self.follow = false;
        }
        cx.notify();
    }

    pub(super) fn render_crop(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Dialog> {
        self.apply_crop?;
        let draw = self.picture.as_ref()?;
        let body = self.crop.as_ref().map(|crop| {
            let theme = cx.theme().clone();
            let words = PageWords::get(cx);
            let view = window.viewport_size();
            let width = (view.width - px(32.)).clamp(px(1.), px(744.));
            let narrow = width < px(510.);
            let room = size(
                (width - px(44.)).max(px(1.)),
                (view.height - px(if narrow { 238. } else { 190. })).max(px(80.)),
            );
            let image = draw(&crop.key, PictureView::Crop(room), window, cx);
            let pixels = size(image.width, image.height);
            let ratio = image.width / image.height;
            let options = [
                (words.free_crop.clone(), None),
                ("1:1".into(), Some(1.)),
                ("4:3".into(), Some(4. / 3.)),
                ("16:9".into(), Some(16. / 9.)),
            ];
            let presets = options.into_iter().enumerate().map(|(id, (label, value))| {
                Button::new(("crop-ratio", id))
                    .size(ButtonSize::Sm)
                    .label(label)
                    .variant(if value == crop.ratio {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Ghost
                    })
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        if let Some(crop) = &mut editor.crop {
                            if crop.ratio != value
                                && let Some(r) = value
                            {
                                crop.area = crop.area.fitted(r / ratio);
                            }
                            crop.ratio = value;
                            cx.notify();
                        }
                    }))
            });
            let header = div()
                .flex()
                .items_center()
                .justify_between()
                .w_full()
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(words.crop_image),
                )
                .child(
                    Button::new("crop-reset")
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Ghost)
                        .label(words.reset_crop)
                        .on_click(cx.listener(|editor, _, _, cx| {
                            if let Some(crop) = &mut editor.crop {
                                crop.area = CropArea::FULL;
                                crop.ratio = None;
                                cx.notify();
                            }
                        })),
                );
            let controls = div()
                .w_full()
                .flex()
                .gap(px(10.))
                .items_center()
                .justify_between()
                .when(narrow, |bar| bar.flex_col())
                .child(div().flex().gap(px(2.)).children(presets))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            Button::new("crop-cancel")
                                .size(ButtonSize::Sm)
                                .variant(ButtonVariant::Ghost)
                                .label(words.cancel_crop)
                                .on_click(cx.listener(|editor, _, _, cx| editor.finish_crop(false, cx))),
                        )
                        .child(
                            Button::new("crop-confirm")
                                .size(ButtonSize::Sm)
                                .label(words.apply_crop)
                                .on_click(cx.listener(|editor, _, _, cx| editor.finish_crop(true, cx))),
                        ),
                );
            div()
                .flex()
                .flex_col()
                .items_center()
                .w(width)
                .gap(px(18.))
                .p(px(16.))
                .bg(theme.bg)
                .text_color(theme.text_primary)
                .rounded(px(12.))
                .child(header)
                .child(
                    div()
                        .relative()
                        .w(image.width)
                        .h(image.height)
                        .flex_none()
                        .child(image.content)
                        .child(crop.selection(pixels, cx)),
                )
                .child(controls)
        });
        Some(
            Dialog::new(("picture-crop", cx.entity_id()))
                .open(body.is_some())
                .on_open_change(cx.listener(|editor, open: &bool, _, cx| {
                    if !open {
                        editor.finish_crop(false, cx)
                    }
                }))
                .children(body),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_keep_the_anchor_and_ratio_inside_the_image() {
        for left in [false, true] {
            for top in [false, true] {
                let corner = Corner { left, top };
                let area = CropArea::FULL.fitted(0.5);
                for d in [-2., -0.2, 0.1, 3.] {
                    let a = area.resized(corner, d, -d * 0.3, Some(0.5), (0.02, 0.04));
                    assert!(a.left >= 0. && a.right <= 1. && a.top >= 0. && a.bottom <= 1.);
                    assert!(((a.right - a.left) / (a.bottom - a.top) - 0.5).abs() < 0.0001);
                    assert_eq!(
                        if left { a.right } else { a.left },
                        if left { area.right } else { area.left }
                    );
                    assert_eq!(
                        if top { a.bottom } else { a.top },
                        if top { area.bottom } else { area.top }
                    );
                }
            }
        }
    }

    #[test]
    fn free_crop_moves_without_resizing_or_leaving_the_image() {
        let area = CropArea::FULL.resized(Corner { left: true, top: true }, 0.25, 0.5, None, (0.01, 0.01));
        assert_eq!(
            area.moved(-1., -1.),
            CropArea {
                left: 0.,
                top: 0.,
                right: 0.75,
                bottom: 0.5
            }
        );
        assert_eq!(area.moved(1., 1.), area);
    }
}
