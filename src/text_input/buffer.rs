//! The text of a field and what editing does to it, apart from drawing: what `gpui::EntityInputHandler` needs of a
//! field, in the UTF-16 offsets the platform's IME speaks.
//!
//! Adapted from Gasho.GPUI's `text_edit.rs` (4rtofl, MPL-2.0).

use std::{cell::Cell, ops::Range};

/// The text of a field, its selection and the IME's text not committed yet.
///
/// Offsets inside are UTF-8 bytes, always on a character boundary; those from and to the IME are UTF-16 units.
#[derive(Debug, Clone, Default)]
pub(crate) struct TextBuffer {
    text: String,
    selected_range: Range<usize>,
    /// Whether the cursor is at the start of the selection.
    selection_reversed: bool,
    /// The IME's text still being composed.
    marked_range: Option<Range<usize>>,
    multiline: bool,
    /// HTML's `maxlength`: the most UTF-16 units typing, pasting and the IME may make the text.
    max_length: Option<usize>,
    /// The place looked up last, on a character boundary of the text. The next one is counted from it: the IME asks
    /// about places close to each other, many times a frame, and a long text is slow to count from its start.
    last_place: Cell<Place>,
}

/// One place in the text, in both units.
#[derive(Debug, Clone, Copy, Default)]
struct Place {
    utf8: usize,
    utf16: usize,
}

impl TextBuffer {
    /// An empty buffer. A multiline one keeps the line breaks it is given; another drops them.
    pub fn new(multiline: bool) -> Self {
        Self {
            multiline,
            ..Self::default()
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_multiline(&self) -> bool {
        self.multiline
    }

    /// Makes the buffer keep line breaks or not; a single-line one drops those it has.
    pub fn set_multiline(&mut self, multiline: bool) {
        self.multiline = multiline;
        let text = self.text.clone();
        self.set_text(&text);
    }

    pub fn set_max_length(&mut self, max_length: Option<usize>) {
        self.max_length = max_length;
    }

    pub fn selected_range(&self) -> Range<usize> {
        self.selected_range.clone()
    }

    pub fn selection_reversed(&self) -> bool {
        self.selection_reversed
    }

    pub fn marked_range(&self) -> Option<Range<usize>> {
        self.marked_range.clone()
    }

    /// Whether the IME is composing: Enter and the arrows then belong to it.
    pub fn is_composing(&self) -> bool {
        self.marked_range.is_some()
    }

    /// Where the cursor is: the end of the selection it moves.
    pub fn cursor(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    /// Whether the cursor sits on the first logical line (no `\n` before it).
    pub fn is_on_first_line(&self) -> bool {
        !self.text[..self.cursor()].contains('\n')
    }

    /// Whether the cursor sits on the last logical line (no `\n` after it).
    pub fn is_on_last_line(&self) -> bool {
        !self.text[self.cursor()..].contains('\n')
    }

    /// The UTF-8 offset of a UTF-16 one: back to the start of the character it falls in, and to the end past it.
    pub fn offset_from_utf16(&self, offset: usize) -> usize {
        self.place(|at| at.utf16 > offset).utf8
    }

    /// The UTF-16 offset of a UTF-8 one: back to the start of the character it falls in, and to the end past it.
    pub fn offset_to_utf16(&self, offset: usize) -> usize {
        self.place(|at| at.utf8 > offset).utf16
    }

    /// The last character boundary that is not `past` what is looked for.
    fn place(&self, past: impl Fn(Place) -> bool) -> Place {
        let mut at = self.last_place.get();
        for c in self.text[..at.utf8].chars().rev() {
            if !past(at) {
                break;
            }
            at.utf8 -= c.len_utf8();
            at.utf16 -= c.len_utf16();
        }
        for c in self.text[at.utf8..].chars() {
            let next = Place {
                utf8: at.utf8 + c.len_utf8(),
                utf16: at.utf16 + c.len_utf16(),
            };
            if past(next) {
                break;
            }
            at = next;
        }
        self.last_place.set(at);
        at
    }

    /// Puts `new` in place of `range` in the text. Every edit of a part goes through here, so that the place looked up
    /// last stays right.
    fn splice(&mut self, range: Range<usize>, new: &str) {
        if self.last_place.get().utf8 > range.start {
            self.place(|at| at.utf8 > range.start);
        }
        self.text.replace_range(range, new);
    }

    pub fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        let (start, end) = (self.offset_from_utf16(range.start), self.offset_from_utf16(range.end));
        start.min(end)..start.max(end)
    }

    pub fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        let (start, end) = (self.offset_to_utf16(range.start), self.offset_to_utf16(range.end));
        start.min(end)..start.max(end)
    }

    /// The text in a UTF-16 range, with the range it took once on character boundaries.
    pub fn text_for_range(&self, range_utf16: &Range<usize>) -> (String, Range<usize>) {
        let range = self.range_from_utf16(range_utf16);
        let actual = self.range_to_utf16(&range);
        (self.text[range].to_owned(), actual)
    }

    /// Puts `new_text` in place of the UTF-16 range, or of the text being composed, or of the selection, and ends
    /// the composition: what the IME commits and what is typed.
    pub fn replace_text_in_range(&mut self, range_utf16: Option<Range<usize>>, new_text: &str) {
        let range = self.target(range_utf16);
        let new_text = self.limit(&range, &self.clean(new_text));
        self.splice(range.clone(), &new_text);
        self.collapse(range.start + new_text.len());
        self.marked_range = None;
    }

    /// Puts the IME's text being composed in place of the UTF-16 range, or of the text composed so far, or of the
    /// selection. `new_selected_range_utf16` is the selection in `new_text`; without it the cursor goes after it.
    ///
    /// The text being composed may pass the maximum length, as in a browser: what is committed is cut to it.
    pub fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
    ) {
        let range = self.target(range_utf16);
        let new_text = self.clean(new_text);
        self.splice(range.clone(), &new_text);
        let start = range.start;
        self.marked_range = (!new_text.is_empty()).then(|| start..start + new_text.len());
        let within = |offset: usize| {
            let mut utf16 = 0;
            for (at, c) in new_text.char_indices() {
                if utf16 + c.len_utf16() > offset {
                    return start + at;
                }
                utf16 += c.len_utf16();
            }
            start + new_text.len()
        };
        match new_selected_range_utf16 {
            Some(selected) => {
                let (a, b) = (within(selected.start), within(selected.end));
                self.selected_range = a.min(b)..a.max(b);
                self.selection_reversed = false;
            }
            None => self.collapse(start + new_text.len()),
        }
    }

