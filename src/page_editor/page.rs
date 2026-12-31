//! The rows of a page, what is selected in them and what the IME composes, and what editing does to them, apart from
//! drawing.

use std::ops::Range;

use crate::text_input::buffer::{from_utf16, next_word_end, previous_word_start, word_at};
use crate::text_input::history::ends_phrase;

use super::content::{Block, BlockKind, Field, Line, LineStyle, next_grapheme, one_line, previous_grapheme, snap};
use super::diff;
use super::history::{History, Step};
use super::markdown;
use super::words::Insert;
use super::{PageColumn, grid::Landing};

/// The deepest a row of a list goes.
pub(super) const MAX_DEPTH: u8 = 8;

/// A place in a page: an offset, in UTF-8 bytes, in a text of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Pos {
    pub block: usize,
    pub field: Field,
    pub offset: usize,
}

impl Pos {
    pub fn text(block: usize, offset: usize) -> Self {
        Self {
            block,
            field: Field::Text,
            offset,
        }
    }

    pub fn end_of(blocks: &[Block], block: usize) -> Self {
        let field = blocks[block].last_field();
        Self {
            block,
            field,
            offset: blocks[block].text_of(field).len(),
        }
    }

    pub(super) fn start_of(blocks: &[Block], block: usize) -> Self {
        Self {
            block,
            field: blocks[block].first_field(),
            offset: 0,
        }
    }

    pub fn is_in(&self, block: usize, field: Field) -> bool {
        self.block == block && self.field == field
    }
}

/// What is selected: from where it was started to where the cursor is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Selection {
    pub anchor: Pos,
    pub head: Pos,
}

impl From<Pos> for Selection {
    fn from(pos: Pos) -> Self {
        Self { anchor: pos, head: pos }
    }
}

impl Selection {
    pub fn ordered(&self) -> (Pos, Pos) {
        (self.anchor.min(self.head), self.anchor.max(self.head))
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// Whether it goes past one text: it is then of whole rows, but for the texts it starts and ends in.
    pub fn is_across(&self) -> bool {
        !self.anchor.is_in(self.head.block, self.head.field)
    }

    fn shift_prefix(&mut self, block: usize, removed: usize, added: usize) {
        for pos in [&mut self.anchor, &mut self.head] {
            if pos.is_in(block, Field::Text) {
                pos.offset = pos.offset.saturating_sub(removed) + added;
            }
        }
    }

    fn moved(self, by: impl Fn(usize) -> usize) -> Self {
        let moved = |pos: Pos| Pos {
            block: by(pos.block),
            ..pos
        };
        Self {
            anchor: moved(self.anchor),
            head: moved(self.head),
        }
    }
}

/// How far a key takes the cursor, or deletes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Reach {
    Character,
    Word,
    Line,
}

/// A change to the rows or the columns of a table, by the cell the cursor is in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TableEdit {
    RowAbove,
    RowBelow,
    ColumnLeft,
    ColumnRight,
    DeleteRow,
    DeleteColumn,
}

/// The IME's text being composed. It is in the page, but not in the history until it is committed.
struct Marked {
    block: usize,
    field: Field,
    range: Range<usize>,
    /// Whether what it replaced was deleted for it: that and what is committed are one step.
    joins: bool,
}

pub(super) struct Page {
    pub(super) live: bool,
    pub(super) commands: bool,
    pub(super) slot_percent: Option<fn(&str) -> Option<u8>>,
    pub(super) image_sizes: &'static [super::ImageSize],
    /// Never empty.
    blocks: Vec<Block>,
    selection: Selection,
    marked: Option<Marked>,
    history: History,
    /// Where typing on goes on with the last step, and whether that deletes.
    run: Option<(Pos, bool)>,
    /// The rows changed since they were last taken: these gave way to so many.
    changes: Vec<(Range<usize>, usize)>,
    /// Whether what the rows are changed since it was last taken, and not only their text.
    reshaped: bool,
    /// Counts the edits of the user's, with what the IME composes.
    revision: u64,
}

