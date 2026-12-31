//! What a page is made of: rows of a kind each ([`Block`]), and the text in them with its looks ([`Line`]).

use std::ops::Range;

use gpui::Hsla;
use unicode_segmentation::GraphemeCursor;

use crate::tailwind;
use crate::theme::Theme;

/// Which side of a two-column section a block belongs to. Each side is an ordered list of blocks.
/// Membership is repeated on the rows so a document can save and sync them independently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageColumn {
    /// Local section identifier.
    pub group: u32,
    /// The second column, with the first one before it in reading order.
    pub right: bool,
    /// The share of space for the left column, in percent.
    pub split: u8,
}

/// A row of a page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Block {
    /// What the row is.
    pub kind: BlockKind,
    /// The width of a part, in quarters of the page. Zero uses the default for its kind.
    pub span: u8,
    /// A column of a section, or None for an independent line.
    pub column: Option<PageColumn>,
    /// How deep the row is indented. Only the rows of a list ([`BlockKind::is_list`]) are.
    pub depth: u8,
    /// The text of the row: the contents of a property, the caption of an image. A divider and a table have none.
    pub line: Line,
    /// Shown dimly while the row has no text.
    pub hint: String,
}

/// What a row of a page is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum BlockKind {
    /// Plain text.
    #[default]
    Text,
    /// A heading of level 1 to 3. Another number is drawn as the nearest of them.
    Heading(u8),
    /// An item of a list with bullets.
    Bullet,
    /// An item of a numbered list. The number is counted from the rows before it.
    Numbered,
    /// Something to do, and whether it is done.
    Todo(bool),
    /// A quotation.
    Quote,
    /// A line across the page.
    Divider,
    /// A name, dim at the left, and what it is at the right (the row's line).
    Property {
        /// The name, which can be edited too.
        name: String,
    },
    /// A table. Every row has as many cells as the first, which is the heading.
    Table {
        /// The rows, from the heading down.
        rows: Vec<Vec<Line>>,
    },
    /// An image, drawn by [`PageEditor::image`](super::PageEditor::image).
    Image {
        /// What the owner knows the image by. An empty key or a configured frame suffix reserves a place for an image.
        key: String,
    },
}

impl BlockKind {
    /// Whether a row of this kind can be indented.
    pub fn is_list(&self) -> bool {
        matches!(self, Self::Bullet | Self::Numbered | Self::Todo(_))
    }

    /// An empty table.
    pub(super) fn table(rows: usize, columns: usize) -> Self {
        Self::Table {
            rows: vec![vec![Line::default(); columns]; rows],
        }
    }

    /// Whether a row of this kind is only its line, so that it can become another such kind and keep it.
    pub(super) fn is_plain(&self) -> bool {
        !matches!(
            self,
            Self::Divider | Self::Property { .. } | Self::Table { .. } | Self::Image { .. }
        )
    }

    /// Whether the text of a row of this kind flows on from the row before it and into the one after it.
    pub(super) fn flows(&self) -> bool {
        self.is_plain() || matches!(self, Self::Property { .. })
    }

    /// The kind of the row that Enter makes after one of this kind.
    pub(super) fn following(&self) -> Self {
        match self {
            Self::Bullet => Self::Bullet,
            Self::Numbered => Self::Numbered,
            Self::Todo(_) => Self::Todo(false),
            Self::Quote => Self::Quote,
            _ => Self::Text,
        }
    }
}

/// A line of text and the looks of its parts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    /// The text. It has no line breaks.
    pub text: String,
    /// The looks, each with the part of the text it is on, in UTF-8 bytes. [`super::PageEditor`] keeps them in the
    /// order of the text, and joins those of one look that touch.
    pub marks: Vec<(Range<usize>, LineStyle)>,
}

/// A look of a part of a [`Line`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LineStyle {
    /// Heavy letters.
    Bold,
    /// Slanted letters.
    /// A line through the letters.
    Strikethrough,
    /// Letters in a color.
    Color(LineColor),
    /// A link to what the owner knows by this text.
    Link(String),
}

impl LineStyle {
    /// Whether a part of a line can have only one of these at a time.
    fn excludes(&self, other: &Self) -> bool {
        matches!(
            (self, other),
            (Self::Color(_), Self::Color(_)) | (Self::Link(_), Self::Link(_))
        )
    }
}

