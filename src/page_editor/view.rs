//! What a [`PageEditor`] draws: its rows, and what floats over them.

mod live;
mod picture;
pub use live::MarkdownLabels;
pub(super) use live::image_index;

use std::ops::Range;

use gpui::{
    Anchor, AnyElement, Context, CursorStyle, ElementInputHandler, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Window, anchored, canvas, deferred, div, list, point, prelude::*, px,
};

use crate::icon::{Icon, IconName};
use crate::popup_menu::{PopupMenu, PopupMenuItem, card};
use crate::text_input::{InputFrame, TextMenuAction, text_menu};
use crate::theme::ActiveTheme;

use super::content::{BlockKind, Field, LineColor, LineStyle, numbers};
use super::element::{CELL, FieldElement, Frame, GUTTER, INDENT, QUOTE};
use super::grid::{Landing, SEAM};
use super::page::TableEdit;
use super::words::{Choice, Insert, PageWords, choices, text_styles};
use super::{Grip, Menu, PageEditor, PageEditorEvent, Slash};

/// How near the window's edges what floats comes.
const MARGIN: Pixels = px(8.);

/// The full set of insertions fits on a desktop. On smaller screens both menus scroll.
fn menu_height(count: usize) -> Pixels {
    px(30.) * count as f32 + px(10.)
}

impl Render for PageEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.shows_selection = self.is_focused(window) || self.linking;
        self.follow_style(window);
        if self.numbers.is_empty() {
            self.numbers = numbers(self.page.blocks());
        }
        self.scroll_by_drag(window, cx);
        if self.follow {
            let view = self.list.viewport_bounds();
            let row = self.grid.row(self.page.head().block);
            let bounds = self.list.bounds_for_item(row);
            if !bounds.is_some_and(|row| row.bottom() > view.top() && row.top() < view.bottom()) {
                self.list.scroll_to_reveal_item(row);
            }
        }
        self.floating.take();
        div()
            .id(("page-editor", cx.entity_id()))
            .key_context("PageEditor")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .overflow_hidden()
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::open_text_menu))
            .on_mouse_down_out(cx.listener(Self::mouse_down_out))
            .child(self.render_ground(cx))
            .child(list(self.list.clone(), cx.processor(Self::render_row)).size_full())
            .children(self.render_band(cx))
            .children(self.render_slash(window, cx))
            .children(self.render_menu(cx))
            .children(self.render_preview(window, cx))
            .children(self.render_crop(window, cx))
    }
}

impl PageEditor {
    /// Takes the font and the size from what the editor is in, where it has none of its own.
    fn follow_style(&mut self, window: &Window) {
        let mut style = window.text_style();
        if let Some(family) = &self.font_family {
            style.font_family = family.clone();
        }
        if let Some(size) = self.text_size {
            style.font_size = size.into();
        }
        if let Some(height) = self.line_height {
            style.line_height = height;
        }
        let rem = window.rem_size();
        let (left, width) = self
            .frame
            .as_ref()
            .map_or((px(0.), px(0.)), |frame| (frame.left, frame.width));
        let frame = Frame {
            font: style.font(),
            size: style.font_size.to_pixels(rem) * self.canvas_scale,
            line_height: style.line_height_in_pixels(rem) * self.canvas_scale,
            color: style.color,
            left,
            width,
        };
        if self
            .frame
            .as_ref()
            .is_some_and(|before| before.size != frame.size || before.line_height != frame.line_height)
        {
            self.list.remeasure();
        }
        self.frame = Some(frame);
    }