impl Page {
    pub fn new() -> Self {
        Self {
            live: false,
            commands: false,
            image_sizes: &[],
            slot_percent: None,
            blocks: vec![Block::default()],
            selection: Pos::text(0, 0).into(),
            marked: None,
            history: History::default(),
            run: None,
            changes: Vec::new(),
            reshaped: true,
            revision: 0,
        }
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    pub fn selection(&self) -> Selection {
        self.selection
    }

    pub fn head(&self) -> Pos {
        self.selection.head
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn take_changes(&mut self) -> Vec<(Range<usize>, usize)> {
        std::mem::take(&mut self.changes)
    }

    pub fn take_reshaped(&mut self) -> bool {
        std::mem::take(&mut self.reshaped)
    }

    pub fn text_of(&self, block: usize, field: Field) -> &str {
        self.blocks[block].text_of(field)
    }

    /// The text the cursor is in.
    fn head_text(&self) -> &str {
        self.text_of(self.head().block, self.head().field)
    }

    fn end(&self) -> Pos {
        Pos::end_of(&self.blocks, self.blocks.len() - 1)
    }

    // ---- Changing rows ----

    /// Every change of the number of rows goes through here.
    fn splice(&mut self, range: Range<usize>, new: Vec<Block>) -> Vec<Block> {
        self.changes.push((range.clone(), new.len()));
        self.reshaped = true;
        self.blocks.splice(range, new).collect()
    }

    /// An edit of the user's: `new` in place of the rows of `range`, and what is selected after it.
    fn edit(&mut self, range: Range<usize>, mut new: Vec<Block>, mut after: Selection, join: bool) {
        if new.is_empty() && range.len() == self.blocks.len() {
            new.push(Block::default());
        }
        let before = self.selection;
        let at = range.start;
        if self.live {
            for (i, row) in new.iter_mut().enumerate() {
                after.shift_prefix(at + i, 0, markdown::expose_heading(row));
            }
        }
        let inserted = new.clone();
        let removed = self.splice(range, new);
        self.selection = after;
        self.record(at, removed, inserted, before, join);
    }

    /// An edit of the user's in one row.
    fn edit_row(&mut self, block: usize, after: Selection, join: bool, edit: impl FnOnce(&mut Block)) {
        let before = self.selection;
        let removed = self.blocks[block].clone();
        let row = &mut self.blocks[block];
        edit(row);
        self.reshaped |=
            std::mem::discriminant(&row.kind) != std::mem::discriminant(&removed.kind) || row.depth != removed.depth;
        let inserted = row.clone();
        self.changes.push((block..block + 1, 1));
        self.selection = after;
        self.record(block, vec![removed], vec![inserted], before, join);
    }

    fn record(&mut self, at: usize, removed: Vec<Block>, inserted: Vec<Block>, before: Selection, join: bool) {
        self.run = None;
        if removed == inserted {
            return;
        }
        self.revision += 1;
        let step = Step {
            at,
            removed,
            inserted,
            before: before.moved(|block| block.saturating_sub(at)),
            after: self.selection.moved(|block| block.saturating_sub(at)),
        };
        self.history.record(step, join);
    }

    /// Changes a text without telling the history: what the IME composes comes and goes.
    fn replace_silently(&mut self, block: usize, field: Field, range: Range<usize>, new: &str) {
        self.blocks[block].replace(field, range, &new.into());
        self.changes.push((block..block + 1, 1));
        self.revision += 1;
    }

    // ---- The history ----

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    pub fn undo(&mut self) {
        self.travel(History::undo);
    }

    pub fn redo(&mut self) {
        self.travel(History::redo);
    }

    fn travel(&mut self, step: fn(&mut History) -> Option<&Step>) {
        if self.is_composing() {
            return;
        }
        let Some(step) = step(&mut self.history) else {
            return;
        };
        let (at, range) = (step.at, step.at..step.at + step.removed.len());
        let (new, after) = (step.inserted.clone(), step.after);
        self.splice(range, new);
        self.selection = after.moved(|block| block + at);
        self.clamp();
        self.run = None;
        self.revision += 1;
    }

    /// Puts the selection back in the page, should a row it was in be another now.
    fn clamp(&mut self) {
        let blocks = &self.blocks;
        let within = |pos: Pos| {
            let block = pos.block.min(blocks.len() - 1);
            if !blocks[block].has(pos.field) {
                return Pos::end_of(blocks, block);
            }
            let offset = snap(blocks[block].text_of(pos.field), pos.offset);
            Pos { block, offset, ..pos }
        };
        self.selection = Selection {
            anchor: within(self.selection.anchor),
            head: within(self.selection.head),
        };
    }

    /// Makes the page these rows, with an edit that is not the user's own. The cursor, and what the IME composes, stay
    /// with the text around them.
    pub fn set_blocks(&mut self, mut new: Vec<Block>) {
        if new.is_empty() {
            new.push(Block::default());
        }
        new.iter_mut().for_each(Block::tidy);
        if self.live {
            for row in &mut new {
                markdown::expose_heading(row);
            }
        }
        let hunks = diff::hunks(&self.blocks, &new);
        if hunks.is_empty() {
            return;
        }
        let follow = |pos| diff::follow(pos, &hunks, &self.blocks, &new);
        let selection = Selection {
            anchor: follow(self.selection.anchor),
            head: follow(self.selection.head),
        };
        let run = self.run.map(|(pos, deletes)| (follow(pos), deletes));
        let marked = self.marked.take().and_then(|marked| {
            let place = |offset| {
                follow(Pos {
                    block: marked.block,
                    field: marked.field,
                    offset,
                })
            };
            let (start, end) = (place(marked.range.start), place(marked.range.end));
            let text = &self.text_of(marked.block, marked.field)[marked.range.clone()];
            let kept = start.is_in(end.block, end.field)
                && new[start.block].text_of(start.field).get(start.offset..end.offset) == Some(text);
            kept.then_some(Marked {
                block: start.block,
                field: start.field,
                range: start.offset..end.offset,
                joins: false,
            })
        });
        for hunk in hunks.iter().rev() {
            self.history.record_foreign(hunk.old.clone(), hunk.new.len());
            self.splice(hunk.old.clone(), new[hunk.new.clone()].to_vec());
        }
        self.marked = marked;
        self.run = run;
        self.selection = selection;
    }

    // ---- What is selected ----

    /// Puts the cursor at a place. With `extend`, what was selected stays so up to there; in a row of several texts, it
    /// keeps to the one it was started in until it leaves the row.
    pub fn select(&mut self, mut pos: Pos, extend: bool) {
        self.run = None;
        if !extend {
            self.selection = pos.into();
            return;
        }
        let anchor = self.selection.anchor;
        if pos.block == anchor.block && pos.field != anchor.field {
            let end = self.text_of(anchor.block, anchor.field).len();
            pos = Pos {
                offset: if pos < anchor { 0 } else { end },
                ..anchor
            };
        }
        self.selection.head = pos;
    }

    pub fn select_all(&mut self) {
        self.run = None;
        self.selection = Selection {
            anchor: Pos::start_of(&self.blocks, 0),
            head: self.end(),
        };
    }

    /// Selects the word at a place, as a double click does.
    pub fn select_word(&mut self, pos: Pos) {
        let word = word_at(self.text_of(pos.block, pos.field), pos.offset).unwrap_or(pos.offset..pos.offset);
        self.select_range(pos, word);
    }

    /// Selects all of the text a place is in, as a triple click does.
    pub fn select_text(&mut self, pos: Pos) {
        let end = self.text_of(pos.block, pos.field).len();
        self.select_range(pos, 0..end);
    }

    fn select_range(&mut self, pos: Pos, range: Range<usize>) {
        self.run = None;
        self.selection = Selection {
            anchor: Pos {
                offset: range.start,
                ..pos
            },
            head: Pos {
                offset: range.end,
                ..pos
            },
        };
    }

    /// The part of each text of a row that is selected.
    pub fn selected_in(&self, block: usize) -> Vec<(Field, Range<usize>)> {
        let (start, end) = self.selection.ordered();
        if self.selection.is_empty() || block < start.block || block > end.block {
            return Vec::new();
        }
        if !self.selection.is_across() {
            return vec![(start.field, start.offset..end.offset)];
        }
        if self.is_whole(block) {
            let row = &self.blocks[block];
            return row
                .fields()
                .into_iter()
                .map(|field| (field, 0..row.text_of(field).len()))
                .collect();
        }
        let from = if block == start.block { start.offset } else { 0 };
        let to = if block == end.block {
            end.offset
        } else {
            self.blocks[block].line.text.len()
        };
        vec![(Field::Text, from..to)]
    }

    /// Whether all of a row is selected as one thing, and not a part of its text.
    pub fn is_whole(&self, block: usize) -> bool {
        let (start, end) = self.selection.ordered();
        if !self.selection.is_across() || block < start.block || block > end.block {
            return false;
        }
        let inside = |pos: Pos| pos.block == block && pos.field == Field::Text;
        !self.blocks[block].kind.flows()
            || (matches!(self.blocks[block].kind, BlockKind::Property { .. }) && !inside(start) && !inside(end))
    }

    /// The rows an action on the row `block` is of: all the selected ones when it is one of several.
    pub fn rows_with(&self, block: usize) -> Range<usize> {
        let (start, end) = self.selection.ordered();
        if start.block < end.block && (start.block..=end.block).contains(&block) {
            start.block..end.block + 1
        } else {
            block..block + 1
        }
    }

    /// The rows selected, cut to what is selected of them.
    pub fn selected_blocks(&self) -> Vec<Block> {
        let (start, end) = self.selection.ordered();
        if self.selection.is_empty() {
            return Vec::new();
        }
        if !self.selection.is_across() {
            let line = self.blocks[start.block].slice(start.field, start.offset..end.offset);
            return vec![Block::new(BlockKind::Text, line)];
        }
        (start.block..=end.block)
            .map(|block| {
                let row = &self.blocks[block];
                match &self.selected_in(block)[..] {
                    [(Field::Text, range)] if row.kind.flows() && *range != (0..row.line.text.len()) => Block {
                        // A row that is cut at its start is only a text.
                        kind: if range.start > 0 {
                            BlockKind::Text
                        } else {
                            row.kind.clone()
                        },
                        depth: if range.start > 0 { 0 } else { row.depth },
                        line: row.line.slice(range.clone()),
                        hint: String::new(),
                        span: 0,
                        column: None,
                    },
                    _ => row.clone(),
                }
            })
            .collect()
    }

    /// Whether something is selected that a look can be put on.
    pub fn has_selected_text(&self) -> bool {
        !self.selection.is_empty() && self.selected_text().next().is_some()
    }

    /// The parts selected that can have looks.
    fn selected_text(&self) -> impl Iterator<Item = (usize, Field, Range<usize>)> {
        let (start, end) = self.selection.ordered();
        (start.block..=end.block).flat_map(move |block| {
            self.selected_in(block)
                .into_iter()
                .filter(|(field, range)| *field != Field::Name && !range.is_empty())
                .map(move |(field, range)| (block, field, range))
        })
    }

    /// Whether everything selected has a look.
    pub fn is_styled(&self, style: &LineStyle) -> bool {
        self.has_selected_text()
            && self.selected_text().all(|(block, field, range)| {
                self.blocks[block]
                    .line(field)
                    .is_some_and(|line| line.has(&range, style))
            })
    }

    /// Whether everything selected goes somewhere as links, whether to one place or several.
    pub fn is_linked(&self) -> bool {
        self.has_selected_text()
            && self.selected_text().all(|(block, field, range)| {
                self.blocks[block]
                    .line(field)
                    .is_some_and(|line| range.clone().all(|at| line.link_at(at).is_some()))
            })
    }

    // ---- Moving ----

    /// The text before or after one, in the order the cursor goes through them.
    pub fn neighbour(&self, block: usize, field: Field, forward: bool) -> Option<(usize, Field)> {
        let fields = self.blocks[block].fields();
        let at = fields.iter().position(|of| *of == field)?;
        if forward {
            match fields.get(at + 1) {
                Some(field) => Some((block, *field)),
                None => Some((block + 1, self.blocks.get(block + 1)?.first_field())),
            }
        } else if at > 0 {
            Some((block, fields[at - 1]))
        } else {
            let block = block.checked_sub(1)?;
            Some((block, self.blocks[block].last_field()))
        }
    }

    /// Where a key takes a place: on in its text, or into the text beside it from its end.
    fn beside(&self, pos: Pos, forward: bool, reach: Reach) -> Pos {
        let text = self.text_of(pos.block, pos.field);
        let edge = if forward { text.len() } else { 0 };
        if pos.offset == edge && reach != Reach::Line {
            return match self.neighbour(pos.block, pos.field, forward) {
                Some((block, field)) => Pos {
                    block,
                    field,
                    offset: if forward { 0 } else { self.text_of(block, field).len() },
                },
                None => pos,
            };
        }
        let offset = match (reach, forward) {
            (Reach::Character, true) => next_grapheme(text, pos.offset),
            (Reach::Character, false) => previous_grapheme(text, pos.offset),
            (Reach::Word, true) => next_word_end(text, pos.offset),
            (Reach::Word, false) => previous_word_start(text, pos.offset),
            (Reach::Line, _) => edge,
        };
        Pos { offset, ..pos }
    }

    pub fn step(&mut self, forward: bool, reach: Reach, extend: bool) {
        let (start, end) = self.selection.ordered();
        let to = if !extend && reach == Reach::Character && !self.selection.is_empty() {
            if forward { end } else { start }
        } else {
            self.beside(self.head(), forward, reach)
        };
        self.select(to, extend);
    }

    // ---- Writing ----

    /// Deletes what is selected. Gives whether there was anything.
    pub fn delete_selection(&mut self) -> bool {
        if self.selection.is_empty() {
            return false;
        }
        let (start, end) = self.selection.ordered();
        if !self.selection.is_across() {
            self.edit_row(start.block, start.into(), false, |row| {
                row.replace(start.field, start.offset..end.offset, &"".into());
            });
            return true;
        }
        let part = |pos: Pos, before: bool| {
            let row = &self.blocks[pos.block];
            (row.kind.flows() && pos.field == Field::Text).then(|| {
                let range = if before {
                    0..pos.offset
                } else {
                    pos.offset..row.line.text.len()
                };
                (row, row.line.slice(range))
            })
        };
        let head = part(start, true).filter(|(_, line)| !line.text.is_empty());
        let tail = part(end, false).filter(|(_, line)| !line.text.is_empty());
        let offset = head.as_ref().map_or(0, |(_, line)| line.text.len());
        // What is left at the start goes on being what it was; with nothing left there, what is left at the end does.
        let left = match (head, tail) {
            (Some((row, mut line)), tail) => {
                if let Some((_, tail)) = tail {
                    line.append(&tail);
                }
                Block { line, ..row.clone() }
            }
            (None, Some((row, line))) => Block { line, ..row.clone() },
            (None, None) => Block::default(),
        };
        self.edit(
            start.block..end.block + 1,
            vec![left],
            Pos::text(start.block, offset).into(),
            false,
        );
        true
    }

    /// Makes room for a text where the cursor is: what is selected goes, and a divider gets a row after it. Gives
    /// whether that changed anything, which what is put in there then is one step with.
    fn make_room(&mut self) -> bool {
        let deleted = self.delete_selection();
        let block = self.head().block;
        if self.blocks[block].kind != BlockKind::Divider {
            return deleted;
        }
        self.insert_after(block, Block::default());
        true
    }

    pub(super) fn enter_body(&mut self, suffix: Option<&str>) {
        if suffix.is_none()
            && let Some(at) = self.blocks.iter().position(|b| b.kind.is_plain())
        {
            self.select(Pos::text(at, 0), false);
            return;
        }
        self.edit(
            0..0,
            vec![Block::text(suffix.unwrap_or_default())],
            Pos::text(0, 0).into(),
            false,
        );
    }

    /// Puts a row after `block`, with the cursor in it.
    pub(super) fn insert_after(&mut self, block: usize, mut row: Block) {
        row.column = self.blocks[block].column;
        let after = Pos {
            block: block + 1,
            field: row.first_field(),
            offset: 0,
        };
        self.edit(block + 1..block + 1, vec![row], after.into(), false);
    }

    /// Puts a line in at the cursor, with nothing selected.
    pub(super) fn insert(&mut self, line: &Line, join: bool) {
        let at = self.head();
        let after = Pos {
            offset: at.offset + line.text.len(),
            ..at
        };
        let live = (self.live || self.commands) && at.field == Field::Text;
        self.edit_row(at.block, after.into(), join, |row| {
            if live && row.line.marks.iter().any(|(r, _)| r.end == at.offset) {
                // After a closing Markdown delimiter the next character is plain.
                let mut left = row.line.slice(0..at.offset);
                left.append(line);
                left.append(&row.line.slice(at.offset..row.line.text.len()));
                row.line = left;
            } else {
                row.replace(at.field, at.offset..at.offset, line);
            }
        });
    }

    /// The text the IME writes in, which its offsets are of: the one it is composing in, or the one the cursor is in.
    pub fn ime_field(&self) -> (usize, Field) {
        match &self.marked {
            Some(marked) => (marked.block, marked.field),
            None => (self.head().block, self.head().field),
        }
    }

    pub fn is_composing(&self) -> bool {
        self.marked.is_some()
    }

    /// What the IME is composing, in its text.
    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.as_ref().map(|marked| marked.range.clone())
    }

    fn marked_in(&self, pos: Pos) -> bool {
        self.marked.as_ref().is_some_and(|marked| {
            pos.is_in(marked.block, marked.field) && (marked.range.start..=marked.range.end).contains(&pos.offset)
        })
    }

    /// Takes out what the IME replaces (the UTF-16 range, else what it composed so far, else what is selected) and puts
    /// the cursor there. Gives whether what is put in now is one step with that.
    fn take_out(&mut self, range_utf16: Option<Range<usize>>) -> bool {
        let (block, field) = self.ime_field();
        let text = self.text_of(block, field);
        let mut range = range_utf16.map(|range| {
            let (start, end) = (from_utf16(text, range.start), from_utf16(text, range.end));
            start.min(end)..start.max(end)
        });
        let mut joins = false;
        if let Some(marked) = self.marked.take() {
            joins = marked.joins;
            let gone = |at: usize| at.min(marked.range.start.max(at.saturating_sub(marked.range.len())));
            let left = range.map_or(marked.range.start..marked.range.start, |range| {
                gone(range.start)..gone(range.end)
            });
            self.replace_silently(block, field, marked.range, "");
            range = Some(left);
        } else if self.selection.is_across() {
            // The offsets are of one text, and what is selected is not.
            range = None;
        }
        if let Some(range) = range {
            self.select_range(
                Pos {
                    block,
                    field,
                    offset: 0,
                },
                range,
            );
        }
        self.make_room() || joins
    }

    /// Writes what is typed, or what the IME commits. Gives where it is, in the row the cursor is then in.
    pub fn write(&mut self, range_utf16: Option<Range<usize>>, text: &str) -> Range<usize> {
        let text = one_line(text);
        // The user pressed the mouse somewhere else while composing: the cursor stays there.
        let away = (self.is_composing() && !(self.marked_in(self.selection.anchor) && self.marked_in(self.head())))
            .then_some(self.selection);
        let run = self.run;
        let was_composing = self.is_composing();
        let joins = self.take_out(range_utf16);
        let at = self.head();
        if text.is_empty() {
            // Deleted by a software keyboard, or a composition given up.
            self.return_to(away, at, 0);
            return at.offset..at.offset;
        }
        let goes_on = run == Some((at, false)) && next_grapheme(&text, 0) == text.len();
        self.insert(&text.as_str().into(), joins || goes_on);
        let after = self.head();
        self.run = (!ends_phrase(&text)).then_some((after, false));
        if was_composing {
            self.return_to(away, at, text.len());
        }
        at.offset..after.offset
    }

    /// Selects again what was selected before `added` bytes came at `at`, in place of what was composed there.
    fn return_to(&mut self, selection: Option<Selection>, at: Pos, added: usize) {
        let Some(selection) = selection else { return };
        let moved = |pos: Pos| {
            if !pos.is_in(at.block, at.field) || pos.offset <= at.offset {
                return pos;
            }
            let end = self.text_of(at.block, at.field).len();
            Pos {
                offset: (pos.offset + added).min(end),
                ..pos
            }
        };
        self.selection = Selection {
            anchor: moved(selection.anchor),
            head: moved(selection.head),
        };
        self.run = None;
        self.clamp();
    }

    /// Shows what the IME is composing. `selected_utf16` is what is selected in it; without it, the cursor is after it.
    pub fn compose(&mut self, range_utf16: Option<Range<usize>>, text: &str, selected_utf16: Option<Range<usize>>) {
        let text = one_line(text);
        let joins = self.take_out(range_utf16);
        let at = self.head();
        if text.is_empty() {
            return;
        }
        self.replace_silently(at.block, at.field, at.offset..at.offset, &text);
        self.marked = Some(Marked {
            block: at.block,
            field: at.field,
            range: at.offset..at.offset + text.len(),
            joins,
        });
        let selected = selected_utf16.map_or(text.len()..text.len(), |range| {
            let (start, end) = (from_utf16(&text, range.start), from_utf16(&text, range.end));
            start.min(end)..start.max(end)
        });
        self.select_range(at, at.offset + selected.start..at.offset + selected.end);
    }

    /// Commits what the IME is composing as it is.
    pub fn commit(&mut self) -> Option<Range<usize>> {
        let marked = self.marked.as_ref()?;
        let text = self.text_of(marked.block, marked.field)[marked.range.clone()].to_owned();
        Some(self.write(None, &text))
    }

    /// Makes the row what the mark typed at its start says (`# `, `- `…), as a step of its own. `written` is what was
    /// written last, in the row the cursor is in.
    pub fn apply_mark(&mut self, written: Range<usize>) {
        let head = self.head();
        if head.field != Field::Text || !self.selection.is_empty() || self.is_composing() {
            return;
        }
        let row = &self.blocks[head.block];
        let Some((kind, mark)) = markdown::typed_mark(row, &written) else {
            if (self.live || self.commands)
                && written.end == head.offset
                && row
                    .line
                    .text
                    .get(written)
                    .is_some_and(|s| s.contains(['*', '~', ']', ')']))
            {
                self.inline_marks(head);
            }
            return;
        };
        if self.live && matches!(kind, BlockKind::Heading(_)) {
            self.inline_marks(head);
            return;
        }
        if kind == BlockKind::Divider {
            self.edit(
                head.block..head.block + 1,
                vec![Block::new(kind, ""), Block::default()],
                Pos::text(head.block + 1, 0).into(),
                false,
            );
            return;
        }
        let after = Pos::text(head.block, head.offset.saturating_sub(mark));
        self.edit_row(head.block, after.into(), false, |row| {
            row.line.replace(0..mark, &"".into());
            if !kind.is_list() {
                row.depth = 0;
            }
            row.kind = kind;
        });
        if self.live || self.commands {
            self.inline_marks(after);
        }
    }

    /// Parse only the unstyled run before the caret. Existing marks must survive another conversion.
    fn inline_marks(&mut self, head: Pos) {
        let line = &self.blocks[head.block].line;
        let start = line
            .marks
            .iter()
            .filter(|(range, _)| range.start < head.offset)
            .map(|(range, _)| range.end)
            .max()
            .unwrap_or(0);
        let Some(text) = line.text.get(start..head.offset) else {
            return;
        };
        if !["**", "~~", "]]", "]("].iter().any(|mark| text.contains(mark)) {
            return;
        }
        let parsed = markdown::read_line(text);
        if parsed.marks.is_empty() {
            return;
        }
        let after = Pos::text(head.block, start + parsed.text.len());
        self.edit_row(head.block, after.into(), false, |row| {
            let mut result = row.line.slice(0..start);
            result.append(&parsed);
            result.append(&row.line.slice(head.offset..row.line.text.len()));
            row.line = result;
        });
    }

    /// Leave the caret inside a pair of Markdown delimiters until the writer steps out.
    pub(super) fn start_style(&mut self, style: LineStyle) {
        let mark = if style == LineStyle::Bold { "**" } else { "~~" };
        let at = self.head();
        self.insert(&Line::from(mark.repeat(2)), false);
        self.select(Pos::text(at.block, at.offset + mark.len()), false);
    }

    pub(super) fn finish_style(&mut self) -> bool {
        let head = self.head();
        if !(self.live || self.commands)
            || !self.selection.is_empty()
            || head.field != Field::Text
            || self.is_composing()
        {
            return false;
        }
        let line = self.head_text();
        for mark in ["**", "~~"] {
            if line[head.offset..].starts_with(mark) && line[..head.offset].contains(mark) {
                let revision = self.revision;
                self.inline_marks(Pos::text(head.block, head.offset + mark.len()));
                return self.revision != revision;
            }
        }
        false
    }

    /// Enter: on in a new row, or out of an empty item of a list.
    pub fn enter(&mut self) {
        self.finish_style();
        let joins = self.delete_selection();
        let head = self.head();
        let row = &self.blocks[head.block];
        match (head.field, &row.kind) {
            (Field::Name, _) => self.select(Pos::text(head.block, row.line.text.len()), false),
            // Keep adjacent properties together. Enter never splits a value between two fields.
            (Field::Text, _)
                if row.is_property()
                    && self
                        .blocks
                        .get(head.block + 1)
                        .is_some_and(|next| next.is_property() || next == &Block::default()) =>
            {
                self.select(
                    Pos::text(head.block + 1, self.blocks[head.block + 1].line.text.len()),
                    false,
                );
            }
            (Field::Cell(at, column), BlockKind::Table { rows }) if at + 1 < rows.len() => {
                let field = Field::Cell(at + 1, column);
                let offset = row.text_of(field).len();
                self.select(Pos { field, offset, ..head }, false);
            }
            (Field::Cell(..), _) | (_, BlockKind::Divider | BlockKind::Image { .. }) => {
                self.insert_after(head.block, Block::default());
            }
            (_, kind) if row.line.text.is_empty() && kind.following() != BlockKind::Text => {
                self.set_plain(head, joins);
            }
            (_, kind) => {
                let new = Block {
                    kind: kind.following(),
                    column: row.column,
                    depth: if kind.is_list() { row.depth } else { 0 },
                    ..Block::default()
                };
                let after = Pos::text(head.block + 1, 0).into();
                if head.offset == 0 && !row.line.text.is_empty() {
                    // The row stays what it is, and makes room above it.
                    self.edit(head.block..head.block, vec![new], after, false);
                    return;
                }
                let end = row.line.text.len();
                let first = Block {
                    line: row.line.slice(0..head.offset),
                    ..row.clone()
                };
                let second = Block {
                    line: row.line.slice(head.offset..end),
                    ..new
                };
                self.edit(head.block..head.block + 1, vec![first, second], after, joins);
            }
        }
    }

    fn set_plain(&mut self, at: Pos, join: bool) {
        self.edit_row(at.block, at.into(), join, |row| {
            row.kind = BlockKind::Text;
            row.depth = 0;
        });
    }

    /// Backspace, or Delete with `forward`.
    pub fn delete(&mut self, forward: bool, reach: Reach) {
        let run = self.run;
        if self.delete_selection() {
            return;
        }
        let head = self.head();
        let edge = if forward { self.head_text().len() } else { 0 };
        if head.offset != edge {
            let to = self.beside(head, forward, reach);
            let (from, to) = (head.offset.min(to.offset), head.offset.max(to.offset));
            let after = Pos { offset: from, ..head };
            let goes_on = run == Some((head, true)) && reach == Reach::Character;
            self.edit_row(head.block, after.into(), goes_on, |row| {
                row.replace(head.field, from..to, &"".into());
            });
            self.run = Some((after, true));
            return;
        }
        if head.field != Field::Text {
            return;
        }
        if forward {
            if head.block + 1 < self.blocks.len() {
                self.join_after(head.block, head);
            }
        } else if self.blocks[head.block].kind != BlockKind::Text {
            self.set_plain(head, false);
        } else if head.block > 0 {
            let before = head.block - 1;
            let end = Pos::end_of(&self.blocks, before);
            if self.blocks[before].kind == BlockKind::Divider {
                self.edit(before..head.block, vec![], Pos::text(before, 0).into(), false);
            } else {
                self.join_after(before, end);
            }
        }
    }

    /// Joins the row after `block` to it, with the cursor at `at`.
    fn join_after(&mut self, block: usize, at: Pos) {
        let (first, second) = (&self.blocks[block], &self.blocks[block + 1]);
        if second.is_blank() || second.kind == BlockKind::Divider {
            self.edit(block + 1..block + 2, vec![], at.into(), false);
        } else if first.is_blank() || first.kind == BlockKind::Divider {
            let after = Pos::start_of(&self.blocks, block + 1);
            self.edit(block..block + 1, vec![], Pos { block, ..after }.into(), false);
        } else if first.kind.flows() && second.kind.flows() {
            let mut joined = first.clone();
            joined.line.append(&second.line);
            self.edit(block..block + 2, vec![joined], at.into(), false);
        } else {
            // A table or an image does not take a text in: the cursor only goes there.
            self.select(at, false);
        }
    }

    /// Move directly between prompted fields when filling in a template.
    pub fn tab_input(&mut self, back: bool) -> bool {
        let head = self.head();
        if head.field != Field::Text || !self.blocks[head.block].is_input() {
            return false;
        }
        let next = if back {
            self.blocks[..head.block].iter().rposition(Block::is_input)
        } else {
            self.blocks
                .iter()
                .enumerate()
                .skip(head.block + 1)
                .find(|(_, block)| block.is_input())
                .map(|(i, _)| i)
        };
        let Some(block) = next else { return false };
        self.select(Pos::text(block, self.blocks[block].line.text.len()), false);
        true
    }

    /// Tab, or Shift+Tab with `back`: in a table and in a property on to the next text, and in a list it indents. Gives
    /// whether it did any of these.
    pub fn tab(&mut self, back: bool) -> bool {
        let head = self.head();
        if head.field != Field::Text || self.blocks[head.block].has(Field::Name) {
            let Some((block, field)) = self.neighbour(head.block, head.field, !back) else {
                return false;
            };
            let offset = self.text_of(block, field).len();
            self.select(Pos { block, field, offset }, false);
            return true;
        }
        let (start, end) = self.selection.ordered();
        let rows = start.block..end.block + 1;
        if !self.blocks[rows.clone()].iter().any(|row| row.kind.is_list()) {
            return false;
        }
        let mut new = self.blocks[rows.clone()].to_vec();
        for row in new.iter_mut().filter(|row| row.kind.is_list()) {
            row.depth = if back {
                row.depth.saturating_sub(1)
            } else {
                (row.depth + 1).min(MAX_DEPTH)
            };
        }
        self.edit(rows, new, self.selection, false);
        true
    }

    // ---- Looks ----

    /// Changes the looks of what is selected.
    fn restyle(&mut self, change: impl Fn(&mut Line, Range<usize>)) {
        let parts: Vec<_> = self.selected_text().collect();
        let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
            return;
        };
        let rows = first.0..last.0 + 1;
        let mut new = self.blocks[rows.clone()].to_vec();
        for (block, field, range) in parts {
            if let Some(line) = new[block - rows.start].line_mut(field) {
                change(line, range);
            }
        }
        self.edit(rows, new, self.selection, false);
    }

