//! What the platform's IME writes in a [`PageEditor`], and the keys and the mouse.
//!
//! The IME knows one text at a time: the one it composes in, or the one the cursor is in. Its offsets are UTF-16 units
//! of that text.

use std::ops::Range;

use gpui::{
    Bounds, ClipboardItem, ClipboardKind, Context, EntityInputHandler, Global, KeyDownEvent, Modifiers, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, UTF16Selection, Window, point, px,
};

use crate::text_input::TextMenuAction;
use crate::text_input::buffer::from_utf16;

use super::content::{Block, BlockKind, Field, LineStyle, snap};
use super::grid::{Landing, SEAM};
use super::page::{Pos, Reach};
use super::{Grip, Menu, PageEditor, PageEditorEvent, markdown};

/// What was copied last from a page, to be pasted as it was: its text has not all of it.
struct Copied {
    text: String,
    blocks: Vec<Block>,
}

impl Global for Copied {}

fn to_utf16(text: &str, range: &Range<usize>) -> Range<usize> {
    let start = text[..range.start].encode_utf16().count();
    start..start + text[range.clone()].encode_utf16().count()
}

impl PageEditor {
    fn ime_text(&self) -> &str {
        let (block, field) = self.page.ime_field();
        self.page.text_of(block, field)
    }

    fn ime_range(&self, range_utf16: &Range<usize>) -> Range<usize> {
        let text = self.ime_text();
        let (start, end) = (from_utf16(text, range_utf16.start), from_utf16(text, range_utf16.end));
        start.min(end)..start.max(end)
    }