    /// Under the rows: it finds how wide they are before they are drawn, and takes the IME and the mouse.
    fn render_ground(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (measured, editor) = (cx.entity(), cx.entity());
        let (focus, editable) = (self.focus.clone(), !self.read_only);
        canvas(
            move |bounds, window, cx| {
                measured.update(cx, |this, _| {
                    this.drop_area = Some(window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal));
                    let room = bounds.size.width - GUTTER * (2. * this.canvas_scale);
                    let width = this
                        .max_width
                        .map_or(room, |most| (most * this.canvas_scale).min(room))
                        .max(px(1.))
                        .floor();
                    if let Some(frame) = &mut this.frame {
                        frame.width = width;
                        frame.left = bounds.left() + ((bounds.size.width - width) / 2.).floor();
                    }
                    this.reflow(width, false);
                    this.block_bounds.clear();
                    this.painted.clear();
                });
            },
            move |bounds, _, window, cx| {
                if editable {
                    window.handle_input(&focus, ElementInputHandler::new(bounds, editor.clone()), cx);
                }
                let weak = editor.downgrade();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() {
                        weak.update(cx, |this, cx| this.mouse_move(event, cx)).ok();
                    }
                });
                let weak = editor.downgrade();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() && event.button == MouseButton::Left {
                        weak.update(cx, |this, cx| this.mouse_up(event, cx)).ok();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    /// The room above and below a row that is of the page. The rows at its ends have it: that of the list would not scroll.
    pub(super) fn padding_of(&self, block: usize) -> (Pixels, Pixels) {
        let (top, bottom) = if self.embedded {
            (px(12.) * self.canvas_scale, px(12.) * self.canvas_scale)
        } else {
            self.padding
        };
        let last = self.grid.blocks(block).end == self.page.blocks().len();
        (
            if block == 0 && !self.embedded && self.title.is_some() {
                top + px(56.)
            } else if block == 0 {
                top
            } else {
                px(0.)
            },
            if last { bottom } else { px(0.) },
        )
    }

    fn render_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let blocks = self.grid.blocks(index);
        let (top, bottom) = self.padding_of(index);
        let mut row = div().w_full().pt(top).pb(bottom).flex().justify_center();
        if index == 0
            && !self.embedded
            && let Some(title) = &self.title
        {
            let width = self.frame.as_ref().map_or(px(0.), |frame| frame.width);
            let header = div()
                .absolute()
                .top((top - px(64.)).max(px(0.)))
                .w(width)
                .h(px(48.))
                .flex()
                .items_center()
                .border_b_1()
                .border_color(cx.theme().border)
                .input_frame(title, cx)
                .on_key_down(|_, _, cx| cx.stop_propagation())
                .child(title.clone());
            row = row.relative().child(header);
        }
        if let Some(pair) = self.pair(index) {
            let width = self.frame.as_ref().map_or(px(0.), |frame| frame.width);
            let left = pair.width(width);
            let stack = |blocks: Range<usize>, size, window: &mut Window, cx: &mut Context<Self>| {
                div()
                    .w(size + GUTTER)
                    .flex_none()
                    .flex()
                    .flex_col()
                    .children(blocks.map(|block| self.render_block(block, window, cx)))
            };
            let seam = left + (SEAM - GUTTER) / 2.;
            let mut section = div()
                .relative()
                .flex()
                .w(width + GUTTER * 2.)
                .pr(GUTTER)
                .gap(SEAM - GUTTER)
                .child(stack(pair.left, left, window, cx))
                .child(stack(pair.right, width - left - SEAM, window, cx));
            if !self.read_only {
                let theme = cx.theme().clone();
                let held = self.resizing.is_some_and(|(row, _)| row == index);
                section = section.child(
                    div()
                        .id(("column-seam", index))
                        .absolute()
                        .left(GUTTER + seam - px(6.))
                        .w(px(12.))
                        .top_0()
                        .bottom_0()
                        .cursor_col_resize()
                        .group("column-divider")
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .w(px(2.))
                                .rounded(px(1.))
                                .bg(if held { theme.indicator_active } else { theme.border })
                                .group_hover("column-divider", |line| line.bg(theme.indicator_active)),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                keep_press(window, cx);
                                if !this.page.is_composing() {
                                    this.resizing = Some((index, pair.split));
                                    cx.notify();
                                }
                            }),
                        ),
                );
            }
            if let Some(Landing::Outside { block, after }) = self.grip.as_ref().and_then(|g| g.to)
                && blocks.contains(&block)
            {
                section = section.child(
                    div()
                        .absolute()
                        .left(GUTTER)
                        .right(GUTTER)
                        .h(px(2.))
                        .bg(cx.theme().indicator_active)
                        .map(|line| if after { line.bottom_0() } else { line.top_0() }),
                );
            }
            row = row.child(section);
        } else if self.page.blocks().get(blocks.start).is_some_and(|b| b.grid_span() > 0) {
            let width = self.frame.as_ref().map_or(px(0.), |frame| frame.width);
            let line = |range: Range<usize>, window: &mut Window, cx: &mut Context<Self>| {
                div()
                    .flex()
                    .gap(super::grid::GAP)
                    .children(range.map(|i| self.render_block(i, window, cx)))
            };
            let parts = if let Some(&mid) = self.grid.wraps.get(&index) {
                div()
                    .flex()
                    .gap(super::grid::GAP)
                    .child(self.render_block(blocks.start, window, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .child(line(blocks.start + 1..mid, window, cx))
                            .child(line(mid..blocks.end, window, cx)),
                    )
            } else {
                line(blocks.clone(), window, cx)
            };
            let last = blocks.end - 1;
            let add = self.markdown.is_none()
                && !self.read_only
                && self.page.blocks()[last].is_tile()
                && !self.page.blocks().get(blocks.end).is_some_and(|b| b.is_tile());
            row = row.child(
                div()
                    .w(width)
                    .flex()
                    .flex_col()
                    .py(px(5.))
                    .child(parts)
                    .when(add, |section| section.child(self.add_property(last, cx))),
            );
        } else {
            row = row.child(self.render_block(blocks.start, window, cx));
            if self.markdown.is_none()
                && !self.read_only
                && index == 0
                && self.page.blocks().len() == 1
                && self.page.blocks()[0] == super::Block::default()
            {
                row = row
                    .relative()
                    .child(div().absolute().top(top).right(GUTTER).child(self.add_property(0, cx)));
            }
        }
        row.into_any_element()
    }

    fn add_property(&self, block: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        div()
            .id(("add-property", block))
            .self_start()
            .flex()
            .items_center()
            .gap(px(5.))
            .px(px(7.))
            .h(px(30.))
            .mt(px(4.))
            .rounded(theme.rounded_sm())
            .cursor_pointer()
            .text_color(theme.text_secondary)
            .text_size(px(13.))
            .hover(|button| button.bg(theme.surface_hover))
            .child(Icon::new(IconName::Plus).size(px(15.)).color(theme.text_secondary))
            .child(PageWords::get(cx).add_property)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    keep_press(window, cx);
                    if this.page.is_composing() {
                        return;
                    }
                    this.focus(window, cx);
                    this.change(cx, |page| {
                        page.insert_choice(block, Insert::Block(BlockKind::Property { name: String::new() }))
                    });
                }),
            )
    }

    fn render_block(&self, block: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (Some(frame), Some(row)) = (self.block_frame(block), self.blocks().get(block)) else {
            return div().into_any_element();
        };
        let theme = cx.theme().clone();
        let editor = cx.entity();
        let field = |field| FieldElement {
            editor: editor.clone(),
            block,
            field,
        };
        let part = row.grid_span() > 0;
        let tile = row.is_tile();
        let active = self.page.head().block == block;
        let marker = || {
            div()
                .flex_none()
                .w(self.marker_width(block, &frame))
                .h(frame.line_height)
                .flex()
                .items_center()
        };
        let mut above = px(2.) * self.canvas_scale;
        let contents = match &row.kind {
            BlockKind::Text => field(Field::Text).into_any_element(),
            BlockKind::Heading(level) => {
                above = (frame.size * if *level <= 1 { 1.2 } else { 0.9 }).round();
                field(Field::Text).into_any_element()
            }
            BlockKind::Bullet => {
                let dot = div().ml(frame.size * 0.45).size(px(6.)).rounded_full();
                let dot = if row.depth % 2 == 0 {
                    dot.bg(frame.color)
                } else {
                    dot.border_1().border_color(frame.color)
                };
                div()
                    .flex()
                    .child(marker().child(dot))
                    .child(field(Field::Text))
                    .into_any_element()
            }
            BlockKind::Numbered => {
                let number = self.numbers.get(block).copied().unwrap_or(1);
                div()
                    .flex()
                    .child(marker().text_size(frame.size).child(format!("{number}.")))
                    .child(field(Field::Text))
                    .into_any_element()
            }
            BlockKind::Todo(done) => div()
                .flex()
                .child(marker().child(self.render_box(block, *done, cx)))
                .child(field(Field::Text))
                .into_any_element(),
            BlockKind::Quote => div()
                .flex()
                .child(
                    div()
                        .w(QUOTE)
                        .flex_none()
                        .flex()
                        .gap(px(8.))
                        .child(div().w(px(3.)).rounded(px(2.)).bg(theme.text_muted.opacity(0.45)))
                        .child(
                            div()
                                .text_size(frame.size * 1.7)
                                .line_height(frame.line_height)
                                .text_color(theme.text_muted)
                                .child("“"),
                        ),
                )
                .child(field(Field::Text))
                .into_any_element(),
            BlockKind::Divider => {
                let here = self.shows_selection && self.page.head().block == block && !self.read_only;
                div()
                    .h(frame.line_height)
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .w_full()
                            .h(px(1.))
                            .bg(if here { theme.text_primary } else { theme.border }),
                    )
                    .into_any_element()
            }
            BlockKind::Property { .. } if part => div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(field(Field::Name))
                .child(
                    div()
                        .w_full()
                        .rounded(theme.rounded_sm())
                        .bg(theme.surface_raised)
                        .border_1()
                        .border_color(
                            if active
                                && self.shows_selection
                                && !self.read_only
                                && self.page.head().field == Field::Text
                            {
                                theme.indicator_active
                            } else {
                                theme.border
                            },
                        )
                        .px(super::element::VALUE_PAD - px(1.))
                        .py(super::element::VALUE_TOP - px(1.))
                        .child(field(Field::Text)),
                )
                .into_any_element(),
            BlockKind::Property { .. } => div()
                .flex()
                .child(div().flex_none().w(Self::name_width(&frame)).child(field(Field::Name)))
                .child(field(Field::Text))
                .into_any_element(),
            BlockKind::Table { rows } => {
                let width = self.cell_width(block, &frame);
                above = px(8.);
                let columns = rows[0].len();
                let table = rows.iter().enumerate().map(|(at, row)| {
                    div()
                        .flex()
                        .border_b_1()
                        .border_color(theme.border)
                        .when(at == 0, |row| row.border_t_1().bg(theme.surface_hover))
                        .children((0..row.len()).map(|column| {
                            div()
                                .relative()
                                .flex_none()
                                .w(width)
                                .px(CELL.0)
                                .py(CELL.1)
                                .child(field(Field::Cell(at, column)))
                                // Over the ground, and out of the way of the text's own place.
                                .child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .bottom_0()
                                        .left_0()
                                        .right_0()
                                        .border_color(theme.border)
                                        .border_l_1()
                                        .when(column + 1 == columns, |line| line.border_r_1()),
                                )
                        }))
                });
                div()
                    .w(width * columns as f32)
                    .flex()
                    .flex_col()
                    .children(table)
                    .into_any_element()
            }
            BlockKind::Image { key } => {
                above = px(8.);
                let shown = self
                    .picture_drag
                    .as_ref()
                    .filter(|drag| drag.block == block)
                    .map_or(key.as_str(), |drag| drag.preview.as_str());
                let image = if self.page.is_empty_image(block) {
                    let width = self
                        .page
                        .empty_width(shown)
                        .map_or(frame.width, |percent| frame.width * (f32::from(percent) / 100.));
                    let slot = self.empty_image(block, gpui::size(width, px(108.)), cx);
                    Some(self.picture_frame(block, key, width, slot, None, cx))
                } else if let Some(draw) = &self.picture {
                    let image = draw(shown, super::PictureView::Inline(frame.width), window, cx);
                    Some(self.render_picture(block, key, image, cx))
                } else {
                    self.image.as_ref().map(|draw| draw(key, window, cx))
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .children(image)
                    .child(field(Field::Text))
                    .into_any_element()
            }
        };
        let indent = if row.kind.is_list() {
            INDENT * row.depth as f32
        } else {
            px(0.)
        };
        let whole = self.shows_selection && self.page.is_whole(block);
        let line = |after: bool| {
            let line = div().absolute().bg(theme.indicator_active);
            if part {
                let edge = -super::grid::GAP / 2.;
                line.top_0()
                    .bottom_0()
                    .w(px(2.))
                    .map(|line| if after { line.right(edge) } else { line.left(edge) })
            } else {
                line.left(GUTTER)
                    .right_0()
                    .h(px(2.))
                    .map(|line| if after { line.bottom_0() } else { line.top_0() })
            }
        };
        let to = self.grip.as_ref().and_then(|grip| grip.to);
        let first_line = self
            .look(block, row.first_field(), cx)
            .map_or(frame.line_height, |look| look.line_height);
        let (left, right) = if part {
            super::grid::margins(row)
        } else {
            (
                GUTTER * self.canvas_scale,
                if self.pair(self.grid.row(block)).is_some() {
                    px(0.)
                } else {
                    GUTTER * self.canvas_scale
                },
            )
        };
        let measure = cx.weak_entity();
        let tools = self.page.commands && !self.embedded
            || self.markdown.is_none()
            || matches!(row.kind, BlockKind::Table { .. });
        let show = (active && !self.page.commands) || self.grip.as_ref().is_some_and(|g| g.rows.contains(&block));
        div()
            .group("page-row")
            .relative()
            .flex_none()
            .w(frame.width + left + right)
            .pl(left)
            .pr(right)
            .pt(above)
            .pb(px(2.) * self.canvas_scale)
            .child(
                canvas(
                    move |bounds, _, cx| {
                        measure
                            .update(cx, |this, _| {
                                this.block_bounds.insert(block, bounds);
                            })
                            .ok();
                    },
                    |_, _, _, _| (),
                )
                .absolute()
                .inset_0(),
            )
            .child(div().pl(indent).child(contents))
            .when(whole, |row| {
                let ground = div().absolute().top_0().bottom_0().left(left).right(right);
                row.child(ground.rounded(px(4.)).bg(theme.accent.opacity(0.12)))
            })
            .when(!self.read_only && tools, |row| {
                row.child(
                    div()
                        .absolute()
                        .map(|tools| if tile { tools.right_0() } else { tools.left_0() })
                        .top(above)
                        .h(first_line)
                        .flex()
                        .items_center()
                        .when(!show, |box_| {
                            box_.opacity(0.).group_hover("page-row", |box_| box_.opacity(1.))
                        })
                        .when(!tile, |tools| tools.child(self.render_add(block, cx)))
                        .child(self.render_grip(block, cx)),
                )
            })
            .when(tile && !self.read_only && self.grid.can_resize(), |card| {
                let held = self.sizing_part.is_some_and(|(at, _, _)| at == block);
                let start = frame.left;
                let span = row.grid_span();
                card.child(
                    div()
                        .id(("resize-part", block))
                        .absolute()
                        .right(-super::grid::GAP)
                        .w(super::grid::GAP)
                        .top(px(28.))
                        .bottom(px(4.))
                        .cursor_col_resize()
                        .flex()
                        .items_center()
                        .justify_center()
                        .group("part-edge")
                        .child(
                            div()
                                .rounded(px(2.))
                                .w(px(3.))
                                .h(px(22.))
                                .bg(if held { theme.indicator_active } else { theme.text_muted })
                                .when(!held, |grip| {
                                    grip.opacity(0.).group_hover("page-row", |grip| grip.opacity(1.))
                                })
                                .group_hover("part-edge", |grip| grip.bg(theme.indicator_active)),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                keep_press(window, cx);
                                if !this.page.is_composing() {
                                    this.sizing_part = Some((block, start, span));
                                    cx.notify();
                                }
                            }),
                        ),
                )
            })
            .when(
                to == Some(Landing::Before(block))
                    || (self.pair(self.grid.row(block)).is_none()
                        && to == Some(Landing::Outside { block, after: false })),
                |row| row.child(line(false)),
            )
            .when(
                to == Some(Landing::After(block))
                    || (self.pair(self.grid.row(block)).is_none()
                        && to == Some(Landing::Outside { block, after: true })),
                |row| row.child(line(true)),
            )
            .when_some(to, |row, to| {
                if let Landing::Beside {
                    block: target,
                    right: side,
                } = to
                    && target == block
                {
                    let half = (frame.width - SEAM) / 2.;
                    row.child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .w(half)
                            .rounded(px(4.))
                            .bg(theme.indicator_active.opacity(0.12))
                            .map(|area| if side { area.right(right) } else { area.left(left) }),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .w(px(3.))
                            .rounded(px(2.))
                            .bg(theme.indicator_active)
                            .map(|bar| if side { bar.right(right) } else { bar.left(left) }),
                    )
                } else {
                    row
                }
            })
            .into_any_element()
    }

    fn render_box(&self, block: usize, done: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .flex_none()
            .size(px(16.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .border_1()
            .border_color(if done { theme.accent } else { theme.text_muted })
            .when(done, |of| {
                of.bg(theme.accent).child(
                    Icon::new(IconName::Check)
                        .size(px(12.))
                        .stroke_width(3.)
                        .color(theme.bg),
                )
            })
            .when(!self.read_only, |of| {
                of.cursor_pointer().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        keep_press(window, cx);
                        this.change(cx, |page| page.toggle_done(block));
                    }),
                )
            })
    }

    fn empty_image(&self, block: usize, size: gpui::Size<Pixels>, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let words = PageWords::get(cx);
        let label = if self.read_only {
            words.image.clone()
        } else {
            words.insert_image.clone()
        };
        div()
            .id(("empty-image", block))
            .w(size.width)
            .h(size.height)
            .overflow_hidden()
            .rounded(px(6.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface_raised)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(7.))
            .text_size(px(13.))
            .text_color(theme.text_secondary)
            .child(Icon::new(IconName::Image).size(px(24.)).color(theme.text_secondary))
            .when(size.width > px(128.) && size.height > px(68.), |slot| slot.child(label))
            .when(!self.read_only, |slot| {
                slot.cursor_pointer()
                    .hover(|slot| slot.bg(theme.surface_hover).border_color(theme.text_muted))
                    .on_mouse_down(MouseButton::Left, |_, window, cx| keep_press(window, cx))
                    .on_click(cx.listener(move |this, _, window, cx| this.ask_for_image(block, window, cx)))
            })
            .into_any_element()
    }

    fn render_add(&self, block: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        div()
            .w(px(20.))
            .h(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .cursor_pointer()
            .hover(|b| b.bg(theme.surface_hover))
            .child(Icon::new(IconName::Plus).size(px(16.)).color(theme.text_muted))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    keep_press(window, cx);
                    if this.page.is_composing() {
                        return;
                    }
                    this.focus(window, cx);
                    if this.page.commands {
                        this.slash = None;
                        this.change(cx, |page| page.insert_after(block, super::Block::default()));
                    } else {
                        this.act(cx, |page| {
                            page.select(super::page::Pos::start_of(page.blocks(), block), false)
                        });
                        this.menu = Some((event.position, Menu::Add { block, expanded: false }));
                    }
                    cx.notify();
                }),
            )
    }

    fn insertions(&self, block: usize, expanded: bool, cx: &Context<Self>) -> Vec<Choice> {
        choices(
            &PageWords::get(cx),
            self.page.blocks()[block].column.is_some(),
            expanded,
        )
    }

    fn add_menu(&self, position: Point<Pixels>, block: usize, expanded: bool, cx: &mut Context<Self>) -> PopupMenu {
        let choices = self.insertions(block, expanded, cx);
        let editor = cx.weak_entity();
        // A new popup takes keyboard focus again after the short menu closes.
        let id = if expanded { "add-all-blocks" } else { "add-block" };
        PopupMenu::new(id, position + point(-px(8.), px(15.)))
            .max_height(menu_height(choices.len()))
            .items(choices.into_iter().map(|choice| {
                let editor = editor.clone();
                PopupMenuItem::new(choice.label)
                    .icon(Icon::new(choice.icon))
                    .on_select(move |_, cx| {
                        editor
                            .update(cx, |this, cx| {
                                if let Some(action) = &choice.action {
                                    this.change(cx, |page| page.insert_choice(block, action.clone()));
                                } else {
                                    this.menu = Some((position, Menu::Add { block, expanded: true }));
                                    cx.notify();
                                }
                            })
                            .ok();
                    })
            }))
    }

    /// The handle of a row, which shows while the pointer is on the row.
    fn render_grip(&self, block: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let hover = theme.surface_hover;
        div()
            .w(px(20.))
            .h(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .cursor(CursorStyle::OpenHand)
            .hover(|grip| grip.bg(hover))
            .child(Icon::new(IconName::GripVertical).size(px(16.)).color(theme.text_muted))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    keep_press(window, cx);
                    if this.page.is_composing() {
                        return;
                    }
                    window.focus(&this.focus, cx);
                    this.pointer = event.position;
                    let rows = this.page.rows_with(block);
                    if rows.len() == 1 && this.page.head().block != block {
                        this.act(cx, |page| {
                            page.select(super::page::Pos::start_of(page.blocks(), block), false)
                        });
                    }
                    this.grip = Some(Grip {
                        rows,
                        from: event.position,
                        to: None,
                    });
                    cx.notify();
                }),
            )
    }

    /// Notes where something that floats over the page is, so that a press on it does not take the focus.
    fn note_floating(&self) -> impl IntoElement + use<> {
        let floating = self.floating.clone();
        canvas(move |bounds, _, _| floating.set(bounds), |_, _, _, _| ())
            .absolute()
            .top_0()
            .left_0()
            .size_full()
    }

    /// The band of looks over what is selected.
    fn render_band(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.shows_selection
            || self.read_only
            || self.menu.is_some()
            || self.selecting.is_some()
            || self.grip.is_some()
            || self.page.is_composing()
            || !self.page.has_selected_text()
        {
            return None;
        }
        let (start, end) = self.page.selection().ordered();
        let view = self.list.viewport_bounds();
        let (at, line_height) = self.below(start).or_else(|| self.below(self.page.head()))?;
        let top = at.y - line_height;
        let position = if top - px(44.) >= view.top() {
            point(at.x, top - px(6.))
        } else {
            // No room above: under the end of it.
            self.below(end).map_or(at, |(at, _)| at) + point(px(0.), px(6.))
        };
        let above = position.y < top;
        let theme = cx.theme().clone();
        let button = |id: &'static str, icon: IconName, on: bool, color: Hsla| {
            div()
                .id(id)
                .size(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .when(on, |button| button.bg(theme.surface_hover))
                .hover(|button| button.bg(theme.surface_hover))
                .child(Icon::new(icon).size(px(15.)).color(color))
        };
        let look = |id, icon, style: LineStyle, cx: &mut Context<Self>| {
            let on = self.page.is_styled(&style);
            let color = if on { theme.text_primary } else { theme.text_secondary };
            button(id, icon, on, color).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    keep_press(window, cx);
                    this.change(cx, |page| page.toggle_style(&style));
                }),
            )
        };
        let linked = self.page.is_linked();
        let link_color = if linked {
            theme.text_primary
        } else {
            theme.text_secondary
        };
        let block = start.block;
        let style = (start.block == end.block
            && matches!(self.blocks()[block].kind, BlockKind::Text | BlockKind::Heading(_)))
        .then(|| {
            let words = PageWords::get(cx);
            let label = match self.blocks()[block].kind {
                BlockKind::Heading(1) => words.heading_1,
                BlockKind::Heading(2) => words.heading_2,
                BlockKind::Heading(3) => words.heading_3,
                BlockKind::Heading(n) => format!("{} {n}", words.heading).into(),
                _ => words.heading,
            };
            div()
                .id("heading")
                .h(px(28.))
                .px(px(6.))
                .flex()
                .items_center()
                .gap(px(4.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_color(theme.text_secondary)
                .hover(|b| b.bg(theme.surface_hover))
                .child(label)
                .child(Icon::new(IconName::ChevronDown).size(px(13.)).color(theme.text_muted))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        keep_press(window, cx);
                        this.coloring = false;
                        this.menu = Some((event.position, Menu::TextStyle(block)));
                        cx.notify();
                    }),
                )
        });
        let band = div()
            .flex()
            .gap(px(2.))
            .child(look("bold", IconName::Bold, LineStyle::Bold, cx))
            .child(look(
                "strikethrough",
                IconName::Strikethrough,
                LineStyle::Strikethrough,
                cx,
            ))
            .child(
                button("color", IconName::Baseline, self.coloring, theme.text_secondary).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        keep_press(window, cx);
                        this.coloring = !this.coloring;
                        cx.notify();
                    }),
                ),
            )
            .child(button("link", IconName::Link, linked, link_color).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    keep_press(window, cx);
                    if linked {
                        this.change(cx, |page| page.clear_link());
                    } else {
                        this.linking = true;
                        cx.emit(PageEditorEvent::PickLink);
                    }
                }),
            ))
            .children(style);
        let colors = self.coloring.then(|| {
            let choices = std::iter::once(None).chain(LineColor::ALL.map(Some));
            div().flex().gap(px(2.)).children(choices.map(|color| {
                let on = color.is_some_and(|color| self.page.is_styled(&LineStyle::Color(color)));
                let drawn = color.map_or(theme.text_primary, |color| color.hsla(&theme));
                button("swatch", IconName::Type, on, drawn)
                    .id(("swatch", color.map_or(0, |color| color as usize + 1)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            keep_press(window, cx);
                            this.change(cx, |page| match color {
                                Some(color) => page.toggle_style(&LineStyle::Color(color)),
                                None => page.clear_color(),
                            });
                        }),
                    )
            }))
        });
        let card = card(&theme)
            .relative()
            .gap(px(2.))
            .cursor(CursorStyle::Arrow)
            .on_mouse_down(MouseButton::Left, |_, window, cx| keep_press(window, cx))
            .children(colors)
            .child(band)
            .child(self.note_floating());
        let place = anchored()
            .position(position)
            .anchor(if above { Anchor::BottomLeft } else { Anchor::TopLeft })
            .snap_to_window_with_margin(MARGIN);
        Some(deferred(place.child(card)).with_priority(1).into_any_element())
    }

    /// What can be put in that what was written after the slash looks for.
    fn slash_choices(&self, cx: &Context<Self>) -> Vec<Choice> {
        let Some(slash) = &self.slash else {
            return Vec::new();
        };
        let text = self.page.text_of(slash.block, Field::Text);
        let query = &text[slash.start..self.page.head().offset];
        let mut query = query.chars();
        query.next();
        let query = query.as_str();
        let mut choices = self.insertions(slash.block, slash.expanded || !query.is_empty(), cx);
        if !query.is_empty() {
            choices.retain(|choice| choice.is_found_by(query));
            // Keep explicit shortcuts such as /h2 without showing every size for /heading.
            if choices.is_empty() {
                choices.extend(
                    text_styles(&PageWords::get(cx), self.page.commands)
                        .into_iter()
                        .filter(|choice| choice.is_found_by(query)),
                );
            }
        }
        choices
    }

    /// A key while the list of what can be put in is open. Gives whether it took it.
    pub(super) fn on_slash_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.markdown.is_some() {
            return self.live_key(key, cx);
        }
        let count = self.slash_choices(cx).len();
        let Some(slash) = self.slash.as_mut().filter(|_| count > 0) else {
            return false;
        };
        let current = slash.current.min(count - 1);
        match key {
            "up" => slash.current = (current + count - 1) % count,
            "down" => slash.current = (current + 1) % count,
            "enter" => self.choose(current, window, cx),
            "escape" => self.slash = None,
            _ => return false,
        }
        if let Some(slash) = &self.slash {
            slash.scroll.scroll_to_item(slash.current);
        }
        cx.notify();
        true
    }

    fn choose(&mut self, index: usize, _: &mut Window, cx: &mut Context<Self>) {
        let mut choices = self.slash_choices(cx);
        if index >= choices.len() || self.page.is_composing() {
            return;
        }
        let Some(action) = choices.swap_remove(index).action else {
            if let Some(slash) = &mut self.slash {
                slash.expanded = true;
                slash.current = index;
                slash.scroll.scroll_to_item(index);
                cx.notify();
            }
            return;
        };
        let Some(Slash { block, start, .. }) = self.slash.take() else {
            return;
        };
        let written = start..self.page.head().offset;
        self.change(cx, |page| {
            page.take_back(written);
            page.insert_choice(block, action);
        });
    }

    fn render_slash(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let slash = self.slash.as_ref()?;
        if let Some(labels) = &self.markdown {
            return self.live_menu(labels, slash, window, cx);
        }
        let choices = self.slash_choices(cx);
        if choices.is_empty() || !self.focus.is_focused(window) {
            return None;
        }
        let (at, line_height) = self.below(super::page::Pos::text(slash.block, slash.start))?;
        let theme = cx.theme().clone();
        let current = slash.current.min(choices.len() - 1);
        // Keep the slash visible. Near the middle, the whole list can fit beside the query.
        let height = menu_height(choices.len());
        let viewport = window.viewport_size();
        let below = viewport.height - at.y - MARGIN - px(4.);
        let above = at.y - line_height - MARGIN - px(4.);
        let full = viewport.height - MARGIN * 2.;
        let end = self.below(self.page.head()).map_or(at, |(end, _)| end);
        let right = at.x.max(end.x) + px(12.);
        let left = at.x.min(end.x) - px(12.);
        let beside = height > below.max(above) && height <= full;
        let width = px(180.);
        let (position, anchor, available) = if beside && right + width + MARGIN <= viewport.width {
            (point(right, at.y - line_height), Anchor::TopLeft, full)
        } else if beside && left >= width + MARGIN {
            (point(left, at.y - line_height), Anchor::TopRight, full)
        } else if height > below && above > below {
            (at - point(px(0.), line_height + px(4.)), Anchor::BottomLeft, above)
        } else {
            (at + point(px(0.), px(4.)), Anchor::TopLeft, below)
        };
        let rows = choices.into_iter().enumerate().map(|(index, choice)| {
            PopupMenuItem::new(choice.label)
                .icon(Icon::new(choice.icon))
                .row(("choice", index), index == current, &theme)
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    if let Some(slash) = this.slash.as_mut().filter(|slash| slash.current != index) {
                        slash.current = index;
                        cx.notify();
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        keep_press(window, cx);
                        this.choose(index, window, cx);
                    }),
                )
        });
        let card = card(&theme).relative().min_w(width).child(
            div()
                .id("choices")
                .flex()
                .flex_col()
                .max_h((available - px(10.)).max(px(30.)))
                .overflow_y_scroll()
                .track_scroll(&slash.scroll)
                .children(rows),
        );
        let place = anchored()
            .position(position)
            .anchor(anchor)
            .snap_to_window_with_margin(MARGIN);
        let card = card.cursor(CursorStyle::Arrow).child(self.note_floating());
        Some(deferred(place.child(card)).with_priority(1).into_any_element())
    }

    fn render_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (position, menu) = self.menu.as_ref()?;
        let closed = cx.weak_entity();
        let on_close = move |_: &mut Window, cx: &mut gpui::App| {
            closed
                .update(cx, |this, cx| {
                    this.menu = None;
                    cx.notify();
                })
                .ok();
        };
        match menu {
            Menu::Add { block, expanded } => Some(
                self.add_menu(*position, *block, *expanded, cx)
                    .on_close(on_close)
                    .into_any_element(),
            ),
            Menu::Text => {
                let selected = !self.page.selection().is_empty();
                let editable = !self.read_only && !self.page.is_composing();
                let enabled = |action| match action {
                    TextMenuAction::Cut => selected && editable,
                    TextMenuAction::Copy => selected,
                    TextMenuAction::Paste => editable,
                    TextMenuAction::SelectAll => true,
                };
                let chosen = cx.weak_entity();
                let on_select = move |action, window: &mut Window, cx: &mut gpui::App| {
                    chosen
                        .update(cx, |this, cx| this.choose_from_text_menu(action, window, cx))
                        .ok();
                };
                Some(text_menu(*position, Vec::new(), enabled, on_select, on_close, cx))
            }
            Menu::TextStyle(block) => {
                let items = self.kind_items(
                    *block..*block + 1,
                    text_styles(&PageWords::get(cx), self.page.commands),
                    cx,
                );
                Some(
                    PopupMenu::new("text-style", *position)
                        .items(items)
                        .on_close(on_close)
                        .into_any_element(),
                )
            }
            Menu::Rows(rows) => Some(
                self.render_rows_menu(*position, rows.clone(), cx)
                    .on_close(on_close)
                    .into_any_element(),
            ),
        }
    }

    fn kind_items(
        &self,
        rows: Range<usize>,
        styles: impl IntoIterator<Item = Choice>,
        cx: &Context<Self>,
    ) -> Vec<PopupMenuItem> {
        let blocks = &self.blocks()[rows.clone()];
        styles
            .into_iter()
            .filter_map(|choice| {
                let Some(Insert::Block(kind)) = choice.action else {
                    return None;
                };
                if !kind.is_plain() {
                    return None;
                }
                let checked = blocks.len() == 1
                    && (blocks[0].kind == kind
                        || matches!((&blocks[0].kind, &kind), (BlockKind::Todo(_), BlockKind::Todo(_))));
                let (editor, rows) = (cx.weak_entity(), rows.clone());
                Some(
                    PopupMenuItem::new(choice.label)
                        .icon(Icon::new(choice.icon))
                        .checked(checked)
                        .on_select(move |_, cx| {
                            if !checked {
                                editor
                                    .update(cx, |this, cx| {
                                        this.change(cx, |page| page.set_kind(rows.clone(), &kind))
                                    })
                                    .ok();
                            }
                        }),
                )
            })
            .collect()
    }

    fn render_rows_menu(&self, position: Point<Pixels>, rows: Range<usize>, cx: &mut Context<Self>) -> PopupMenu {
        let words = PageWords::get(cx);
        let blocks = &self.blocks()[rows.clone()];
        let editor = cx.weak_entity();
        type Act = Box<dyn Fn(&mut super::page::Page, Range<usize>)>;
        let item = |label: &gpui::SharedString, act: Act| {
            let (editor, rows) = (editor.clone(), rows.clone());
            PopupMenuItem::new(label.clone()).on_select(move |_, cx| {
                editor
                    .update(cx, |this, cx| this.change(cx, |page| act(page, rows.clone())))
                    .ok();
            })
        };
        let mut menu = PopupMenu::new("page-rows", position);
        if self.markdown.is_none()
            && blocks.len() == 1
            && blocks[0].column.is_none()
            && matches!(blocks[0].kind, BlockKind::Property { .. } | BlockKind::Image { .. })
        {
            menu = menu
                .items(words.widths.iter().enumerate().map(|(i, label)| {
                    let span = (i + 1) as u8;
                    item(label, Box::new(move |page, rows| page.set_span(rows, span)))
                        .checked(blocks[0].grid_span() == span)
                }))
                .separator();
        }
        let layout = if self.markdown.is_some() || (blocks.len() == 1 && blocks[0].is_property()) {
            None
        } else if blocks.len() == 1 && (blocks[0].column.is_some() || blocks[0].span > 0) {
            Some(
                item(
                    &words.flatten,
                    Box::new(|page, rows| page.layout_columns(rows.start, None)),
                )
                .icon(Icon::new(IconName::ArrowDown)),
            )
        } else if blocks.len() == 1 {
            Some(
                item(&words.add_column, Box::new(|page, rows| page.add_column(rows.start)))
                    .icon(Icon::new(IconName::Columns2)),
            )
        } else {
            None
        };
        if blocks.iter().any(|block| block.kind.flows()) {
            let styles = text_styles(&words, self.page.commands).into_iter().chain(
                choices(&words, false, true)
                    .into_iter()
                    .filter(|choice| !matches!(choice.action, Some(Insert::Block(BlockKind::Heading(_))))),
            );
            let kinds = self.kind_items(rows.clone(), styles, cx);
            let turn = PopupMenuItem::new(words.turn_into.clone()).icon(Icon::new(IconName::RefreshCw));
            menu = menu.item(turn.submenu(kinds));
        }
        if let (1, BlockKind::Table { .. }) = (blocks.len(), &blocks[0].kind) {
            let block = rows.start;
            let edits = [
                (&words.row_above, IconName::ArrowUp, TableEdit::RowAbove),
                (&words.row_below, IconName::ArrowDown, TableEdit::RowBelow),
                (&words.column_left, IconName::ArrowLeft, TableEdit::ColumnLeft),
                (&words.column_right, IconName::ArrowRight, TableEdit::ColumnRight),
                (&words.delete_row, IconName::Minus, TableEdit::DeleteRow),
                (&words.delete_column, IconName::Minus, TableEdit::DeleteColumn),
            ];
            menu = menu
                .items(edits.map(|(label, icon, edit)| {
                    item(label, Box::new(move |page, _| page.edit_table(block, edit)))
                        .icon(Icon::new(icon))
                        .disabled(!self.page.can_edit_table(block, edit))
                }))
                .separator();
        }
        if self.hint_editing && self.page.can_hide_text(&rows) {
            menu = menu.item(
                item(&words.text_to_hint, Box::new(|page, rows| page.hide_text(rows)))
                    .icon(Icon::new(IconName::EyeOff)),
            );
        }
        if self.hint_editing && self.page.can_show_hint(&rows) {
            menu = menu.item(
                item(&words.hint_to_text, Box::new(|page, rows| page.show_hint(rows))).icon(Icon::new(IconName::Eye)),
            );
        }
        let same_column = |index: usize| {
            self.page
                .blocks()
                .get(index)
                .is_some_and(|b| b.column == blocks[0].column)
        };
        let single_column = blocks.iter().all(|b| b.column == blocks[0].column);
        menu.items(layout)
            .item(
                item(
                    &words.move_before,
                    Box::new(|page, rows| {
                        if let Some(to) = rows.start.checked_sub(1) {
                            page.move_rows(rows, to);
                        }
                    }),
                )
                .icon(Icon::new(IconName::ArrowUp))
                .disabled(!single_column || !rows.start.checked_sub(1).is_some_and(same_column)),
            )
            .item(
                item(
                    &words.move_after,
                    Box::new(|page, rows| {
                        let to = rows.end + 1;
                        if to <= page.blocks().len() {
                            page.move_rows(rows, to);
                        }
                    }),
                )
                .icon(Icon::new(IconName::ArrowDown))
                .disabled(!single_column || !same_column(rows.end)),
            )
            .separator()
            .item(item(&words.duplicate, Box::new(|page, rows| page.duplicate(rows))).icon(Icon::new(IconName::Copy)))
            .item(item(&words.delete, Box::new(|page, rows| page.delete_rows(rows))).icon(Icon::new(IconName::Trash2)))
    }
}

/// Keeps a press from the page under a button, and the focus where it is.
fn keep_press(window: &mut Window, cx: &mut gpui::App) {
    window.prevent_default();
    cx.stop_propagation();
}