    /// Puts a look on what is selected, or takes it off when all of that has it.
    pub fn toggle_style(&mut self, style: &LineStyle) {
        if self.is_styled(style) {
            self.restyle(|line, range| line.clear(&range, |of| of == style));
        } else {
            self.restyle(|line, range| line.add(range, style.clone()));
        }
    }

    pub fn clear_color(&mut self) {
        self.restyle(|line, range| line.clear(&range, |of| matches!(of, LineStyle::Color(_))));
    }

    pub fn set_link(&mut self, target: &str) {
        self.restyle(|line, range| line.add(range, LineStyle::Link(target.to_owned())));
    }

    pub fn clear_link(&mut self) {
        self.restyle(|line, range| line.clear(&range, |of| matches!(of, LineStyle::Link(_))));
    }

    // ---- Whole rows ----

    /// Makes rows of another kind, those that keep their line in it.
    pub fn set_kind(&mut self, rows: Range<usize>, kind: &BlockKind) {
        let mut new = self.blocks[rows.clone()].to_vec();
        let mut after = self.selection;
        for (i, row) in new.iter_mut().enumerate() {
            if !row.kind.flows() {
                continue;
            }
            if self.live {
                after.shift_prefix(rows.start + i, markdown::restore_heading(row), 0);
            }
            if row.is_property() && !matches!(kind, BlockKind::Property { .. }) {
                row.span = 0;
            }
            row.kind = kind.clone();
            if !kind.is_list() {
                row.depth = 0;
            }
        }
        self.edit(rows, new, after, false);
        // The name of a property may be gone.
        self.clamp();
    }