    pub(super) fn paste_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let blocks = match cx.try_global::<Copied>() {
            Some(copied) if copied.text == text => copied.blocks.clone(),
            _ => markdown::read(text),
        };
        self.act(cx, |page| page.paste(blocks));
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let blocks = self.page.selected_blocks();
        if blocks.is_empty() {
            return;
        }
        let text = markdown::write(&blocks);
        cx.write_clipboard(ClipboardKind::Standard, ClipboardItem::new_string(text.clone()));
        cx.set_global(Copied { text, blocks });
    }

    fn cut(&mut self, cx: &mut Context<Self>) {
        self.copy(cx);
        self.act(cx, |page| {
            page.delete_selection();
        });
    }

    pub(super) fn choose_from_text_menu(
        &mut self,
        action: TextMenuAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            TextMenuAction::Cut => self.cut(cx),
            TextMenuAction::Copy => self.copy(cx),
            TextMenuAction::SelectAll => self.act(cx, |page| page.select_all()),
            TextMenuAction::Paste => {
                if let Some(item) = cx.read_clipboard(ClipboardKind::Standard) {
                    return self.paste(item, window, cx);
                }
                // A browser gives the clipboard later, and may ask the user first. It must be asked now, while the
                // press lasts.
                let read = cx.read_clipboard_async(ClipboardKind::Standard);
                self.pasting = true;
                cx.spawn_in(window, async move |this, cx| {
                    let item = read.await;
                    this.update_in(cx, |this, window, cx| {
                        this.pasting = false;
                        if let Ok(Some(item)) = item {
                            this.paste(item, window, cx);
                        }
                        this.tell_blur(window, cx);
                    })
                    .ok();
                })
                .detach();
            }
        }
    }

    pub(super) fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.preview.is_some() || self.crop.is_some() {
            return;
        }
        let keystroke = &event.keystroke;
        let key = keystroke.key.as_str();
        let modifiers = keystroke.modifiers;
        let shift = modifiers.shift;
        let secondary = modifiers.secondary(cx) && !modifiers.alt;
        let plain = !modifiers.modified();
        let plain_or_shift = !(Modifiers {
            shift: false,
            ..modifiers
        })
        .modified();
        let mac = cx.platform_info().is_mac();
        let by_word = if mac {
            modifiers.alt && !modifiers.control && !modifiers.platform
        } else {
            modifiers.control && !modifiers.alt
        };
        let by_line = mac && modifiers.platform && !modifiers.alt && !modifiers.control;
        let reach = if by_line {
            Reach::Line
        } else if by_word {
            Reach::Word
        } else {
            Reach::Character
        };

        // While the IME composes, these keys are its own: Enter commits, the arrows pick a candidate. An edit by any
        // other key would take the text from under it.
        if self.page.is_composing()
            && (secondary
                || matches!(
                    key,
                    "enter"
                        | "escape"
                        | "tab"
                        | "up"
                        | "down"
                        | "left"
                        | "right"
                        | "home"
                        | "end"
                        | "backspace"
                        | "delete"
                ))
        {
            return;
        }
        if (plain || (plain_or_shift && key == "tab" && self.page.commands))
            && self.on_slash_key(if key == "tab" && shift { "up" } else { key }, window, cx)
        {
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        let image_key = modifiers.alt && !modifiers.control && !modifiers.platform;
        if image_key && matches!(key, "+" | "=" | "-" | "0") && self.resize_picture_key(key, cx) {
            cx.stop_propagation();
            window.prevent_default();
            return;
        }
        if image_key
            && key == "enter"
            && self.picture.is_some()
            && let BlockKind::Image { key } = &self.page.blocks()[self.page.head().block].kind
            && !self.page.is_empty_image(self.page.head().block)
        {
            if shift {
                self.ask_for_image(self.page.head().block, window, cx);
            } else {
                self.preview = Some(key.clone());
            }
            window.prevent_default();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let edits = matches!(key, "enter" | "backspace" | "delete")
            || (secondary && matches!(key, "x" | "v" | "z" | "y" | "b" | "i"));
        if self.read_only && edits {
            return;
        }
        let block_shortcut = self.page.commands
            && !self.read_only
            && (modifiers.control || modifiers.platform)
            && (shift || modifiers.alt);
        match key {
            "up" | "down" if block_shortcut => {
                self.change(cx, |page| {
                    let rows = page.rows_with(page.head().block);
                    let up = key == "up";
                    let next = if up { rows.start.checked_sub(1) } else { Some(rows.end) };
                    if let Some(other) = next.and_then(|at| page.blocks().get(at))
                        && page.blocks()[rows.clone()].iter().all(|b| b.column == other.column)
                    {
                        let to = if up { rows.start - 1 } else { rows.end + 1 };
                        page.move_rows(rows, to);
                    }
                });
            }
            "z" if secondary && shift => self.redo(cx),
            "z" if secondary => self.undo(cx),
            "y" if secondary && !mac && !shift => self.redo(cx),
            "enter" if (secondary || image_key) && self.page.is_empty_image(self.page.head().block) => {
                self.ask_for_image(self.page.head().block, window, cx);
            }
            "enter" if plain => self.act(cx, |page| page.enter()),
            // A row has no line breaks.
            "enter" if plain_or_shift => {}
            "backspace" => self.act(cx, |page| page.delete(false, reach)),
            "delete" => self.act(cx, |page| page.delete(true, reach)),
            "tab" if plain_or_shift => {
                let mut moved = false;
                // A row that can only be read is not indented, but the cells can be gone through.
                if !self.read_only || self.page.head().field != Field::Text {
                    let filling = !self.hint_editing && !self.read_only;
                    self.act(cx, |page| moved = (filling && page.tab_input(shift)) || page.tab(shift));
                }
                if !moved {
                    crate::focus::tab(event, window, cx);
                    return;
                }
            }
            "up" | "down" if by_line => {
                let up = key == "up";
                self.act(cx, |page| {
                    let head = page.head();
                    page.select_all();
                    let (start, end) = page.selection().ordered();
                    page.select(head, false);
                    page.select(if up { start } else { end }, shift);
                });
            }
            "up" | "down" if plain_or_shift => self.move_vertically(key == "up", shift, window, cx),
            "left" | "right" => self.act(cx, |page| {
                if !(plain && key == "right" && page.finish_style()) {
                    page.step(key == "right", reach, shift)
                }
            }),
            "home" | "end" => self.act(cx, |page| page.step(key == "end", Reach::Line, shift)),
            "a" if secondary => self.act(cx, |page| page.select_all()),
            "b" if secondary => self.act(cx, |page| page.toggle_style(&LineStyle::Bold)),
            "c" if secondary => self.copy(cx),
            "x" if secondary => self.cut(cx),
            "v" if secondary => {
                // A browser gives no clipboard here. Left alone, the key makes it paste through the platform's input
                // handler instead.
                let Some(text) = cx.read_clipboard(ClipboardKind::Standard).and_then(|item| item.text()) else {
                    return;
                };
                self.paste_text(&text, cx);
            }
            // A character typed: the platform gives it to the IME, or to `replace_text_in_range`.
            _ => return,
        }
        cx.stop_propagation();
    }

    /// One visual row up or down, into the text above or below at its edge, keeping the cursor's x.
    fn move_vertically(&mut self, up: bool, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        let head = self.page.head();
        let preferred = self.visual_row;
        let goal = self.goal_x;
        let Some(painted) = self.painted(head.block, head.field, window, cx) else {
            return;
        };
        let layout = &painted.layout;
        let (at, row) = layout.position_with_row(head.offset.saturating_sub(painted.look.hidden), preferred);
        let x = goal.unwrap_or(layout.origin.x + at.x);
        let edge = if up {
            row == 0
        } else {
            row + 1 >= layout.total_visual_lines()
        };
        let (pos, row) = if !edge {
            let row = if up { row - 1 } else { row + 1 };
            let (offset, row) = layout.offset_on_visual_row(x - layout.origin.x, row);
            (
                Pos {
                    offset: offset + painted.look.hidden,
                    ..head
                },
                Some(row),
            )
        } else if let Some((block, field)) = self.vertical_neighbour(head, up, extend, x) {
            let Some(painted) = self.painted(block, field, window, cx) else {
                return;
            };
            let layout = &painted.layout;
            let row = if up { usize::MAX } else { 0 };
            let (offset, row) = layout.offset_on_visual_row(x - layout.origin.x, row);
            (
                Pos {
                    block,
                    field,
                    offset: offset + painted.look.hidden,
                },
                Some(row),
            )
        } else {
            let end = self.page.text_of(head.block, head.field).len();
            let offset = if up { 0 } else { end };
            (Pos { offset, ..head }, None)
        };
        let pos = self.snapped(pos);
        self.act(cx, |page| page.select(pos, extend));
        self.visual_row = row;
        self.goal_x = Some(x);
    }

    /// The text above or below the one of `pos`, nearest to `x`.
    fn vertical_neighbour(&self, pos: Pos, up: bool, extend: bool, x: Pixels) -> Option<(usize, Field)> {
        let blocks = self.page.blocks();
        // What is selected leaves a table at once: it does not go from cell to cell.
        if let (Field::Cell(row, column), false) = (pos.field, extend) {
            let next = if up { row.checked_sub(1) } else { Some(row + 1) };
            let next = next.map(|row| Field::Cell(row, column));
            if let Some(next) = next.filter(|next| blocks[pos.block].has(*next)) {
                return Some((pos.block, next));
            }
        }
        if blocks[pos.block].grid_span() > 0 && matches!(blocks[pos.block].kind, BlockKind::Property { .. }) {
            match (up, pos.field) {
                (true, Field::Text) => return Some((pos.block, Field::Name)),
                (false, Field::Name) => return Some((pos.block, Field::Text)),
                _ => {}
            }
        }
        let current = self.grid.row(pos.block);
        let wrap = self.grid.wraps.get(&current).copied();
        let column = self.column_at_x(
            current,
            self.block_frame(pos.block)?.left,
            wrap.is_some_and(|at| pos.block >= at),
        );
        let block = if let Some(mid) = wrap
            && pos.block != self.grid.blocks(current).start
            && up == (pos.block >= mid)
        {
            self.column_at_x(current, x, !up).start
        } else if up && pos.block > column.start {
            pos.block - 1
        } else if !up && pos.block + 1 < column.end {
            pos.block + 1
        } else {
            let next = if up { current.checked_sub(1)? } else { current + 1 };
            if next >= self.list.item_count() {
                return None;
            }
            let range = self.column_at_x(next, x, up);
            if up { range.end - 1 } else { range.start }
        };
        let row = blocks.get(block)?;
        let field = match (&row.kind, pos.field) {
            (BlockKind::Property { .. }, _) if row.grid_span() > 0 => {
                if up {
                    Field::Text
                } else {
                    Field::Name
                }
            }
            (BlockKind::Property { .. }, Field::Name) => Field::Name,
            (BlockKind::Table { rows }, _) => {
                let frame = self.block_frame(block)?;
                let column = ((x - frame.left) / self.cell_width(block, &frame)).max(0.) as usize;
                let at = if up { rows.len() - 1 } else { 0 };
                Field::Cell(at, column.min(rows[0].len() - 1))
            }
            _ => Field::Text,
        };
        Some((block, field))
    }

    fn snapped(&self, pos: Pos) -> Pos {
        Pos {
            offset: snap(self.page.text_of(pos.block, pos.field), pos.offset),
            ..pos
        }
    }

    /// The rows in view, with where each is: without the room above the first and below the last, which are of them.
    pub(super) fn rows_in_view(&self) -> impl Iterator<Item = (usize, Bounds<Pixels>)> {
        let bottom = self.list.viewport_bounds().bottom();
        (self.list.logical_scroll_top().item_ix..self.list.item_count())
            .map_while(|block| {
                let mut bounds = self.list.bounds_for_item(block)?;
                let (above, below) = self.padding_of(block);
                bounds.origin.y += above;
                bounds.size.height -= above + below;
                Some((block, bounds))
            })
            .take_while(move |(_, bounds)| bounds.top() < bottom)
    }

    fn column_at_x(&self, row: usize, x: Pixels, lower: bool) -> Range<usize> {
        if let Some(pair) = self.pair(row)
            && let Some(frame) = &self.frame
        {
            return if x < frame.left + pair.width(frame.width) + SEAM / 2. {
                pair.left
            } else {
                pair.right
            };
        }
        let mut blocks = self.grid.blocks(row);
        if let Some(&mid) = self.grid.wraps.get(&row) {
            if lower {
                if self
                    .block_frame(mid)
                    .is_some_and(|frame| x < frame.left - super::grid::GAP / 2.)
                {
                    return blocks.start..blocks.start + 1;
                }
                blocks.start = mid;
            } else {
                blocks.end = mid;
            }
        }
        let block = blocks
            .clone()
            .rev()
            .find(|&index| {
                let Some(block) = self.page.blocks().get(index) else {
                    return false;
                };
                let left = super::grid::margins(block).0;
                self.block_frame(index)
                    .is_some_and(|frame| x >= frame.left - left - super::grid::GAP / 2.)
            })
            .unwrap_or(blocks.start);
        block..block + 1
    }

    fn block_at(&self, row: usize, at: Point<Pixels>) -> usize {
        let lower = self
            .grid
            .wraps
            .get(&row)
            .and_then(|mid| self.block_bounds.get(mid))
            .is_some_and(|bounds| at.y >= bounds.top());
        let mut column = self.column_at_x(row, at.x, lower);
        column
            .find(|i| self.block_bounds.get(i).is_some_and(|bounds| at.y < bounds.bottom()))
            .unwrap_or(column.end - 1)
    }

    fn landing(&self, at: Point<Pixels>) -> Option<Landing> {
        let (row, bounds) = self
            .rows_in_view()
            .find(|(_, bounds)| at.y < bounds.bottom())
            .or_else(|| self.rows_in_view().last())?;
        let block = self.block_at(row, at);
        let item = self.page.blocks().get(block)?;
        let frame = self.block_frame(block)?;
        let rect = self.block_bounds.get(&block).copied().unwrap_or(bounds);
        if item.column.is_some() && (at.y < bounds.top() + px(3.) || at.y > bounds.bottom() - px(3.)) {
            let after = at.y > bounds.center().y;
            let section = self.grid.blocks(row);
            return Some(Landing::Outside {
                block: if after { section.end - 1 } else { section.start },
                after,
            });
        }
        if item.grid_span() > 0 {
            return Some(if at.x < frame.left + frame.width / 2. {
                Landing::Before(block)
            } else {
                Landing::After(block)
            });
        }
        let x = at.x - frame.left;
        let edge = (frame.width * 0.18).min(px(95.));
        if !self.page.commands
            && item.column.is_none()
            && self.frame.as_ref()?.width >= super::grid::PAIR_MIN
            && at.y > rect.top() + px(3.)
            && at.y < rect.bottom() - px(3.)
            && x >= px(0.)
            && x <= frame.width
            && (x < edge || x > frame.width - edge)
            && !self.grip.as_ref()?.rows.contains(&block)
        {
            return Some(Landing::Beside { block, right: x > edge });
        }
        Some(if at.y < rect.center().y {
            Landing::Before(block)
        } else {
            Landing::After(block)
        })
    }

    /// The place closest to a point of the window, and the visual row it is on. Below all the rows, it is the end of the
    /// last.
    pub(super) fn place_at(&self, at: Point<Pixels>) -> Option<(Pos, Option<usize>)> {
        let (row, bounds) = self
            .rows_in_view()
            .find(|(_, bounds)| at.y < bounds.bottom())
            .or_else(|| self.rows_in_view().last())?;
        if at.y >= bounds.bottom() && row + 1 == self.list.item_count() {
            return Some((Pos::end_of(self.page.blocks(), self.page.blocks().len() - 1), None));
        }
        let block = self.block_at(row, at);
        let far = |bounds: Bounds<Pixels>| {
            let off = |at: Pixels, from: Pixels, to: Pixels| f32::from((from - at).max(at - to).max(px(0.)));
            (
                off(at.y, bounds.top(), bounds.bottom()),
                off(at.x, bounds.left(), bounds.right()),
            )
        };
        let item = &self.page.blocks()[block];
        let in_value = item.is_property()
            && self
                .painted
                .get(&(block, Field::Text))
                .is_some_and(|painted| at.y >= painted.bounds().top() - super::element::VALUE_TOP);
        let fields = item
            .fields()
            .into_iter()
            .filter(|field| !in_value || *field == Field::Text);
        let (field, painted) = fields
            .filter_map(|field| Some((field, self.painted.get(&(block, field))?)))
            .min_by(|(_, a), (_, b)| {
                far(a.bounds())
                    .partial_cmp(&far(b.bounds()))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })?;
        let (offset, row) = painted.layout.offset_and_row(at - painted.layout.origin);
        let offset = offset + painted.look.hidden;
        Some((self.snapped(Pos { block, field, offset }), Some(row)))
    }

    /// Where a place was last painted, if it is in view: the corner under it, and the height of its line.
    pub(super) fn below(&self, pos: Pos) -> Option<(Point<Pixels>, Pixels)> {
        let painted = self.painted.get(&(pos.block, pos.field))?;
        let layout = &painted.layout;
        let at = layout.origin
            + layout.position(pos.offset.saturating_sub(painted.look.hidden))
            + point(px(0.), layout.line_height);
        painted.placed.then_some((at, layout.line_height))
    }

    /// Where the link right under a point goes.
    fn link_at(&self, at: Point<Pixels>) -> Option<String> {
        let (pos, _) = self.place_at(at)?;
        let painted = self.painted.get(&(pos.block, pos.field))?;
        let line = painted.layout.lines.first().filter(|_| !painted.layout.placeholder)?;
        let index = line
            .index_for_position(at - painted.layout.origin, painted.layout.line_height)
            .ok()?;
        self.page.blocks()[pos.block]
            .line(pos.field)?
            .link_at(index + painted.look.hidden)
            .map(str::to_owned)
    }

    pub(super) fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A button in the editor took it.
        if window.default_prevented() {
            return;
        }
        self.slash = None;
        window.focus(&self.focus, cx);
        // A focusable parent would take the focus next.
        window.prevent_default();
        let Some((pos, row)) = self.place_at(event.position) else {
            return;
        };
        self.act(cx, |page| {
            let before = page.head();
            let mut pos = pos;
            if (before.block != pos.block || pos.offset > before.offset)
                && page.finish_style()
                && pos.is_in(before.block, before.field)
            {
                // The closing pair is gone. Positions after it keep their distance from the new end.
                pos.offset = page.head().offset + pos.offset.saturating_sub(before.offset + 2);
            }
            match event.click_count {
                2 => page.select_word(pos),
                count if count >= 3 => page.select_text(pos),
                _ => page.select(pos, event.modifiers.shift),
            }
        });
        if event.click_count == 1 {
            self.visual_row = row;
            self.pointer = event.position;
            self.selecting = Some(event.position);
            self.pressed_link = self.link_at(event.position).filter(|_| !event.modifiers.shift);
        }
    }

    /// The mouse moved anywhere in the window.
    pub(super) fn mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if let Some(crop) = &mut self.crop {
            if crop.drag_to(event) {
                cx.notify();
            }
            return;
        }
        if self.picture_drag.is_some() {
            self.drag_picture(event, cx);
            return;
        }
        if let Some((block, left, old)) = self.sizing_part
            && let Some(frame) = &self.frame
        {
            let width = frame.width;
            if event.pressed_button.is_none() {
                self.sizing_part = None;
            } else {
                let step = (width + super::grid::GAP) / 4.;
                let span = ((event.position.x - left + super::grid::GAP) / step)
                    .round()
                    .clamp(1., 4.) as u8;
                if span == old {
                    return;
                }
                self.sizing_part = Some((block, left, span));
            }
            self.layout_parts(width);
            cx.notify();
            return;
        }
        if let Some((row, old)) = self.resizing
            && let Some(frame) = &self.frame
        {
            if event.pressed_button.is_none() {
                self.resizing = None;
            } else {
                let room = frame.width - SEAM;
                if room < px(310.) {
                    return;
                }
                let x = (event.position.x - frame.left - (SEAM - super::element::GUTTER) / 2.)
                    .clamp(px(155.), room - px(155.));
                let split = (x / room * 100.).round() as u8;
                if split == old {
                    return;
                }
                self.resizing = Some((row, split));
            }
            self.list.remeasure_items(row..row + 1);
            cx.notify();
            return;
        }
        if self.selecting.is_none() && self.grip.is_none() {
            return;
        }
        if event.pressed_button.is_none() {
            // It was let go outside the window.
            self.selecting = None;
            self.grip = None;
            cx.notify();
            return;
        }
        self.pointer = event.position;
        self.drag(cx);
        // Start scrolling even when the selection already ends at the edge.
        let view = self.list.viewport_bounds();
        if self.pointer.y < view.top() || self.pointer.y > view.bottom() {
            cx.notify();
        }
    }

    /// Selects up to the pointer, or shows where the rows held would go.
    fn drag(&mut self, cx: &mut Context<Self>) {
        let at = self.pointer;
        let far = |from: Point<Pixels>| (at.x - from.x).abs().max((at.y - from.y).abs()) > px(4.);
        if let Some(from) = self.selecting {
            // A press on a link that does not hold still is not one on the link.
            if self.pressed_link.is_some() && !far(from) {
                return;
            }
            self.pressed_link = None;
            if let Some((pos, row)) = self.place_at(at)
                && pos != self.page.head()
            {
                self.act(cx, |page| page.select(pos, true));
                self.visual_row = row;
                // The page scrolls by where the pointer is.
                self.follow = false;
            }
        } else if self
            .grip
            .as_ref()
            .is_some_and(|grip| grip.to.is_some() || far(grip.from))
        {
            let to = self.landing(at);
            if let Some(grip) = &mut self.grip {
                grip.to = to;
            }
            cx.notify();
        }
    }

    /// While something is dragged past the top or the bottom, scrolls on that way.
    pub(super) fn scroll_by_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.list.viewport_bounds();
        let past = (self.pointer.y - view.bottom()).max(px(0.)) + (self.pointer.y - view.top()).min(px(0.));
        if past == px(0.) || (self.selecting.is_none() && self.grip.is_none()) {
            return;
        }
        self.list.scroll_by((past / 4.).clamp(px(-24.), px(24.)));
        cx.on_next_frame(window, |this, _, cx| {
            if this.selecting.is_some() || this.grip.is_some() {
                this.drag(cx);
                cx.notify();
            }
        });
    }

    /// The button went up anywhere in the window.
    pub(super) fn mouse_up(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        if let Some(crop) = &mut self.crop {
            crop.release();
            return;
        }
        if let Some(drag) = self.picture_drag.take() {
            self.change(cx, |page| page.replace_image(drag.block, &drag.key, drag.preview));
            self.follow = false;
            cx.notify();
            return;
        }
        if self.selecting.take().is_some() {
            if let Some(target) = self.pressed_link.take() {
                cx.emit(PageEditorEvent::OpenLink(target));
            }
            cx.notify();
        }
        if let Some((block, _, span)) = self.sizing_part.take() {
            if self.page.blocks()[block].grid_span() != span {
                self.change(cx, |page| page.set_span(block..block + 1, span));
            }
            cx.notify();
        }
        if let Some((row, split)) = self.resizing.take()
            && let Some(pair) = self.pair(row)
        {
            self.change(cx, |page| page.layout_columns(pair.left.start, Some(split)));
            cx.notify();
        }
        if let Some(Grip { rows, to, .. }) = self.grip.take() {
            match to {
                Some(to) => self.change(cx, |page| page.drop_rows(rows, to)),
                None => self.menu = Some((event.position, Menu::Rows(rows))),
            }
            cx.notify();
        }
    }

    pub(super) fn mouse_down_out(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Runs in the capture phase, before what was pressed takes the focus for itself. A press whose default is
        // prevented by then leaves the focus where it is, as in a browser; so does one on what floats over the page.
        let floating = self.floating.get().contains(&event.position);
        if !floating && !window.default_prevented() && self.focus.is_focused(window) {
            window.blur(cx);
        }
    }

    /// Opens the menu of the text where the right button went down. The cursor goes there too, unless that is on what is
    /// selected.
    pub(super) fn open_text_menu(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if window.default_prevented() {
            return;
        }
        window.focus(&self.focus, cx);
        if let Some((pos, row)) = self.place_at(event.position) {
            let on_selection = self.page.is_whole(pos.block)
                || self
                    .page
                    .selected_in(pos.block)
                    .iter()
                    .any(|(field, range)| *field == pos.field && (range.start..=range.end).contains(&pos.offset));
            if !on_selection {
                self.act(cx, |page| page.select(pos, false));
                self.visual_row = row;
            }
        }
        self.menu = Some((event.position, Menu::Text));
        // A parent would take the focus, or open a menu of its own.
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
}