    /// Commits the text being composed as it is, cut to the maximum length.
    pub fn unmark_text(&mut self) {
        if let Some(marked) = self.marked_range.take() {
            let composed = self.text[marked.clone()].to_owned();
            self.splice(marked.clone(), "");
            let kept = self.limit(&(marked.start..marked.start), &composed);
            self.splice(marked.start..marked.start, &kept);
            let cursor = self.cursor().min(marked.start + kept.len());
            self.collapse(cursor);
        }
    }

    /// One character left, or to the start of the selection; with `extend`, the selection's moving end.
    pub fn move_left(&mut self, extend: bool) {
        if !extend && !self.selected_range.is_empty() {
            self.collapse(self.selected_range.start);
        } else {
            self.go(self.previous_boundary(self.cursor()), extend);
        }
    }

    /// One character right, or to the end of the selection; with `extend`, the selection's moving end.
    pub fn move_right(&mut self, extend: bool) {
        if !extend && !self.selected_range.is_empty() {
            self.collapse(self.selected_range.end);
        } else {
            self.go(self.next_boundary(self.cursor()), extend);
        }
    }

    /// To the start of the word before the cursor.
    pub fn move_word_left(&mut self, extend: bool) {
        self.go(self.previous_word_start(self.cursor()), extend);
    }

    /// To the end of the word after the cursor.
    pub fn move_word_right(&mut self, extend: bool) {
        self.go(self.next_word_end(self.cursor()), extend);
    }

    /// To the start of the cursor's line.
    pub fn move_home(&mut self, extend: bool) {
        let cursor = self.cursor();
        let start = self.text[..cursor].rfind('\n').map_or(0, |at| at + 1);
        self.go(start, extend);
    }