    /// Whether a row of these has a text that can become its hint.
    pub fn can_hide_text(&self, rows: &Range<usize>) -> bool {
        self.blocks[rows.clone()].iter().any(Block::hides_text)
    }

    /// Makes the text of each row its hint, without its looks.
    pub fn hide_text(&mut self, rows: Range<usize>) {
        let mut new = self.blocks[rows.clone()].to_vec();
        for row in new.iter_mut().filter(|row| row.hides_text()) {
            row.hint = std::mem::take(&mut row.line).text;
        }
        self.edit(rows, new, self.selection, false);
        self.clamp();
    }

    /// Whether a row of these shows a hint that can become its text.
    pub fn can_show_hint(&self, rows: &Range<usize>) -> bool {
        self.blocks[rows.clone()].iter().any(Block::shows_hint)
    }

    /// Makes the hint of each empty row its text.
    pub fn show_hint(&mut self, rows: Range<usize>) {
        let mut new = self.blocks[rows.clone()].to_vec();
        for row in new.iter_mut().filter(|row| row.shows_hint()) {
            row.line = one_line(&std::mem::take(&mut row.hint)).into();
        }
        self.edit(rows, new, self.selection, false);
    }

    pub fn toggle_done(&mut self, block: usize) {
        if let BlockKind::Todo(done) = self.blocks[block].kind {
            self.edit_row(block, self.selection, false, |row| row.kind = BlockKind::Todo(!done));
        }
    }

