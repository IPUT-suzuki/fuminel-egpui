//! Parts keep their order in the document. Only the list of visible rows groups them into columns.

use super::{Block, PageEditor, element::Frame};
use gpui::{Pixels, px};
use std::ops::Range;

pub(super) const GAP: Pixels = px(10.);
pub(super) const LEFT: Pixels = px(24.);
pub(super) const RIGHT: Pixels = px(10.);

/// No index is needed on a page of ordinary lines.
#[derive(Default)]
pub(super) struct Grid {
    columns: usize,
    rows: Vec<Range<usize>>,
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
    fn new(blocks: &[Block], columns: usize) -> Self {
        let mut grid = Self {
            columns,
            rows: Vec::new(),
        };
        if !blocks.iter().any(|block| block.span > 0) {
            return grid;
        }
        let mut used = columns;
        for (index, block) in blocks.iter().enumerate() {
            let span = grid.span(block);
            if used + span > columns {
                grid.rows.push(index..index + 1);
                used = span;
            } else if let Some(row) = grid.rows.last_mut() {
                row.end += 1;
                used += span;
            }
        }
        grid
    }

    fn span(&self, block: &Block) -> usize {
        match block.span {
            1..=4 => (block.span as usize * self.columns).div_ceil(4),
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

    /// The offset and width of the card, including its padding.
    fn slot(&self, blocks: &[Block], block: usize, width: Pixels) -> (Pixels, Pixels) {
        let start = self.blocks(self.row(block)).start;
        let before: usize = blocks[start..block].iter().map(|b| self.span(b)).sum();
        let at = |i| ((width + GAP) * i as f32 / self.columns as f32).floor();
        let left = at(before);
        (left, at(before + self.span(&blocks[block])) - left - GAP)
    }
}

impl PageEditor {
    pub(super) fn reflow(&mut self, width: Pixels, changed: bool) -> bool {
        let columns = columns(width);
        if !changed && self.grid.columns == columns {
            return false;
        }
        let grid = Grid::new(self.page.blocks(), columns);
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

    pub(super) fn block_frame(&self, block: usize) -> Option<Frame> {
        let mut frame = self.frame.clone()?;
        if self.page.blocks().get(block)?.span > 0 {
            let (left, width) = self.grid.slot(self.page.blocks(), block, frame.width);
            frame.left += left + LEFT;
            frame.width = (width - LEFT - RIGHT).max(px(1.));
        }
        Some(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_wrap_without_changing_their_saved_widths() {
        let blocks = [1, 1, 2, 0, 3, 1, 4, 2].map(|span| Block {
            span,
            ..Block::default()
        });
        let wide = Grid::new(&blocks, columns(px(720.)));
        assert_eq!(wide.rows, [0..3, 3..4, 4..6, 6..7, 7..8]);
        assert_eq!(wide.slot(&blocks, 2, px(720.)), (px(365.), px(355.)));
        let half = Grid::new(&blocks, columns(px(340.)));
        assert_eq!(half.rows, [0..2, 2..3, 3..4, 4..5, 5..6, 6..7, 7..8]);
        for (i, row) in half.rows.iter().enumerate() {
            for b in row.clone() {
                assert_eq!(half.row(b), i);
            }
        }
        assert_eq!(Grid::new(&blocks, columns(px(250.))).rows.len(), blocks.len());
    }
}
