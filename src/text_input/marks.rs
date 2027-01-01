//! The ruby and the emphasis dots over the lines of a [`TextInput`](super::TextInput).

use std::ops::Range;

use gpui::{
    App, Bounds, Hsla, Pixels, Point, SharedString, TextAlign, TextRun, Window, WrappedLine, fill, point, px, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::ruby::Shown;

/// The size of ruby, to that of the text.
const RUBY: f32 = 0.5;
/// How wide a dot is, and how far above the letters its center is, to the size of the text.
const DOT: f32 = 0.2;
const ABOVE: f32 = 0.22;

/// A letter's row, and where it is in it.
type Cell = (Pixels, Range<Pixels>);

/// Paints the marks on the lines that are in view.
pub(super) fn paint(
    shown: &Shown,
    lines: &[WrappedLine],
    origin: Point<Pixels>,
    bounds: Bounds<Pixels>,
    color: Hsla,
    window: &mut Window,
    cx: &mut App,
) {
    let line_height = window.line_height();
    let font_size = window.text_style().font_size.to_pixels(window.rem_size());
    let mask = window.content_mask().bounds;
    let mut bases = shown.bases().peekable();
    let (mut start, mut y) = (0, origin.y);
    for line in lines {
        let end = start + line.len();
        let bottom = y + line_height * (line.wrap_boundaries().len() + 1) as f32;
        let seen = bottom >= mask.top() && y <= mask.bottom() + line_height;
        while let Some((base, reading)) = bases.next_if(|(base, _)| base.start < end) {
            if !seen {
                continue;
            }
            let word = &shown.text()[base.clone()];
            let cells = word.grapheme_indices(true).filter_map(|(at, letter)| {
                let from = base.start - start + at;
                let (top, across) = cell(line, from..from + letter.len(), line_height, font_size)?;
                let cell = (y + top, origin.x + across.start..origin.x + across.end);
                Some((cell, letter))
            });
            let cells: Vec<(Cell, &str)> = cells.collect();
            // The top of the letters, in a row.
            let gap = (line_height - font_size) / 2.;
            match reading {
                Some(reading) => {
                    let cells: Vec<Cell> = cells.into_iter().map(|(cell, _)| cell).collect();
                    let letters: Vec<&str> = reading.graphemes(true).collect();
                    let mut given = 0;
                    let mut passed = 0;
                    // A word that goes on in the next row has its part of the reading there.
                    for row in cells.chunk_by(|a, b| a.0 == b.0) {
                        passed += row.len();
                        let until = (letters.len() * passed).div_ceil(cells.len());
                        let across = row[0].1.start..row[row.len() - 1].1.end;
                        let part = &letters[given..until];
                        paint_reading(part, across, row[0].0 + gap, font_size, bounds, color, window, cx);
                        given = until;
                    }
                }
                None => {
                    for ((top, across), letter) in cells {
                        if letter.trim().is_empty() {
                            continue;
                        }
                        let width = font_size * DOT;
                        let middle = (across.start + across.end) / 2.;
                        let at = point(middle - width / 2., top + gap - font_size * ABOVE - width / 2.);
                        let dot = Bounds::new(at, size(width, width));
                        window.paint_quad(fill(dot, color).corner_radii(width / 2.));
                    }
                }
            }
        }
        start = end + 1;
        y = bottom;
    }
}

/// The row of a letter, from the top of its line, and where the letter is in it.
fn cell(line: &WrappedLine, at: Range<usize>, line_height: Pixels, font_size: Pixels) -> Option<Cell> {
    let from = line.position_for_index(at.start, line_height)?;
    let to = line.position_for_index(at.end, line_height)?;
    Some(if from.y == to.y {
        (from.y, from.x..to.x)
    } else if to.x > px(0.) {
        // A row's end and the next one's start are one offset: the letter is the first of the next row.
        (to.y, px(0.)..to.x)
    } else {
        (from.y, from.x..from.x + font_size)
    })
}

/// Paints a reading over `across`, its bottom at `bottom`: spread over a longer word, and out at both ends of a shorter
/// one.
#[expect(clippy::too_many_arguments)]
fn paint_reading(
    letters: &[&str],
    across: Range<Pixels>,
    bottom: Pixels,
    font_size: Pixels,
    bounds: Bounds<Pixels>,
    color: Hsla,
    window: &mut Window,
    cx: &mut App,
) {
    if letters.is_empty() {
        return;
    }
    let shape = |size: Pixels, window: &Window| {
        let shape = |letter: &&str| {
            let run = TextRun {
                len: letter.len(),
                font: window.text_style().font(),
                color,
                ..TextRun::default()
            };
            let letter = SharedString::from((*letter).to_owned());
            window.text_system().shape_line(letter, size, &[run], None)
        };
        letters.iter().map(shape).collect::<Vec<_>>()
    };
    let mut size = font_size * RUBY;
    let mut shaped = shape(size, window);
    let width = |shaped: &[gpui::ShapedLine]| shaped.iter().fold(px(0.), |sum, letter| sum + letter.width);
    let word = across.end - across.start;
    // It may reach half a letter over those at both sides. A longer one is made smaller.
    let most = word + font_size;
    if width(&shaped) > most {
        size *= most / width(&shaped);
        shaped = shape(size, window);
    }
    let long = width(&shaped);
    let spread = ((word - long) / letters.len() as f32).max(px(0.));
    let left = across.start + (word - long - spread * letters.len() as f32) / 2.;
    let mut x = left.min(bounds.right() - long).max(bounds.left()) + spread / 2.;
    for letter in shaped {
        letter
            .paint(point(x, bottom - size), size, TextAlign::Left, None, window, cx)
            .ok();
        x += letter.width + spread;
    }
}
