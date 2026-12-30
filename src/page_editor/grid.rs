//! Parts keep their order in the document. Only the list of visible rows groups them into columns.

use super::{Block, BlockKind, PageEditor, element::Frame};
use gpui::{Pixels, px};
use std::{collections::HashMap, ops::Range};

pub(super) const SEAM: Pixels = px(60.);
pub(super) const PAIR_MIN: Pixels = px(410.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Landing {
    Before(usize),
    After(usize),
    Beside { block: usize, right: bool },
    Outside { block: usize, after: bool },
}

/// The children of a section, flattened in reading order for selection, clipboard and history.
#[derive(Clone)]
pub(super) struct Pair {
    pub left: Range<usize>,
    pub right: Range<usize>,
    pub split: u8,
}

impl Pair {
    pub fn width(&self, available: Pixels) -> Pixels {
        let room = available - SEAM;
        (room * (self.split as f32 / 100.))
            .floor()
            .clamp(px(155.), room - px(155.))
    }
}

pub(super) const GAP: Pixels = px(10.);
pub(super) const LEFT: Pixels = super::element::GUTTER;
pub(super) const RIGHT: Pixels = px(10.);

/// No index is needed on a page of ordinary lines.
#[derive(Default)]
pub(super) struct Grid {
    columns: usize,
    /// Start of a second line of properties beside a leading image.
    pub wraps: HashMap<usize, usize>,
    preview: Option<(usize, u8)>,
    show_pairs: bool,
    rows: Vec<Range<usize>>,
    pairs: HashMap<usize, Pair>,
}

fn columns(width: Pixels) -> usize {
    if width >= px(600.) {
        4
    } else if width >= px(300.) {
        2
    } else {
        1
    }
}

impl Grid {
    #[cfg(test)]
    fn new(blocks: &[Block], width: Pixels) -> Self {
        Self::layout(blocks, width, None)
    }

    fn layout(blocks: &[Block], width: Pixels, preview: Option<(usize, u8)>) -> Self {
        let mut grid = Self {
            columns: columns(width),
            preview,
            show_pairs: width >= PAIR_MIN,
            ..Self::default()
        };
        if !blocks
            .iter()
            .any(|block| block.grid_span() > 0 || block.column.is_some())
        {
            return grid;
        }
        let mut index = 0;
        let capacity = grid.columns;
        let mut used = capacity;
        while index < blocks.len() {
            let block = &blocks[index];
            if let Some(col) = block.column
                && !col.right
                && grid.show_pairs
            {
                let mut middle = index + 1;
                let same = |at: usize, right| {
                    blocks
                        .get(at)
                        .and_then(|b| b.column)
                        .is_some_and(|c| c.group == col.group && c.right == right)
                };
                while same(middle, false) {
                    middle += 1;
                }
                let mut end = middle;
                while same(end, true) {
                    end += 1;
                }
                if middle < end {
                    grid.pairs.insert(
                        grid.rows.len(),
                        Pair {
                            left: index..middle,
                            right: middle..end,
                            split: col.split,
                        },
                    );
                    grid.rows.push(index..end);
                } else {
                    grid.rows.extend((index..end).map(|i| i..i + 1));
                }
                used = capacity;
                index = end;
                continue;
            }
            let span = grid.span(index, block);
            if used + span > capacity && span < capacity && matches!(block.kind, BlockKind::Image { .. }) {
                // Pack up to two lines of fields to the right of an image, leaving document order intact.
                let fill = |mut end: usize| {
                    let mut room = capacity - span;
                    while let Some(next) = blocks.get(end).filter(|b| b.is_property()) {
                        let size = grid.span(end, next);
                        if size > room {
                            break;
                        }
                        room -= size;
                        end += 1;
                    }
                    end
                };
                let middle = fill(index + 1);
                let end = fill(middle);
                if end > middle {
                    grid.wraps.insert(grid.rows.len(), middle);
                    grid.rows.push(index..end);
                    index = end;
                    used = capacity;
                    continue;
                }
            }
            if used + span > capacity {
                grid.rows.push(index..index + 1);
                used = span;
            } else if let Some(row) = grid.rows.last_mut() {
                row.end += 1;
                used += span;
            }
            index += 1;
        }
        grid
    }

    pub fn can_resize(&self) -> bool {
        self.columns == 4
    }

    fn span(&self, index: usize, block: &Block) -> usize {
        match self
            .preview
            .filter(|(at, _)| *at == index)
            .map_or_else(|| block.grid_span(), |(_, span)| span)
        {
            span @ 1..=4 => (span as usize * self.columns).div_ceil(4),
            _ => self.columns,
        }
    }

    pub fn active(&self) -> bool {
        !self.rows.is_empty()
    }

    pub fn blocks(&self, row: usize) -> Range<usize> {
        self.rows.get(row).cloned().unwrap_or(row..row + 1)
    }

    pub fn row(&self, block: usize) -> usize {
        if self.active() {
            self.rows.partition_point(|row| row.end <= block)
        } else {
            block
        }
    }

    /// Horizontal offset and width for a slot in the displayed row.
    fn slot(&self, blocks: &[Block], block: usize, width: Pixels) -> (Pixels, Pixels) {
        let start = self.blocks(self.row(block)).start;
        let wrap = self.wraps.get(&self.row(block)).copied().filter(|&at| at <= block);
        let before: usize = (start..block)
            .filter(|&i| i == start || i >= wrap.unwrap_or(start))
            .map(|i| self.span(i, &blocks[i]))
            .sum();
        let at = |i| ((width + GAP) * i as f32 / self.columns as f32).floor();
        let left = at(before);
        (left, at(before + self.span(block, &blocks[block])) - left - GAP)
    }
}

pub(super) fn margins(block: &Block) -> (Pixels, Pixels) {
    if block.is_tile() {
        (px(0.), px(0.))
    } else {
        (LEFT, RIGHT)
    }
}

impl PageEditor {
    pub(super) fn reflow(&mut self, width: Pixels, changed: bool) -> bool {
        if !changed && self.grid.columns == columns(width) && self.grid.show_pairs == (width >= PAIR_MIN) {
            return false;
        }
        self.sizing_part = None;
        self.layout_parts(width)
    }

    pub(super) fn layout_parts(&mut self, width: Pixels) -> bool {
        let preview = self.sizing_part.map(|(index, _, span)| (index, span));
        let grid = Grid::layout(self.page.blocks(), width, preview);
        self.resizing = None;
        let was_active = self.grid.active();
        let mut top = self.list.logical_scroll_top();
        let anchor = self.grid.blocks(top.item_ix).start;
        self.grid = grid;
        if !was_active && !self.grid.active() {
            return false;
        }
        let count = if self.grid.active() {
            self.grid.rows.len()
        } else {
            self.page.blocks().len()
        };
        self.list.reset_with_uniform_height(count, px(28.));
        top.item_ix = self.grid.row(anchor.min(self.page.blocks().len() - 1));
        self.list.scroll_to(top);
        self.painted.clear();
        true
    }

    pub(super) fn pair(&self, row: usize) -> Option<Pair> {
        let mut pair = self.grid.pairs.get(&row)?.clone();
        if let Some((at, split)) = self.resizing
            && at == row
        {
            pair.split = split;
        }
        Some(pair)
    }

    pub(super) fn block_frame(&self, block: usize) -> Option<Frame> {
        let mut frame = self.frame.clone()?;
        if let Some(pair) = self.pair(self.grid.row(block)) {
            let width = pair.width(frame.width);
            if pair.left.contains(&block) {
                frame.width = width;
            } else {
                frame.left += width + SEAM;
                frame.width -= width + SEAM;
            }
        } else if self.page.blocks().get(block)?.grid_span() > 0 {
            let (left, width) = self.grid.slot(self.page.blocks(), block, frame.width);
            let (leading, trailing) = margins(&self.page.blocks()[block]);
            frame.left += left + leading;
            frame.width = (width - leading - trailing).max(px(1.));
        }
        Some(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_shares_two_lines_with_fields_without_reordering_them() {
        let mut blocks = [1, 1, 1, 1, 1, 2, 1].map(|span| Block {
            span,
            ..Block::new(BlockKind::Property { name: "field".into() }, "")
        });
        blocks[0].kind = BlockKind::Image { key: String::new() };
        let wide = Grid::new(&blocks, px(720.));
        assert_eq!(wide.rows, [0..6, 6..7]);
        assert_eq!(wide.wraps.get(&0), Some(&4));
        assert_eq!(wide.slot(&blocks, 1, px(720.)), wide.slot(&blocks, 4, px(720.)));
        assert_eq!(wide.slot(&blocks, 5, px(720.)), (px(365.), px(355.)));
        let preview = Grid::layout(&blocks, px(720.), Some((1, 2)));
        assert_eq!(preview.wraps.get(&0), Some(&3));
        assert_eq!(blocks[1].span, 1);
        assert!(Grid::new(&blocks, px(260.)).wraps.is_empty());
    }

    #[test]
    fn parts_wrap_without_changing_their_saved_widths() {
        let blocks = [1, 1, 2, 0, 3, 1, 4, 2].map(|span| Block {
            span,
            ..Block::default()
        });
        let wide = Grid::new(&blocks, px(720.));
        assert_eq!(wide.rows, [0..3, 3..4, 4..6, 6..7, 7..8]);
        assert_eq!(wide.slot(&blocks, 2, px(720.)), (px(365.), px(355.)));
        let half = Grid::new(&blocks, px(340.));
        assert_eq!(half.rows, [0..2, 2..3, 3..4, 4..5, 5..6, 6..7, 7..8]);
        for (i, row) in half.rows.iter().enumerate() {
            for b in row.clone() {
                assert_eq!(half.row(b), i);
            }
        }
        assert_eq!(Grid::new(&blocks, px(250.)).rows.len(), blocks.len());
    }
}