/// A color of letters. Each is drawn in a tone that can be read on the light page and another for the dark one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LineColor {
    /// Gray.
    Gray,
    /// Red.
    Red,
    /// Orange.
    Orange,
    /// Green.
    Green,
    /// Blue.
    Blue,
    /// Purple.
    Purple,
}

impl LineColor {
    /// Every color, in the order they are offered in.
    pub const ALL: [Self; 6] = [
        Self::Gray,
        Self::Red,
        Self::Orange,
        Self::Green,
        Self::Blue,
        Self::Purple,
    ];

    /// The color on the page of `theme`.
    pub fn hsla(self, theme: &Theme) -> Hsla {
        let (light, dark) = match self {
            Self::Gray => (tailwind::ZINC_500, tailwind::ZINC_400),
            Self::Red => (tailwind::RED_700, tailwind::RED_400),
            Self::Orange => (tailwind::ORANGE_700, tailwind::ORANGE_400),
            Self::Green => (tailwind::GREEN_700, tailwind::GREEN_400),
            Self::Blue => (tailwind::BLUE_700, tailwind::BLUE_400),
            Self::Purple => (tailwind::PURPLE_700, tailwind::PURPLE_400),
        };
        gpui::rgb(if theme.is_dark() { dark } else { light }).into()
    }
}

/// A text of a row that the cursor can be in, in the order it goes through them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Field {
    /// The name of a property.
    Name,
    /// The row's line.
    Text,
    /// A cell of a table: its row and its column.
    Cell(usize, usize),
}

impl Block {
    /// A row of plain text.
    pub fn text(text: impl Into<String>) -> Self {
        Self::new(BlockKind::Text, text)
    }

    /// A row of this kind, not indented.
    pub fn new(kind: BlockKind, line: impl Into<Line>) -> Self {
        Self {
            kind,
            line: line.into(),
            ..Self::default()
        }
    }

    pub(super) fn fields(&self) -> Vec<Field> {
        match &self.kind {
            BlockKind::Property { .. } => vec![Field::Name, Field::Text],
            BlockKind::Table { rows } => (0..rows.len())
                .flat_map(|row| (0..rows[row].len()).map(move |column| Field::Cell(row, column)))
                .collect(),
            _ => vec![Field::Text],
        }
    }

    pub(super) fn first_field(&self) -> Field {
        match &self.kind {
            BlockKind::Property { .. } => Field::Name,
            BlockKind::Table { .. } => Field::Cell(0, 0),
            _ => Field::Text,
        }
    }

    pub(super) fn last_field(&self) -> Field {
        match &self.kind {
            BlockKind::Table { rows } => Field::Cell(rows.len() - 1, rows[0].len() - 1),
            _ => Field::Text,
        }
    }

    pub(super) fn has(&self, field: Field) -> bool {
        match (field, &self.kind) {
            (Field::Text, kind) => !matches!(kind, BlockKind::Table { .. }),
            (Field::Name, kind) => matches!(kind, BlockKind::Property { .. }),
            (Field::Cell(row, column), BlockKind::Table { rows }) => row < rows.len() && column < rows[row].len(),
            _ => false,
        }
    }

    /// The line of a field. A name has none: it is only a text.
    pub(super) fn line(&self, field: Field) -> Option<&Line> {
        match (field, &self.kind) {
            (Field::Text, _) => Some(&self.line),
            (Field::Cell(row, column), BlockKind::Table { rows }) => rows.get(row)?.get(column),
            _ => None,
        }
    }

    pub(super) fn line_mut(&mut self, field: Field) -> Option<&mut Line> {
        match (field, &mut self.kind) {
            (Field::Text, _) => Some(&mut self.line),
            (Field::Cell(row, column), BlockKind::Table { rows }) => rows.get_mut(row)?.get_mut(column),
            _ => None,
        }
    }

    pub(super) fn text_of(&self, field: Field) -> &str {
        match (field, &self.kind) {
            (Field::Name, BlockKind::Property { name }) => name,
            _ => self.line(field).map_or("", |line| &line.text),
        }
    }

    pub(super) fn slice(&self, field: Field, range: Range<usize>) -> Line {
        match self.line(field) {
            Some(line) => line.slice(range),
            None => self.text_of(field)[range].into(),
        }
    }