    /// To the end of the cursor's line.
    pub fn move_end(&mut self, extend: bool) {
        let cursor = self.cursor();
        let end = self.text[cursor..].find('\n').map_or(self.text.len(), |at| cursor + at);
        self.go(end, extend);
    }

    /// To a UTF-8 offset, such as where the mouse points: back to the start of the character it falls in.
    pub fn move_to(&mut self, offset: usize, extend: bool) {
        let mut offset = offset.min(self.text.len());
        while !self.text.is_char_boundary(offset) {
            offset -= 1;
        }
        self.go(offset, extend);
    }

    pub fn select_all(&mut self) {
        self.selected_range = 0..self.text.len();
        self.selection_reversed = false;
    }

    /// Selects the word at a UTF-8 offset (what a double click selects), or the run of spaces or the mark there.
    pub fn select_word_at(&mut self, offset: usize) {
        let offset = offset.min(self.text.len());
        let class_at = |at: usize| self.text[at..].chars().next().map(char_class);
        let Some(class) = class_at(offset).or_else(|| {
            let before = self.previous_boundary(offset);
            (before < offset).then(|| class_at(before)).flatten()
        }) else {
            return;
        };
        let mut start = offset;
        while let Some((at, c)) = self.text[..start].char_indices().next_back() {
            if char_class(c) != class {
                break;
            }
            start = at;
        }
        let mut end = start;
        for c in self.text[start..].chars() {
            if char_class(c) != class {
                break;
            }
            end += c.len_utf8();
        }
        self.selected_range = start..end;
        self.selection_reversed = false;
    }

    /// Selects the paragraph at a UTF-8 offset (what a triple click selects), without its line break.
    pub fn select_paragraph_at(&mut self, offset: usize) {
        let offset = offset.min(self.text.len());
        let start = self.text[..offset].rfind('\n').map_or(0, |at| at + 1);
        let end = self.text[offset..].find('\n').map_or(self.text.len(), |at| offset + at);
        self.selected_range = start..end;
        self.selection_reversed = false;
    }

    /// Deletes the selection, or the character before the cursor.
    pub fn backspace(&mut self) {
        if self.selected_range.is_empty() {
            self.go(self.previous_boundary(self.cursor()), true);
        }
        self.insert("");
    }

    /// Deletes the selection, or the word before the cursor.
    pub fn backspace_word(&mut self) {
        if self.selected_range.is_empty() {
            self.go(self.previous_word_start(self.cursor()), true);
        }
        self.insert("");
    }

    /// Deletes the selection, or the line before the cursor.
    pub fn backspace_line(&mut self) {
        if self.selected_range.is_empty() {
            self.move_home(true);
        }
        self.insert("");
    }

    /// Deletes the selection, or the character after the cursor.
    pub fn delete(&mut self) {
        if self.selected_range.is_empty() {
            self.go(self.next_boundary(self.cursor()), true);
        }
        self.insert("");
    }

    /// Deletes the selection, or the word after the cursor.
    pub fn delete_word(&mut self) {
        if self.selected_range.is_empty() {
            self.go(self.next_word_end(self.cursor()), true);
        }
        self.insert("");
    }

    /// The selection's text, if anything is selected.
    pub fn selected_text(&self) -> Option<&str> {
        (!self.selected_range.is_empty()).then(|| &self.text[self.selected_range.clone()])
    }

    /// Deletes the selection, giving back its text.
    pub fn cut(&mut self) -> Option<String> {
        let text = self.selected_text()?.to_owned();
        self.insert("");
        Some(text)
    }

    /// Puts `text` in place of the selection, the cursor after it, as much of it as the maximum length leaves room
    /// for. A line break stays only in a multiline buffer.
    pub fn insert(&mut self, text: &str) {
        let range = self.selected_range.clone();
        let text = self.limit(&range, &self.clean(text));
        self.splice(range.clone(), &text);
        self.collapse(range.start + text.len());
        self.marked_range = None;
    }

    /// Replaces the whole text, the cursor at its end. The maximum length does not cut it, as setting an
    /// `<input>`'s value does not.
    pub fn set_text(&mut self, text: &str) {
        self.text = self.clean(text);
        self.last_place.take();
        self.collapse(self.text.len());
        self.marked_range = None;
    }