impl EntityInputHandler for PageEditor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.ime_range(&range_utf16);
        let text = self.ime_text();
        *adjusted_range = Some(to_utf16(text, &range));
        Some(text[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let (block, field) = self.page.ime_field();
        let selection = self.page.selection();
        let range = if !selection.head.is_in(block, field) {
            // The cursor was put elsewhere while composing.
            let end = self.page.marked()?.end;
            end..end
        } else if selection.is_across() {
            selection.head.offset..selection.head.offset
        } else {
            let (start, end) = selection.ordered();
            start.offset..end.offset
        };
        Some(UTF16Selection {
            range: to_utf16(self.ime_text(), &range),
            reversed: !selection.is_across() && selection.head < selection.anchor,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        Some(to_utf16(self.ime_text(), &self.page.marked()?))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.commit(cx);
    }

    fn paste(&mut self, item: ClipboardItem, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = item.text() {
            self.paste_text(&text, cx);
        }
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A platform may give a key that nobody took as its character: Enter is not a text.
        if self.read_only || (!text.is_empty() && text.chars().all(char::is_control)) {
            return;
        }
        self.write(cx, |page| {
            let written = page.write(range_utf16, text);
            page.apply_mark(written.clone());
            written
        });
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only {
            return;
        }
        self.write(cx, |page| {
            page.compose(range_utf16, new_text, new_selected_range_utf16);
            page.marked().unwrap_or_default()
        });
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.ime_range(&range_utf16);
        let (block, field) = self.page.ime_field();
        let at_cursor = range.is_empty()
            && self.page.head()
                == Pos {
                    block,
                    field,
                    offset: range.start,
                };
        let preferred = at_cursor.then_some(self.visual_row).flatten();
        let painted = self.painted(block, field, window, cx)?;
        // A row that was not painted yet has no place. The last one known is near it, until the next paint.
        if painted.placed {
            self.ime_bounds = Some(painted.layout.bounds_for_range(range, preferred));
        }
        self.ime_bounds
    }

    fn character_index_for_point(&mut self, at: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let (pos, _) = self.place_at(at)?;
        let (block, field) = self.page.ime_field();
        pos.is_in(block, field)
            .then(|| to_utf16(self.ime_text(), &(0..pos.offset)).end)
    }

    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        !self.read_only
    }
}