    pub fn empty_width(&self, key: &str) -> Option<u8> {
        self.slot_percent.and_then(|percent| percent(key)).or_else(|| {
            self.image_sizes
                .iter()
                .find(|frame| frame.suffix == key)
                .map(|frame| frame.percent)
        })
    }

    fn placeholder(&self, key: &str) -> bool {
        key.is_empty() || self.empty_width(key).is_some()
    }

    pub fn is_empty_image(&self, block: usize) -> bool {
        matches!(self.blocks.get(block).map(|row| &row.kind), Some(BlockKind::Image { key }) if self.placeholder(key))
    }

    pub fn fill_image(&mut self, block: usize, mut key: String) {
        if !key.is_empty() && self.is_empty_image(block) {
            self.edit_row(block, self.selection, false, |row| {
                if let BlockKind::Image { key: slot } = &mut row.kind {
                    key.push_str(slot);
                    *slot = key;
                }
            });
        }
    }

    /// The row can have moved or been replaced while the menu or picker was open.
    pub fn replace_image(&mut self, block: usize, expected: &str, key: String) {
        if (!key.is_empty() || self.placeholder(expected))
            && key != expected
            && matches!(self.blocks.get(block).map(|row| &row.kind), Some(BlockKind::Image { key }) if key == expected)
        {
            self.edit_row(block, self.selection, false, |row| row.kind = BlockKind::Image { key });
        }
    }