    /// Puts `new` in place of `range`, keeping the selection on the text around it. What was selected in `range` ends
    /// up after `new`.
    pub fn replace_around_cursor(&mut self, range: Range<usize>, new: &str) {
        self.splice(range.clone(), new);
        let moved = |at: usize| {
            if at <= range.start {
                at
            } else {
                range.start + new.len() + at.saturating_sub(range.end)
            }
        };
        self.selected_range = moved(self.selected_range.start)..moved(self.selected_range.end);
    }

    /// What editing replaces: the UTF-16 range given, else the text being composed, else the selection.
    fn target(&self, range_utf16: Option<Range<usize>>) -> Range<usize> {
        match range_utf16 {
            Some(range) => self.range_from_utf16(&range),
            None => self.marked_range.clone().unwrap_or_else(|| self.selected_range.clone()),
        }
    }

    /// As much of `text`, put in place of `range`, as keeps the text within the maximum length.
    fn limit(&self, range: &Range<usize>, text: &str) -> String {
        let Some(max) = self.max_length else {
            return text.to_owned();
        };
        let kept = self.text[..range.start].encode_utf16().count() + self.text[range.end..].encode_utf16().count();
        let mut room = max.saturating_sub(kept);
        let mut end = 0;
        for c in text.chars() {
            if c.len_utf16() > room {
                break;
            }
            room -= c.len_utf16();
            end += c.len_utf8();
        }
        text[..end].to_owned()
    }

    fn clean(&self, text: &str) -> String {
        if self.multiline {
            text.replace("\r\n", "\n")
                .chars()
                .map(|c| if c == '\r' { '\n' } else { c })
                .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
                .collect()
        } else {
            // A browser's `<input>` drops line breaks pasted into it.
            text.chars().filter(|c| !c.is_control()).collect()
        }
    }

    fn collapse(&mut self, offset: usize) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
    }

    /// Moves the cursor to `offset`, keeping the other end of the selection with `extend`.
    fn go(&mut self, offset: usize, extend: bool) {
        if !extend {
            self.collapse(offset);
            return;
        }
        let anchor = if self.selection_reversed {
            self.selected_range.end
        } else {
            self.selected_range.start
        };
        self.selection_reversed = offset < anchor;
        self.selected_range = anchor.min(offset)..anchor.max(offset);
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.text[..offset].char_indices().next_back().map_or(0, |(at, _)| at)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.text[offset..]
            .chars()
            .next()
            .map_or(self.text.len(), |c| offset + c.len_utf8())
    }

    /// Back over the spaces and marks before `offset`, then over the word before them.
    fn previous_word_start(&self, offset: usize) -> usize {
        let mut at = offset;
        let mut in_word = false;
        while let Some((start, c)) = self.text[..at].char_indices().next_back() {
            let word = char_class(c) == CharClass::Word;
            if in_word && !word {
                break;
            }
            in_word |= word;
            at = start;
        }
        at
    }

    /// Forward over the spaces and marks after `offset`, then over the word after them.
    fn next_word_end(&self, offset: usize) -> usize {
        let mut at = offset;
        let mut in_word = false;
        for c in self.text[offset..].chars() {
            let word = char_class(c) == CharClass::Word;
            if in_word && !word {
                break;
            }
            in_word |= word;
            at += c.len_utf8();
        }
        at
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Word,
    Space,
    Mark,
}