    pub(super) fn replace(&mut self, field: Field, range: Range<usize>, new: &Line) {
        if let (Field::Name, BlockKind::Property { name }) = (field, &mut self.kind) {
            name.replace_range(range, &new.text);
        } else if let Some(line) = self.line_mut(field) {
            line.replace(range, new);
        }
    }

    fn has_line(&self) -> bool {
        !matches!(self.kind, BlockKind::Divider | BlockKind::Table { .. })
    }

    pub(super) fn hides_text(&self) -> bool {
        self.has_line() && !self.line.text.is_empty()
    }

    /// Standalone properties use one slot unless a different width was saved.
    pub(super) fn grid_span(&self) -> u8 {
        if self.is_property() {
            self.span.max(1)
        } else {
            self.span
        }
    }

    pub(super) fn is_property(&self) -> bool {
        self.column.is_none() && matches!(self.kind, BlockKind::Property { .. })
    }

    /// Grid images and properties share the same resize and insertion controls.
    pub(super) fn is_tile(&self) -> bool {
        self.is_property() || (self.span > 0 && matches!(self.kind, BlockKind::Image { .. }))
    }

    /// A template's prompt stays on the row after a value has been written.
    pub(super) fn is_input(&self) -> bool {
        self.is_property()
            || (!self.hint.is_empty() && matches!(self.kind, BlockKind::Property { .. } | BlockKind::Text))
    }

    pub(super) fn shows_hint(&self) -> bool {
        self.has_line() && self.line.text.is_empty() && !self.hint.is_empty()
    }

    /// Whether nothing is written in the row and nothing would be lost with it.
    pub(super) fn is_blank(&self) -> bool {
        self.kind.is_plain() && self.line.text.is_empty()
    }

    /// Puts right what the editor counts on: no line breaks, looks in order, and a table with cells in every place.
    pub(super) fn tidy(&mut self) {
        self.span = if matches!(self.kind, BlockKind::Table { .. } | BlockKind::Divider) {
            0
        } else {
            self.span.min(4)
        };
        self.line.tidy();
        match &mut self.kind {
            BlockKind::Property { name } => *name = one_line(name),
            BlockKind::Table { rows } => {
                let columns = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
                if rows.is_empty() {
                    rows.push(Vec::new());
                }
                for row in rows {
                    row.resize_with(columns, Line::default);
                    row.iter_mut().for_each(Line::tidy);
                }
            }
            _ => {}
        }
    }
}

/// `text` with its line breaks as spaces, and without the other control characters.
pub(super) fn one_line(text: &str) -> String {
    text.replace("\r\n", " ")
        .chars()
        .map(|c| if matches!(c, '\n' | '\r' | '\t') { ' ' } else { c })
        .filter(|c| !c.is_control())
        .collect()
}

impl<T: Into<String>> From<T> for Line {
    fn from(text: T) -> Self {
        Self {
            text: text.into(),
            marks: Vec::new(),
        }
    }
}

impl Line {
    /// Gives a part of the line (UTF-8 bytes) a look.
    pub fn styled(mut self, range: Range<usize>, style: LineStyle) -> Self {
        self.add(range, style);
        self.tidy();
        self
    }

    fn tidy(&mut self) {
        if self.text.contains(char::is_control) {
            // The looks are kept in place: a line break and the space for it are one byte.
            let clean: String = self
                .text
                .chars()
                .map(|c| if c.is_control() && c.len_utf8() == 1 { ' ' } else { c })
                .collect();
            self.text = clean;
        }
        let text = &self.text;
        for (range, _) in &mut self.marks {
            *range = text.floor_char_boundary(range.start)..text.floor_char_boundary(range.end);
        }
        self.marks.retain(|(range, _)| range.start < range.end);
        self.marks
            .sort_by(|(a, x), (b, y)| x.cmp(y).then(a.start.cmp(&b.start)));
        self.marks.dedup_by(|(next, style), (range, kept)| {
            let joins = style == kept && next.start <= range.end;
            if joins {
                range.end = range.end.max(next.end);
            }
            joins
        });
        self.marks
            .sort_by(|(a, x), (b, y)| (a.start, a.end).cmp(&(b.start, b.end)).then(x.cmp(y)));
    }