    pub fn set_span(&mut self, rows: Range<usize>, span: u8) {
        let mut new = self.blocks[rows.clone()].to_vec();
        for block in &mut new {
            if !matches!(block.kind, BlockKind::Table { .. } | BlockKind::Divider) {
                block.span = span.min(4);
            }
        }
        if self.blocks[rows.clone()] != new {
            self.edit(rows, new, self.selection, false);
        }
    }

    pub fn duplicate(&mut self, rows: Range<usize>) {
        let new = self.blocks[rows.clone()].to_vec();
        let after = Selection {
            anchor: Pos::start_of(&self.blocks, rows.start),
            head: Pos::end_of(&self.blocks, rows.end - 1),
        };
        let after = if rows.len() == 1 { after.head.into() } else { after };
        self.edit(rows.end..rows.end, new, after.moved(|block| block + rows.len()), false);
    }

    pub fn delete_rows(&mut self, rows: Range<usize>) {
        let after = if rows.end < self.blocks.len() {
            Pos {
                block: rows.start,
                ..Pos::start_of(&self.blocks, rows.end)
            }
        } else if rows.start > 0 {
            Pos::end_of(&self.blocks, rows.start - 1)
        } else {
            Pos::text(0, 0)
        };
        self.edit(rows, vec![], after.into(), false);
    }