fn char_class(c: char) -> CharClass {
    if c.is_alphanumeric() || c == '_' {
        CharClass::Word
    } else if c.is_whitespace() {
        CharClass::Space
    } else {
        CharClass::Mark
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(text: &str) -> TextBuffer {
        let mut buffer = TextBuffer::new(false);
        buffer.set_text(text);
        buffer
    }

    // The IME counts in UTF-16 and the buffer in UTF-8: a character of each width must map both ways.
    #[test]
    fn utf16_offsets_map_to_utf8_on_character_boundaries() {
        let buffer = buffer("aあ😀b");
        assert_eq!(buffer.offset_from_utf16(1), 1);
        assert_eq!(buffer.offset_from_utf16(2), 4);
        // Inside the surrogate pair: back to the start of the emoji.
        assert_eq!(buffer.offset_from_utf16(3), 4);
        assert_eq!(buffer.offset_from_utf16(4), 8);
        assert_eq!(buffer.offset_to_utf16(8), 4);
        assert_eq!(buffer.offset_to_utf16(9), 5);
    }

    // Places are counted from the one looked up last, so they must come out right in any order and after any edit.
    #[test]
    fn utf16_offsets_stay_right_in_any_order_and_after_edits() {
        fn check(buffer: &TextBuffer) {
            let text = buffer.text();
            let places: Vec<_> = (0..=text.len())
                .filter(|&at| text.is_char_boundary(at))
                .map(|at| (at, text[..at].encode_utf16().count()))
                .collect();
            for &(from, _) in &places {
                for &(utf8, utf16) in &places {
                    buffer.offset_to_utf16(from);
                    assert_eq!(buffer.offset_to_utf16(utf8), utf16);
                    buffer.offset_to_utf16(from);
                    assert_eq!(buffer.offset_from_utf16(utf16), utf8);
                }
            }
            // Leaves the end looked up last, which the next edit moves.
            assert_eq!(buffer.offset_from_utf16(usize::MAX), text.len());
        }

        let mut buffer = buffer("aあ😀b二😀c");
        check(&buffer);
        buffer.replace_and_mark_text_in_range(Some(1..4), "にほ😀", None);
        check(&buffer);
        buffer.replace_and_mark_text_in_range(None, "日", None);
        check(&buffer);
        buffer.unmark_text();
        check(&buffer);
        buffer.replace_text_in_range(Some(0..1), "😀é");
        check(&buffer);
        buffer.move_to(0, false);
        buffer.delete();
        check(&buffer);
        buffer.replace_around_cursor(0..2, "𠮟る");
        check(&buffer);
        buffer.set_text("あ");
        check(&buffer);
    }

    #[test]
    fn the_maximum_length_cuts_what_is_typed_and_committed_but_not_what_is_composed() {
        let mut buffer = buffer("ab");
        buffer.set_max_length(Some(4));
        buffer.insert("cdef");
        assert_eq!(buffer.text(), "abcd");

        // Replacing a selection makes room for what replaces it.
        buffer.select_all();
        buffer.insert("😀😀😀");
        assert_eq!(buffer.text(), "😀😀");

        let mut buffer = self::buffer("");
        buffer.set_max_length(Some(2));
        buffer.replace_and_mark_text_in_range(None, "にほんご", None);
        assert_eq!(buffer.text(), "にほんご");
        buffer.replace_text_in_range(None, "日本語");
        assert_eq!(buffer.text(), "日本");
        assert_eq!(buffer.cursor(), "日本".len());
    }

    #[test]
    fn words_are_skipped_over_spaces_and_marks() {
        let mut buffer = buffer("hello, big world");
        buffer.move_word_left(false);
        assert_eq!(buffer.cursor(), "hello, big ".len());
        buffer.move_word_left(false);
        assert_eq!(buffer.cursor(), "hello, ".len());
        buffer.move_word_left(false);
        assert_eq!(buffer.cursor(), 0);
        buffer.move_word_right(false);
        assert_eq!(buffer.cursor(), "hello".len());
        buffer.move_word_right(false);
        assert_eq!(buffer.cursor(), "hello, big".len());

        buffer.select_word_at(2);
        assert_eq!(buffer.selected_text(), Some("hello"));
        buffer.select_word_at("hello, big world".len());
        assert_eq!(buffer.selected_text(), Some("world"));
    }

    #[test]
    fn a_triple_click_selects_the_paragraph() {
        let mut buffer = buffer("");
        buffer.set_multiline(true);
        buffer.set_text("一\n二つ\n\n三");
        for (offset, paragraph) in [
            (0, 0..3),
            (3, 0..3),
            (4, 4..10),
            (10, 4..10),
            (11, 11..11),
            (12, 12..15),
        ] {
            buffer.select_paragraph_at(offset);
            assert_eq!(buffer.selected_range(), paragraph);
        }
    }

    #[test]
    fn a_single_line_buffer_drops_line_breaks() {
        let mut buffer = buffer("a\nb\r\nc");
        assert_eq!(buffer.text(), "abc");
        buffer.set_multiline(true);
        buffer.set_text("a\r\nb\rc");
        assert_eq!(buffer.text(), "a\nb\nc");
    }
}