    /// Puts `new` in place of a part of the line. It takes the looks of the text it goes into or right after, other
    /// than a link it only follows.
    pub(super) fn replace(&mut self, range: Range<usize>, new: &Line) {
        let (at, added) = (range.start, new.text.len());
        self.text.replace_range(range.clone(), &new.text);
        let gone = |place: usize| {
            if place <= at {
                place
            } else {
                at.max(place.saturating_sub(range.len()))
            }
        };
        for (mark, style) in &mut self.marks {
            let (mut start, mut end) = (gone(mark.start), gone(mark.end));
            if start >= at {
                start += added;
                end += added;
            } else if end > at || (end == at && !matches!(style, LineStyle::Link(_))) {
                end += added;
            }
            *mark = start..end;
        }
        for (mark, style) in &new.marks {
            self.add(mark.start + at..mark.end + at, style.clone());
        }
        self.tidy();
    }

    pub(super) fn slice(&self, range: Range<usize>) -> Line {
        let mut line = Line::from(&self.text[range.clone()]);
        for (mark, style) in &self.marks {
            let part = mark.start.max(range.start)..mark.end.min(range.end);
            if part.start < part.end {
                line.marks
                    .push((part.start - range.start..part.end - range.start, style.clone()));
            }
        }
        line
    }

    /// Puts `other` at the end, with its own looks only.
    pub(super) fn append(&mut self, other: &Line) {
        let end = self.text.len();
        self.text.push_str(&other.text);
        self.marks.extend(
            other
                .marks
                .iter()
                .map(|(range, style)| (range.start + end..range.end + end, style.clone())),
        );
        self.tidy();
    }

    /// Whether all of a part of the line has a look.
    pub(super) fn has(&self, range: &Range<usize>, style: &LineStyle) -> bool {
        self.marks
            .iter()
            .any(|(mark, of)| of == style && mark.start <= range.start && range.end <= mark.end)
    }

    /// Gives a part of the line a look, in place of those that cannot go with it.
    pub(super) fn add(&mut self, range: Range<usize>, style: LineStyle) {
        self.clear(&range, |of| of.excludes(&style));
        self.marks.push((range, style));
        self.tidy();
    }

    /// Takes looks off a part of the line.
    pub(super) fn clear(&mut self, range: &Range<usize>, which: impl Fn(&LineStyle) -> bool) {
        let mut kept = Vec::new();
        for (mark, style) in std::mem::take(&mut self.marks) {
            if which(&style) {
                kept.push((mark.start..mark.end.min(range.start), style.clone()));
                kept.push((mark.start.max(range.end)..mark.end, style));
            } else {
                kept.push((mark, style));
            }
        }
        self.marks = kept;
        self.marks.retain(|(range, _)| range.start < range.end);
        self.tidy();
    }

    /// Where the link that the character at an offset is in goes.
    pub(super) fn link_at(&self, offset: usize) -> Option<&str> {
        self.marks.iter().find_map(|(mark, style)| match style {
            LineStyle::Link(target) if mark.contains(&offset) => Some(target.as_str()),
            _ => None,
        })
    }
}

/// The end of the character after `offset`, as a reader sees characters: an emoji of several parts is one.
pub(super) fn next_grapheme(text: &str, offset: usize) -> usize {
    let mut cursor = GraphemeCursor::new(offset, text.len(), true);
    cursor.next_boundary(text, 0).ok().flatten().unwrap_or(text.len())
}

/// The start of the character before `offset`.
pub(super) fn previous_grapheme(text: &str, offset: usize) -> usize {
    let mut cursor = GraphemeCursor::new(offset, text.len(), true);
    cursor.prev_boundary(text, 0).ok().flatten().unwrap_or(0)
}

/// The start of the character `offset` is in, or `offset` itself between two.
pub(super) fn snap(text: &str, offset: usize) -> usize {
    let offset = text.floor_char_boundary(offset);
    match GraphemeCursor::new(offset, text.len(), true).is_boundary(text, 0) {
        Ok(false) => previous_grapheme(text, offset),
        _ => offset,
    }
}