    fn section(&self, block: usize) -> Range<usize> {
        let Some(column) = self.blocks[block].column else {
            return block..block + 1;
        };
        let same = |b: &Block| b.column.is_some_and(|c| c.group == column.group);
        let left = self.blocks[..block].iter().rev().take_while(|b| same(b)).count();
        let right = self.blocks[block..].iter().take_while(|b| same(b)).count();
        block - left..block + right
    }

    fn new_column(&self) -> PageColumn {
        let group = self
            .blocks
            .iter()
            .filter_map(|b| b.column.map(|c| c.group))
            .max()
            .unwrap_or(0)
            .wrapping_add(1);
        PageColumn {
            group,
            right: false,
            split: 50,
        }
    }

    pub fn add_column(&mut self, block: usize) {
        let column = self.new_column();
        let mut left = self.blocks[block].clone();
        left.span = 0;
        left.column = Some(column);
        let right = Block {
            column: Some(PageColumn { right: true, ..column }),
            ..Block::default()
        };
        self.edit(
            block..block + 1,
            vec![left, right],
            Pos::text(block + 1, 0).into(),
            false,
        );
    }

    pub fn below_columns(&mut self, block: usize) {
        let end = self.section(block).end;
        self.edit(end..end, vec![Block::default()], Pos::text(end, 0).into(), false);
    }

    pub fn layout_columns(&mut self, block: usize, split: Option<u8>) {
        let range = self.section(block);
        let mut new = self.blocks[range.clone()].to_vec();
        for b in &mut new {
            b.column = b.column.and_then(|col| split.map(|split| PageColumn { split, ..col }));
            b.span = 0;
        }
        if new != self.blocks[range.clone()] {
            self.edit(range, new, self.selection, false);
        }
    }

    /// Use the current blank line or preserve what was already written and add below it.
    pub fn insert_choice(&mut self, block: usize, action: Insert) {
        let kind = match action {
            Insert::Column => return self.add_column(block),
            Insert::BelowColumns => return self.below_columns(block),
            Insert::Block(kind) => kind,
        };
        let current = &self.blocks[block];
        let empty = current.is_blank() && current.hint.is_empty();
        let at = block + usize::from(!empty);
        let mut row = Block::new(kind, "");
        row.column = current.column;
        if row.is_property() {
            row.span = 1;
        }
        let after = Pos {
            block: at,
            field: row.first_field(),
            offset: 0,
        };
        // On a blank page leave the body available to click below the first property.
        let end = if row.is_property() && self.blocks.len() == 1 && current == &Block::default() {
            at
        } else {
            block + 1
        };
        self.edit(at..end, vec![row], after.into(), false);
    }

    pub fn drop_rows(&mut self, rows: Range<usize>, landing: Landing) {
        let (to, target, beside) = match landing {
            Landing::Before(i) => (i, self.blocks[i].column, None),
            Landing::After(i) => (i + 1, self.blocks[i].column, None),
            Landing::Outside { block, after } => {
                let section = self.section(block);
                (if after { section.end } else { section.start }, None, None)
            }
            Landing::Beside { block, right } => {
                if rows.contains(&block) {
                    return;
                }
                let column = self.new_column();
                (
                    block + usize::from(right),
                    Some(PageColumn { right, ..column }),
                    Some((
                        block,
                        PageColumn {
                            right: !right,
                            ..column
                        },
                    )),
                )
            }
        };
        if rows.start < to && to < rows.end {
            return;
        }
        let mut range = rows.start.min(to)..rows.end.max(to);
        if let Some((i, _)) = beside {
            range.start = range.start.min(i);
            range.end = range.end.max(i + 1);
        }
        let mut new = self.blocks[range.clone()].to_vec();
        if let Some((i, column)) = beside {
            let anchor = &mut new[i - range.start];
            anchor.column = Some(column);
            anchor.span = 0;
        }
        let start = rows.start - range.start;
        for b in &mut new[start..start + rows.len()] {
            b.column = target;
            if target.is_some() {
                b.span = 0;
            }
        }
        let at = if to <= rows.start { to } else { to - rows.len() };
        if at < rows.start {
            new[at - range.start..rows.end - range.start].rotate_right(rows.len());
        } else if at > rows.start {
            new[start..to - range.start].rotate_left(rows.len());
        }
        if self.blocks[range.clone()] != new {
            let after = Pos {
                block: at,
                field: new[at - range.start].first_field(),
                offset: 0,
            };
            self.edit(range, new, after.into(), false);
        }
    }