/// The number of each row, where it is an item of a numbered list: counted on over deeper rows, and from 1 again after
/// a row of another kind.
pub(super) fn numbers(blocks: &[Block]) -> Vec<u32> {
    let mut counts: Vec<u32> = Vec::new();
    blocks
        .iter()
        .map(|block| {
            let depth = block.depth as usize;
            if block.kind == BlockKind::Numbered {
                counts.resize(depth + 1, 0);
                counts[depth] += 1;
                counts[depth]
            } else {
                counts.truncate(if block.kind.is_list() { depth } else { 0 });
                0
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bold(text: &str, range: Range<usize>) -> Line {
        Line::from(text).styled(range, LineStyle::Bold)
    }

    #[test]
    fn looks_follow_the_text_they_are_on() {
        // Typing in and after a bold part goes on in bold, before it does not.
        let mut line = bold("abcd", 1..3);
        line.replace(2..2, &"x".into());
        assert_eq!(line, bold("abxcd", 1..4));
        line.replace(4..4, &"y".into());
        assert_eq!(line, bold("abxcyd", 1..5));
        line.replace(1..1, &"z".into());
        assert_eq!(line, bold("azbxcyd", 2..6));
        // Deleting across its start, then all of it.
        line.replace(0..3, &"".into());
        assert_eq!(line, bold("xcyd", 0..3));
        line.replace(0..3, &"".into());
        assert_eq!(line, "d".into());
    }

    #[test]
    fn a_link_does_not_grow_at_its_end() {
        let link = LineStyle::Link("to".into());
        let mut line = Line::from("ab").styled(0..2, link.clone());
        line.replace(2..2, &"c".into());
        assert_eq!(line, Line::from("abc").styled(0..2, link.clone()));
        line.replace(1..1, &"-".into());
        assert_eq!(line, Line::from("a-bc").styled(0..3, link));
    }

    #[test]
    fn looks_are_joined_cut_and_put_in_place_of_each_other() {
        let mut line = bold("abcdef", 0..2);
        line.add(2..4, LineStyle::Bold);
        assert_eq!(line, bold("abcdef", 0..4));
        line.clear(&(1..2), |style| *style == LineStyle::Bold);
        assert_eq!(line.marks, [(0..1, LineStyle::Bold), (2..4, LineStyle::Bold)]);
        assert!(line.has(&(2..4), &LineStyle::Bold) && !line.has(&(0..4), &LineStyle::Bold));

        let (red, blue) = (LineStyle::Color(LineColor::Red), LineStyle::Color(LineColor::Blue));
        let line = Line::from("abcd").styled(0..4, red.clone()).styled(1..2, blue.clone());
        assert_eq!(line.marks, [(0..1, red.clone()), (1..2, blue), (2..4, red)]);
        let mut joined = line.slice(0..2);
        joined.append(&line.slice(2..4));
        assert_eq!(joined, line);
    }

    #[test]
    fn emoji_and_combining_characters_are_not_cut() {
        let text = "a👨‍👩‍👧がe\u{301}🇯🇵";
        let mut at = 0;
        let mut ends = Vec::new();
        while at < text.len() {
            let next = next_grapheme(text, at);
            assert_eq!(previous_grapheme(text, next), at);
            assert!((at..next).all(|inside| snap(text, inside) == at));
            ends.push(&text[at..next]);
            at = next;
        }
        assert_eq!(ends, ["a", "👨‍👩‍👧", "が", "e\u{301}", "🇯🇵"]);
    }

    #[test]
    fn numbers_count_on_over_deeper_rows() {
        let row = |kind: BlockKind, depth| Block {
            kind,
            depth,
            ..Block::default()
        };
        let blocks = [
            row(BlockKind::Numbered, 0),
            row(BlockKind::Numbered, 1),
            row(BlockKind::Bullet, 1),
            row(BlockKind::Numbered, 1),
            row(BlockKind::Numbered, 0),
            row(BlockKind::Text, 0),
            row(BlockKind::Numbered, 0),
        ];
        assert_eq!(numbers(&blocks), [1, 1, 0, 1, 2, 0, 1]);
    }

    #[test]
    fn a_table_gets_a_cell_in_every_place_and_a_line_no_break() {
        let mut block = Block::new(
            BlockKind::Table {
                rows: vec![vec!["a".into()], vec!["b\nc".into(), "d".into()]],
            },
            "",
        );
        block.tidy();
        assert_eq!(block.fields().len(), 4);
        assert_eq!(block.text_of(Field::Cell(1, 0)), "b c");
        block.kind = BlockKind::Table { rows: vec![] };
        block.tidy();
        assert_eq!(block.fields(), [Field::Cell(0, 0)]);
    }
}