    /// Moves rows to before the row `to`.
    pub fn move_rows(&mut self, rows: Range<usize>, to: usize) {
        if (rows.start..=rows.end).contains(&to) {
            return;
        }
        let (range, turn) = if to < rows.start {
            (to..rows.end, rows.start - to)
        } else {
            (rows.start..to, rows.len())
        };
        let mut new = self.blocks[range.clone()].to_vec();
        new.rotate_left(turn);
        let after = self.selection.moved(|block| {
            if rows.contains(&block) {
                if to < rows.start {
                    block - rows.start + to
                } else {
                    block + to - rows.end
                }
            } else if (to..rows.start).contains(&block) {
                block + rows.len()
            } else if (rows.end..to).contains(&block) {
                block - rows.len()
            } else {
                block
            }
        });
        self.edit(range, new, after, false);
    }

    pub(super) fn append(&mut self, rows: Vec<Block>) {
        self.commit();
        let end = self.blocks.len();
        let at = end - usize::from(self.blocks.last() == Some(&Block::default()));
        let mut after = Pos::end_of(&rows, rows.len() - 1);
        after.block += at;
        self.edit(at..end, rows, after.into(), false);
    }

    /// Puts a row that is not a text where the cursor is: in place of an empty row, or after the row. A divider and an
    /// image get a row after them to write on in.
    pub fn insert_row(&mut self, mut row: Block) {
        self.commit();
        let block = self.head().block;
        let current = &self.blocks[block];
        row.column = current.column;
        let replaced = usize::from(current.is_blank() && current.span == 0 && current.hint.is_empty());
        let at = block + 1 - replaced;
        let on = row.kind == BlockKind::Divider
            || (row.span == 0 && matches!(&row.kind, BlockKind::Image { key } if !self.placeholder(key)));
        let after = Pos {
            block: at + usize::from(on),
            field: if on { Field::Text } else { row.first_field() },
            offset: 0,
        };
        let mut new = vec![row];
        if on {
            new.push(Block {
                column: current.column,
                ..Block::default()
            });
        }
        self.edit(at..at + replaced, new, after.into(), false);
    }

    /// Takes out what was written to look for a row to insert, `range` of the row the cursor is in.
    pub fn take_back(&mut self, range: Range<usize>) {
        let block = self.head().block;
        self.edit_row(block, Pos::text(block, range.start).into(), true, |row| {
            row.line.replace(range, &"".into());
        });
    }

    /// The row and the column of the table `block` that a change to it is by: the cursor's, or the last.
    fn cell_of(&self, block: usize) -> Option<(usize, usize)> {
        match (self.head(), self.blocks[block].last_field()) {
            (head, _) if head.block == block && matches!(head.field, Field::Cell(..)) => match head.field {
                Field::Cell(row, column) => Some((row, column)),
                _ => None,
            },
            (_, Field::Cell(row, column)) => Some((row, column)),
            _ => None,
        }
    }

    pub fn can_edit_table(&self, block: usize, edit: TableEdit) -> bool {
        match (&self.blocks[block].kind, edit) {
            (BlockKind::Table { rows }, TableEdit::DeleteRow) => rows.len() > 1,
            (BlockKind::Table { rows }, TableEdit::DeleteColumn) => rows[0].len() > 1,
            (BlockKind::Table { .. }, _) => true,
            _ => false,
        }
    }

    pub fn edit_table(&mut self, block: usize, edit: TableEdit) {
        let Some((mut row, mut column)) = self.cell_of(block).filter(|_| self.can_edit_table(block, edit)) else {
            return;
        };
        let mut new = self.blocks[block].clone();
        let BlockKind::Table { rows } = &mut new.kind else {
            return;
        };
        match edit {
            TableEdit::RowAbove | TableEdit::RowBelow => {
                row += usize::from(edit == TableEdit::RowBelow);
                rows.insert(row, vec![Line::default(); rows[0].len()]);
            }
            TableEdit::ColumnLeft | TableEdit::ColumnRight => {
                column += usize::from(edit == TableEdit::ColumnRight);
                rows.iter_mut().for_each(|row| row.insert(column, Line::default()));
            }
            TableEdit::DeleteRow => {
                rows.remove(row);
                row = row.min(rows.len() - 1);
            }
            TableEdit::DeleteColumn => {
                rows.iter_mut().for_each(|row| {
                    row.remove(column);
                });
                column = column.min(rows[0].len() - 1);
            }
        }
        let field = Field::Cell(row, column);
        let after = Pos {
            block,
            field,
            offset: new.text_of(field).len(),
        };
        self.edit(block..block + 1, vec![new], after.into(), false);
    }

    /// Puts rows in place of what is selected. In a text that holds no rows, a cell or a name, they come as one line.
    pub fn paste(&mut self, mut rows: Vec<Block>) {
        self.commit();
        if rows.is_empty() {
            return;
        }
        let joins = self.make_room();
        let head = self.head();
        let current = self.blocks[head.block].clone();
        if head.field != Field::Text || matches!(current.kind, BlockKind::Image { .. }) {
            let mut line = Line::default();
            for row in &rows {
                for field in row.fields() {
                    let part = row.slice(field, 0..row.text_of(field).len());
                    if !line.text.is_empty() && !part.text.is_empty() {
                        line.append(&" ".into());
                    }
                    line.append(&part);
                }
            }
            return self.insert(&line, joins);
        }
        if let [row] = &rows[..]
            && row.kind == BlockKind::Text
        {
            return self.insert(&row.line, joins);
        }
        let first = Block {
            line: current.line.slice(0..head.offset),
            ..current.clone()
        };
        let tail = current.line.slice(head.offset..current.line.text.len());
        if rows[0].kind == BlockKind::Text {
            // The first row goes on from what is before the cursor.
            let line = std::mem::take(&mut rows[0].line);
            rows[0] = first;
            rows[0].line.append(&line);
        } else if !first.line.text.is_empty() {
            rows.insert(0, first);
        }
        let mut after = Pos::end_of(&rows, rows.len() - 1);
        after.block += head.block;
        if !tail.text.is_empty() {
            match rows.last_mut().filter(|row| row.kind.flows()) {
                Some(last) => last.line.append(&tail),
                None => rows.push(Block::new(BlockKind::Text, tail)),
            }
        }
        if let Some(column) = current.column {
            for row in &mut rows {
                row.column = Some(column);
                row.span = 0;
            }
        }
        self.edit(head.block..head.block + 1, rows, after.into(), joins);
    }
}

#[cfg(test)]
mod tests;
